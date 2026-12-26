//! A project is bound to an explicitly chosen local file, an authenticated
//! server and a lineage. Neither the server nor a downloaded note supplies a path.
use super::{
    Access, Error,
    remote::{Manifest, Remote},
};
use crate::{
    atomic_file,
    legacy_history::{Directory, MISSING, valid_id},
    profile::{Profile, identity},
    save_layout::Layout,
    storage::{
        SharedUpdate, Store,
        server_files::{ServerFiles, stage_file},
    },
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

pub use super::remote::EventCancel;
pub use super::remote::audit::{Audit, AuditFile};
mod automatic;
pub use automatic::AutoConnect;
mod backups;
mod batch;
mod delta;
mod layout;
mod retention;
mod window;
pub use backups::{Backup, Backups};
mod copies;
pub use copies::{Checkout, Choice, WorkingCopy};
mod detached;
mod protection;
pub use protection::ProtectionPolicy;
mod remove;
pub use remove::remove_local;
mod relocate;
pub use relocate::relocate;
pub(crate) use relocate::relocation_committed;
mod working;
pub use working::validate_empty_folder;
use working::{Selection, Staged};

type Result<T> = std::result::Result<T, Error>;
const FILE: &str = "server-projects.json";
const LIMIT: usize = 1024 * 1024;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Link {
    path: PathBuf,
    origin: String,
    pin: String,
    project: String,
    lineage: String,
    encrypted: bool,
    #[serde(default)]
    paused: bool,
    #[serde(default)]
    pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    protected_lineage: Option<String>,
}

fn registry(dir: &Path) -> Result<(Vec<Link>, Option<[u8; 32]>)> {
    let (list, raw) = read_registry(dir)?;
    Ok((list, raw.map(|bytes| Sha256::digest(bytes).into())))
}

fn read_registry(dir: &Path) -> Result<(Vec<Link>, Option<Vec<u8>>)> {
    let d = Directory::root(dir).map_err(|_| Error::Settings)?;
    let raw = match d.bytes(FILE.as_ref(), LIMIT) {
        Ok(bytes) => bytes,
        Err(MISSING) => return Ok((Vec::new(), None)),
        Err(_) => return Err(Error::Settings),
    };
    let list: Vec<Link> = serde_json::from_slice(&raw).map_err(|_| Error::Settings)?;
    let mut paths = HashSet::new();
    let mut projects = HashSet::new();
    for link in &list {
        if !valid_id(&link.pin)
            || !valid_id(&link.lineage)
            || link.protected_lineage.as_ref().is_some_and(|id| {
                !valid_id(id) || id == &link.lineage || link.encrypted || link.pending
            })
            || !link.path.is_absolute()
            || link.path.file_name().is_none_or(|s| s != "Videron.space")
            || (!link.project.is_empty() && !valid_id(&link.project))
            || !paths.insert(identity(&link.path))
            || !projects.insert((&link.origin, &link.pin, &link.project))
        {
            return Err(Error::Settings);
        }
    }
    Ok((list, Some(raw)))
}

impl Link {
    fn new(access: &Access, id: &str, path: &Path, lineage: &str, encrypted: bool) -> Self {
        Self {
            path: path.to_owned(),
            origin: access.origin().into(),
            pin: access.pin.clone(),
            project: id.into(),
            lineage: lineage.into(),
            encrypted,
            paused: false,
            pending: false,
            protected_lineage: None,
        }
    }

    /// A UI hint only. Project::open_in rechecks the manifest, registry and
    /// working folder after explicit selection.
    pub fn can_reattach(dir: &Path, access: &Access, id: &str, store: &Store) -> bool {
        let Some(lineage) = store.server_lineage() else {
            return false;
        };
        let Ok(Some(prior)) = detached::read(dir, store.path()) else {
            return false;
        };
        let link = Self::new(access, id, store.path(), lineage, store.encrypted());
        detached::fingerprint(&link).is_ok_and(|hash| hash == prior)
    }

    pub fn approved(dir: &Path, access: &Access) -> Result<Vec<Self>> {
        let (mut entries, _) = registry(dir)?;
        entries.retain(|l| l.same_server(access) && !l.pending);
        Ok(entries)
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn id(&self) -> &str {
        &self.project
    }
    pub fn matches(&self, store: &Store) -> bool {
        self.path == store.path()
            && store.server_lineage() == Some(self.lineage.as_str())
            && store.encrypted() == self.encrypted
    }
    /// Resolve the exact local association for an explicit management action,
    /// even offline or paused. This is never authorization to exchange files.
    pub fn local_for(dir: &Path, store: &Store) -> Result<Option<Self>> {
        if !store.shared_folder() || store.library() {
            return Ok(None);
        }
        let path = identity(store.path());
        let link = registry(dir)?
            .0
            .into_iter()
            .find(|l| identity(l.path()) == path);
        if store.protection_pending(dir)
            || link.as_ref().is_some_and(|l| l.protected_lineage.is_some())
        {
            return Err(Error::ProtectionPending);
        }
        if let Some(binding) = &link {
            if binding.pending || !binding.matches(store) {
                return Err(Error::Changed);
            }
            // Do not offer controls for a file replaced since this view opened.
            store.server_files().map_err(|_| Error::Changed)?;
        }
        Ok(link)
    }
    fn same_server(&self, access: &Access) -> bool {
        self.origin == access.origin() && self.pin == access.pin
    }
    pub fn for_store(dir: &Path, access: &Access, store: &Store) -> Result<Option<Self>> {
        if !store.shared_folder() {
            return Ok(None);
        }
        let (list, _) = registry(dir)?;
        let link = list.into_iter().find(|l| {
            l.same_server(access)
                && !l.paused
                && !l.pending
                && identity(&l.path) == identity(store.path())
        });
        if let Some(link) = link {
            return link.recover_protection(dir, store).map(Some);
        }
        Ok(None)
    }
    /// Unbind only the exact copy the user selected. Never remove its files.
    pub fn detach(&self, dir: &Path) -> Result<()> {
        let (mut list, digest) = registry(dir)?;
        let slot = list.iter().position(|l| l == self).ok_or(Error::Changed)?;
        if self.protected_lineage.is_some() {
            return Err(Error::ProtectionPending);
        }
        if self.pending {
            return Err(Error::Changed);
        }
        // A crash before publishing the registry leaves the original link
        // active. A receipt by itself can never reactivate a detached link.
        detached::save(dir, self)?;
        list.remove(slot);
        Self::write(dir, &list, digest)
    }

    /// The catalog response may have raced a concurrent create or connection.
    /// Before forgetting any binding, confirm absence on a fresh catalog and
    /// compare-and-swap the registry snapshot taken before the second request.
    pub fn prune_missing(
        dir: &Path,
        access: &Access,
        projects: &[super::Project],
    ) -> Result<(Vec<Self>, Vec<Self>)> {
        let (mut list, digest) = registry(dir)?;
        let mut removed = Vec::new();
        let ids: HashSet<_> = projects.iter().map(|p| p.id.as_str()).collect();
        let suspect = |l: &Self| l.same_server(access) && !ids.contains(l.id());
        if list.iter().any(suspect) {
            let fresh = access.check(dir)?;
            if fresh.catalog {
                let fresh_ids: HashSet<_> = fresh.projects.iter().map(|p| p.id.as_str()).collect();
                let before = list.len();
                list.retain(|l| {
                    let keep = !suspect(l) || fresh_ids.contains(l.id());
                    if !keep && !l.pending {
                        removed.push(l.clone());
                    }
                    keep
                });
                if list.len() != before {
                    Self::write(dir, &list, digest)?;
                }
            }
        }
        list.retain(|l| l.same_server(access) && !l.pending);
        Ok((list, removed))
    }

    fn write(dir: &Path, list: &[Self], digest: Option<[u8; 32]>) -> Result<()> {
        let bytes = serde_json::to_vec(list).map_err(|_| Error::Settings)?;
        atomic_file::write_limited(&dir.join(FILE), &bytes, digest, LIMIT)
            .map_err(|_| Error::Settings)
    }

    fn register(&self, dir: &Path, previous: Option<&Self>) -> Result<()> {
        let (mut list, digest) = registry(dir)?;
        // A reservation is never eligible for automatic uploads. A verified
        // checkout can finish it after a lost response to the first PUT.
        if list.iter().any(|l| {
            identity(&l.path) == identity(&self.path)
                && (l.origin != self.origin || l.pin != self.pin || l.project != self.project)
        }) {
            return Err(Error::Space);
        }
        if let Some(other) = list
            .iter_mut()
            .find(|l| l.origin == self.origin && l.pin == self.pin && l.project == self.project)
        {
            if previous != Some(&*other) {
                return Err(Error::Changed);
            }
            if !other.pending
                && (self.pending
                    || self.lineage != other.lineage
                    || self.encrypted != other.encrypted
                    || self.protected_lineage != other.protected_lineage)
            {
                return Err(Error::Space);
            }
            if self == other {
                return Ok(());
            }
            if !other.pending && identity(&other.path) != identity(&self.path) {
                // Preserve proof of origin for a previous working folder, not
                // another active binding or a second list of local paths.
                detached::save(dir, other)?;
            }
            *other = self.clone();
        } else {
            if previous.is_some() {
                return Err(Error::Changed);
            }
            list.push(self.clone());
        }
        Self::write(dir, &list, digest)
    }
    pub fn pause(&self, dir: &Path) -> Result<()> {
        let (mut list, digest) = registry(dir)?;
        let entry = list.iter_mut().find(|l| *l == self).ok_or(Error::Changed)?;
        entry.paused = true;
        Self::write(dir, &list, digest)
    }
}

#[derive(Default, Clone)]
pub struct Cancel {
    state: Arc<TransferState>,
    request: EventCancel,
}

#[derive(Default)]
struct TransferState {
    stopped: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
    objects: AtomicUsize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct HistoryProgress {
    pub done: usize,
    pub data_files: usize,
    pub versions: usize,
}

impl Cancel {
    pub fn progress(&self) -> (usize, usize) {
        (
            self.state.done.load(Ordering::Relaxed),
            self.state.total.load(Ordering::Relaxed),
        )
    }
    // The transfer plan is already split into objects followed by revisions.
    // Publish that boundary with the total, without enumerating the store again.
    fn begin_history(&self, total: usize, objects: usize) {
        debug_assert!(objects <= total);
        self.state.done.store(0, Ordering::Relaxed);
        self.state.objects.store(objects, Ordering::Relaxed);
        self.state.total.store(total, Ordering::Release);
    }

    /// Files missing from the destination, not a count of the project's notes.
    pub fn history_progress(&self) -> HistoryProgress {
        let total = self.state.total.load(Ordering::Acquire);
        let objects = self.state.objects.load(Ordering::Relaxed).min(total);
        HistoryProgress {
            done: self.state.done.load(Ordering::Relaxed).min(total),
            data_files: objects,
            versions: total - objects,
        }
    }

    pub fn stop(&self) {
        self.state.stopped.store(true, Ordering::Release);
        self.request.stop();
    }
    pub fn stopped(&self) -> bool {
        self.state.stopped.load(Ordering::Acquire)
    }
    fn check(&self) -> Result<()> {
        if self.stopped() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}
#[cfg(test)]
#[test]
fn transfer_plan_counts_only_missing_data_and_versions() {
    let transfer = Cancel::default();
    let ui = transfer.clone();
    for (total, data_files) in [(0, 0), (2400, 1250), (2, 1), (3, 0), (4, 4)] {
        transfer.begin_history(total, data_files);
        assert_eq!(ui.progress(), (0, total));
        transfer.state.done.store(total, Ordering::Relaxed);
        assert_eq!(
            ui.history_progress(),
            HistoryProgress {
                done: total,
                data_files,
                versions: total - data_files
            }
        );
    }
}

pub struct Project {
    dir: PathBuf,
    access: Access,
    id: String,
    cancel: Cancel,
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub uploaded: usize,
    pub downloaded: usize,
    pub sent: u64,
    pub received: u64,
}
#[derive(Default)]
pub struct Cache {
    ledger: crate::legacy_history::window::Ledger,
    versions: usize,
    latest: Option<(Link, Manifest)>,
    acknowledged: Option<([u8; 32], crate::storage::FolderStamp)>,
}
impl Cache {
    /// This cursor covers only records installed by a successful exchange.
    /// The separate index cursor can also move on unattached objects.
    pub fn cursor(&self, link: &Link) -> Option<&str> {
        self.acknowledged.as_ref()?;
        let (bound, manifest) = self.latest.as_ref()?;
        (bound == link && !manifest.cursor.is_empty()).then_some(manifest.cursor.as_str())
    }
    pub fn confirmed(&self, store: &Store) -> bool {
        self.latest.as_ref().is_some_and(|(l, _)| l.matches(store))
            && self
                .acknowledged
                .as_ref()
                .is_some_and(|(d, _)| *d == store.server_version())
    }
}
fn staging(dir: &Path) -> Result<tempfile::TempDir> {
    // Keep a new working copy's path identical to the one Profile returns
    // on reopen, even when macOS supplies a /var or /tmp alias.
    #[cfg(target_os = "macos")]
    let dir = identity(dir);
    tempfile::Builder::new()
        .prefix("server-copy-")
        .tempdir_in(dir)
        .map_err(|_| Error::Local)
}
fn local<T>(value: std::result::Result<T, &'static str>) -> Result<T> {
    value.map_err(|err| match err {
        crate::legacy_history::CHANGED => Error::Changed,
        _ => Error::Local,
    })
}
impl Project {
    pub fn new(dir: &Path, access: &Access, id: &str, cancel: Cancel) -> Self {
        Self {
            dir: dir.to_owned(),
            access: access.clone(),
            id: id.to_owned(),
            cancel,
        }
    }
    fn remote(&self) -> Result<Remote> {
        self.cancel.check()?;
        Remote::new(&self.dir, &self.access, &self.id)
    }
    /// Fetch only the authenticated server inventory. No working copy,
    /// decryption key or synchronization acknowledgment is required.
    pub fn audit(&self) -> Result<Audit> {
        let audit = self.remote()?.audit(&self.cancel.request)?;
        self.cancel.check()?;
        Ok(audit)
    }
    /// A notification is a wakeup, never an acknowledgement.
    pub fn wait_change(&self, since: &str, cancel: &EventCancel) -> Result<bool> {
        if cancel.stopped() {
            return Err(Error::Cancelled);
        }
        let changed = self.remote()?.wait_change(since, cancel)?;
        self.cancel.check()?;
        Ok(changed)
    }
    fn link(&self, path: &Path, lineage: &str, encrypted: bool) -> Link {
        Link::new(&self.access, &self.id, path, lineage, encrypted)
    }
    // Return None only after proving this particular remote slot is empty.
    pub fn open(&self) -> Result<Option<Link>> {
        self.open_in(None)
    }

    pub fn open_in(&self, folder: Option<&Path>) -> Result<Option<Link>> {
        match self.checkout(Choice::Folder(folder))? {
            Checkout::Ready(link) => Ok(Some(link)),
            Checkout::Empty => Ok(None),
            Checkout::Copies(_) => Err(Error::Changed),
        }
    }

    pub fn checkout(&self, choice: Choice<'_>) -> Result<Checkout> {
        self.cancel.check()?;
        let folder = match choice {
            Choice::Folder(folder) => folder,
            Choice::Existing(copy) => Some(copy.path().parent().ok_or(Error::WrongFolder)?),
            Choice::Default | Choice::List => None,
        };
        let selection = folder.map(|p| Selection::check(&self.dir, p)).transpose()?;
        if matches!(choice, Choice::Existing(_))
            && !matches!(selection, Some(Selection::Existing(_)))
        {
            return Err(Error::Changed);
        }
        let remote = self.remote()?;
        let index = remote.manifest(None)?;
        self.cancel.check()?;
        let (list, registry_version) = registry(&self.dir)?;
        let previous = list
            .iter()
            .find(|l| l.same_server(&self.access) && l.project == self.id);
        if let Some(link) = previous {
            link.check_transition(&index.lineage, &index.previous_lineage)?;
        }
        let old = previous.filter(|l| !l.pending || l.lineage == index.lineage);
        if let Some(link) = old.filter(|l| l.lineage != index.lineage) {
            if !link.pending && !link.encrypted && link.lineage == index.previous_lineage {
                if folder.is_none() && !matches!(choice, Choice::List) {
                    return link
                        .reopen_protected(&self.dir, &index)
                        .map(Checkout::Ready);
                }
                // A stale local working copy may hold offline edits. Only the
                // user can authorize converting it with the workspace password.
                return Err(Error::Protected);
            }
            return Err(Error::Space);
        }
        if index.main.is_empty() {
            if matches!(selection, Some(Selection::Existing(_))) {
                return Err(Error::NotEmpty);
            }
            if matches!(choice, Choice::List) {
                return Ok(Checkout::Copies(Vec::new()));
            }
            return Ok(Checkout::Empty);
        }
        let profile = local(Profile::load_in(&self.dir))?;
        if matches!(choice, Choice::Default | Choice::List) {
            let list_all = matches!(choice, Choice::List);
            let copies =
                self.working_copies(&profile, &index, &list, registry_version, list_all)?;
            if copies.len() > 1 || list_all {
                return Ok(Checkout::Copies(copies));
            }
        }
        let (existing, target) = match selection {
            Some(Selection::Existing(path)) => (Some(path), None),
            Some(Selection::Empty(path)) => (None, Some(path)),
            None => (
                old.map(|l| local(profile.checked_file(l.path())))
                    .transpose()?,
                None,
            ),
        };
        let link = if let Some(path) = existing {
            if folder.is_some() {
                working::no_pending(&path)?;
            }
            let known = old.filter(|l| identity(l.path()) == identity(&path));
            let detached = if known.is_none() && folder.is_some() {
                detached::previous(&self.dir, self.link(&path, &index.lineage, false))?
            } else {
                None
            };
            let (encrypted, _) = working::verify_existing(
                &path,
                &remote,
                &index,
                known.or(detached.as_ref()),
                folder.is_none(),
            )?;
            if profile.was_encrypted(&path) && !encrypted {
                return Err(Error::WrongFolder);
            }
            if let Some(source) = old.filter(|_| known.is_none()) {
                // Refuse to leave edits behind when the chosen folder already
                // has its own files. The user can sync first or choose empty.
                if let Ok(old_path) = profile.checked_file(source.path()) {
                    working::no_pending(&old_path)?;
                    let present = working::records(&path, &index.lineage)?
                        .into_iter()
                        .collect::<HashSet<_>>();
                    for name in working::records(&old_path, &index.lineage)? {
                        if name.contains("/revisions/")
                            && !index.files.contains_key(&name)
                            && !present.contains(&name)
                        {
                            return Err(Error::Changed);
                        }
                    }
                }
            }
            let link = self.link(&path, &index.lineage, encrypted);
            if let Choice::Existing(copy) = choice {
                // Checking the remote bootstrap and outgoing revisions can
                // take time. Re-read the selected file just before binding.
                self.cancel.check()?;
                working::no_pending(&path)?;
                let raw = zeroize::Zeroizing::new(local(atomic_file::read(&path))?);
                copy.check(&link, &raw, registry_version, &profile)?;
            }
            link
        } else {
            let staged = Staged::new(&self.dir, target)?;
            let path = staged.path();
            let source = old.and_then(|l| profile.checked_file(l.path()).ok().map(|p| (l, p)));
            let mut have = HashSet::new();
            let main = if let Some((link, original)) = source.as_ref() {
                let (_, raw) =
                    working::verify_existing(original, &remote, &index, Some(link), false)?;
                have.extend(working::copy_history(original, &path, link, &self.cancel)?);
                raw
            } else {
                remote.download("", &index.main)?
            };
            let encrypted = Store::server_protection(&main).map_err(|_| Error::Corrupt)?;
            let mut link = self.link(&path, &index.lineage, encrypted);
            local(stage_file(&path, &index.lineage, "", &main))?;
            let records: Vec<_> = index
                .files
                .iter()
                .filter(|(p, _)| !have.contains(*p))
                .collect();
            let boundary = records.partition_point(|(p, _)| p.contains("/objects/"));
            self.cancel.begin_history(records.len(), boundary);
            self.receive_records(&remote, &index, &records, |name, data| {
                local(stage_file(&path, &index.lineage, name, data))
            })?;
            self.cancel.check()?;
            window::stage_window(&remote, &index, &path)?;
            if !encrypted {
                let mut file = Store::open(&path, None).map_err(|_| Error::Corrupt)?;
                if !link.matches(&file.store) {
                    return Err(Error::Space);
                }
                // Main is the bootstrap only. Show the latest head on first open.
                for _ in 0..16 {
                    let layout = Layout::capture(&file.file.maps);
                    match file
                        .store
                        .sync_folder(&layout, None)
                        .map_err(|_| Error::Corrupt)?
                    {
                        SharedUpdate::Applied(next) => file = *next,
                        SharedUpdate::Current | SharedUpdate::Conflict(_) => break,
                    }
                }
            }
            if let Some((_, original)) = source.as_ref() {
                working::no_pending(original)?;
                if *zeroize::Zeroizing::new(local(atomic_file::read(original))?) != *main
                    || working::records(original, &index.lineage)?
                        .into_iter()
                        .any(|name| !have.contains(&name))
                {
                    return Err(Error::Changed);
                }
            }
            self.cancel.check()?;
            link.path = staged.finish(&self.dir, &index.lineage)?;
            link
        };
        self.cancel.check()?;
        link.register(&self.dir, previous)?;
        if folder.is_some() {
            detached::forget(&self.dir, link.path());
        }
        Ok(Checkout::Ready(link))
    }

    pub fn publish_empty(
        &self,
        name: &str,
        password: Option<&str>,
        folder: Option<&Path>,
    ) -> Result<(Link, Stats)> {
        self.cancel.check()?;
        let target = folder
            .map(|p| Selection::check(&self.dir, p)?.empty())
            .transpose()?;
        let stage = Staged::new(&self.dir, target)?;
        let file = local(Store::create_workspace(&stage.path(), name, password))?;
        self.publish_source(&file.store, Some(stage))
    }

    pub fn publish(&self, store: &Store, layout: &Layout) -> Result<(Link, Stats)> {
        self.publish_in(store, layout, None)
    }

    /// Publishing another project from an already connected one must fork
    /// the current snapshot, not rebind the source or reuse its identity.
    pub fn publish_in(
        &self,
        store: &Store,
        layout: &Layout,
        folder: Option<&Path>,
    ) -> Result<(Link, Stats)> {
        self.cancel.check()?;
        if store.changed(layout) {
            return Err(Error::Changed);
        }
        let target = folder
            .map(|p| Selection::check(&self.dir, p)?.empty())
            .transpose()?;
        let (links, _) = registry(&self.dir)?;
        if !store.encrypted()
            && links.iter().any(|l| {
                l.protected_lineage.is_some() && identity(l.path()) == identity(store.path())
            })
        {
            return Err(Error::Protected);
        }
        // A detached source may still belong to a different project and
        // contain unpublished history. Preserve it for explicit reconnection.
        let fork = !store.shared_folder()
            || detached::read(&self.dir, store.path())?.is_some()
            || links.iter().any(|l| {
                identity(l.path()) == identity(store.path())
                    && !(l.pending && l.same_server(&self.access) && l.id() == self.id)
            });
        // Avoid copying a large workspace for an already occupied slot.
        // publish_source checks again before registering or uploading.
        if !self.remote()?.manifest(None)?.main.is_empty() {
            return Err(Error::Space);
        }
        self.cancel.check()?;
        if fork {
            let stage = Staged::new(&self.dir, target)?;
            let copy = local(store.project_copy(&stage.path(), layout))?;
            self.publish_source(&copy.store, Some(stage))
        } else if !links
            .iter()
            .any(|l| identity(l.path()) == identity(store.path()))
            && local(local(store.server_files())?.needs_history_copy())?
        {
            // A first publication can safely fork a long, unbound folder.
            // Never change lineage during a retry of an interrupted upload.
            let stage = Staged::new(&self.dir, target)?;
            let copy = store
                .compact_history_copy(&stage.path(), Store::HISTORY_DEPTH)
                .map_err(|_| Error::History)?;
            self.publish_source(&copy.store, Some(stage))
        } else if target.is_some() {
            let stage = Staged::new(&self.dir, target)?;
            let files = local(store.server_files())?;
            let raw = local(files.main())?;
            let path = stage.path();
            let link = self.link(&path, files.lineage(), store.encrypted());
            working::copy_history(files.path(), &path, &link, &self.cancel)?;
            local(stage_file(&path, files.lineage(), "", &raw))?;
            self.publish_source(store, Some(stage))
        } else {
            self.publish_source(store, None)
        }
    }

    fn publish_source(&self, store: &Store, staged: Option<Staged>) -> Result<(Link, Stats)> {
        let remote = self.remote()?;
        let initial = remote.manifest(None)?;
        if !initial.main.is_empty() {
            return Err(Error::Space);
        }
        let (links, _) = registry(&self.dir)?;
        let previous = links
            .iter()
            .find(|l| l.same_server(&self.access) && l.project == self.id);
        if previous.is_some_and(|l| !l.pending) {
            return Err(Error::Space);
        }
        let mut local_files = local(store.server_files())?;
        let raw = local(local_files.main())?;
        self.cancel.check()?;
        if let Some(stage) = staged {
            let path = stage.finish(&self.dir, local_files.lineage())?;
            local_files = local(local_files.relocated(&path))?;
        }
        let link = self.link(local_files.path(), local_files.lineage(), store.encrypted());
        // Loss of the response does not imply the server rejected the write.
        // Leave the local copy discoverable but inert until the server confirms.
        let mut pending = link.clone();
        pending.pending = true;
        pending.register(&self.dir, previous)?;
        self.cancel.check()?;
        remote.upload_main(&link.lineage, &raw)?;
        self.cancel.check()?;
        let index = remote.manifest(None)?;
        if index.lineage != link.lineage || !super::remote::digest_matches(&raw, &index.main) {
            return Err(Error::Changed);
        }
        self.cancel.check()?;
        link.register(&self.dir, Some(&pending))?;
        let mut stats = Stats {
            uploaded: 1,
            sent: raw.len() as u64,
            ..Default::default()
        };
        drop(raw);
        let mut ledger = Default::default();
        let mut state = window::ExchangeWindow::open(&remote, &index, &local_files, &mut ledger)?;
        self.reconcile(
            &remote,
            &link,
            &local_files,
            index,
            None,
            &mut stats,
            &mut state,
        )?;
        Ok((link, stats))
    }
    /// Exchange records only. The folder reconciler handles the actual
    /// three-way merge and defers incoming changes to the active editor.
    pub fn exchange(&self, link: &Link, store: &Store, cache: &mut Cache) -> Result<Stats> {
        // An interrupted refresh loses its receipt, not the last complete
        // index. On reconnect the server can send just the intervening delta.
        let prior = cache.acknowledged.take();
        if link.protected_lineage.is_some() {
            return Err(Error::Protected);
        }
        if !link.matches(store)
            || !link.same_server(&self.access)
            || link.project != self.id
            || link.pending
            || link.paused
        {
            return Err(Error::Space);
        }
        if Link::for_store(&self.dir, &self.access, store)?.as_ref() != Some(link) {
            return Err(Error::Changed);
        }
        let remote = self.remote()?;
        let stamp = local(store.folder_stamp())?.ok_or(Error::Local)?;
        let version = store.server_version();
        let mut stats = Stats::default();
        let cached = cache.latest.as_ref().filter(|(l, _)| l == link);
        let index = if let Some((_, previous)) = cached {
            match remote.manifest_if_changed(previous)? {
                Some(i) => i,
                None if prior.is_some_and(|(rev, old)| rev == version && old == stamp) => {
                    self.cancel.check()?;
                    cache.acknowledged = Some((version, stamp));
                    return Ok(stats);
                }
                None => cache.latest.take().ok_or(Error::Changed)?.1,
            }
        } else {
            remote.manifest(None)?
        };
        let files = local(store.server_files())?;
        let mut state = window::ExchangeWindow::open(&remote, &index, &files, &mut cache.ledger)?;
        let mut index = self.reconcile(
            &remote,
            link,
            &files,
            index,
            store.server_head(),
            &mut stats,
            &mut state,
        )?;
        if let Some(head) = store.server_head() {
            state.maintain(self, &remote, &mut index, &files, head)?;
        }
        if let Some(head) = store.server_head()
            && !index.files.contains_key(&format!(
                ".videron-sync/{}/revisions/{head}.json",
                link.lineage
            ))
        {
            if !state.waiting
                && !state
                    .window
                    .as_ref()
                    .is_some_and(|w| w.retired.contains_key(head))
            {
                return Err(Error::Corrupt);
            }
            // Reconcile on disk first. Do not mark an offline edit as sent.
            cache.versions = index
                .files
                .keys()
                .filter(|p| p.contains("/revisions/"))
                .count();
            cache.latest = Some((link.clone(), index));
            return Ok(stats);
        }
        let stamp = local(store.folder_stamp())?.ok_or(Error::Local)?;
        cache.versions = index
            .files
            .keys()
            .filter(|p| p.contains("/revisions/"))
            .count();
        cache.latest = Some((link.clone(), index));
        cache.acknowledged = Some((version, stamp));
        Ok(stats)
    }
    fn reconcile(
        &self,
        remote: &Remote,
        link: &Link,
        files: &ServerFiles,
        mut index: Manifest,
        head: Option<&str>,
        stats: &mut Stats,
        state: &mut window::ExchangeWindow<'_>,
    ) -> Result<Manifest> {
        if !link.encrypted && index.previous_lineage == link.lineage {
            return Err(Error::Protected);
        }
        if index.lineage != files.lineage() || index.main.is_empty() {
            return Err(Error::Space);
        }
        self.cancel.check()?;
        let paths = local(files.list())?;
        let mut uploaded = Vec::new();
        // Take revisions first, publish them last. No reader should discover
        // a new head before all of its objects have reached the server.
        let send = state.outgoing(self, &index, files, &paths, head)?;
        let boundary = send.partition_point(|p| p.contains("/objects/"));
        self.cancel.begin_history(send.len(), boundary);
        let bases = if !link.encrypted && index.layout_delta && boundary > 0 {
            layout::sources(files, &index, &send[boundary..]).unwrap_or_default()
        } else {
            Default::default()
        };
        for chunk in [&send[..boundary], &send[boundary..]] {
            let sent = self.send_records(remote, &index, files, chunk, !link.encrypted, &bases)?;
            for (path, sum, len) in sent {
                stats.uploaded += usize::from(len != 0);
                stats.sent += len;
                uploaded.push((path, sum))
            }
        }
        let mut collisions = HashSet::new();
        if !uploaded.is_empty() {
            self.cancel.check()?;
            let next = remote.manifest(Some(&index))?;
            if next.lineage != link.lineage || next.main != index.main {
                return Err(Error::Changed);
            }
            for (path, sum) in uploaded {
                let expected = next.files.get(path).ok_or(Error::Changed)?;
                if sum.iter().map(|b| format!("{b:02x}")).collect::<String>() != *expected {
                    // Two clients may seal the very same record with different
                    // nonces. Verify both logical IDs rather than replace either.
                    collisions.insert(path);
                }
            }
            index = next
        }
        let present: HashSet<_> = paths.iter().map(String::as_str).collect();
        let receive: Vec<_> = index
            .files
            .iter()
            .filter(|(p, _)| !present.contains(p.as_str()) || collisions.contains(p.as_str()))
            .collect();
        if !receive.is_empty() {
            let objects = receive.partition_point(|(p, _)| p.contains("/objects/"));
            self.cancel
                .state
                .objects
                .fetch_add(objects, Ordering::Relaxed);
            self.cancel
                .state
                .total
                .fetch_add(receive.len(), Ordering::Release);
            stats.received += self.receive_updates(
                remote,
                &index,
                files,
                &receive,
                objects,
                head.filter(|_| !link.encrypted),
            )?;
            stats.downloaded += receive.len();
        }
        self.cancel.check()?;
        files.current().map_err(|_| Error::Changed)?;
        Ok(index)
    }
}
