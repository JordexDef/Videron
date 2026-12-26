//! Resolve an explicit picker result through the same component and volume
//! checks as an ordinary workspace. Only a client-chosen folder can be used.
//! A working copy consists of Videron.space and its own immutable history.
use super::*;
use crate::{
    history_write::publish,
    legacy_history::{SIZE, window},
    recovery_file::Journal,
    storage::server_files::{copy_record, local_records},
};
use std::fs;
use zeroize::Zeroizing;

pub(super) const MAIN: &str = "Videron.space";
pub(super) const HISTORY: &str = ".videron-sync";

pub(super) enum Selection {
    Existing(PathBuf),
    Empty(PathBuf),
}
impl Selection {
    pub(super) fn check(dir: &Path, folder: &Path) -> Result<Self> {
        let picker = local(Profile::load_in(dir))?;
        let path = folder.join(MAIN);
        if let Ok(dest) = picker.checked_destination(&path) {
            check_empty(dest.parent().ok_or(Error::WrongFolder)?, None)?;
            return Ok(Self::Empty(dest));
        }
        let existing = picker.checked_file(&path).map_err(|_| Error::WrongFolder)?;
        if existing.file_name().is_none_or(|s| s != MAIN) {
            return Err(Error::WrongFolder);
        }
        Ok(Self::Existing(existing))
    }
    pub(super) fn empty(self) -> Result<PathBuf> {
        match self {
            Self::Empty(p) => Ok(p),
            Self::Existing(_) => Err(Error::NotEmpty),
        }
    }
}

pub fn validate_empty_folder(dir: &Path, folder: &Path) -> Result<()> {
    Selection::check(dir, folder)?.empty().map(drop)
}

fn check_empty(folder: &Path, stage: Option<&Path>) -> Result<()> {
    let mut entries = fs::read_dir(folder).map_err(|_| Error::WrongFolder)?;
    for item in &mut entries {
        let entry = item.map_err(|_| Error::Local)?;
        if Some(entry.path().as_path()) != stage {
            return Err(Error::NotEmpty);
        }
    }
    Ok(())
}

pub(super) struct Staged {
    dir: tempfile::TempDir,
    target: Option<PathBuf>,
    // Hold the checked destination throughout transfer on Windows.
    _guard: Option<Directory>,
    pub(super) installed_history: bool,
}

impl Staged {
    pub(super) fn new(profile: &Path, target: Option<PathBuf>) -> Result<Self> {
        let parent = target.as_deref().and_then(Path::parent);
        let guard = parent
            .map(Directory::root)
            .transpose()
            .map_err(|_| Error::WrongFolder)?;
        if let Some(path) = parent {
            check_empty(path, None)?;
        }
        let dir = staging(parent.unwrap_or(profile))?;
        Ok(Self {
            dir,
            target,
            _guard: guard,
            installed_history: false,
        })
    }

    pub(super) fn path(&self) -> PathBuf {
        self.dir.path().join(MAIN)
    }

    /// Install only completed files. A cancelled download or a second actor
    /// populating the folder while we were working must never replace a file.
    pub(super) fn finish(mut self, profile: &Path, lineage: &str) -> Result<PathBuf> {
        if self.target.is_none() {
            return Ok(self.dir.keep().join(MAIN));
        }
        let raw = Zeroizing::new(local(atomic_file::read(&self.path()))?);
        self.install(profile, lineage, &raw)
    }

    pub(super) fn install(&mut self, profile: &Path, lineage: &str, raw: &[u8]) -> Result<PathBuf> {
        let target = self.target.as_ref().ok_or(Error::WrongFolder)?;
        let rechecked = local(Profile::load_in(profile))?
            .checked_destination(target)
            .map_err(|_| Error::NotEmpty)?;
        if &rechecked != target || !valid_id(lineage) {
            return Err(Error::WrongFolder);
        }
        let parent = target.parent().ok_or(Error::WrongFolder)?;
        check_empty(parent, Some(self.dir.path()))?;
        let history = self.dir.path().join(HISTORY);
        if history.try_exists().map_err(|_| Error::Local)? {
            let _from = local(Directory::root(&history))?;
            let parent_history = parent.join(HISTORY);
            // Reserve a fresh directory, even if a concurrent application has
            // created an empty one since the recheck. Never merge by pathname.
            fs::create_dir(&parent_history).map_err(|_| Error::NotEmpty)?;
            let _into = local(Directory::root(&parent_history))?;
            if fs::rename(history.join(lineage), parent_history.join(lineage)).is_err() {
                drop(_into);
                let _ = fs::remove_dir(&parent_history);
                return Err(Error::Local);
            }
            self.installed_history = true;
        }
        local(stage_file(target, lineage, "", raw))?;
        Ok(target.clone())
    }
}

/// A downloaded encrypted bootstrap has no visible lineage. Recognize an
/// edited copy only by its encryption parameters and a common immutable
/// revision. All uploads still require the authenticated lineage after unlock.
pub(super) fn verify_existing(
    path: &Path,
    remote: &Remote,
    index: &Manifest,
    known: Option<&Link>,
    automatic: bool,
) -> Result<(bool, Zeroizing<Vec<u8>>)> {
    let raw = Zeroizing::new(atomic_file::read(path).map_err(|_| Error::WrongFolder)?);
    let encrypted = Store::server_protection(&raw).map_err(|_| Error::WrongFolder)?;
    if known.is_some_and(|l| l.encrypted != encrypted || l.lineage != index.lineage) {
        return Err(Error::Space);
    }
    if !encrypted {
        let file = Store::open(path, None).map_err(|_| Error::WrongFolder)?;
        if file.store.server_lineage() != Some(index.lineage.as_str()) || file.store.library() {
            return Err(Error::WrongFolder);
        }
    }
    // A routine reopen never downloads the whole bootstrap to inspect
    // a known encrypted file. Link::matches checks the actual lineage when
    // the local file is unlocked and before any data can be sent.
    if (known.is_some() && (automatic || !encrypted))
        || super::super::remote::digest_matches(&raw, &index.main)
    {
        return Ok((encrypted, raw));
    }
    let bootstrap = remote.download("", &index.main)?;
    if Store::server_protection(&bootstrap).map_err(|_| Error::Corrupt)? != encrypted {
        return Err(Error::WrongFolder);
    }
    if encrypted {
        #[derive(Deserialize)]
        struct Parameters<'a> {
            salt: &'a str,
        }
        let salt = |bytes: &[u8]| {
            serde_json::from_slice::<Parameters<'_>>(
                bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes),
            )
            .map(|k| k.salt.to_owned())
            .map_err(|_| Error::WrongFolder)
        };
        if salt(&raw)? != salt(&bootstrap)? {
            return Err(Error::WrongFolder);
        }
    }
    if known.is_none() && !common_revision(path, index, encrypted)? {
        return Err(Error::WrongFolder);
    }
    Ok((encrypted, raw))
}

pub(super) fn common_revision(path: &Path, index: &Manifest, encrypted: bool) -> Result<bool> {
    for name in local(local_records(path, &index.lineage))? {
        if name.contains("/revisions/")
            && let Some(expected) = index.files.get(&name)
        {
            let bytes = local(copy_record(path, &index.lineage, &name, encrypted))?;
            if super::super::remote::digest_matches(&bytes, expected) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn no_pending(path: &Path) -> Result<()> {
    if local(local(Journal::new(path))?.exists())? {
        return Err(Error::Changed);
    }
    Ok(())
}

pub(super) fn records(path: &Path, lineage: &str) -> Result<Vec<String>> {
    local(local_records(path, lineage))
}

fn graph(main: &Path, lineage: &str) -> std::result::Result<Directory, &'static str> {
    if !valid_id(lineage) {
        return Err(crate::legacy_history::INVALID);
    }
    Directory::root(main.parent().ok_or(crate::legacy_history::UNSAFE)?)?
        .child(HISTORY)?
        .child(lineage)
}

fn window_bytes(main: &Path, lineage: &str) -> Result<Option<Vec<u8>>> {
    match graph(main, lineage).and_then(|dir| dir.bytes(window::NAME.as_ref(), SIZE)) {
        Ok(raw) => Ok(Some(raw)),
        Err(MISSING) => Ok(None),
        Err(_) => Err(Error::Local),
    }
}

pub(super) fn window_digest(main: &Path, lineage: &str) -> Result<Option<[u8; 32]>> {
    Ok(window_bytes(main, lineage)?.map(|raw| Sha256::digest(raw).into()))
}

/// This receipt is local graph metadata, never a record in the file index.
/// Preserve its exact preimage so rollback and removal can check the bytes.
pub(super) fn copy_window(
    source: &Path,
    target: Option<&Path>,
    lineage: &str,
) -> Result<Option<[u8; 32]>> {
    let Some(raw) = window_bytes(source, lineage)? else {
        return Ok(None);
    };
    let receipt: window::Window = serde_json::from_slice(&raw).map_err(|_| Error::Corrupt)?;
    if receipt.lineage != lineage {
        return Err(Error::Corrupt);
    }
    receipt.validate().map_err(|_| Error::Corrupt)?;
    if let Some(target) = target {
        let dest = local(graph(target, lineage))?;
        publish(&dest, window::NAME, &raw).map_err(|_| Error::Local)?;
    }
    Ok(Some(Sha256::digest(raw).into()))
}

pub(super) fn copy_history(
    source: &Path,
    target: &Path,
    link: &Link,
    cancel: &Cancel,
) -> Result<Vec<String>> {
    no_pending(source)?;
    let before = window_digest(source, &link.lineage)?;
    let records = records(source, &link.lineage)?;
    for name in records.iter().rev() {
        cancel.check()?;
        let bytes = local(copy_record(source, &link.lineage, name, link.encrypted))?;
        local(stage_file(target, &link.lineage, name, &bytes))?;
    }
    cancel.check()?;
    if copy_window(source, Some(target), &link.lineage)? != before {
        return Err(Error::Changed);
    }
    Ok(records)
}

#[cfg(test)]
pub(super) fn retire_root(store: &Store, id: &str) -> window::Window {
    let files = store.server_files().unwrap();
    let window = window::Window {
        lineage: files.lineage().into(),
        version: "f".repeat(64),
        retired: [(id.into(), Vec::new())].into(),
    };
    window.save(files.path()).unwrap();
    files.erase_record("revisions", id).unwrap();
    window
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    fn binding(path: &Path, line: &str) -> Link {
        Link {
            origin: "https://127.0.0.1:12345".into(),
            path: path.into(),
            pin: "1".repeat(64),
            project: "2".repeat(64),
            lineage: line.into(),
            encrypted: false,
            paused: false,
            pending: false,
            protected_lineage: None,
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn automatic_copy_keeps_the_same_path_when_reopened_via_a_system_alias() {
        let home = tempfile::tempdir_in("/tmp").unwrap();
        let profile = Profile::load_in(home.path()).unwrap();
        let stage = Staged::new(home.path(), None).unwrap();
        let file = Store::create_workspace(&stage.path(), "Test", None).unwrap();
        let path = stage
            .finish(home.path(), file.store.server_lineage().unwrap())
            .unwrap();
        assert_eq!(path, profile.checked_file(&path).unwrap());
    }

    #[test]
    fn install_rechecks_folder_and_preserves_a_file_created_during_transfer() {
        let profile = tempdir().unwrap();
        let target = tempdir().unwrap();
        let selection = Selection::check(profile.path(), target.path())
            .unwrap()
            .empty()
            .unwrap();
        let stage = Staged::new(profile.path(), Some(selection)).unwrap();
        let file = Store::create_workspace(&stage.path(), "Test", None).unwrap();
        let file = file.store.create_note("A", "B", None, 0., 0.).unwrap();
        let line = file.store.server_lineage().unwrap();
        let unrelated = target.path().join("another.txt");
        fs::write(&unrelated, b"unchanged").unwrap();
        assert_eq!(stage.finish(profile.path(), line), Err(Error::NotEmpty));
        assert_eq!(fs::read(unrelated).unwrap(), b"unchanged");
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 1);
    }

    #[test]
    fn move_keeps_unsent_history_separate_and_old_link_cannot_remove_new_copy() {
        for password in [None, Some("working-copy-password")] {
            let profile = tempdir().unwrap();
            let original = tempdir().unwrap();
            let target = tempdir().unwrap();
            let destination = |folder: &Path| {
                Selection::check(profile.path(), folder)
                    .unwrap()
                    .empty()
                    .unwrap()
            };
            let src = destination(original.path());
            let dst = destination(target.path());
            let file = Store::create_workspace(&src, "Test", password).unwrap();
            let edited = file
                .store
                .create_note("offline", "B", None, 0., 0.)
                .unwrap();
            let files = edited.store.server_files().unwrap();
            let mut first = binding(&src, files.lineage());
            first.encrypted = password.is_some();
            first.register(profile.path(), None).unwrap();
            let stage = Staged::new(profile.path(), Some(dst.clone())).unwrap();
            let raw = files.main().unwrap();
            let paths = copy_history(&src, &stage.path(), &first, &Cancel::default()).unwrap();
            assert!(paths.iter().any(|n| n.contains("/revisions/")));
            stage_file(&stage.path(), files.lineage(), "", &raw).unwrap();
            let installed = stage.finish(profile.path(), files.lineage()).unwrap();
            let mut second = first.clone();
            second.path = installed.clone();
            second.register(profile.path(), Some(&first)).unwrap();
            assert_eq!(first.detach(profile.path()), Err(Error::Changed));
            assert_eq!(registry(profile.path()).unwrap().0, vec![second.clone()]);
            second.detach(profile.path()).unwrap();
            assert!(registry(profile.path()).unwrap().0.is_empty());
            let moved = files.relocated(&installed).unwrap();
            assert_eq!(moved.list().unwrap(), paths);
            for name in paths {
                assert!(*files.read(&name).unwrap() == *moved.read(&name).unwrap());
            }
            assert!(fs::read(&src).unwrap() == fs::read(&dst).unwrap());
            let reopened = Store::open(&dst, password).unwrap();
            assert_eq!(reopened.file.maps[0].scene.nodes[0].title, "offline");
        }
    }
}
