//! A .ref is local consent. Both active and pending markers contain only
//! random bytes encoded in hex. No key, password, path or title is persisted.
use super::native;
use crate::{
    atomic_file,
    legacy_history::{Directory, LIMIT, MISSING, checked_path, valid_id},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, &'static str>;
const ACCESS: &str = "Не удалось открыть настройки запоминания на этом устройстве";
const INVALID: &str = "Повреждена ссылка на сохранённый ключ. Удалите её и введите пароль заново.";
const PENDING: &str =
    "Запоминание отключено. Разблокируйте системное хранилище для удаления ключа.";

struct Slot<'a> {
    dir: PathBuf,
    target: &'a str,
    active: String,
    removing: String,
    root: Directory,
    // Pin the profile directory during operations on its children.
    _profile: Directory,
}

fn directory(path: &Path, create: bool) -> Result<Option<Directory>> {
    match Directory::root(path) {
        Ok(d) => return Ok(Some(d)),
        Err(MISSING) if !create => return Ok(None),
        Err(MISSING) => {}
        Err(_) => return Err(ACCESS),
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(err) = builder.recursive(true).create(path)
        && err.kind() != ErrorKind::AlreadyExists
    {
        return Err(ACCESS);
    }
    Directory::root(path).map(Some).map_err(|_| ACCESS)
}

impl<'a> Slot<'a> {
    fn open(dir: &Path, target: &'a str, create: bool) -> Result<Option<Self>> {
        if !valid_id(target)
            || !dir.is_absolute()
            || dir.components().any(|c| matches!(c, Component::ParentDir))
        {
            return Err(ACCESS);
        }
        let dir = checked_path(dir).map_err(|_| ACCESS)?;
        let Some(profile) = directory(dir.parent().ok_or(ACCESS)?, create)? else {
            return Ok(None);
        };
        let Some(root) = directory(&dir, create)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            target,
            dir,
            active: format!("{target}.ref"),
            removing: format!("{target}.ref.removing"),
            root,
            _profile: profile,
        }))
    }

    /// Keep a stable, empty lock file. The OS releases the lock on process
    /// termination. Multiple instances must serialize the native operation
    /// and publication or revocation of its pointer as one transaction.
    fn lock(&self) -> Result<File> {
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            const REPARSE: u32 = 0x400;
            let file = File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(3)
                .custom_flags(OPEN_REPARSE_POINT)
                .open(self.dir.join(".lock"))
                .map_err(|_| ACCESS)?;
            if file.metadata().map_err(|_| ACCESS)?.file_attributes() & REPARSE != 0 {
                return Err(ACCESS);
            }
            file
        };
        #[cfg(unix)]
        let file: File = {
            use rustix::fs::{Mode, OFlags, openat};
            let open = || {
                openat(
                    &self.root.handle,
                    ".lock",
                    OFlags::RDWR
                        | OFlags::CREATE
                        | OFlags::CLOEXEC
                        | OFlags::NOFOLLOW
                        | OFlags::NONBLOCK,
                    Mode::from_bits_truncate(0o600),
                )
            };
            let fd = open();
            // Darwin can return ENOENT to the losing openat(O_CREAT) calls
            // when several windows create the first lock together. Retry once
            // against the same pinned directory with all safeguards intact.
            #[cfg(target_os = "macos")]
            let fd = match fd {
                Err(rustix::io::Errno::NOENT) => open(),
                other => other,
            };
            fd.map_err(|_| ACCESS)?.into()
        };
        if !file.metadata().map_err(|_| ACCESS)?.is_file() {
            return Err(ACCESS);
        }
        file.lock().map_err(|_| ACCESS)?;
        Ok(file)
    }

    fn item(&self, name: &str) -> Result<Option<String>> {
        let bytes = match self.root.bytes(name.as_ref(), 64) {
            Ok(raw) => raw,
            Err(MISSING) => return Ok(None),
            Err(LIMIT) => return Err(INVALID),
            Err(_) => return Err(ACCESS),
        };
        let nonce = std::str::from_utf8(&bytes).map_err(|_| INVALID)?;
        if !valid_id(nonce) {
            return Err(INVALID);
        }
        // Copying a marker onto another target must not grant access to,
        // update, or even delete that other target's credential.
        let digest = Sha256::new()
            .chain_update(b"Videron Rust local consent v1\0")
            .chain_update(self.target)
            .chain_update(nonce)
            .finalize();
        Ok(Some(digest.iter().map(|b| format!("{b:02x}")).collect()))
    }

    fn move_marker(&self, from: &str, to: &str) -> Result<()> {
        #[cfg(windows)]
        fs::rename(self.dir.join(from), self.dir.join(to)).map_err(|_| ACCESS)?;
        #[cfg(unix)]
        {
            let parent = &self.root.handle;
            rustix::fs::renameat(parent, from, parent, to).map_err(|_| ACCESS)?;
            parent.sync_all().map_err(|_| ACCESS)?;
        }
        Ok(())
    }

    fn unlink(&self, name: &str) -> Result<()> {
        #[cfg(windows)]
        fs::remove_file(self.dir.join(name)).map_err(|_| ACCESS)?;
        #[cfg(unix)]
        {
            rustix::fs::unlinkat(&self.root.handle, name, rustix::fs::AtFlags::empty())
                .map_err(|_| ACCESS)?;
            self.root.handle.sync_all().map_err(|_| ACCESS)?;
        }
        Ok(())
    }

    fn finish(&self, remove: &impl Fn(&str) -> Result<()>) -> Result<()> {
        match self.item(&self.removing) {
            Ok(None) => return Ok(()),
            Ok(Some(item)) => remove(&item).map_err(|_| PENDING)?,
            // A malformed marker cannot identify an OS item. Never use
            // malformed identifiers with a credential API.
            Err(INVALID) => {}
            Err(e) => return Err(e),
        }
        self.unlink(&self.removing)
    }
    fn forget(&self, remove: impl Fn(&str) -> Result<()>) -> Result<()> {
        let _lock = self.lock()?;
        self.finish(&remove)?;
        match self.item(&self.active) {
            Ok(None) => return Ok(()),
            Err(INVALID) => return self.unlink(&self.active),
            Err(e) => return Err(e),
            Ok(Some(_)) => {}
        }
        self.remove_active(&remove)
    }
    // Called with the slot locked and pending removals complete.
    fn remove_active(&self, remove: &impl Fn(&str) -> Result<()>) -> Result<()> {
        // Opt out locally *before* touching a possibly locked system vault.
        self.move_marker(&self.active, &self.removing)?;
        self.finish(remove)
    }
    #[cfg(feature = "server")]
    fn forget_if(
        &self,
        load: impl FnOnce(&str) -> Result<Option<Zeroizing<Vec<u8>>>>,
        remove: impl Fn(&str) -> Result<()>,
        matches: impl FnOnce(&[u8]) -> bool,
    ) -> Result<()> {
        let _lock = self.lock()?;
        self.finish(&remove)?;
        let Some(item) = self.item(&self.active)? else {
            return Ok(());
        };
        match load(&item)? {
            Some(data) if matches(&data) => self.remove_active(&remove),
            Some(_) => Ok(()),
            None => self.unlink(&self.active),
        }
    }
    fn read(
        &self,
        load: impl FnOnce(&str) -> Result<Option<Zeroizing<Vec<u8>>>>,
        remove: impl Fn(&str) -> Result<()>,
    ) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let _lock = self.lock()?;
        self.finish(&remove)?;
        let Some(item) = self.item(&self.active)? else {
            return Ok(None);
        };
        let value = load(&item)?;
        if value.is_none() {
            self.unlink(&self.active)?;
            return Err(super::REMOVED);
        }
        Ok(value)
    }

    fn enroll(
        &self,
        bytes: &[u8],
        store: impl FnOnce(&str, &[u8]) -> Result<()>,
        remove: impl Fn(&str) -> Result<()>,
    ) -> Result<()> {
        let _lock = self.lock()?;
        self.finish(&remove)?;
        let replacing = match self.item(&self.active) {
            // A macOS item retains the creating build's ACL even when a write
            // from a newer build succeeds. Give a re-enrollment its own ACL.
            Ok(Some(item)) if !cfg!(target_os = "macos") => return store(&item, bytes),
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(INVALID) => {
                self.unlink(&self.active)?;
                false
            }
            Err(e) => return Err(e),
        };
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|_| ACCESS)?;
        let nonce: String = random.iter().map(|b| format!("{b:02x}")).collect();
        // Keep the new credential disabled and recoverable if interrupted
        // between creation in the keychain and publishing the .ref.
        atomic_file::write(&self.dir.join(&self.removing), nonce.as_bytes(), None)
            .map_err(|_| ACCESS)?;
        let item = self.item(&self.removing)?.ok_or(ACCESS)?;
        if let Err(e) = store(&item, bytes) {
            self.unlink(&self.removing)?;
            return Err(e);
        }
        #[cfg(target_os = "macos")]
        if replacing {
            // On either side of the swap, .ref is usable and .removing is
            // the only record eligible for cleanup, including after a crash.
            use rustix::fs::{RenameFlags, renameat_with};
            let dir = &self.root.handle;
            if renameat_with(
                dir,
                &self.removing,
                dir,
                &self.active,
                RenameFlags::EXCHANGE,
            )
            .is_err()
            {
                self.finish(&remove)?;
                return Err(ACCESS);
            }
            dir.sync_all().map_err(|_| ACCESS)?;
            return self.finish(&remove).map_err(|_| super::CLEANUP_PENDING);
        }
        #[cfg(not(target_os = "macos"))]
        debug_assert!(!replacing);
        if let Err(e) = self.move_marker(&self.removing, &self.active) {
            self.finish(&remove)?;
            return Err(e);
        }
        Ok(())
    }
}

pub(crate) fn put(dir: &Path, target: &str, bytes: &[u8]) -> Result<()> {
    Slot::open(dir, target, true)?
        .ok_or(ACCESS)?
        .enroll(bytes, native::put, native::delete)
}
pub(crate) fn get(dir: &Path, target: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
    let Some(slot) = Slot::open(dir, target, false)? else {
        return Ok(None);
    };
    slot.read(native::get, native::delete)
}
pub(crate) fn delete(dir: &Path, target: &str) -> Result<()> {
    let Some(slot) = Slot::open(dir, target, false)? else {
        return Ok(());
    };
    slot.forget(native::delete)
}
#[cfg(feature = "server")]
pub(crate) fn delete_if(
    dir: &Path,
    target: &str,
    matches: impl FnOnce(&[u8]) -> bool,
) -> Result<()> {
    let Some(slot) = Slot::open(dir, target, false)? else {
        return Ok(());
    };
    slot.forget_if(native::get, native::delete, matches)
}
pub(crate) fn enabled(dir: &Path, target: &str) -> Result<bool> {
    let Some(slot) = Slot::open(dir, target, false)? else {
        return Ok(false);
    };
    Ok(slot.item(&slot.active)?.is_some())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashMap, sync::Mutex, thread};

    #[derive(Default)]
    struct Mock(Mutex<HashMap<String, Zeroizing<Vec<u8>>>>);
    impl Mock {
        fn remove(&self, id: &str) -> Result<()> {
            assert!(valid_id(id));
            self.0.lock().unwrap().remove(id);
            Ok(())
        }
        fn enroll(&self, slot: &Slot, bytes: &[u8]) -> Result<()> {
            slot.enroll(
                bytes,
                |id, value| {
                    assert!(valid_id(id));
                    self.0
                        .lock()
                        .unwrap()
                        .insert(id.to_owned(), Zeroizing::new(value.to_owned()));
                    Ok(())
                },
                |id| self.remove(id),
            )
        }
        fn read(&self, slot: &Slot) -> Result<Option<Zeroizing<Vec<u8>>>> {
            slot.read(
                |id| Ok(self.0.lock().unwrap().get(id).cloned()),
                |id| self.remove(id),
            )
        }
    }

    #[cfg(feature = "server")]
    #[test]
    fn delayed_revocation_keeps_a_new_credential_in_the_same_slot() {
        let tmp = tempfile::tempdir().unwrap();
        let target = "a".repeat(64);
        let dir = tmp.path().join("server-access");
        let slot = Slot::open(&dir, &target, true).unwrap().unwrap();
        let mock = Mock::default();
        let revoke = |rejected: &[u8]| {
            slot.forget_if(
                |id| Ok(mock.0.lock().unwrap().get(id).cloned()),
                |id| mock.remove(id),
                |value| value == rejected,
            )
            .unwrap()
        };
        mock.enroll(&slot, b"old").unwrap();
        mock.enroll(&slot, b"new").unwrap();
        revoke(b"old");
        assert_eq!(&**mock.read(&slot).unwrap().unwrap(), b"new");
        revoke(b"new");
        assert!(mock.read(&slot).unwrap().is_none());
        assert!(mock.0.lock().unwrap().is_empty());
    }

    #[test]
    fn only_a_random_marker_is_written_and_missing_items_can_be_reenrolled() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path().join("profile").join("saved-unlock");
        let target = "a".repeat(64);
        let mock = Mock::default();
        assert!(!enabled(&dir, &target).unwrap());
        assert!(!dir.exists());
        let slot = Slot::open(&dir, &target, true).unwrap().unwrap();
        mock.enroll(&slot, b"synthetic-key").unwrap();
        drop(slot);
        let slot = Slot::open(&dir, &target, false).unwrap().unwrap();
        assert!(enabled(&dir, &target).unwrap());
        assert_eq!(&**mock.read(&slot).unwrap().unwrap(), b"synthetic-key");
        let nonce = fs::read_to_string(dir.join(&slot.active)).unwrap();
        assert!(valid_id(&nonce));
        assert_ne!(nonce, target);
        assert!(fs::metadata(dir.join(".lock")).unwrap().len() == 0);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        mock.0.lock().unwrap().clear();
        assert_eq!(mock.read(&slot), Err(crate::device::REMOVED));
        assert!(!enabled(&dir, &target).unwrap());
        mock.enroll(&slot, b"replacement").unwrap();
        assert_ne!(fs::read_to_string(dir.join(&slot.active)).unwrap(), nonce);
    }

    #[test]
    fn opt_out_disables_access_even_when_vault_is_locked_then_retries_on_open() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("saved-unlock");
        let target = "b".repeat(64);
        let mock = Mock::default();
        let slot = Slot::open(&dir, &target, true).unwrap().unwrap();
        mock.enroll(&slot, b"sample").unwrap();
        assert_eq!(slot.forget(|_| Err("locked")), Err(PENDING));
        assert!(!enabled(&dir, &target).unwrap());
        assert!(dir.join(&slot.removing).exists());
        assert_eq!(
            slot.read(|_| panic!("disabled credential"), |_| Err("locked")),
            Err(PENDING)
        );
        assert_eq!(
            slot.enroll(
                b"another",
                |_, _| panic!("unfinished removal"),
                |_| Err("locked")
            ),
            Err(PENDING)
        );
        assert_eq!(mock.0.lock().unwrap().len(), 1);
        assert!(mock.read(&slot).unwrap().is_none());
        assert!(!dir.join(&slot.removing).exists());
        assert!(mock.0.lock().unwrap().is_empty());
        slot.forget(|_| panic!("already deleted")).unwrap();
    }

    #[test]
    fn invalid_or_copied_marker_never_selects_another_targets_key() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("saved-unlock");
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let first = Slot::open(&dir, &a, true).unwrap().unwrap();
        let second = Slot::open(&dir, &b, true).unwrap().unwrap();
        let mock = Mock::default();
        mock.enroll(&first, b"key A").unwrap();
        fs::copy(dir.join(&first.active), dir.join(&second.active)).unwrap();
        second.forget(|id| mock.remove(id)).unwrap();
        assert_eq!(&**mock.read(&first).unwrap().unwrap(), b"key A");
        for bad in ["a".repeat(63), "A".repeat(64), "f".repeat(65)] {
            fs::write(dir.join(&second.active), bad).unwrap();
            assert_eq!(enabled(&dir, &b), Err(INVALID));
            assert_eq!(second.read(|_| panic!(), |_| panic!()), Err(INVALID));
            second.forget(|_| panic!("invalid id")).unwrap();
            assert!(!dir.join(&second.active).exists());
        }
        fs::write(dir.join(&second.active), b"broken").unwrap();
        mock.enroll(&second, b"key B").unwrap();
        assert_eq!(&**mock.read(&second).unwrap().unwrap(), b"key B");
        assert!(enabled(&dir, "../escape").is_err());
    }

    #[test]
    fn failed_enrollment_never_activates_and_interrupted_enrollment_is_reclaimed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("saved-unlock");
        let target = "a".repeat(64);
        let slot = Slot::open(&dir, &target, true).unwrap().unwrap();
        assert_eq!(
            slot.enroll(b"sample", |_, _| Err("offline"), |_| panic!()),
            Err("offline")
        );
        assert!(!enabled(&dir, &target).unwrap());
        let mock = Mock::default();
        mock.enroll(&slot, b"sample").unwrap();
        assert_eq!(slot.read(|_| Err("locked"), |_| panic!()), Err("locked"));
        assert!(enabled(&dir, &target).unwrap());
        assert_eq!(&**mock.read(&slot).unwrap().unwrap(), b"sample");
        slot.move_marker(&slot.active, &slot.removing).unwrap();
        assert!(!enabled(&dir, &target).unwrap());
        assert!(mock.read(&slot).unwrap().is_none());
        assert!(mock.0.lock().unwrap().is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_keychain_reenrollment_rotates_account_only_after_success() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("saved-unlock");
        let target = "a".repeat(64);
        let slot = Slot::open(&dir, &target, true).unwrap().unwrap();
        let mock = Mock::default();
        mock.enroll(&slot, b"old").unwrap();
        let old = slot.item(&slot.active).unwrap().unwrap();
        assert_eq!(
            slot.enroll(
                b"bad",
                |id, _| {
                    assert_ne!(id, old);
                    Err("denied")
                },
                |_| panic!("keep the working credential")
            ),
            Err("denied")
        );
        assert_eq!(&**mock.read(&slot).unwrap().unwrap(), b"old");
        mock.enroll(&slot, b"new").unwrap();
        assert_ne!(slot.item(&slot.active).unwrap().unwrap(), old);
        assert!(!mock.0.lock().unwrap().contains_key(&old));
        assert_eq!(&**mock.read(&slot).unwrap().unwrap(), b"new");

        // A crash/denial after exchange must retire only the previous item.
        assert_eq!(
            slot.enroll(
                b"next",
                |id, data| {
                    mock.0
                        .lock()
                        .unwrap()
                        .insert(id.to_owned(), Zeroizing::new(data.to_vec()));
                    Ok(())
                },
                |_| Err("interrupted")
            ),
            Err(super::super::CLEANUP_PENDING)
        );
        drop(slot);
        let reopened = Slot::open(&dir, &target, false).unwrap().unwrap();
        assert_eq!(&**mock.read(&reopened).unwrap().unwrap(), b"next");
        assert_eq!(mock.0.lock().unwrap().len(), 1);
        assert!(!dir.join(&reopened.removing).exists());
    }

    #[test]
    fn simultaneous_windows_share_one_credential() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("saved-unlock");
        let target = "a".repeat(64);
        let mock = Mock::default();
        let start = std::sync::Barrier::new(4);
        thread::scope(|s| {
            for n in 0..4 {
                let (dir, target, mock, start) = (&dir, &target, &mock, &start);
                s.spawn(move || {
                    let slot = Slot::open(dir, target, true);
                    // Race the first .lock creation even on a fast test machine.
                    start.wait();
                    let slot = slot.unwrap().unwrap();
                    mock.enroll(&slot, &[n]).unwrap();
                });
            }
        });
        let slot = Slot::open(&dir, &target, false).unwrap().unwrap();
        assert_eq!(mock.0.lock().unwrap().len(), 1);
        assert!(mock.read(&slot).unwrap().is_some());
        slot.forget(|id| mock.remove(id)).unwrap();
        assert!(mock.0.lock().unwrap().is_empty());
    }

    #[test]
    fn redirected_marker_and_lock_are_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("saved-unlock");
        let target = "a".repeat(64);
        let slot = Slot::open(&dir, &target, true).unwrap().unwrap();
        let victim = tmp.path().join("outside");
        fs::write(&victim, "a".repeat(64)).unwrap();
        let mock = Mock::default();
        for name in [&*slot.active, ".lock"] {
            let link = dir.join(name);
            #[cfg(unix)]
            std::os::unix::fs::symlink(&victim, &link).unwrap();
            #[cfg(windows)]
            if let Err(e) = std::os::windows::fs::symlink_file(&victim, &link) {
                if e.raw_os_error() == Some(1314) {
                    return;
                }
                panic!("{e}");
            }
            assert!(mock.enroll(&slot, b"sample").is_err());
            assert!(mock.read(&slot).is_err());
            assert!(slot.forget(|_| panic!()).is_err());
            assert!(link.is_symlink());
            assert!(mock.0.lock().unwrap().is_empty());
            fs::remove_file(link).unwrap();
            if name != ".lock" {
                fs::remove_file(dir.join(".lock")).unwrap();
            }
        }
        assert_eq!(fs::read_to_string(&victim).unwrap(), "a".repeat(64));
    }
}
