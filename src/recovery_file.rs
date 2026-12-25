//! Crash checkpoint for one explicitly selected document. The storage layer
//! supplies an already protected payload and verifies it on recovery. The
//! checksum here only detects damage and accidental cross-file substitution.
use crate::{
    atomic_file,
    legacy_history::{CHANGED, Directory, ENVELOPE_SIZE, MISSING, checked_path},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, &'static str>;
const MAGIC: &[u8] = b"VDR-PEND\x01";
const HEADER: usize = MAGIC.len() + 32;
const CHECKSUM: usize = 32;
const MAX_SIZE: usize = ENVELOPE_SIZE + 1024;
const INVALID: &str = "Повреждён файл восстановления. Исходный документ не изменён";
const READ: &str = "Не удалось прочитать файл восстановления";
const WRITE: &str = "Не удалось записать файл восстановления";
const REMOVE: &str = "Не удалось убрать файл восстановления";
const CONFLICT: &str = "Версия для восстановления изменилась. Откройте файл заново";
pub(crate) const BUSY: &str = "Файл уже редактируется в другом окне или экземпляре Videron";

// The longer-lived Lease below protects the entire sequence across processes.
// Serialize remove's compare + unlink with a local writer, even for clones.
static ACCESS: Mutex<()> = Mutex::new(());

#[derive(Clone)]
pub(crate) struct Journal {
    path: PathBuf,
    id: String,
}

pub(crate) struct Record {
    pub base: [u8; 32],
    pub bytes: Zeroizing<Vec<u8>>,
    pub token: [u8; 32],
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Journal {
    pub(crate) fn new(path: &Path) -> Result<Self> {
        let path = checked_path(path)?;
        let _dir = Directory::root(path.parent().ok_or(READ)?).map_err(|_| READ)?;
        let info = fs::symlink_metadata(&path).map_err(|_| READ)?;
        if !info.is_file() {
            return Err(READ);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if info.file_attributes() & 0x400 != 0 {
                return Err(READ);
            }
        }
        let canonical = checked_path(&path.canonicalize().map_err(|_| READ)?)?;
        let id = hex(&Sha256::digest(canonical.as_os_str().as_encoded_bytes()));
        let path = canonical.with_file_name(format!(".videron-recovery-{id}.pending"));
        Ok(Self { path, id })
    }

    /// Keep this handle while editing or replaying a checkpoint. Do not lock
    /// the workspace itself. It must remain readable and atomically replaceable.
    pub(crate) fn try_lease(&self) -> Result<Lease> {
        let lock = std::env::temp_dir().join(format!(".videron-recovery-{}.lock", self.id));
        Lease::acquire(&checked_path(&lock)?)
    }

    fn checksum(&self, data: &[u8]) -> [u8; 32] {
        Sha256::new()
            .chain_update(self.id.as_bytes())
            .chain_update(data)
            .finalize()
            .into()
    }

    pub(crate) fn exists(&self) -> Result<bool> {
        match fs::symlink_metadata(&self.path) {
            Ok(meta) if meta.is_file() => Ok(true),
            Ok(_) => Err(READ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(READ),
        }
    }

    pub(crate) fn load(&self) -> Result<Option<Record>> {
        self.load_for_recovery(&mut None)
    }

    // Only the exact bytes rejected at open may later be put aside. The
    // failed read itself is side-effect free, including on read-only opens.
    pub(crate) fn load_for_recovery(
        &self,
        rejected: &mut Option<[u8; 32]>,
    ) -> Result<Option<Record>> {
        let _guard = ACCESS.lock().map_err(|_| READ)?;
        let dir = Directory::root(self.path.parent().ok_or(READ)?).map_err(|_| READ)?;
        let Some(mut bytes) = self.frame(&dir)? else {
            return Ok(None);
        };
        let token = Sha256::digest(&*bytes).into();
        if !self.valid(&bytes) {
            *rejected = Some(token);
            return Err(INVALID);
        }
        let base = bytes[MAGIC.len()..HEADER].try_into().map_err(|_| INVALID)?;
        let end = bytes.len() - CHECKSUM;
        bytes.truncate(end);
        bytes.drain(..HEADER);
        Ok(Some(Record { base, bytes, token }))
    }

    fn frame(&self, dir: &Directory) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let bytes = match dir.bytes(self.path.file_name().ok_or(READ)?, MAX_SIZE) {
            Ok(raw) => Zeroizing::new(raw),
            Err(MISSING) => return Ok(None),
            Err(crate::legacy_history::LIMIT) => return Err(INVALID),
            Err(_) => return Err(READ),
        };
        if !bytes.starts_with(MAGIC) {
            return Err(INVALID);
        }
        Ok(Some(bytes))
    }

    fn valid(&self, bytes: &[u8]) -> bool {
        if bytes.len() <= HEADER + CHECKSUM {
            return false;
        }
        let end = bytes.len() - CHECKSUM;
        self.checksum(&bytes[..end]) == bytes[end..]
    }

    pub(crate) fn put(
        &self,
        base: [u8; 32],
        bytes: &[u8],
        expected: Option<[u8; 32]>,
    ) -> Result<[u8; 32]> {
        if bytes.is_empty() || bytes.len() > MAX_SIZE - HEADER - CHECKSUM {
            return Err(WRITE);
        }
        let mut frame = Zeroizing::new(Vec::with_capacity(HEADER + bytes.len() + CHECKSUM));
        frame.extend_from_slice(MAGIC);
        frame.extend_from_slice(&base);
        frame.extend_from_slice(bytes);
        let checksum = self.checksum(&frame);
        frame.extend_from_slice(&checksum);
        let token = Sha256::digest(&*frame).into();
        let _guard = ACCESS.lock().map_err(|_| WRITE)?;
        atomic_file::write_limited(&self.path, &frame, expected, MAX_SIZE).map_err(|e| {
            if e == CHANGED || e == atomic_file::EXISTS {
                CONFLICT
            } else {
                WRITE
            }
        })?;
        Ok(token)
    }

    pub(crate) fn remove(&self, expected: [u8; 32]) -> Result<()> {
        self.finish(expected, false)
    }

    pub(crate) fn preserve(&self, expected: [u8; 32]) -> Result<()> {
        self.finish(expected, true)
    }

    fn finish(&self, expected: [u8; 32], preserve: bool) -> Result<()> {
        let _guard = ACCESS.lock().map_err(|_| REMOVE)?;
        let dir = Directory::root(self.path.parent().ok_or(REMOVE)?).map_err(|_| REMOVE)?;
        let Some(frame) = self.frame(&dir)? else {
            return if preserve { Err(CONFLICT) } else { Ok(()) };
        };
        if (!preserve && !self.valid(&frame))
            || <[u8; 32]>::from(Sha256::digest(&*frame)) != expected
        {
            return Err(CONFLICT);
        }
        if preserve {
            let path = self
                .path
                .with_extension(format!("conflict-{}", hex(&expected)));
            match atomic_file::write_limited(&path, &frame, None, MAX_SIZE) {
                Ok(()) => {}
                Err(atomic_file::EXISTS) => {
                    // A previous attempt may have completed the copy before crashing.
                    let saved = Zeroizing::new(
                        dir.bytes(path.file_name().ok_or(READ)?, MAX_SIZE)
                            .map_err(|_| READ)?,
                    );
                    if *saved != *frame {
                        return Err(CONFLICT);
                    }
                }
                Err(_) => return Err(WRITE),
            }
        }
        #[cfg(windows)]
        fs::remove_file(&self.path).map_err(|_| REMOVE)?;
        #[cfg(unix)]
        {
            rustix::fs::unlinkat(
                &dir.handle,
                self.path.file_name().ok_or(REMOVE)?,
                rustix::fs::AtFlags::empty(),
            )
            .map_err(|_| REMOVE)?;
            dir.handle.sync_all().map_err(|_| REMOVE)?;
        }
        Ok(())
    }
}

/// Process death releases ownership automatically. No permanent lock file
/// lives beside the document, and read-only opens never require a lease.
pub(crate) struct Lease {
    _handle: File,
    #[cfg(unix)]
    path: PathBuf,
}

#[cfg(windows)]
impl Lease {
    fn acquire(path: &Path) -> Result<Self> {
        use std::{io::ErrorKind, os::windows::fs::OpenOptionsExt};
        const DELETE_ON_CLOSE: u32 = 0x0400_0000;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let handle = File::options()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(DELETE_ON_CLOSE | OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|e| match e.kind() {
                ErrorKind::AlreadyExists | ErrorKind::PermissionDenied => BUSY,
                _ if e.raw_os_error() == Some(32) => BUSY,
                _ => WRITE,
            })?;
        Ok(Self { _handle: handle })
    }
}

#[cfg(unix)]
impl Lease {
    fn acquire(path: &Path) -> Result<Self> {
        use rustix::fs::{Mode, OFlags, open};
        use std::os::unix::fs::MetadataExt;
        let handle: File = open(
            path,
            OFlags::CREATE | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )
        .map_err(|_| WRITE)?
        .into();
        let info = handle.metadata().map_err(|_| WRITE)?;
        if !info.is_file() || info.len() != 0 || info.nlink() != 1 {
            return Err(WRITE);
        }
        handle.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => BUSY,
            _ => WRITE,
        })?;
        // A previous owner may have unlinked the old lock after our open.
        if !Self::same_file(&handle, path) {
            return Err(BUSY);
        }
        Ok(Self {
            _handle: handle,
            path: path.to_owned(),
        })
    }

    fn same_file(handle: &File, path: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        match (handle.metadata(), fs::symlink_metadata(path)) {
            (Ok(a), Ok(b)) => a.ino() == b.ino() && a.dev() == b.dev(),
            _ => false,
        }
    }
}

#[cfg(unix)]
impl Drop for Lease {
    fn drop(&mut self) {
        if Self::same_file(&self._handle, &self.path) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn document(dir: &Path, name: &str) -> (PathBuf, Journal) {
        let path = dir.join(name);
        fs::write(&path, b"document").unwrap();
        let journal = Journal::new(&path).unwrap();
        (path, journal)
    }

    #[test]
    fn only_a_writer_needs_a_lease_and_it_does_not_lock_the_document() {
        let dir = tempfile::tempdir().unwrap();
        let (path, a) = document(dir.path(), "Карта 1.space");
        let alias = Journal::new(&path.canonicalize().unwrap()).unwrap();
        let (_, b) = document(dir.path(), "Карта 2.space");
        assert!(a.load().unwrap().is_none());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        let owner = a.try_lease().unwrap();
        assert!(matches!(alias.try_lease(), Err(BUSY)));
        let _other = b.try_lease().unwrap();
        let digest = Sha256::digest(atomic_file::read(&path).unwrap()).into();
        atomic_file::write(&path, b"saved", Some(digest)).unwrap();
        assert!(matches!(
            Journal::new(&path).unwrap().try_lease(),
            Err(BUSY)
        ));
        drop(owner);
        let _next = alias.try_lease().unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn token_tracks_the_entire_record_and_prevents_stale_overwrite_or_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let (path, a) = document(dir.path(), "a.json");
        let b = Journal::new(&path).unwrap();
        let first = a.put([1; 32], b"one", None).unwrap();
        assert_eq!(
            first,
            <[u8; 32]>::from(Sha256::digest(fs::read(&a.path).unwrap()))
        );
        assert!(b.put([2; 32], b"two", None).is_err());
        let next = thread::scope(|s| {
            let one = s.spawn(|| a.put([2; 32], b"two", Some(first)));
            let two = s.spawn(|| b.put([2; 32], b"two", Some(first)));
            match (one.join().unwrap(), two.join().unwrap()) {
                (Ok(new), Err(CONFLICT)) | (Err(CONFLICT), Ok(new)) => new,
                _ => panic!("only one writer can replace the checkpoint"),
            }
        });
        assert_eq!(a.remove(first), Err(CONFLICT));
        assert_eq!(a.preserve(first), Err(CONFLICT));
        let record = a.load().unwrap().unwrap();
        assert_eq!(record.base, [2; 32]);
        assert_eq!(record.token, next);
        assert_eq!(record.bytes.as_slice(), b"two");
        b.remove(next).unwrap();
        assert!(a.load().unwrap().is_none());
        assert_eq!(fs::read(&path).unwrap(), b"document");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn wrong_document_corruption_truncation_and_oversize_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let (_, a) = document(dir.path(), "first.space");
        let (_, b) = document(dir.path(), "second.space");
        let expected = a.put([9; 32], b"payload", None).unwrap();
        let frame = fs::read(&a.path).unwrap();
        fs::write(&b.path, &frame).unwrap();
        assert!(matches!(b.load(), Err(INVALID)));
        for offset in [0, MAGIC.len(), HEADER, frame.len() - 1] {
            let mut corrupted = frame.clone();
            corrupted[offset] ^= 1;
            fs::write(&a.path, &corrupted).unwrap();
            assert!(matches!(a.load(), Err(INVALID)));
            assert!(a.remove(expected).is_err());
            assert!(a.preserve(expected).is_err());
            assert_eq!(fs::read(&a.path).unwrap(), corrupted);
        }
        for size in [0, HEADER, frame.len() - 1, MAX_SIZE + 1] {
            File::create(&a.path).unwrap().set_len(size as u64).unwrap();
            assert!(matches!(a.load(), Err(INVALID)));
        }
        assert!(a.put([1; 32], b"", None).is_err());
    }

    #[test]
    fn preserving_a_conflict_never_clobbers_another_copy_and_is_resumable() {
        let dir = tempfile::tempdir().unwrap();
        let (_, journal) = document(dir.path(), "doc.space");
        let token = journal.put([7; 32], b"pending", None).unwrap();
        let conflict = journal
            .path
            .with_extension(format!("conflict-{}", hex(&token)));
        fs::write(&conflict, b"other").unwrap();
        let frame = fs::read(&journal.path).unwrap();
        assert!(journal.preserve(token).is_err());
        assert_eq!(fs::read(&conflict).unwrap(), b"other");
        assert_eq!(fs::read(&journal.path).unwrap(), frame);
        fs::remove_file(&conflict).unwrap();
        journal.preserve(token).unwrap();
        assert_eq!(fs::read(&conflict).unwrap(), frame);
        assert!(journal.load().unwrap().is_none());
        // Crash after the copy reached disk but before the pending file was removed.
        fs::write(&journal.path, &frame).unwrap();
        journal.preserve(token).unwrap();
        assert_eq!(fs::read(&conflict).unwrap(), frame);
        assert!(journal.load().unwrap().is_none());
    }

    #[test]
    fn redirecting_the_pending_file_does_not_redirect_io() {
        let dir = tempfile::tempdir().unwrap();
        let (path, a) = document(dir.path(), "a.json");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, &a.path).unwrap();
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_file(&path, &a.path) {
            if e.raw_os_error() == Some(1314) {
                return;
            }
            panic!("{e}");
        }
        let expected = Sha256::digest(b"document").into();
        assert!(Journal::new(&a.path).is_err());
        assert!(a.load().is_err());
        assert!(a.put([7; 32], b"pending", Some(expected)).is_err());
        assert!(a.remove(expected).is_err());
        assert!(a.preserve(expected).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"document");
        assert!(a.path.is_symlink());
    }
}
