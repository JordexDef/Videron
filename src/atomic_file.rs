//! IO for the one file the user selected. Never resolve a path supplied by
//! a workspace, follow the final symlink, or open a destination for truncation.
use crate::legacy_history::{CHANGED, Directory, ENVELOPE_SIZE, LIMIT, MISSING, checked_path};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::Path,
    sync::Mutex,
};

type Result<T> = std::result::Result<T, &'static str>;
pub const EXPECTED: &str = "Перетащите один локальный файл .json или .space";
const READ: &str = "Не удалось прочитать файл пространства";
const WRITE: &str = "Не удалось сохранить файл пространства";
pub(crate) const EXISTS: &str = "Файл уже существует. Выберите другое имя";
const TOO_LARGE: &str = "Файл пространства слишком большой";

// Two editor windows can be looking at the same file. Serialize the final
// compare-and-publish in this process, including independent Save As calls.
static PUBLISH: Mutex<()> = Mutex::new(());

fn source(root: &Directory, path: &Path, limit: usize) -> Result<Vec<u8>> {
    match fs::symlink_metadata(path) {
        Ok(info) if info.is_file() => {}
        Ok(_) => return Err(EXPECTED),
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(MISSING),
        Err(_) => return Err(READ),
    }
    root.bytes(path.file_name().ok_or(EXPECTED)?, limit)
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    let path = checked_path(path).map_err(|_| EXPECTED)?;
    let root = Directory::root(path.parent().ok_or(EXPECTED)?).map_err(|_| READ)?;
    source(&root, &path, ENVELOPE_SIZE).map_err(|e| match e {
        EXPECTED => EXPECTED,
        LIMIT => TOO_LARGE,
        _ => READ,
    })
}

pub fn write(path: &Path, bytes: &[u8], expected: Option<[u8; 32]>) -> Result<()> {
    write_limited(path, bytes, expected, ENVELOPE_SIZE)
}

// Journal framing needs a little more room than the protected payload.
// Enforce the caller's bound for both the new bytes and the CAS read.
pub(crate) fn write_limited(
    path: &Path,
    bytes: &[u8],
    expected: Option<[u8; 32]>,
    limit: usize,
) -> Result<()> {
    write_checked(path, bytes, expected, limit, &|| Ok(()))
}

pub(crate) fn write_checked(
    path: &Path,
    bytes: &[u8],
    expected: Option<[u8; 32]>,
    limit: usize,
    check: &dyn Fn() -> Result<()>,
) -> Result<()> {
    if bytes.len() > limit {
        return Err(TOO_LARGE);
    }
    let path = checked_path(path).map_err(|_| EXPECTED)?;
    let parent = path.parent().ok_or(EXPECTED)?;
    let root = Directory::root(parent).map_err(|_| WRITE)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".videron-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(|_| WRITE)?;
    temp.write_all(bytes).map_err(|_| WRITE)?;
    temp.as_file().sync_all().map_err(|_| WRITE)?;
    let _guard = PUBLISH.lock().map_err(|_| WRITE)?;
    if let Some(expected) = expected {
        let current = source(&root, &path, limit).map_err(|_| CHANGED)?;
        if <[u8; 32]>::from(Sha256::digest(current)) != expected {
            return Err(CHANGED);
        }
        #[cfg(test)]
        tests::interrupt_at_publish(&path);
        // Last authorization check, after temp-file sync and the disk digest.
        check()?;
        temp.persist(&path).map_err(|_| WRITE)?;
    } else {
        check()?;
        temp.persist_noclobber(&path)
            .map_err(|e| match e.error.kind() {
                ErrorKind::AlreadyExists => EXISTS,
                _ => WRITE,
            })?;
    }
    #[cfg(unix)]
    root.handle.sync_all().map_err(|_| WRITE)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    thread_local! {
        static INTERRUPT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    pub(super) fn interrupt_at_publish(path: &Path) {
        if INTERRUPT.get() && path.ends_with("library.json") {
            // Exit without unwinding, after sync_all but before rename.
            std::process::exit(88);
        }
    }

    #[test]
    fn crash_after_sync_before_replace_keeps_the_old_file_and_the_new_edit() {
        use crate::{save_layout::Layout, storage::Store};
        const SOURCE: &[u8] = include_bytes!("../fixtures/protected/library.json");
        const PASSWORD: &str = "workspace-fixture-only";
        const NOTE: &str = "document-fixture-only";
        const EDIT: &str = "Crash test private title before replace";
        const FLAG: &str = "VIDERON_TEMPFILE_TEST";
        if std::env::var_os(FLAG).is_some() {
            let cwd = std::env::current_dir().unwrap();
            assert!(
                cwd.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("vd-before-rename-")
            );
            let path = cwd.join("library.json");
            assert!(fs::read(&path).unwrap() == SOURCE);
            let mut view = Store::open(&path, Some(PASSWORD)).unwrap();
            let mut secret = view.store.unlock("log", NOTE).unwrap();
            view.store.rename("log", Some(&mut secret), EDIT).unwrap();
            INTERRUPT.set(true);
            view.store.flush(&Layout::capture(&view.file.maps)).unwrap();
            panic!("expected interruption");
        }
        let root = tempfile::Builder::new()
            .prefix("vd-before-rename-")
            .tempdir()
            .unwrap();
        let path = root.path().join("library.json");
        fs::write(&path, SOURCE).unwrap();
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.current_dir(root.path()).env(FLAG,"1").args(["--exact","atomic_file::tests::crash_after_sync_before_replace_keeps_the_old_file_and_the_new_edit"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        assert_eq!(cmd.status().unwrap().code(), Some(88));
        assert!(fs::read(&path).unwrap() == SOURCE);
        for f in fs::read_dir(root.path()).unwrap() {
            let data = fs::read(f.unwrap().path()).unwrap();
            for text in [EDIT, PASSWORD, NOTE] {
                assert!(!String::from_utf8_lossy(&data).contains(text));
            }
        }
        let mut next = Store::open(&path, Some(PASSWORD)).unwrap();
        assert!(next.store.recovered());
        assert_eq!(next.store.unlock("log", NOTE).unwrap().title(), EDIT);
        next.store.save(&Layout::capture(&next.file.maps)).unwrap();
        let saved = Store::open(&path, Some(PASSWORD)).unwrap();
        assert!(!saved.store.recovered());
        assert_eq!(saved.store.unlock("log", NOTE).unwrap().title(), EDIT);
    }

    #[test]
    fn only_one_editor_can_publish_against_a_given_digest() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Мой проект.space");
        write(&path, b"old", None).unwrap();
        assert_eq!(write(&path, b"copy", None), Err(EXISTS));
        assert_eq!(read(&path).unwrap(), b"old");
        let before = Some(Sha256::digest(b"old").into());
        thread::scope(|s| {
            let first = s.spawn(|| write(&path, b"first", before));
            let second = s.spawn(|| write(&path, b"second", before));
            match (first.join().unwrap(), second.join().unwrap()) {
                (Ok(()), Err(CHANGED)) => assert_eq!(read(&path).unwrap(), b"first"),
                (Err(CHANGED), Ok(())) => assert_eq!(read(&path).unwrap(), b"second"),
                other => panic!("both windows must observe the same writer: {other:?}"),
            }
        });
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        fs::remove_file(&path).unwrap();
        assert_eq!(write(&path, b"again", before), Err(CHANGED));
        assert!(!path.exists());
    }

    #[test]
    fn reject_directory_and_oversized_input_without_allocating_or_truncating() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read(folder.path()), Err(EXPECTED));
        let path = folder.path().join("large.json");
        let len = ENVELOPE_SIZE as u64 + 1;
        fs::File::create(&path).unwrap().set_len(len).unwrap();
        assert_eq!(read(&path), Err(TOO_LARGE));
        assert!(write(&path, b"new", Some([0; 32])).is_err());
        assert_eq!(path.metadata().unwrap().len(), len);
    }

    #[test]
    fn redirected_document_is_never_read_or_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("original.space");
        let link = folder.path().join("link.space");
        fs::write(&file, b"original").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&file, &link).unwrap();
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_file(&file, &link) {
            if e.raw_os_error() == Some(1314) {
                return;
            }
            panic!("{e}");
        }
        assert!(read(&link).is_err());
        assert!(write(&link, b"copy", None).is_err());
        assert!(write(&link, b"edit", Some(Sha256::digest(b"original").into())).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"original");
        assert!(link.is_symlink());
    }

    #[cfg(windows)]
    #[test]
    fn reject_redirected_windows_paths_before_any_access() {
        for value in [
            r"\\host\share\x.json",
            r"\\.\pipe\x.json",
            r"C:\test:ads.json",
        ] {
            let unsafe_path = Path::new(value);
            assert_eq!(read(unsafe_path), Err(EXPECTED));
            assert_eq!(write(unsafe_path, b"test", None), Err(EXPECTED));
        }
    }
}
