//! Stage a complete export beside its destination. Only the final rename
//! makes the chosen name visible, and that rename must never replace a file
//! or even an empty directory.
use super::{ASSETS, Batch, CANCELLED, Format, INVALID, LIMIT, MAX_ENTRIES, Result, names::key};
use crate::legacy_history::{Directory, checked_path};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const WRITE: &str = "Не удалось записать экспорт. Проверьте папку назначения";
const EXISTS: &str = "Файл или папка уже существует. Выберите другое имя";
const PAYLOAD: &str = "contents";

fn check(cancel: &dyn Fn() -> bool) -> Result<()> {
    if cancel() { Err(CANCELLED) } else { Ok(()) }
}

fn component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 120
        || name.trim() != name
        || name.ends_with('.')
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || name.contains(char::is_control)
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
}

struct Plan<'a> {
    directories: Vec<&'a str>,
    files: Vec<(&'a str, &'a [u8], CompressionMethod)>,
}

fn prepare<'a>(batch: &'a Batch, cancel: &dyn Fn() -> bool) -> Result<Plan<'a>> {
    if batch.files.is_empty() || !component(&batch.name) {
        return Err(INVALID);
    }
    if batch.directories.len() + batch.files.len() > MAX_ENTRIES {
        return Err(LIMIT);
    }
    // Register implicit parents too. A/B.md + a/C.md is ambiguous even
    // when the destination filesystem itself is case-sensitive.
    let mut names = HashMap::new();
    let mut directories = Vec::new();
    let mut claim = |mut path: &'a str, mut dir: bool| -> Result<()> {
        check(cancel)?;
        if path.len() > 4096 || path.split('/').count() > 64 || !path.split('/').all(component) {
            return Err(INVALID);
        }
        loop {
            let folded = key(path);
            if let Some(&(previous, is_dir)) = names.get(&folded) {
                return if dir && is_dir && previous == path {
                    Ok(())
                } else {
                    Err(INVALID)
                };
            }
            if names.len() == MAX_ENTRIES {
                return Err(LIMIT);
            }
            names.insert(folded, (path, dir));
            if dir {
                directories.push(path);
            }
            let Some((parent, _)) = path.rsplit_once('/') else {
                return Ok(());
            };
            path = parent;
            dir = true;
        }
    };
    for name in &batch.directories {
        claim(name, true)?;
    }
    let mut files = Vec::with_capacity(batch.files.len());
    let mut remaining = 128 << 20;
    for (name, data) in &batch.files {
        claim(name, false)?;
        if data.len() > 64 << 20 || data.len() > remaining {
            return Err(LIMIT);
        }
        remaining -= data.len();
        let ext = name.rsplit_once('.').ok_or(INVALID)?.1.to_ascii_lowercase();
        let method = match ext.as_str() {
            "md" | "csv" | "tsv" => {
                std::str::from_utf8(data).map_err(|_| INVALID)?;
                CompressionMethod::Deflated
            }
            "bin" if name.rsplit_once('/').is_some_and(|(dir, _)| dir == ASSETS) => {
                CompressionMethod::Stored
            }
            _ => {
                let kind = crate::note_import::raster_type(data).ok_or(INVALID)?;
                if kind != ext && !(kind == "jpeg" && ext == "jpg") {
                    return Err(INVALID);
                }
                CompressionMethod::Stored
            }
        };
        files.push((name.as_str(), data.as_slice(), method));
    }
    directories.sort_unstable();
    Ok(Plan { directories, files })
}

fn write_data(mut output: impl Write, data: &[u8], cancel: &dyn Fn() -> bool) -> Result<()> {
    for chunk in data.chunks(64 * 1024) {
        check(cancel)?;
        output.write_all(chunk).map_err(|_| WRITE)?;
    }
    Ok(())
}

fn archive(stage: &Directory, plan: &Plan<'_>, cancel: &dyn Fn() -> bool) -> Result<()> {
    let file = create_file(stage, PAYLOAD)?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let now = jiff::tz::TimeZone::UTC.to_datetime(jiff::Timestamp::now());
    let time = zip::DateTime::from_date_and_time(
        now.year() as u16,
        now.month() as u8,
        now.day() as u8,
        now.hour() as u8,
        now.minute() as u8,
        now.second() as u8,
    )
    .unwrap_or_default();
    let options = SimpleFileOptions::default().last_modified_time(time);
    for &path in &plan.directories {
        check(cancel)?;
        zip.add_directory(path, options.unix_permissions(0o700))
            .map_err(|_| WRITE)?;
    }
    for &(path, data, method) in &plan.files {
        check(cancel)?;
        zip.start_file(
            path,
            options.unix_permissions(0o600).compression_method(method),
        )
        .map_err(|_| WRITE)?;
        write_data(&mut zip, data, cancel)?;
    }
    let mut output = zip.finish().map_err(|_| WRITE)?;
    output.flush().map_err(|_| WRITE)?;
    output.get_ref().sync_all().map_err(|_| WRITE)
}

// Each step opens one child without following redirects. Keep ancestor
// handles live throughout creation, including on Windows.
fn with_parent<T>(
    dir: &Directory,
    path: &str,
    create: impl FnOnce(&Directory, &str) -> Result<T>,
) -> Result<T> {
    if let Some((name, rest)) = path.split_once('/') {
        let child = dir.child(name).map_err(|_| WRITE)?;
        with_parent(&child, rest, create)
    } else {
        create(dir, path)
    }
}

fn create_dir(dir: &Directory, name: &str) -> Result<()> {
    #[cfg(windows)]
    std::fs::create_dir(dir.path.join(name)).map_err(|_| WRITE)?;
    #[cfg(unix)]
    rustix::fs::mkdirat(
        &dir.handle,
        name,
        rustix::fs::Mode::from_bits_truncate(0o700),
    )
    .map_err(|_| WRITE)?;
    Ok(())
}

fn create_file(dir: &Directory, name: &str) -> Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        File::options()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(dir.path.join(name))
            .map_err(|_| WRITE)
    }
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, openat};
        openat(
            &dir.handle,
            name,
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::from_bits_truncate(0o600),
        )
        .map(File::from)
        .map_err(|_| WRITE)
    }
}

fn folder(stage: &Directory, plan: &Plan<'_>, cancel: &dyn Fn() -> bool) -> Result<()> {
    create_dir(stage, PAYLOAD)?;
    let root = stage.child(PAYLOAD).map_err(|_| WRITE)?;
    for &name in &plan.directories {
        check(cancel)?;
        with_parent(&root, name, create_dir)?;
    }
    // Opening paths, exclusive creation and cancellation stay on this thread.
    // Overlap only durable flushes. Each worker owns at most one handle. The
    // stage cannot be published or removed until they have all finished.
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        if plan.files.len() >= 32 {
            for _ in 0..4 {
                let (send, receive) = std::sync::mpsc::sync_channel::<File>(0);
                let worker = std::thread::Builder::new().spawn_scoped(scope, move || {
                    for file in receive {
                        file.sync_all().map_err(|_| WRITE)?;
                    }
                    Ok(())
                });
                match worker {
                    Ok(join) => workers.push((send, join)),
                    Err(_) => break,
                }
            }
        }
        let mut result = plan
            .files
            .iter()
            .enumerate()
            .try_for_each(|(i, &(name, data, _))| {
                check(cancel)?;
                let file = with_parent(&root, name, create_file)?;
                write_data(&file, data, cancel)?;
                if workers.is_empty() {
                    file.sync_all().map_err(|_| WRITE)
                } else {
                    workers[i % workers.len()].0.send(file).map_err(|_| WRITE)
                }
            });
        for (send, join) in workers {
            drop(send);
            result = result.and(join.join().unwrap_or(Err(WRITE)));
        }
        result
    })
}

struct Stage<'a> {
    parent: &'a Directory,
    dir: Directory,
    // Drop the Windows directory guard before TempDir removes the tree.
    #[cfg(windows)]
    _temp: tempfile::TempDir,
    #[cfg(unix)]
    name: String,
    #[cfg(unix)]
    plan: &'a Plan<'a>,
}

impl<'a> Stage<'a> {
    #[cfg(windows)]
    fn new(parent: &'a Directory, _: &Plan<'_>) -> Result<Self> {
        let temp = tempfile::Builder::new()
            .prefix(".videron-export-")
            .rand_bytes(20)
            .tempdir_in(&parent.path)
            .map_err(|_| WRITE)?;
        let name = temp
            .path()
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(WRITE)?;
        let dir = parent.child(name).map_err(|_| WRITE)?;
        Ok(Self {
            parent,
            dir,
            _temp: temp,
        })
    }

    #[cfg(unix)]
    fn new(parent: &'a Directory, plan: &'a Plan<'a>) -> Result<Self> {
        use rustix::fs::{AtFlags, unlinkat};
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| WRITE)?;
        let name = format!(".videron-export-{:032x}", u128::from_le_bytes(random));
        create_dir(parent, &name)?;
        let dir = parent.child(&name).map_err(|_| {
            let _ = unlinkat(&parent.handle, name.as_str(), AtFlags::REMOVEDIR);
            WRITE
        })?;
        Ok(Self {
            parent,
            dir,
            name,
            plan,
        })
    }
}

// An open Unix directory can be renamed while the export runs. Clean up
// only planned names relative to the original handles, never the old path.
#[cfg(unix)]
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        use rustix::fs::{AtFlags, unlinkat};
        let remove = |dir: &Directory, name: &str, flags| {
            unlinkat(&dir.handle, name, flags).map_err(|_| WRITE)
        };
        if let Ok(root) = self.dir.child(PAYLOAD) {
            for &(path, _, _) in &self.plan.files {
                let _ = with_parent(&root, path, |dir, name| remove(dir, name, AtFlags::empty()));
            }
            for &path in self.plan.directories.iter().rev() {
                let _ = with_parent(&root, path, |dir, name| {
                    remove(dir, name, AtFlags::REMOVEDIR)
                });
            }
            let _ = remove(&self.dir, PAYLOAD, AtFlags::REMOVEDIR);
        } else {
            let _ = remove(&self.dir, PAYLOAD, AtFlags::empty());
        }
        let _ = remove(self.parent, &self.name, AtFlags::REMOVEDIR);
    }
}

#[cfg(windows)]
fn publish(stage: &Stage<'_>, name: &str) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
    // checked_path permits only absolute disk and verbatim disk paths.
    // Supply the long-path prefix ourselves for the direct Win32 call.
    let wide = |path: PathBuf| {
        let mut path = path.into_os_string();
        if !path.as_encoded_bytes().starts_with(br"\\?\") {
            let mut extended = std::ffi::OsString::from(r"\\?\");
            extended.push(path);
            path = extended;
        }
        path.encode_wide().chain([0]).collect::<Vec<_>>()
    };
    let from = wide(stage.dir.path.join(PAYLOAD));
    let to = wide(stage.parent.path.join(name));
    // SAFETY: both paths are NUL-terminated buffers live for this call.
    // Omitting MOVEFILE_REPLACE_EXISTING makes collisions atomic.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn publish(stage: &Stage<'_>, name: &str) -> io::Result<()> {
    rustix::fs::renameat_with(
        &stage.dir.handle,
        PAYLOAD,
        &stage.parent.handle,
        name,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(io::Error::from)
}

#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android"
)))]
fn publish(_: &Stage<'_>, _: &str) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub(super) fn write(
    batch: &Batch,
    format: Format,
    destination: &Path,
    cancel: &dyn Fn() -> bool,
) -> Result<PathBuf> {
    check(cancel)?;
    let path = checked_path(destination).map_err(|_| INVALID)?;
    let (parent, base, attempts) = match format {
        Format::Folder => (path.as_path(), batch.name.as_str(), 10_000),
        Format::Zip => {
            let name = destination
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or(INVALID)?;
            if !component(name) || !name.to_ascii_lowercase().ends_with(".zip") {
                return Err(INVALID);
            }
            (path.parent().ok_or(INVALID)?, name, 1)
        }
    };
    let plan = prepare(batch, cancel)?;
    let root = Directory::root(parent).map_err(|_| WRITE)?;
    if matches!(format, Format::Zip) && path.symlink_metadata().is_ok() {
        return Err(EXISTS);
    }
    check(cancel)?;
    let stage = Stage::new(&root, &plan)?;
    match format {
        Format::Folder => folder(&stage.dir, &plan, cancel)?,
        Format::Zip => archive(&stage.dir, &plan, cancel)?,
    }
    for i in 1..=attempts {
        let candidate = if i == 1 {
            base.to_owned()
        } else {
            let suffix = format!(" ({i})");
            let stem =
                base[..base.floor_char_boundary(120 - suffix.len())].trim_end_matches(['.', ' ']);
            format!("{stem}{suffix}")
        };
        let target = parent.join(&candidate);
        check(cancel)?;
        match publish(&stage, &candidate) {
            Ok(()) => return Ok(target),
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    || target.symlink_metadata().is_ok() =>
            {
                continue;
            }
            Err(_) => return Err(WRITE),
        }
    }
    Err(EXISTS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs, io::Read, thread};

    fn sample() -> Batch {
        Batch {
            name: "Проект".into(),
            directories: vec!["Пустая/Ещё".into()],
            files: vec![
                ("Работа/День.md".into(), "# Пример\n".as_bytes().to_vec()),
                ("_attachments/test.bin".into(), vec![0, 255, 1]),
            ],
            summary: Default::default(),
        }
    }

    #[test]
    fn large_export_waits_for_flush_and_cleans_up_on_cancellation() {
        let temp = tempfile::tempdir().unwrap();
        let mut batch = sample();
        batch.directories.clear();
        batch.files = (0..128)
            .map(|i| (format!("Notes/{i}.md"), format!("# Note {i}").into_bytes()))
            .collect();
        let interrupted = Cell::new(false);
        let cancel = || {
            let midway = fs::read_dir(temp.path())
                .unwrap()
                .flatten()
                .any(|dir| dir.path().join("contents/Notes/40.md").exists());
            interrupted.set(midway);
            midway
        };
        assert_eq!(
            write(&batch, Format::Folder, temp.path(), &cancel),
            Err(CANCELLED)
        );
        assert!(interrupted.get());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
        let folder = write(&batch, Format::Folder, temp.path(), &|| false).unwrap();
        for (name, data) in batch.files {
            assert_eq!(fs::read(folder.join(name)).unwrap(), data);
        }
    }

    #[test]
    fn concurrent_folders_skip_an_existing_empty_directory() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path();
        let original = parent.join("Проект");
        fs::create_dir(&original).unwrap();
        let batch = sample();
        let export = || write(&batch, Format::Folder, parent, &|| false).unwrap();
        let mut paths = thread::scope(|s| {
            let other = s.spawn(export);
            [export(), other.join().unwrap()]
        });
        paths.sort();
        assert_eq!(
            paths,
            [parent.join("Проект (2)"), parent.join("Проект (3)")]
        );
        for dir in paths {
            assert!(dir.join("Пустая/Ещё").is_dir());
            for (name, data) in &batch.files {
                assert_eq!(&fs::read(dir.join(name)).unwrap(), data);
            }
        }
        assert_eq!(fs::read_dir(original).unwrap().count(), 0);
        assert_eq!(fs::read_dir(parent).unwrap().count(), 3);
    }

    #[test]
    fn archive_preserves_names_empty_directories_and_binary_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Проект.ZIP");
        let batch = sample();
        assert_eq!(
            write(&batch, Format::Zip, &path, &|| false),
            Ok(path.clone())
        );
        let mut zip = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
        assert!(zip.by_name("Пустая/Ещё/").unwrap().is_dir());
        for (name, expected) in &batch.files {
            let mut item = zip.by_name(name).unwrap();
            let method = if name.ends_with(".md") {
                CompressionMethod::Deflated
            } else {
                CompressionMethod::Stored
            };
            assert_eq!(item.compression(), method);
            let mut actual = Vec::new();
            item.read_to_end(&mut actual).unwrap();
            assert_eq!(&actual, expected);
        }
        assert_eq!(write(&batch, Format::Zip, &path, &|| false), Err(EXISTS));
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn last_check_can_cancel_or_race_with_another_zip_writer() {
        let batch = sample();
        for format in [Format::Folder, Format::Zip] {
            let dest = |parent: &Path| match format {
                Format::Folder => parent.to_owned(),
                Format::Zip => parent.join("vault.zip"),
            };
            // Count the successful write's checkpoints so this test always
            // interrupts immediately before publication.
            let trial = tempfile::tempdir().unwrap();
            let count = Cell::new(0);
            write(&batch, format, &dest(trial.path()), &|| {
                count.set(count.get() + 1);
                false
            })
            .unwrap();
            let last = count.get();
            let temp = tempfile::tempdir().unwrap();
            let path = dest(temp.path());
            for stop in [last - 1, last] {
                count.set(0);
                assert_eq!(
                    write(&batch, format, &path, &|| {
                        count.set(count.get() + 1);
                        count.get() == stop
                    }),
                    Err(CANCELLED)
                );
                assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
            }
            if format == Format::Zip {
                count.set(0);
                assert_eq!(
                    write(&batch, format, &path, &|| {
                        count.set(count.get() + 1);
                        if count.get() == last {
                            fs::write(&path, b"existing").unwrap()
                        }
                        false
                    }),
                    Err(EXISTS)
                );
                assert_eq!(fs::read(&path).unwrap(), b"existing");
                assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
            }
        }
    }

    #[test]
    fn rejects_traversal_devices_bad_assets_and_conflicting_parents() {
        let temp = tempfile::tempdir().unwrap();
        let mut batch = sample();
        for name in [
            "../escape.md",
            "a/./b.md",
            "a//b.md",
            "D:/note.md",
            "a\\b.md",
            "demo:ads.md",
            "COM¹.md",
            "bad.jpg",
            "file.bin",
            "test.html",
            "работа/other.md",
            "Работа/День.md/other.md",
            "Работа/День.md",
        ] {
            batch.files[1].0 = name.into();
            for format in [Format::Folder, Format::Zip] {
                let path = match format {
                    Format::Folder => temp.path().to_owned(),
                    Format::Zip => temp.path().join("output.zip"),
                };
                assert_eq!(
                    write(&batch, format, &path, &|| false),
                    Err(INVALID),
                    "{name}"
                );
            }
        }
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_cleans_the_original_directory_after_a_parent_rename() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("selected");
        let moved = temp.path().join("moved");
        fs::create_dir(&parent).unwrap();
        let result = write(&sample(), Format::Folder, &parent, &|| {
            let Some(entry) = fs::read_dir(&parent).unwrap().next() else {
                return false;
            };
            let stage = entry.unwrap().path();
            if !stage.join(PAYLOAD).join("Работа/День.md").is_file() {
                return false;
            }
            fs::rename(&parent, &moved).unwrap();
            fs::create_dir_all(&stage).unwrap();
            fs::write(stage.join("unrelated"), b"keep").unwrap();
            true
        });
        assert_eq!(result, Err(CANCELLED));
        assert_eq!(fs::read_dir(moved).unwrap().count(), 0);
        let other = fs::read_dir(parent)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(fs::read(other.join("unrelated")).unwrap(), b"keep");
    }
}
