//! Disk side of Videron Sync. Only an unlocked folder can authorize an upload.
//! Network names are parsed as protocol identifiers, never as filesystem paths.
pub mod audit;

use super::{Key, OpenFile, Result, Store, canonical_path};
use crate::{
    history_write::{ensure_child, publish},
    legacy_history::{
        CHANGED, Directory, ENVELOPE_SIZE, INVALID, LIMIT, MISSING, Marker, SIZE, UNSAFE,
        checked_path, parents, record_id, valid_id,
    },
    sync_server::remote::MAX_RECORDS,
    vault::{Envelope, SYNC},
};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
};
use zeroize::Zeroizing;

const MAIN: &str = "Videron.space";
const ROOT: &str = ".videron-sync";
const WRITE: &str = "Не удалось записать рабочую копию проекта";

/// An immutable view of one saved document. Never retain the unlocked editor
/// or note buffers for the duration of a network request.
#[derive(Clone)]
pub struct ServerFiles {
    path: PathBuf,
    identity: PathBuf,
    digest: [u8; 32],
    lineage: String,
    key: Option<Arc<Key>>,
}

impl Store {
    /// Number of versions retained when starting a compact history generation.
    pub const HISTORY_DEPTH: usize = 64;

    pub fn server_files(&self) -> Result<ServerFiles> {
        if self.library() || self.path.file_name() != Some(OsStr::new(MAIN)) {
            return Err(INVALID);
        }
        let marker: Marker =
            serde_json::from_value(self.marker.clone().ok_or(INVALID)?).map_err(|_| INVALID)?;
        if !valid_id(&marker.lineage)
            || (!marker.head.is_empty() && !valid_id(&marker.head))
            || (!parents(marker.parents)?.is_empty() && marker.head.is_empty())
        {
            return Err(INVALID);
        }
        let files = ServerFiles {
            path: self.path.clone(),
            identity: self.identity()?.to_owned(),
            digest: self.digest,
            lineage: marker.lineage,
            key: self.key.clone(),
        };
        files.current()?;
        Ok(files)
    }
}

struct Record<'a> {
    kind: &'a str,
    name: &'a str,
    id: &'a str,
    prefix: &'a str,
}

fn record_id_from_name(name: &str) -> Option<&str> {
    name.strip_suffix(".json").filter(|s| valid_id(s))
}

fn record<'a>(lineage: &str, path: &'a str) -> Result<Record<'a>> {
    let relative = path.strip_prefix(".videron-sync/").ok_or(INVALID)?;
    let (owner, tail) = relative.split_once('/').ok_or(INVALID)?;
    let (kind, name) = tail.split_once('/').ok_or(INVALID)?;
    let id = record_id_from_name(name).ok_or(INVALID)?;
    if owner != lineage || !matches!(kind, "objects" | "revisions") {
        return Err(INVALID);
    }
    Ok(Record {
        kind,
        name,
        id,
        prefix: &relative[..relative.len() - name.len()],
    })
}

impl Record<'_> {
    // Check exactly the bytes to be transmitted. Encrypted records can have
    // different nonces for the same ID, so compare the authenticated identity.
    fn verify(&self, key: Option<&Key>, raw: &[u8]) -> Result<()> {
        if raw.len() > ENVELOPE_SIZE {
            return Err(LIMIT);
        }
        let decrypted;
        let plain = if let Some(key) = key {
            decrypted =
                Envelope::parse(raw, SYNC)?.open(key, &format!("{}{}", self.prefix, self.id))?;
            decrypted.as_slice()
        } else {
            raw
        };
        if plain.len() > SIZE + 1024 {
            return Err(LIMIT);
        }
        if plain.is_empty()
            || record_id(key, self.prefix, plain) != self.id
            || std::str::from_utf8(plain).is_err()
        {
            return Err(INVALID);
        }
        Ok(())
    }

    fn load(&self, dir: &Directory, key: Option<&Key>) -> Result<Zeroizing<Vec<u8>>> {
        let raw = Zeroizing::new(dir.bytes(OsStr::new(self.name), ENVELOPE_SIZE)?);
        self.verify(key, &raw)?;
        Ok(raw)
    }
}

// Hold all parent handles until the operation completes. On Windows this
// prevents renaming a checked directory between validation and publication.
// On Unix every operation stays relative to an open directory descriptor.
fn with_dir<T>(
    main: &Path,
    lineage: &str,
    kind: &str,
    create: bool,
    operation: impl FnOnce(&Directory) -> Result<T>,
) -> Result<T> {
    let child = if create {
        ensure_child
    } else {
        Directory::child
    };
    let root = Directory::root(main.parent().ok_or(UNSAFE)?)?;
    let state = child(&root, ROOT)?;
    let graph = child(&state, lineage)?;
    let dir = child(&graph, kind)?;
    operation(&dir)
}

fn list_records(dir: &Directory, mut visit: impl FnMut(&str, u64) -> Result<()>) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        for entry in std::fs::read_dir(&dir.path).map_err(|_| UNSAFE)? {
            let item = entry.map_err(|_| UNSAFE)?;
            let name = item.file_name();
            if let Some(id) = name.to_str().and_then(record_id_from_name) {
                let info = item.metadata().map_err(|_| UNSAFE)?;
                if !info.is_file() || info.file_attributes() & 0x400 != 0 {
                    return Err(UNSAFE);
                }
                visit(id, info.len())?;
            }
        }
    }
    #[cfg(unix)]
    {
        use rustix::fs::{AtFlags, Dir, FileType, statat};
        for entry in Dir::read_from(&dir.handle).map_err(|_| UNSAFE)? {
            let item = entry.map_err(|_| UNSAFE)?;
            if let Some(id) = item.file_name().to_str().ok().and_then(record_id_from_name) {
                let info = statat(&dir.handle, item.file_name(), AtFlags::SYMLINK_NOFOLLOW)
                    .map_err(|_| UNSAFE)?;
                if FileType::from_raw_mode(info.st_mode) != FileType::RegularFile {
                    return Err(UNSAFE);
                }
                visit(id, info.st_size.try_into().map_err(|_| UNSAFE)?)?;
            }
        }
    }
    Ok(())
}

impl ServerFiles {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn lineage(&self) -> &str {
        &self.lineage
    }

    pub fn main(&self) -> Result<Zeroizing<Vec<u8>>> {
        if canonical_path(&self.path)? != self.identity {
            return Err(CHANGED);
        }
        let bytes = Zeroizing::new(crate::atomic_file::read(&self.path)?);
        if <[u8; 32]>::from(Sha256::digest(bytes.as_slice())) != self.digest {
            return Err(CHANGED);
        }
        Ok(bytes)
    }

    /// Verify that the exact encrypted bootstrap being sent uses the key
    /// that also supplied the server's backup recipient.
    pub(crate) fn authenticated_main(&self) -> Result<Zeroizing<Vec<u8>>> {
        let bytes = self.main()?;
        Envelope::parse(&bytes, crate::vault::SPACE)?
            .open(self.key.as_deref().ok_or(INVALID)?, "")?;
        Ok(bytes)
    }

    pub fn current(&self) -> Result<()> {
        self.main().map(drop)
    }

    /// A user-selected destination has just received a byte-for-byte copy.
    /// The original store, key and editor remain bound to their original file.
    pub(crate) fn relocated(&self, path: &Path) -> Result<Self> {
        let mut copy = self.clone();
        copy.path = path.to_owned();
        copy.identity = canonical_path(path)?;
        copy.current()?;
        Ok(copy)
    }

    /// Only after verifying this exact copy of the unlocked file may the key
    /// be used at a new path. Never resume a path-bound recovery journal here.
    pub(crate) fn open_relocated(&self, path: &Path) -> Result<OpenFile> {
        let copy = self.relocated(path)?;
        let disk = copy.main()?;
        let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&disk);
        let clear;
        let (payload, scope) = if let Some(key) = &self.key {
            clear = Envelope::parse(bytes, crate::vault::SPACE)?.open(key, "")?;
            (clear.as_slice(), Some(crate::vault::SPACE))
        } else {
            (bytes, None)
        };
        let opened = Store::project(copy.path, &disk, payload, scope, self.key.clone())?;
        if opened.store.identity()? != copy.identity
            || opened.store.lineage() != Some(self.lineage())
            || matches!(opened.history, Some(Err(_)))
        {
            return Err(CHANGED);
        }
        Ok(opened)
    }

    pub(crate) fn verify_staged_history(
        &self,
        path: &Path,
        head: Option<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        crate::legacy_history::protection::Inventory::read(path, self.lineage())?.verify_relocation(
            path,
            self.key.clone(),
            head,
            cancelled,
        )
    }

    pub(crate) fn inspect_history(
        &self,
        ledger: &mut crate::legacy_history::window::Ledger,
        ids: &std::collections::HashSet<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        ledger.inspect(
            &self.identity,
            self.key.clone(),
            &self.lineage,
            ids,
            cancelled,
        )
    }

    pub(crate) fn erase_record(&self, kind: &str, id: &str) -> Result<()> {
        let path = format!("{ROOT}/{}/{kind}/{id}.json", self.lineage);
        let item = record(&self.lineage, &path)?;
        with_dir(&self.identity, &self.lineage, item.kind, false, |dir| {
            let raw = item.load(dir, self.key.as_deref())?;
            crate::legacy_history::protection::remove_copy(
                dir,
                item.name,
                &Sha256::digest(&raw).into(),
            )
        })
    }

    pub(crate) fn needs_history_copy(&self) -> Result<bool> {
        use crate::legacy_history::protection::HISTORY_BUDGET;
        // A standalone publication must not depend on another server's
        // tombstones even when there are exactly 64 physical revisions.
        if crate::legacy_history::window::Window::load(&self.identity, &self.lineage)?.is_some() {
            return Ok(true);
        }
        let result = with_dir(&self.identity, &self.lineage, "revisions", false, |dir| {
            let mut count = 0usize;
            let mut bytes = 0u64;
            list_records(dir, |_, size| {
                count += 1;
                bytes = bytes.saturating_add(size);
                Ok(())
            })?;
            Ok(count > Store::HISTORY_DEPTH || bytes > HISTORY_BUDGET as u64)
        });
        match result {
            Err(MISSING) => Ok(false),
            other => other,
        }
    }

    pub fn list(&self) -> Result<Vec<String>> {
        local_records(&self.identity, &self.lineage)
    }
}

/// A locked working copy can be relocated without opening it. Enumeration and
/// reading do not confer permission to upload. That always needs a verified
/// ServerFiles from an unlocked Store.
pub(crate) fn local_records(main: &Path, lineage: &str) -> Result<Vec<String>> {
    if !valid_id(lineage) {
        return Err(INVALID);
    }
    let mut files = Vec::new();
    // Writers commit objects before revisions. Snapshot in the opposite
    // order so a concurrent save cannot introduce a dangling revision.
    for kind in ["revisions", "objects"] {
        let start = files.len();
        let found = with_dir(main, lineage, kind, false, |dir| {
            list_records(dir, |id, _| {
                if files.len() == MAX_RECORDS {
                    return Err(LIMIT);
                }
                files.push(format!("{ROOT}/{lineage}/{kind}/{id}.json"));
                Ok(())
            })
        });
        // A new space may not have had its first revision yet.
        if let Err(e) = found
            && e != MISSING
        {
            return Err(e);
        }
        files[start..].sort_unstable();
    }
    Ok(files)
}

pub(crate) fn copy_record(
    main: &Path,
    lineage: &str,
    path: &str,
    encrypted: bool,
) -> Result<Zeroizing<Vec<u8>>> {
    let item = record(lineage, path)?;
    with_dir(main, lineage, item.kind, false, |dir| {
        if !encrypted {
            return item.load(dir, None);
        }
        let raw = Zeroizing::new(dir.bytes(OsStr::new(item.name), ENVELOPE_SIZE)?);
        Envelope::parse(&raw, SYNC)?;
        Ok(raw)
    })
}

impl ServerFiles {
    pub fn read(&self, path: &str) -> Result<Zeroizing<Vec<u8>>> {
        let item = record(&self.lineage, path)?;
        with_dir(&self.identity, &self.lineage, item.kind, false, |dir| {
            item.load(dir, self.key.as_deref())
        })
    }

    /// Never replace an immutable record, even on a concurrent receive.
    pub fn put(&self, path: &str, data: &[u8]) -> Result<()> {
        let item = record(&self.lineage, path)?;
        item.verify(self.key.as_deref(), data)?;
        with_dir(
            &self.identity,
            &self.lineage,
            item.kind,
            true,
            |dir| match publish(dir, item.name, data) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    item.load(dir, self.key.as_deref()).map(drop)
                }
                Err(_) => Err(WRITE),
            },
        )
    }
}

/// Initial download into a private, caller-owned staging directory. The caller
/// checks the server's SHA-256 digest before staging each file. No key is
/// available before unlock, so these bytes are not authorized for upload.
pub fn stage_file(main_path: &Path, lineage: &str, path: &str, data: &[u8]) -> Result<()> {
    let main = checked_path(main_path)?;
    if main.file_name() != Some(OsStr::new(MAIN)) || !valid_id(lineage) || data.is_empty() {
        return Err(INVALID);
    }
    if data.len() > ENVELOPE_SIZE {
        return Err(LIMIT);
    }
    if path.is_empty() {
        let dir = Directory::root(main.parent().ok_or(UNSAFE)?)?;
        return publish(&dir, MAIN, data).map_err(|_| WRITE);
    }
    let item = record(lineage, path)?;
    with_dir(&main, lineage, item.kind, true, |dir| {
        publish(dir, item.name, data).map_err(|_| WRITE)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_a_saved_folder_can_publish_and_a_stale_bootstrap_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let library = Store::create_personal(&tmp.path().join("library.json")).unwrap();
        assert!(library.store.server_files().is_err());
        let tmp = tempfile::tempdir().unwrap();
        let main = tmp.path().join(MAIN);
        let original = Store::create_workspace(&main, "Test", None).unwrap();
        let empty = original.store.server_files().unwrap();
        assert_eq!(empty.path(), main);
        assert!(empty.list().unwrap().is_empty());
        let edited = original.store.create_note("A", "B", None, 1., 2.).unwrap();
        assert_eq!(empty.main().unwrap_err(), CHANGED);
        assert_eq!(empty.current(), Err(CHANGED));
        assert!(original.store.server_files().is_err());
        assert!(edited.store.server_files().is_ok());
    }

    #[test]
    fn working_copy_authenticates_the_exact_record_on_both_read_and_publish() {
        for password in [None, Some("server-fixture-only")] {
            let first = tempfile::tempdir().unwrap();
            let second = tempfile::tempdir().unwrap();
            let source =
                Store::create_workspace(&first.path().join(MAIN), "Test", password).unwrap();
            let source = source
                .store
                .create_note("Note", "Fixture text", None, 0., 0.)
                .unwrap();
            let src = source.store.server_files().unwrap();
            let files = src.list().unwrap();
            assert!(files.first().unwrap().contains("/revisions/"));
            assert!(files.last().unwrap().contains("/objects/"));
            let main = second.path().join(MAIN);
            stage_file(&main, src.lineage(), "", &src.main().unwrap()).unwrap();
            assert!(stage_file(&main, src.lineage(), "", b"replacement").is_err());
            let dst = Store::open(&main, password)
                .unwrap()
                .store
                .server_files()
                .unwrap();
            for path in files.iter().rev() {
                let raw = src.read(path).unwrap();
                assert!(dst.put(path, b"wrong bytes").is_err());
                assert!(!second.path().join(path).exists());
                dst.put(path, &raw).unwrap();
                dst.put(path, &raw).unwrap();
                if let Some(key) = &src.key {
                    let item = record(src.lineage(), path).unwrap();
                    let binding = format!("{}{}", item.prefix, item.id);
                    let clear = Envelope::parse(&raw, SYNC)
                        .unwrap()
                        .open(key, &binding)
                        .unwrap();
                    let resealed = key.seal(SYNC, &binding, &clear).unwrap();
                    assert_ne!(raw.as_slice(), resealed.as_bytes());
                    dst.put(path, resealed.as_bytes()).unwrap();
                    assert!(dst.put(path, &clear).is_err());
                }
                assert_eq!(dst.read(path).unwrap().as_slice(), raw.as_slice());
            }
            assert_eq!(dst.list().unwrap(), files);
            let path = &files[0];
            fs::write(second.path().join(path), b"corrupt").unwrap();
            assert!(dst.read(path).is_err());
            assert!(dst.put(path, &src.read(path).unwrap()).is_err());
            assert_eq!(fs::read(second.path().join(path)).unwrap(), b"corrupt");
        }
    }

    #[test]
    fn staging_accepts_only_canonical_records_in_its_own_lineage() {
        let tmp = tempfile::tempdir().unwrap();
        let main = tmp.path().join(MAIN);
        let lineage = "a".repeat(64);
        let name = format!("{}.json", "b".repeat(64));
        let path = format!("{ROOT}/{lineage}/objects/{name}");
        for bad in [
            format!("../{path}"),
            path.replace('/', "\\"),
            path.replace(&lineage, &"c".repeat(64)),
            path.replace("objects", "../objects"),
            path.replace("objects", "Objects"),
            path.replace("objects", "revisions//"),
            path.replace(".json", ".json:stream"),
            path.replace(&name, "name.json"),
        ] {
            assert!(stage_file(&main, &lineage, &bad, b"x").is_err());
        }
        assert!(fs::read_dir(tmp.path()).unwrap().next().is_none());
        stage_file(&main, &lineage, &path, b"original").unwrap();
        assert!(stage_file(&main, &lineage, &path, b"replacement").is_err());
        assert_eq!(fs::read(tmp.path().join(&path)).unwrap(), b"original");
    }

    #[test]
    fn staging_never_follows_a_redirected_history_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let link = tmp.path().join(ROOT);
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_dir(outside.path(), &link) {
            if e.raw_os_error() == Some(1314) {
                return;
            }
            panic!("{e}");
        }
        let lineage = "a".repeat(64);
        let path = format!("{ROOT}/{lineage}/objects/{}.json", "b".repeat(64));
        assert!(stage_file(&tmp.path().join(MAIN), &lineage, &path, b"x").is_err());
        assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
    }
}
