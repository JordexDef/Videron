use super::*;
use sha2::{Digest, Sha256};
use std::io::{ErrorKind, Seek};
use tempfile::{Builder, NamedTempFile};

impl Pin {
    /// Read at most one byte past the declared size, for both network and ZIP
    /// inputs. Even a server that omits its length cannot grow the staging file.
    pub(super) fn copy(
        self,
        mut src: impl Read,
        mut dst: impl Write,
        cancel: &AtomicBool,
        mut progress: impl FnMut(u64),
        read_error: &'static str,
    ) -> Result<()> {
        let mut bytes = 0;
        let mut buffer = [0u8; 64 * 1024];
        let mut hash = Sha256::new();
        loop {
            check(cancel)?;
            let limit = (self.0 + 1 - bytes).min(buffer.len() as u64) as usize;
            let n = src.read(&mut buffer[..limit]).map_err(|_| read_error)?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if bytes > self.0 {
                return Err(INVALID);
            }
            hash.update(&buffer[..n]);
            dst.write_all(&buffer[..n]).map_err(|_| CACHE)?;
            progress(bytes);
        }
        use std::fmt::Write as _;
        let mut digest = String::with_capacity(64);
        for byte in hash.finalize() {
            write!(digest, "{byte:02x}").expect("writing to a string");
        }
        if bytes != self.0 || digest != self.1 {
            return Err(INVALID);
        }
        Ok(())
    }

    fn verify(self, path: &Path, cancel: &AtomicBool) -> Result<File> {
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            const REPARSE: u32 = 0x400;
            let file = File::options()
                .read(true)
                .share_mode(1)
                .custom_flags(OPEN_REPARSE_POINT)
                .open(path)
                .map_err(|_| INVALID)?;
            if file.metadata().map_err(|_| INVALID)?.file_attributes() & REPARSE != 0 {
                return Err(INVALID);
            }
            file
        };
        #[cfg(unix)]
        let file: File = {
            use rustix::fs::{Mode, OFlags, open};
            open(
                path,
                OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map_err(|_| INVALID)?
            .into()
        };
        let info = file.metadata().map_err(|_| INVALID)?;
        if !info.is_file() || info.len() != self.0 {
            return Err(INVALID);
        }
        self.copy(&file, io::sink(), cancel, |_| {}, INVALID)?;
        #[cfg(unix)]
        {
            // An open descriptor does not block writes/renames on POSIX.
            // Reject a replacement or in-place change during verification.
            use std::os::unix::fs::MetadataExt;
            let stamp = |m: &fs::Metadata| {
                (
                    m.dev(),
                    m.ino(),
                    m.len(),
                    m.ctime(),
                    m.ctime_nsec(),
                    m.mtime(),
                    m.mtime_nsec(),
                )
            };
            let current = path.symlink_metadata().map_err(|_| INVALID)?;
            if !current.is_file() || stamp(&current) != stamp(&info) {
                return Err(INVALID);
            }
        }
        Ok(file)
    }
}

fn directory(path: &Path, create: bool) -> Result<Directory> {
    if create
        && path
            .symlink_metadata()
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
    {
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        if let Err(e) = builder.create(path)
            && e.kind() != ErrorKind::AlreadyExists
        {
            return Err(CACHE);
        }
    }
    Directory::root(path).map_err(|_| CACHE)
}

impl Package {
    fn parent(self, root: &Path, create: bool) -> Result<Lease> {
        let mut lease = Lease::default();
        lease.folders.push(directory(root, create)?);
        if self.path.starts_with("vosk/") {
            lease.folders.push(directory(&root.join("vosk"), create)?);
        }
        Ok(lease)
    }

    pub(super) fn verify(self, root: &Path, cancel: &AtomicBool) -> Result<Lease> {
        let mut lease = self.parent(root, false)?;
        let dest = root.join(self.path);
        if self.entries.is_empty() {
            lease.files.push(self.pin.verify(&dest, cancel)?);
        } else {
            self.verify_folder(&dest, "", &mut lease, cancel)?;
            if lease.files.len() != self.entries.len() {
                return Err(INVALID);
            }
        }
        Ok(lease)
    }

    /// Reject unpinned auxiliary files too. Vosk reads optional configuration
    /// and Windows may load native dependencies from the library directory.
    fn verify_folder(
        self,
        path: &Path,
        prefix: &str,
        lease: &mut Lease,
        cancel: &AtomicBool,
    ) -> Result<()> {
        lease.folders.push(directory(path, false)?);
        for entry in fs::read_dir(path).map_err(|_| INVALID)? {
            check(cancel)?;
            let entry = entry.map_err(|_| INVALID)?;
            let leaf = entry.file_name().into_string().map_err(|_| INVALID)?;
            let mut relative = format!("{prefix}{leaf}");
            let kind = entry.file_type().map_err(|_| INVALID)?;
            if kind.is_dir() {
                relative.push('/');
                if !self
                    .entries
                    .iter()
                    .any(|(name, _)| name.starts_with(&relative))
                {
                    return Err(INVALID);
                }
                self.verify_folder(&entry.path(), &relative, lease, cancel)?;
            } else if kind.is_file() {
                let (_, pin) = self
                    .entries
                    .iter()
                    .find(|(name, _)| *name == relative)
                    .ok_or(INVALID)?;
                lease.files.push(pin.verify(&entry.path(), cancel)?);
            } else {
                return Err(INVALID);
            }
        }
        Ok(())
    }

    pub(super) fn install(
        self,
        root: &Path,
        cancel: &AtomicBool,
        progress: impl FnMut(u64),
    ) -> Result<()> {
        let _parent = self.parent(root, true)?;
        let dest = root.join(self.path);
        let parent = dest.parent().ok_or(CACHE)?;
        let mut archive = NamedTempFile::new_in(parent).map_err(|_| CACHE)?;
        fetch(
            &http_client(),
            self.url,
            self.pin,
            archive.as_file_mut(),
            cancel,
            progress,
        )?;
        check(cancel)?;
        if self.entries.is_empty() {
            archive.persist(&dest).map_err(|_| CACHE)?;
        } else {
            self.publish_archive(&dest, archive.as_file_mut(), cancel)?;
        }
        Ok(())
    }

    pub(super) fn publish_archive(
        self,
        dest: &Path,
        archive: &mut File,
        cancel: &AtomicBool,
    ) -> Result<()> {
        archive.rewind().map_err(|_| CACHE)?;
        Self::publish_directory(dest, cancel, |ready| self.extract(archive, ready, cancel))
    }

    /// The mirror is restricted to public language data. Binaries and
    /// Whisper weights never use this path. An integrity failure is final.
    pub(super) fn alternate(self, error: &str) -> Option<(String, u64)> {
        if error != NETWORK {
            return None;
        }
        let lang = if self.url == RUSSIAN.url {
            "ru"
        } else if self.url == ENGLISH.url {
            "en-us"
        } else {
            return None;
        };
        let model = self.path.strip_prefix("vosk/")?;
        let url = format!("{VOSK_MIRROR}/{lang}/{model}");
        Some((url, self.entries.iter().map(|(_, pin)| pin.0).sum()))
    }

    pub(super) fn install_files(
        self,
        root: &Path,
        cancel: &AtomicBool,
        mut fetch_file: impl FnMut(&str, Pin, &mut File, u64) -> Result<()>,
    ) -> Result<()> {
        let _parent = self.parent(root, true)?;
        Self::publish_directory(&root.join(self.path), cancel, |ready| {
            let mut offset = 0;
            for &(name, pin) in self.entries {
                check(cancel)?;
                let mut out = Self::entry(ready, name)?;
                fetch_file(name, pin, &mut out, offset)?;
                offset += pin.0;
            }
            Ok(())
        })
    }

    fn publish_directory(
        dest: &Path,
        cancel: &AtomicBool,
        fill: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let stage = Builder::new()
            .prefix(".install-")
            .tempdir_in(dest.parent().ok_or(CACHE)?)
            .map_err(|_| CACHE)?;
        let ready = stage.path().join("ready");
        fs::create_dir(&ready).map_err(|_| CACHE)?;
        fill(&ready)?;
        check(cancel)?;
        if fs::rename(&ready, dest).is_ok() {
            return Ok(());
        }
        // Never patch an active model directory in place. If replacing a
        // damaged install fails, restore it. A later check can safely retry.
        let backup = stage.path().join("old");
        if !dest.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(CACHE);
        }
        // Reject Windows junctions as well as symlinks before the move.
        drop(directory(dest, false)?);
        fs::rename(dest, &backup).map_err(|_| CACHE)?;
        if fs::rename(&ready, dest).is_err() {
            if fs::rename(&backup, dest).is_err() {
                // Keep the previous tree if another process won the race.
                let _ = stage.keep();
            }
            return Err(CACHE);
        }
        Ok(())
    }

    fn entry(dest: &Path, name: &str) -> Result<File> {
        let path = dest.join(name);
        fs::create_dir_all(path.parent().ok_or(CACHE)?).map_err(|_| CACHE)?;
        let mut out = File::options();
        out.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            out.mode(0o600);
        }
        out.open(path).map_err(|_| CACHE)
    }

    /// Every output name comes from the embedded manifest. A member such
    /// as "../file" can never choose a target path, even in a valid ZIP.
    fn extract(self, src: impl Read + Seek, dest: &Path, cancel: &AtomicBool) -> Result<()> {
        let mut zip = zip::ZipArchive::new(src).map_err(|_| INVALID)?;
        if zip.len() > 256 {
            return Err(INVALID);
        }
        for &(name, pin) in self.entries {
            check(cancel)?;
            let member = zip
                .by_name(&format!("{}{name}", self.prefix))
                .map_err(|_| INVALID)?;
            if !member.is_file() || member.size() != pin.0 {
                return Err(INVALID);
            }
            let mut out = Self::entry(dest, name)?;
            pin.copy(member, &mut out, cancel, |_| {}, INVALID)?;
            out.sync_all().map_err(|_| CACHE)?;
        }
        Ok(())
    }
}
