//! Device-local list of files the user has opened. Inline space identities and
//! the active inline space live inside each library. Never follow folder
//! references from workspace JSON or copy any UI labels, keys or content here.
mod canvas;
mod display;
pub use display::DisplayOptions;
mod editor;
#[cfg(windows)]
mod portable;
mod theme;
#[cfg(windows)]
mod updates;
#[cfg(windows)]
pub use updates::UpdateOptions;
mod window;
use crate::{
    atomic_file, idle,
    legacy_history::{Directory, MISSING, checked_path},
    recovery_file::{Journal, Lease},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};
pub use window::{WindowFile, WindowPosition};

const INDEX: &str = "workspaces.json";
const MAX_BYTES: usize = 1024 * 1024;
const INVALID: &str = "Не удалось проверить список пространств. Данные не изменены";
const ROOT: &str = "Папка личной библиотеки недоступна";
const MISSING_FILE: &str =
    "Файл пространства недоступен. Проверьте расположение или выберите другой файл";
const UPDATE: &str = "Не удалось обновить список пространств. Откройте приложение заново";
const DOWNGRADE: &str = "Прежде этот файл был зашифрован. Проверьте его и подключите заново";
type Result<T> = std::result::Result<T, &'static str>;

// Slot zero is always the application-owned personal library. External paths
// retain first-use order, including when a removable drive is disconnected.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    version: u8,
    active: usize,
    external: Vec<PathBuf>,
    encrypted: Vec<bool>,
    // A restart between the two file replacements may accept only the
    // exact document approved by the password operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_protection: Option<[u8; 32]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_relocation: Option<Relocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_extraction: Option<Extraction>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Extraction {
    target: PathBuf,
    library: [u8; 32],
}

impl Index {
    fn pending(&self) -> bool {
        self.pending_protection.is_some()
            || self.pending_relocation.is_some()
            || self.pending_extraction.is_some()
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Relocation {
    target: PathBuf,
    encrypted: bool,
    registry: [u8; 32],
}

#[derive(Clone)]
pub struct Profile {
    personal: PathBuf,
    index: Arc<Index>,
    slots: Arc<HashMap<PathBuf, usize>>,
    digest: Option<[u8; 32]>,
}

impl Profile {
    pub fn local() -> Result<Self> {
        #[cfg(windows)]
        if let Some(dir) = Self::portable_dir()? {
            portable::prepare(dir)?;
            return Self::load_in(dir);
        }
        Self::load_in(&idle::config_dir().map_err(|_| ROOT)?)
    }

    pub fn load_in(dir: &Path) -> Result<Self> {
        let dir = absolute(dir).map_err(|_| ROOT)?;
        verify_components(&dir, true).map_err(|_| ROOT)?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&dir).map_err(|_| ROOT)?;
        let root = Directory::root(&dir).map_err(|_| ROOT)?;
        let personal = canonical(&dir)?.join("library.json");
        let (index, digest) = match root.bytes(INDEX.as_ref(), MAX_BYTES) {
            Ok(raw) => {
                if raw.trim_ascii_start().first() != Some(&b'{') {
                    return Err(INVALID);
                }
                let index: Index = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
                if index.version != 1
                    || index.active > index.external.len()
                    || index.encrypted.len() != index.external.len() + 1
                    || index.pending_protection.is_some() && index.pending_relocation.is_some()
                    || index.pending_extraction.is_some()
                        && (index.active != 0
                            || index.pending_protection.is_some()
                            || index.pending_relocation.is_some())
                {
                    return Err(INVALID);
                }
                (index, Some(Sha256::digest(&raw).into()))
            }
            Err(MISSING) => (
                Index {
                    version: 1,
                    active: 0,
                    external: Vec::new(),
                    encrypted: vec![false],
                    pending_protection: None,
                    pending_relocation: None,
                    pending_extraction: None,
                },
                None,
            ),
            Err(_) => return Err(INVALID),
        };
        let slots = Self::slot_index(&personal, &index.external)?;
        let mut profile = Self {
            personal,
            index: Arc::new(index),
            slots,
            digest,
        };
        if let Some(pending) = &profile.index.pending_extraction {
            let _lease = profile.lock_index()?;
            // An interrupted move is decided by the exact personal library,
            // without opening an untrusted or temporarily disconnected path.
            let disk = atomic_file::read(&profile.personal).map_err(|_| UPDATE)?;
            let committed = <[u8; 32]>::from(Sha256::digest(disk)) == pending.library;
            profile.finish_extraction(committed)?;
        }
        if let Some(expected) = profile.index.pending_protection {
            // A live writer may not have published the library yet. Only
            // recover an abandoned intent from the same revision of the index.
            let _lease = profile.lock_index()?;
            let disk = atomic_file::read(&profile.personal).map_err(|_| UPDATE)?;
            let committed = <[u8; 32]>::from(Sha256::digest(disk)) == expected;
            if committed {
                profile.forget_cameras(profile.personal());
            }
            profile.finish_library_password(committed)?;
        }
        #[cfg(feature = "server")]
        if profile.index.pending_relocation.is_some() {
            // A live writer still owns the old selection. Startup may read
            // it, but cannot overwrite an unresolved transaction.
            let _ = profile.recover_relocation(&dir);
        }
        Ok(profile)
    }

    pub fn personal(&self) -> &Path {
        &self.personal
    }

    pub fn external(&self) -> &[PathBuf] {
        &self.index.external
    }

    pub fn active(&self) -> &Path {
        self.path(self.index.active)
    }

    /// Missing projects remain in the menu for reconnection or explicit
    /// removal. The fallback does not overwrite the remembered startup choice.
    pub fn startup(&self) -> PathBuf {
        self.resolve(self.active())
            .unwrap_or_else(|_| self.personal.clone())
    }

    fn path(&self, slot: usize) -> &Path {
        if slot == 0 {
            self.personal()
        } else {
            &self.index.external[slot - 1]
        }
    }

    // Validate registry paths without touching inactive drives. Build the
    // lookup once, so rendering protection badges never scans the list per row.
    fn slot_index(personal: &Path, external: &[PathBuf]) -> Result<Arc<HashMap<PathBuf, usize>>> {
        let mut slots = HashMap::from([(identity(personal), 0)]);
        for (i, path) in external.iter().enumerate() {
            if document(path)? != *path || slots.insert(identity(path), i + 1).is_some() {
                return Err(INVALID);
            }
        }
        Ok(Arc::new(slots))
    }

    fn slot(&self, path: &Path) -> Option<usize> {
        self.slots.get(&identity(path)).copied()
    }

    pub fn was_encrypted(&self, path: &Path) -> bool {
        self.slot(path).is_some_and(|i| self.index.encrypted[i])
    }

    /// Resolve a menu entry or startup selection. A new path must instead go
    /// through the explicit open command and a successful document load.
    pub fn resolve(&self, path: &Path) -> Result<PathBuf> {
        let recorded = self.path(self.slot(path).ok_or(MISSING_FILE)?);
        let current = existing_file(recorded)?;
        if identity(&current) != identity(recorded) {
            return Err(MISSING_FILE);
        }
        Ok(current)
    }

    /// Validate a previously approved path or an explicit picker result
    /// without registering the selection until the caller has opened it.
    pub fn checked_file(&self, path: &Path) -> Result<PathBuf> {
        if self.slot(path).is_some() {
            self.resolve(path)
        } else {
            existing_file(path)
        }
    }

    /// Check the location before writing the first byte of a new workspace.
    /// The caller still checks folder contents and uses create-new publication.
    pub fn checked_destination(&self, path: &Path) -> Result<PathBuf> {
        let path = document(path)?;
        if path.file_name().is_none_or(|name| name != "Videron.space") {
            return Err("Файл пространства должен называться Videron.space");
        }
        let parent = path.parent().ok_or(MISSING_FILE)?;
        verify_components(parent, false)?;
        let _dir = Directory::root(parent).map_err(|_| MISSING_FILE)?;
        let dest = canonical(parent)?.join("Videron.space");
        if self.slot(&dest).is_some() {
            return Err("Папка уже подключена. Выберите другую папку");
        }
        match fs::symlink_metadata(&dest) {
            Ok(_) => {
                Err("В этой папке уже есть пространство. Откройте его или выберите другую папку")
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(dest),
            Err(_) => Err(MISSING_FILE),
        }
    }

    // Publish the new external slot only once the personal document has
    // stopped containing the moved notes. Hold the index lease until then.
    #[cfg(feature = "server")]
    pub(crate) fn prepare_extraction(
        &mut self,
        target: &Path,
        encrypted: bool,
        library: [u8; 32],
    ) -> Result<Lease> {
        if self.index.pending()
            || self.index.active != 0
            || self.index.encrypted[0] && !encrypted
            || self.checked_destination(target)? != target
        {
            return Err(UPDATE);
        }
        if self.digest.is_none() {
            self.write_index((*self.index).clone())?;
        }
        let lease = self.lock_index()?;
        let mut next = (*self.index).clone();
        next.encrypted[0] = encrypted;
        next.pending_extraction = Some(Extraction {
            target: target.to_owned(),
            library,
        });
        self.write_index(next)?;
        Ok(lease)
    }

    pub(crate) fn finish_extraction(&mut self, committed: bool) -> Result<()> {
        let mut next = (*self.index).clone();
        let pending = next.pending_extraction.take().ok_or(UPDATE)?;
        if committed {
            if document(&pending.target)? != pending.target || self.slot(&pending.target).is_some()
            {
                return Err(UPDATE);
            }
            next.external.push(pending.target);
            next.encrypted.push(next.encrypted[0]);
            next.active = next.external.len();
        }
        if let Err(e) = self.write_index(next.clone()) {
            // The caller has already made its last data write. Keep displaying
            // the new choice. Recovery will retry the same index publication.
            if committed {
                self.slots = Self::slot_index(&self.personal, &next.external)?;
                self.index = Arc::new(next);
            }
            return Err(e);
        }
        Ok(())
    }

    // Do not weaken activate()'s downgrade check. Only the authenticated
    // rewrite of the personal file may change this flag in both directions.
    pub(crate) fn prepare_library_password(
        &mut self,
        path: &Path,
        encrypted: bool,
        next_encrypted: bool,
        bytes: &[u8],
    ) -> Result<Lease> {
        if path != self.personal || self.index.pending() || self.index.encrypted[0] && !encrypted {
            return Err(UPDATE);
        }
        // The default profile can exist in memory only. Create the baseline
        // once so the index has its own lease, separate from the library WAL.
        if self.digest.is_none() {
            self.write_index((*self.index).clone())?;
        }
        let lease = self.lock_index()?;
        let mut next = (*self.index).clone();
        next.encrypted[0] = encrypted;
        if encrypted != next_encrypted {
            next.pending_protection = Some(Sha256::digest(bytes).into());
        }
        if next != *self.index {
            self.write_index(next)?;
        }
        Ok(lease)
    }

    // Called with the lease acquired by prepare_library_password or recovery.
    pub(crate) fn finish_library_password(&mut self, committed: bool) -> Result<()> {
        let mut next = (*self.index).clone();
        if next.pending_protection.take().is_none() {
            return Ok(());
        }
        if committed {
            next.encrypted[0] = !next.encrypted[0];
        }
        if let Err(e) = self.write_index(next.clone()) {
            // The library may already be committed. Keep today's selection
            // in memory and leave the on-disk intent for the next startup.
            self.index = Arc::new(next);
            return Err(e);
        }
        Ok(())
    }

    /// Call after opening the selected file successfully. A failed write does
    /// not advance the in-memory selection, including on a stale profile.
    pub fn activate(&mut self, path: &Path, encrypted: bool) -> Result<()> {
        let path = self.checked_file(path)?;
        let mut next = (*self.index).clone();
        let slot = if let Some(slot) = self.slot(&path) {
            if next.encrypted[slot] && !encrypted {
                return Err(DOWNGRADE);
            }
            next.encrypted[slot] = encrypted;
            slot
        } else {
            next.external.push(path);
            next.encrypted.push(encrypted);
            next.external.len()
        };
        next.active = slot;
        self.publish(next)
    }

    /// Forget a local registration only. No filesystem operation on the
    /// removed project, even when it is missing or has since been replaced.
    pub fn forget(&mut self, path: &Path) -> Result<()> {
        self.publish(self.without(path)?)?;
        self.forget_cameras(path);
        Ok(())
    }

    fn without(&self, path: &Path) -> Result<Index> {
        let slot = self
            .slot(path)
            .filter(|&i| i > 0)
            .ok_or("Выберите подключённый файл")?;
        let mut next = (*self.index).clone();
        next.external.remove(slot - 1);
        next.encrypted.remove(slot);
        if next.active == slot {
            next.active = 0;
        } else if next.active > slot {
            next.active -= 1;
        }
        Ok(next)
    }

    /// The caller holds lock_index and the document lease. Run the final
    /// ownership check only after the new catalog is ready for publication.
    #[cfg(feature = "server")]
    pub(crate) fn remove_inactive_locked(
        &mut self,
        path: &Path,
        commit: &dyn Fn() -> Result<()>,
    ) -> Result<()> {
        if self.index.pending()
            || self.slot(path) == Some(self.index.active)
            || self.resolve(path)? != path
        {
            return Err(UPDATE);
        }
        self.write_index_checked(self.without(path)?, commit)
    }

    fn check_index(&self) -> Result<()> {
        let dir = self.personal.parent().ok_or(ROOT)?;
        verify_components(dir, false).map_err(|_| ROOT)?;
        let root = Directory::root(dir).map_err(|_| ROOT)?;
        let digest = match root.bytes(INDEX.as_ref(), MAX_BYTES) {
            Ok(bytes) => Some(Sha256::digest(bytes).into()),
            Err(MISSING) => None,
            Err(_) => return Err(UPDATE),
        };
        (digest == self.digest).then_some(()).ok_or(UPDATE)
    }

    pub(crate) fn lock_index(&self) -> Result<Lease> {
        let lease = Journal::new(&self.personal.with_file_name(INDEX))?.try_lease()?;
        self.check_index()?;
        Ok(lease)
    }

    fn publish(&mut self, next: Index) -> Result<()> {
        if self.index.pending() {
            return Err(UPDATE);
        }
        if next == *self.index {
            // Unchanged selections must still observe another writer.
            return self.check_index();
        }
        let _lease = self.digest.map(|_| self.lock_index()).transpose()?;
        self.write_index(next)
    }

    // Create without replacement, or replace under the index lease and CAS.
    fn write_index(&mut self, next: Index) -> Result<()> {
        self.write_index_checked(next, &|| Ok(()))
    }

    // Both folders are already complete. Keep the old selection until the
    // registry has published the exact binding approved for this destination.
    #[cfg(feature = "server")]
    pub(crate) fn prepare_relocation(
        &mut self,
        target: &Path,
        encrypted: bool,
        registry: [u8; 32],
    ) -> Result<()> {
        if self.index.pending() {
            return Err(UPDATE);
        }
        let mut next = (*self.index).clone();
        next.pending_relocation = Some(Relocation {
            target: target.to_owned(),
            encrypted,
            registry,
        });
        self.write_index(next)
    }

    #[cfg(feature = "server")]
    pub(crate) fn abort_relocation(&mut self) -> Result<()> {
        let mut next = (*self.index).clone();
        next.pending_relocation = None;
        self.write_index(next)
    }

    #[cfg(feature = "server")]
    fn recover_relocation(&mut self, dir: &Path) -> Result<()> {
        let _lease = self.lock_index()?;
        let mut next = (*self.index).clone();
        let pending = next.pending_relocation.take().ok_or(UPDATE)?;
        // Check a local registry snapshot only. Never open a path taken
        // from the server registry or probe a disconnected volume here.
        if next.active != 0
            && self
                .active()
                .file_name()
                .is_some_and(|s| s == "Videron.space")
            && (!next.encrypted[next.active] || pending.encrypted)
            && self.slot(&pending.target).is_none()
            && document(&pending.target)? == pending.target
            && crate::sync_server::project::relocation_committed(
                dir,
                &pending.target,
                pending.encrypted,
                pending.registry,
            )
            .map_err(|_| UPDATE)?
        {
            next.external[next.active - 1] = pending.target;
            next.encrypted[next.active] = pending.encrypted;
        }
        self.write_index(next)
    }

    /// Keep the active slot and every other registration in place. The
    /// relocation holds the index lease across the server binding switch.
    #[cfg(feature = "server")]
    pub(crate) fn relocate_locked(
        &mut self,
        source: &Path,
        target: &Path,
        encrypted: bool,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<()> {
        let slot = self.index.active;
        if slot == 0
            || self.index.pending_protection.is_some()
            || self.index.pending_extraction.is_some()
            || self.active() != source
            || self.resolve(source)? != source
            || self.slot(target).is_some()
            || existing_file(target)? != target
            || self.index.encrypted[slot] && !encrypted
        {
            return Err(UPDATE);
        }
        let mut next = (*self.index).clone();
        next.pending_relocation = None;
        next.external[slot - 1] = target.to_owned();
        next.encrypted[slot] = encrypted;
        self.write_index_checked(next, check)
    }

    fn write_index_checked(&mut self, next: Index, check: &dyn Fn() -> Result<()>) -> Result<()> {
        let path = self.personal.with_file_name(INDEX);
        let dir = path.parent().ok_or(ROOT)?;
        verify_components(dir, false).map_err(|_| ROOT)?;
        let slots = if self.index.external == next.external {
            self.slots.clone()
        } else {
            Self::slot_index(&self.personal, &next.external)?
        };
        let bytes = serde_json::to_vec(&next).map_err(|_| UPDATE)?;
        atomic_file::write_checked(&path, &bytes, self.digest, MAX_BYTES, check)
            .map_err(|_| UPDATE)?;
        self.digest = Some(Sha256::digest(&bytes).into());
        self.slots = slots;
        self.index = Arc::new(next);
        Ok(())
    }
}

pub(crate) fn identity(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        PathBuf::from(s.trim_start_matches(r"\\?\").to_lowercase())
    }
    #[cfg(not(windows))]
    {
        // macOS supplies TMPDIR under /var, a standard alias of /private/var.
        // Match only the two system aliases, never follow arbitrary symlinks.
        #[cfg(target_os = "macos")]
        if (path.starts_with("/var") || path.starts_with("/tmp"))
            && let Ok(parts) = path.strip_prefix("/")
        {
            return Path::new("/private").join(parts);
        }
        path.to_owned()
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        || path
            .to_str()
            .is_none_or(|s| s.contains('\0') || s.starts_with("//"))
    {
        return Err(INVALID);
    }
    let path = checked_path(path).map_err(|_| INVALID)?;
    #[cfg(windows)]
    if let Some(dos) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        return checked_path(Path::new(dos)).map_err(|_| INVALID);
    }
    #[cfg(target_os = "macos")]
    let path = identity(&path);
    Ok(path)
}

fn document(path: &Path) -> Result<PathBuf> {
    let path = absolute(path)?;
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json") || s.eq_ignore_ascii_case("space"))
    {
        return Err(INVALID);
    }
    Ok(path)
}

fn canonical(path: &Path) -> Result<PathBuf> {
    absolute(&path.canonicalize().map_err(|_| MISSING_FILE)?)
}

fn existing_file(path: &Path) -> Result<PathBuf> {
    let path = document(path)?;
    verify_components(&path, false)?;
    if !path.is_file() {
        return Err(MISSING_FILE);
    }
    canonical(&path)
}

// Check from the root down, before canonicalization, so even a redirected
// ancestor of a remembered file cannot cause an automatic network access.
fn verify_components(path: &Path, allow_missing: bool) -> Result<()> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        // absolute() has already excluded UNC, device paths and non-disk prefixes.
        let root = [
            path.as_os_str().as_encoded_bytes()[0] as u16,
            b':' as u16,
            b'\\' as u16,
            0,
        ];
        // SAFETY: root is a NUL-terminated drive root, alive for this call.
        if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6) {
            return Err(MISSING_FILE);
        }
    }
    let mut part = PathBuf::new();
    for component in path.components() {
        part.push(component);
        if !matches!(component, Component::Normal(_)) {
            continue;
        }
        let meta = match fs::symlink_metadata(&part) {
            Ok(meta) => meta,
            Err(e) if allow_missing && e.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => return Err(MISSING_FILE),
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(MISSING_FILE);
            }
        }
        if meta.is_symlink() {
            return Err(MISSING_FILE);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_intent_survives_a_concurrent_start_and_recovers_only_exact_publication() {
        let tmp = tempfile::tempdir().unwrap();
        let mut profile = Profile::load_in(tmp.path()).unwrap();
        let path = profile.personal().to_owned();
        let index = path.with_file_name(INDEX);
        let approved =
            br#"{"version":3,"active":"personal","spaces":{"personal":{"notes":[],"areas":[]}}}"#;
        fs::write(
            &path,
            include_bytes!("../fixtures/protected/v047/library.json"),
        )
        .unwrap();
        profile.activate(&path, true).unwrap();
        let stale = profile.clone();

        // While the writer is alive even an unchanged library must not be
        // interpreted as an interrupted password removal.
        let owner = profile
            .prepare_library_password(&path, true, false, approved)
            .unwrap();
        let intent = fs::read(&index).unwrap();
        assert!(Profile::load_in(tmp.path()).is_err());
        assert_eq!(fs::read(&index).unwrap(), intent);
        drop(owner);

        // An abandoned intent before replacement rolls back. A different
        // plaintext document does not authorize removal either.
        let mut profile = Profile::load_in(tmp.path()).unwrap();
        assert!(profile.was_encrypted(&path));
        assert!(profile.index.pending_protection.is_none());
        assert_eq!(profile.activate(&path, false), Err(DOWNGRADE));
        let owner = profile
            .prepare_library_password(&path, true, false, approved)
            .unwrap();
        fs::write(&path, b"other library").unwrap();
        drop(owner);
        let mut profile = Profile::load_in(tmp.path()).unwrap();
        assert_eq!(profile.activate(&path, false), Err(DOWNGRADE));

        // After replacement, restart completes the exact approved downgrade.
        let owner = profile
            .prepare_library_password(&path, true, false, approved)
            .unwrap();
        fs::write(&path, approved).unwrap();
        drop(owner);
        let mut recovered = Profile::load_in(tmp.path()).unwrap();
        recovered.activate(&path, false).unwrap();
        assert!(!recovered.was_encrypted(&path));
        assert!(recovered.index.pending_protection.is_none());
        assert!(stale.lock_index().is_err());
        assert!(!Profile::load_in(tmp.path()).unwrap().was_encrypted(&path));
    }
}
