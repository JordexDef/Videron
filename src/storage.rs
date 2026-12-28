//! Writable sessions retain the Go document. The display projection omits
//! attachments, extensions and private fields and must never be serialized.
use crate::{
    atomic_file,
    device::{Device, STALE, Target},
    history_write,
    legacy_content::Source,
    legacy_history::{self, History},
    legacy_note,
    legacy_workspace::{self, Loaded},
    save_layout::Layout,
    vault::{self, Envelope, Key, NOTE, PROJECT, SPACE},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};
use zeroize::Zeroizing;

#[path = "storage_recovery.rs"]
mod recovery;
pub use recovery::{Checkpoint, PausedNote};
#[path = "storage_camera.rs"]
mod camera;
mod quick_draft;
pub use camera::ViewWrite as CameraWrite;
pub use quick_draft::{DraftCheckpoint, DraftLog, DraftRecovery};
#[path = "storage_navigation.rs"]
mod navigation;
pub use navigation::{Navigation, NavigationMode, NavigationWrite};
#[path = "storage_catalog.rs"]
mod catalog;
#[cfg(feature = "desktop")]
pub(crate) use catalog::new_id as fresh_id;
pub use catalog::{CellKind, SpaceInfo};
#[cfg(feature = "desktop")]
mod ai;
#[cfg(test)]
mod create_tests;
#[cfg(feature = "desktop")]
mod exporting;
#[cfg(feature = "desktop")]
mod extension_notes;
#[cfg(feature = "desktop")]
mod mcp;
#[cfg(feature = "desktop")]
pub use mcp::{AgentRow, SharedRevision, TaskEdit, TaskInput, TaskPlan, TaskSaved};
#[cfg(feature = "desktop")]
mod extensions;
#[cfg(feature = "desktop")]
mod languages;
#[cfg(feature = "desktop")]
pub use ai::CopySource;
#[cfg(feature = "desktop")]
mod importing;
#[cfg(feature = "desktop")]
pub use importing::UndoImport;
#[cfg(feature = "desktop")]
mod note_copies;
#[cfg(feature = "desktop")]
pub use note_copies::{NoteCopies, NotePaste};
#[cfg(feature = "desktop")]
pub(crate) fn import_text(title: &str, body: Vec<Value>) -> Result<Value> {
    editor::updated(
        &json!({"body":[],"links":[]}),
        title,
        Some(std::borrow::Cow::Owned(body)),
    )
}
#[cfg(feature = "desktop")]
pub(crate) fn import_data(title: &str, text: &str, language: &str) -> Result<Value> {
    let mut note = json!({"title":title,"body":[],"bodyVersion":1,"tags":[]});
    data::initialize(&mut note, text, language)?;
    Ok(note)
}
#[path = "storage_connections.rs"]
mod connections;
mod data;
#[path = "storage_deletion.rs"]
mod deletion;
#[cfg(any(feature = "desktop", test))]
mod demo;
#[path = "storage_editor.rs"]
mod editor;
mod library_password;
#[cfg(feature = "server")]
mod move_inline;
mod note_password;
mod protection;
pub use protection::Protection;
#[cfg(feature = "server")]
mod backup_stream;
#[cfg(feature = "server")]
mod restore;
#[cfg(feature = "server")]
mod server_copy;
#[cfg(feature = "server")]
pub mod server_files;
mod shared;
pub use editor::editor_plain;
pub use shared::{
    Comparison, Difference, FolderCommit, FolderPlan, FolderStamp, Fragment, SharedChoices,
    SharedConflict, SharedUpdate,
};
#[path = "storage_excerpt.rs"]
mod excerpt;
#[path = "storage_folder_views.rs"]
mod folder_views;
pub use folder_views::FolderView;
#[path = "storage_materialize.rs"]
mod materialize;
#[path = "storage_metrics.rs"]
mod metrics;
#[path = "storage_quick.rs"]
mod quick;
pub use quick::{new_quick_entry, quick_editor_body};
#[path = "storage_routes.rs"]
mod routes;
#[path = "storage_undo.rs"]
mod undo;
pub use undo::{UndoBuffer, UndoSpace};

pub const LOCKED: &str = "Введите пароль файла";
const BAD: &str = "Некорректный файл Videron";
const BAD_NOTE: &str = "Некорректная запись заметки";
const LARGE: &str = "Размер содержимого превышает 32 МиБ";
const MARKER: &str = "_videronSync";
type Result<T> = std::result::Result<T, &'static str>;
pub type Archive = Option<Result<History>>;

// Older clients allowed longer titles. Body edits, including journal replay,
// must preserve the original verbatim. Validate every user-supplied rename.
fn check_edited_title(previous: &Value, title: &str) -> Result<()> {
    if previous["title"].as_str() == Some(title) {
        return Ok(());
    }
    check_note_title(title)
}

fn check_note_title(title: &str) -> Result<()> {
    if title.chars().count() > 500 || title.contains(['\r', '\n', '\0']) {
        return Err("Название должно занимать одну строку до 500 символов");
    }
    Ok(())
}

// Old clients kept a separate public alias. A private mapLabel may be an
// unrelated extension field. Preserve it and any previously migrated alias.
fn migrate_map_label(wrapper: &Value, record: &mut Value) -> Result<bool> {
    let Some(label) = wrapper.get("mapLabel") else {
        return Ok(false);
    };
    crate::locked_note::validate(wrapper)?;
    let fields = record.as_object_mut().ok_or(BAD_NOTE)?;
    let mut name = "legacyMapLabel".to_owned();
    let mut suffix = 2;
    while let Some(previous) = fields.get(&name) {
        if previous == label {
            return Ok(true);
        }
        name = format!("legacyMapLabel{suffix}");
        suffix += 1;
    }
    fields.insert(name, label.clone());
    Ok(true)
}

// On large protected data notes, copying the wrapper just to overwrite
// its old ciphertext would temporarily duplicate the entire payload.
fn with_ciphertext(wrapper: &Value, sealed: String, migrated_label: bool) -> Result<Value> {
    let mut fields: serde_json::Map<String, Value> = wrapper
        .as_object()
        .ok_or(BAD_NOTE)?
        .iter()
        .filter(|(k, _)| *k != "sealed" && !(migrated_label && *k == "mapLabel"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    fields.insert("sealed".into(), sealed.into());
    Ok(Value::Object(fields))
}

pub(crate) fn timestamp_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// Serialize history preparation with final in-place protection on this process.
static SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub struct OpenFile {
    pub file: Loaded,
    pub history: Archive,
    pub store: Store,
}

#[derive(Clone)]
struct Original {
    // Independent of the decrypted document. A cached note can only be used
    // within this projection, including its background-save clones.
    session: Arc<()>,
    canonical_path: Option<PathBuf>,
    // A space (unwrapped) or an entire library including inactive spaces.
    document: Value,
    active: Option<String>,
    outer: Option<Value>,
    index: HashMap<String, usize>,
    // Membership changes (creation, protection or reload) re-project the
    // file. Edits to text, status, weight and layout keep the same slots.
    #[cfg(feature = "desktop")]
    agent_slots: HashMap<String, Vec<usize>>,
    // Shared only by save snapshots of this projection, just like the note index.
    area_colors: HashMap<String, Option<u32>>,
    layout: Layout,
}

#[derive(Clone)]
pub struct Store {
    path: PathBuf,
    digest: [u8; 32],
    // Size subject to the Go document limit, before encryption but including
    // the wrapper of an unencrypted folder space.
    saved_bytes: usize,
    original: Arc<Original>,
    key: Option<Arc<Key>>,
    undo: undo::Access,
    marker: Option<Value>,
    sync_cache: legacy_history::ParentCache,
    // Only public document records, never an unlocked note or a password.
    // Sharing individual records keeps a new keystroke during a save from
    // cloning the contents of every previously edited note.
    edits: Arc<HashMap<usize, Arc<Value>>>,
    saved_edits: Arc<HashMap<usize, Arc<Value>>>,
    // Localized demo snapshots belong only to public read projections.
    // They never participate in the save, recovery or sync overlays.
    #[cfg(any(feature = "desktop", test))]
    demo_projection: Option<Arc<demo::Projection>>,
    quick_cursor: Option<editor::QuickCursor>,
    // Overlay for the active space only. None borrows the unmodified Go
    // document. Even an empty list is significant after deleting a route.
    route_rows: Option<Arc<Vec<Value>>>,
    saved_route_rows: Option<Arc<Vec<Value>>>,
    routes_revision: u64,
    metrics: metrics::State,
    // Never renumber the edit slots. Undo uses the current records, including
    // pending edits and ciphertext, instead of keeping a second document.
    removed: Arc<HashSet<String>>,
    saved_removed: Arc<HashSet<String>>,
    incoming: Arc<HashMap<String, Vec<(usize, usize)>>>,
    saved_layout: Option<Arc<Layout>>,
    // Loading an old file may normalize duplicate seats and missing fragments.
    // These are safe to fold into the first write, unlike unsaved user edits.
    pending_repairs: bool,
    pending: bool,
    recovered: bool,
    recovered_ids: Option<Arc<recovery::Membership>>,
    rejected_checkpoint: Option<[u8; 32]>,
    recovery_warning: Option<&'static str>,
    journal: Arc<std::sync::Mutex<Option<recovery::Pending>>>,
}

/// Read-only search projection. Shares the current public edits and base
/// document but carries no vault key, private editor buffer or save queue.
#[derive(Clone)]
pub struct SearchSource {
    original: Arc<Original>,
    edits: Arc<HashMap<usize, Arc<Value>>>,
    removed: Arc<HashSet<String>>,
}

/// Weak, content-free identities for an existing search result. They never
/// keep records, a store, an edit snapshot or an encryption key alive.
pub struct SearchStamp {
    source: std::sync::Weak<Original>,
    edits: HashMap<usize, std::sync::Weak<Value>>,
}

impl SearchStamp {
    pub fn unchanged(&self, source: &SearchSource, id: &str) -> bool {
        if self.source.as_ptr() != Arc::as_ptr(&source.original) || source.removed.contains(id) {
            return false;
        }
        let Some(i) = source.original.index.get(id) else {
            return false;
        };
        match (self.edits.get(i), source.edits.get(i)) {
            (None, None) => true,
            (Some(previous), Some(current)) => previous.as_ptr() == Arc::as_ptr(current),
            _ => false,
        }
    }
}

impl SearchSource {
    pub fn stamp(&self) -> SearchStamp {
        SearchStamp {
            source: Arc::downgrade(&self.original),
            edits: self
                .edits
                .iter()
                .map(|(slot, record)| (*slot, Arc::downgrade(record)))
                .collect(),
        }
    }

    pub fn public_note(&self, id: &str) -> Option<&Value> {
        if self.removed.contains(id) {
            return None;
        }
        let i = *self.original.index.get(id)?;
        let value = self
            .edits
            .get(&i)
            .map(Arc::as_ref)
            .unwrap_or_else(|| &self.original.space()["notes"][i]);
        (!legacy_note::private_note(value)).then_some(value)
    }
}

impl Original {
    fn space(&self) -> &Value {
        self.active
            .as_ref()
            .map_or(&self.document, |id| &self.document["spaces"][id])
    }
}

#[derive(Clone)]
pub struct PrivateNote {
    record: Arc<Value>,
    access: NoteAccess,
}

/// Session handles retain neither passwords nor a decrypted projection.
/// The last owner of a derived key drops (and zeroizes) it.
#[derive(Clone)]
pub struct FileAccess {
    path: PathBuf,
    scope: &'static str,
    lineage: Option<String>,
    key: Arc<Key>,
}

fn canonical_path(path: &Path) -> Result<PathBuf> {
    legacy_history::checked_path(&path.canonicalize().map_err(|_| legacy_history::UNSAFE)?)
}

impl FileAccess {
    pub fn target(&self) -> Target {
        Target::new(&self.path, self.scope, "", "")
    }

    /// Read the current file, including edits made while another space was
    /// active. Never fall back to plaintext if its protection has changed.
    pub fn reopen(&self, path: &Path) -> Result<OpenFile> {
        let path = legacy_history::checked_path(path)?;
        if canonical_path(&path)? != self.path {
            return Err(LOCKED);
        }
        let disk = atomic_file::read(&path)?;
        let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&disk);
        let clear = Envelope::parse(bytes, self.scope)
            .and_then(|envelope| envelope.open(&self.key, ""))
            .map_err(|_| LOCKED)?;
        let opened = Store::project(
            path,
            &disk,
            &clear,
            Some(self.scope),
            Some(self.key.clone()),
        )?;
        if opened.store.original.canonical_path.as_ref() != Some(&self.path)
            || opened.store.lineage() != self.lineage.as_deref()
        {
            return Err(LOCKED);
        }
        Ok(opened.resume(&disk))
    }
}

#[derive(Clone)]
pub struct NoteAccess {
    session: Arc<()>,
    id: String,
    key: Arc<Key>,
    token: [u8; 32],
}
impl NoteAccess {
    /// This ownership check is for ephemeral presentation only. Reopening the
    /// record always checks its sealed bytes as well.
    pub fn same_projection(&self, store: &Store, id: &str) -> bool {
        Arc::ptr_eq(&self.session, &store.original.session) && self.id == id
    }

    fn matches(&self, store: &Store, id: &str, sealed: &str) -> bool {
        self.same_projection(store, id) && self.token == <[u8; 32]>::from(Sha256::digest(sealed))
    }
}
impl PrivateNote {
    pub fn can_remove_password(&self) -> bool {
        crate::locked_note::validate(&self.record).is_ok()
    }
    pub fn access(&self) -> NoteAccess {
        self.access.clone()
    }
    pub fn id(&self) -> &str {
        self.record["id"].as_str().unwrap()
    }
    pub fn title(&self) -> &str {
        self.record["title"].as_str().unwrap()
    }
    pub fn plain(&self) -> String {
        legacy_note::parse(&self.record, 0)
            .map(|n| n.plain)
            .unwrap_or_default()
    }
    pub fn source(&self) -> Option<Source> {
        Source::from_note((*self.record).clone())
    }
}

// A Value alone would silently collapse duplicate fields during a save.
struct Unique;
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_any(Unique)
    }
}
impl<'de> serde::de::Visitor<'de> for Unique {
    type Value = Self;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(
        self,
        mut map: A,
    ) -> std::result::Result<Self, A::Error> {
        let mut keys = std::collections::HashSet::new();
        while let Some(k) = map.next_key::<String>()? {
            if !keys.insert(k) {
                return Err(serde::de::Error::custom("duplicate key"));
            }
            map.next_value::<Unique>()?;
        }
        Ok(self)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<Self, A::Error> {
        while seq.next_element::<Unique>()?.is_some() {}
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_unit<E>(self) -> std::result::Result<Self, E> {
        Ok(self)
    }
}
fn parse(raw: &[u8]) -> Result<Value> {
    if raw.len() > legacy_history::SIZE {
        return Err(LARGE);
    }
    serde_json::from_slice::<Unique>(raw).map_err(|_| BAD)?;
    serde_json::from_slice(raw).map_err(|_| BAD)
}
fn scope_of(bytes: &[u8]) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct Header {
        #[serde(default, deserialize_with = "scope")]
        vault: Option<String>,
    }
    fn scope<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Option<String>, D::Error> {
        String::deserialize(d).map(Some)
    }
    Ok(serde_json::from_slice::<Header>(bytes)
        .map_err(|_| BAD)?
        .vault)
}

enum OpenWith<'a> {
    Password(Option<&'a str>),
    Device {
        device: &'a Device,
        allow_plain: bool,
    },
}

impl Store {
    pub fn open(path: &Path, password: Option<&str>) -> Result<OpenFile> {
        Self::open_with(path, OpenWith::Password(password))
    }

    /// Strictly encrypted entry point for a previously locked file.
    pub fn open_saved(path: &Path, device: &Device) -> Result<OpenFile> {
        Self::open_with(
            path,
            OpenWith::Device {
                device,
                allow_plain: false,
            },
        )
    }

    /// Open an explicitly selected file. Read and classify the bytes once,
    /// without touching the credential manager for an ordinary workspace.
    pub fn open_auto(path: &Path, device: &Device) -> Result<OpenFile> {
        Self::open_with(
            path,
            OpenWith::Device {
                device,
                allow_plain: true,
            },
        )
    }

    fn open_with(path: &Path, method: OpenWith<'_>) -> Result<OpenFile> {
        let path = legacy_history::checked_path(path)?;
        let disk = atomic_file::read(&path)?;
        let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&disk);
        let scope = scope_of(bytes)?;
        let scope = match scope.as_deref() {
            Some(s @ (PROJECT | SPACE)) => s,
            Some(_) => return Err(vault::INVALID),
            None => {
                return match method {
                    OpenWith::Password(Some(_)) => {
                        Err("Защита файла изменилась. Откройте его заново")
                    }
                    OpenWith::Device {
                        allow_plain: false, ..
                    } => Err(STALE),
                    _ => {
                        Self::project(path, &disk, bytes, None, None).map(|file| file.resume(&disk))
                    }
                };
            }
        };
        let envelope = Envelope::parse(bytes, scope)?;
        match method {
            OpenWith::Password(password) => {
                let (key, clear) = envelope.unlock(password.ok_or(LOCKED)?, "")?;
                Self::project(path, &disk, &clear, Some(scope), Some(Arc::new(key)))
                    .map(|file| file.resume(&disk))
            }
            OpenWith::Device { device, .. } => {
                let target = Target::new(&canonical_path(&path)?, scope, "", "");
                let (key, binding) = device.load(&target)?;
                let clear = envelope.open(&key, "").map_err(|_| STALE)?;
                let opened = Self::project(path, &disk, &clear, Some(scope), Some(Arc::new(key)))?;
                if opened.store.current_file_target()? != target
                    || opened.store.file_binding() != binding
                {
                    return Err(STALE);
                }
                // A manual or system lock can arrive while a large workspace
                // is being authenticated and projected on a background thread.
                if !device.allowed(&target) {
                    return Err(LOCKED);
                }
                Ok(opened.resume(&disk))
            }
        }
    }

    /// Identify the credential for a locked file before asking for a password.
    /// Once the file is open, current_file_target avoids another disk read.
    pub fn file_target(path: &Path) -> Result<Target> {
        let path = legacy_history::checked_path(path)?;
        let disk = atomic_file::read(&path)?;
        let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&disk);
        match scope_of(bytes)?.as_deref() {
            Some(scope @ (PROJECT | SPACE)) => {
                Ok(Target::new(&canonical_path(&path)?, scope, "", ""))
            }
            _ => Err(vault::INVALID),
        }
    }

    fn identity(&self) -> Result<&Path> {
        self.original
            .canonical_path
            .as_deref()
            .ok_or(legacy_history::UNSAFE)
    }

    pub fn current_file_target(&self) -> Result<Target> {
        if !self.encrypted() {
            return Err(vault::INVALID);
        }
        let scope = if self.library() { PROJECT } else { SPACE };
        Ok(Target::new(self.identity()?, scope, "", ""))
    }

    /// Called only after removal of this exact working copy. These device
    /// entries belong to this path, including independently locked notes.
    pub fn forget_copy_access(&self, device: &Device) -> bool {
        let mut ok = true;
        for target in self.current_file_target().into_iter().chain(
            self.original
                .index
                .keys()
                .filter_map(|id| self.note_target(id).ok()),
        ) {
            if device.forget(&target).is_err() {
                ok = false;
            }
        }
        ok
    }

    pub fn note_target(&self, id: &str) -> Result<Target> {
        let active = self.active().unwrap_or_default();
        if id.is_empty() || id.contains('\0') || active.contains('\0') || !self.protected(id) {
            return Err(BAD_NOTE);
        }
        Ok(Target::new(self.identity()?, NOTE, active, id))
    }

    // The lineage lives inside the encrypted file. Check it after opening the
    // envelope, so a detached copy using the same key cannot replace a replica.
    fn file_binding(&self) -> [u8; 32] {
        self.lineage()
            .map(|s| Sha256::digest(s).into())
            .unwrap_or_default()
    }

    fn ensure_current(&self) -> Result<()> {
        if canonical_path(&self.path)? != self.identity()?
            || <[u8; 32]>::from(Sha256::digest(atomic_file::read(&self.path)?)) != self.digest
        {
            return Err(legacy_history::CHANGED);
        }
        Ok(())
    }

    pub fn remember_file(&self, device: &Device) -> Result<()> {
        let target = self.current_file_target()?;
        let key = self.key.as_deref().ok_or(vault::INVALID)?;
        self.ensure_current()?;
        device.save(&target, key, self.file_binding())
    }

    pub fn remember_note(&self, note: &PrivateNote, device: &Device) -> Result<()> {
        let id = note.id();
        let target = self.note_target(id)?;
        let sealed = self.note(id)?["sealed"].as_str().ok_or(BAD_NOTE)?;
        if !note.access.matches(self, id, sealed) {
            return Err(BAD_NOTE);
        }
        self.ensure_current()?;
        device.save(&target, &note.access.key, self.file_binding())
    }

    pub fn unlock_saved(&self, id: &str, device: &Device) -> Result<PrivateNote> {
        let target = self.note_target(id)?;
        let (key, binding) = device.load(&target)?;
        if self.file_binding() != binding {
            return Err(STALE);
        }
        self.ensure_current()?;
        let sealed = self.note(id)?["sealed"].as_str().ok_or(BAD_NOTE)?;
        let bytes = Envelope::parse(sealed.as_bytes(), NOTE)?
            .open(&key, id)
            .map_err(|_| STALE)?;
        let note = self.open_private(id, sealed, key, &bytes)?;
        if !device.allowed(&target) {
            return Err(LOCKED);
        }
        Ok(note)
    }

    fn open_private(&self, id: &str, sealed: &str, key: Key, bytes: &[u8]) -> Result<PrivateNote> {
        let access = NoteAccess {
            session: self.original.session.clone(),
            id: id.to_owned(),
            key: Arc::new(key),
            token: Sha256::digest(sealed).into(),
        };
        self.private(bytes, access)
    }

    fn project(
        path: PathBuf,
        disk: &[u8],
        payload: &[u8],
        scope: Option<&str>,
        key: Option<Arc<Key>>,
    ) -> Result<OpenFile> {
        let mut document = parse(payload)?;
        let json = std::str::from_utf8(payload).map_err(|_| BAD)?;
        let file = legacy_workspace::read(json)?;
        let active = document["active"].as_str().map(str::to_owned);
        if scope == Some(PROJECT) && active.is_none()
            || scope == Some(SPACE) && (active.is_some() || document.get("space").is_some())
        {
            return Err(BAD);
        }
        let outer = if document["format"] == SPACE {
            let inner = document["space"].take();
            Some(std::mem::replace(&mut document, inner))
        } else {
            None
        };
        let space = if let Some(a) = &active {
            &document["spaces"][a]
        } else {
            &document
        };
        let marker = space.get(MARKER).cloned();
        let mut index = HashMap::new();
        let mut metrics = metrics::State::default();
        #[cfg(feature = "desktop")]
        let mut agent_slots = HashMap::<String, Vec<usize>>::new();
        for (i, n) in space["notes"].as_array().ok_or(BAD)?.iter().enumerate() {
            let id = n["id"].as_str().ok_or(BAD_NOTE)?;
            #[cfg(feature = "desktop")]
            if let Some(root) = n.get("agentTask").and_then(|t| t["rootId"].as_str())
                && !root.is_empty()
                && root.len() <= 512 * 3
                && root != id
            {
                if let Some(slots) = agent_slots.get_mut(root) {
                    slots.push(i);
                } else {
                    agent_slots.insert(root.to_owned(), vec![i]);
                }
            }
            if n.get("mapMetric").is_some() {
                metrics.register(id);
            }
            if index.insert(id.to_owned(), i).is_some() {
                return Err(BAD_NOTE);
            }
        }
        let area_colors = editor::area_colors(space);
        let layout = Layout::capture(&file.maps);
        let edits = layout.repaired_seats(space);
        let route_rows = routes::repaired_rows(space);
        let pending_repairs = !edits.is_empty() || route_rows.is_some();
        let canonical_path = canonical_path(&path).ok();
        let store = Self {
            path,
            digest: Sha256::digest(disk).into(),
            saved_bytes: payload.len(),
            original: Arc::new(Original {
                session: Arc::new(()),
                canonical_path,
                document,
                active,
                outer,
                index,
                #[cfg(feature = "desktop")]
                agent_slots,
                area_colors,
                layout,
            }),
            key,
            undo: Default::default(),
            marker,
            sync_cache: Default::default(),
            edits: Arc::new(edits),
            saved_edits: Arc::default(),
            #[cfg(any(feature = "desktop", test))]
            demo_projection: None,
            quick_cursor: None,
            route_rows,
            saved_route_rows: None,
            routes_revision: routes::next_revision(),
            metrics,
            removed: Arc::default(),
            saved_removed: Arc::default(),
            incoming: Arc::default(),
            saved_layout: None,
            pending_repairs,
            pending: false,
            recovered: false,
            recovered_ids: None,
            rejected_checkpoint: None,
            recovery_warning: None,
            journal: Default::default(),
        };
        let history = store.history(disk, json);
        Ok(OpenFile {
            file,
            history,
            store,
        })
    }
    fn history(&self, disk: &[u8], payload: &str) -> Archive {
        if self.library() {
            return None;
        }
        match &self.key {
            Some(k) => History::from_unlocked(&self.path, disk, payload, k.clone()).transpose(),
            None => History::from_document(&self.path, std::str::from_utf8(disk).ok()?).transpose(),
        }
    }
    // Views may be saved before the first workspace write. Give new folders
    // the same identity the layout encoder will use on disk.
    pub fn new_folder_id(&self, page: usize) -> Option<String> {
        self.original.layout.new_folder_id(page)
    }

    fn has_pending_changes(&self) -> bool {
        self.pending || self.pending_repairs
    }

    pub fn changed(&self, layout: &Layout) -> bool {
        self.has_pending_changes()
            || self
                .saved_layout
                .as_deref()
                .unwrap_or(&self.original.layout)
                != layout
    }

    // Saving a layout does not replace the original note records. For tabs
    // and for unlocking a note, prefer the most recently committed style.
    fn saved_appearance(&self, id: &str) -> Option<crate::Appearance> {
        if self.removed.contains(id) {
            return None;
        }
        self.saved_layout
            .as_ref()
            .and_then(|l| l.appearance(id))
            .or_else(|| self.original.layout.appearance(id))
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn encrypted(&self) -> bool {
        self.key.is_some()
    }
    pub fn library(&self) -> bool {
        self.original.active.is_some()
    }
    fn lineage(&self) -> Option<&str> {
        if self.library() {
            return None;
        }
        self.marker.as_ref()?["lineage"].as_str()
    }
    pub fn access(&self) -> Option<FileAccess> {
        Some(FileAccess {
            key: self.key.clone()?,
            path: self.original.canonical_path.clone()?,
            scope: if self.library() { PROJECT } else { SPACE },
            lineage: self.lineage().map(str::to_owned),
        })
    }
    pub fn active(&self) -> Option<&str> {
        self.original.active.as_deref()
    }

    pub(crate) fn note(&self, id: &str) -> Result<&Value> {
        if self.removed.contains(id) {
            return Err(BAD_NOTE);
        }
        let i = *self.original.index.get(id).ok_or(BAD_NOTE)?;
        if let Some(value) = self.edits.get(&i) {
            return Ok(value);
        }
        Ok(self.original_note(i))
    }

    pub fn search_source(&self) -> SearchSource {
        SearchSource {
            original: self.original.clone(),
            #[cfg(any(feature = "desktop", test))]
            edits: self.projected_edits(),
            #[cfg(not(any(feature = "desktop", test)))]
            edits: self.edits.clone(),
            removed: self.removed.clone(),
        }
    }

    fn original_space(&self) -> &Value {
        self.original.space()
    }

    fn original_note(&self, i: usize) -> &Value {
        &self.original_space()["notes"][i]
    }
    pub fn public_title(&self, id: &str) -> Option<&str> {
        let note = self.note(id).ok()?;
        if legacy_note::private_note(note) {
            return None;
        }
        Some(note["title"].as_str().unwrap_or_default())
    }
    pub fn protected(&self, id: &str) -> bool {
        self.note(id).is_ok_and(|n| n.get("sealed").is_some())
    }
    pub fn unlock(&self, id: &str, password: &str) -> Result<PrivateNote> {
        let sealed = self.note(id)?["sealed"].as_str().ok_or(BAD_NOTE)?;
        let (key, bytes) = Envelope::parse(sealed.as_bytes(), NOTE)?.unlock(password, id)?;
        self.open_private(id, sealed, key, &bytes)
    }
    pub fn reopen_note(&self, id: &str, access: &NoteAccess) -> Result<PrivateNote> {
        let sealed = self.note(id)?["sealed"].as_str().ok_or(BAD_NOTE)?;
        if !access.matches(self, id, sealed) {
            return Err(BAD_NOTE);
        }
        self.ensure_current()?;
        let bytes = Envelope::parse(sealed.as_bytes(), NOTE)?.open(&access.key, id)?;
        self.private(&bytes, access.clone())
    }
    fn private(&self, bytes: &[u8], access: NoteAccess) -> Result<PrivateNote> {
        let mut record = parse(bytes)?;
        if record["id"] != access.id
            || legacy_note::private(&record)
            || !record["title"].is_string()
            || ["body", "tags", "links"]
                .iter()
                .any(|k| !record[k].is_array())
        {
            return Err(BAD_NOTE);
        }
        // As in Go's noteWithMapFields, the public map can be edited while
        // the note remains sealed. Its directed links override the old copy.
        let wrapper = self.note(&access.id)?;
        if wrapper["links"].is_array() {
            record["links"].clone_from(&wrapper["links"]);
        }
        // A legacy note can have a private style with no public counterpart.
        // Only overlay public fields if the wrapper actually has a style,
        // keeping extension data inside the private editor record.
        if let Some(style) = self.saved_appearance(&access.id)
            && (wrapper["appearance"].is_object() || style != crate::Appearance::default())
        {
            style.write(&mut record["appearance"], None);
        }
        Ok(PrivateNote {
            record: Arc::new(record),
            access,
        })
    }

    /// Keep a private change only as fresh ciphertext in the pending document.
    /// A handle from a stale preview cannot reseal another file's note.
    pub fn rename(
        &mut self,
        id: &str,
        private: Option<&mut PrivateNote>,
        title: &str,
    ) -> Result<()> {
        self.update_note(id, private, title, None)
    }

    fn update_note(
        &mut self,
        id: &str,
        private: Option<&mut PrivateNote>,
        title: &str,
        body: Option<&[Value]>,
    ) -> Result<()> {
        self.stage_note(id, private, title, |previous| {
            let check_size = body.is_some_and(|b| match previous["type"].as_str() {
                Some("quick") => b.len() > previous["body"].as_array().map_or(0, Vec::len),
                None | Some("text") => b.iter().rev().any(editor::imported_drawing),
                _ => false,
            });
            Ok((
                editor::updated(previous, title, body.map(Into::into))?,
                check_size,
            ))
        })
    }

    /// Build the complete record before committing to the edit overlay.
    /// All editors share the same key check and private wrapper update.
    fn stage_note(
        &mut self,
        id: &str,
        private: Option<&mut PrivateNote>,
        title: &str,
        update: impl FnOnce(&Value) -> Result<(Value, bool)>,
    ) -> Result<()> {
        let current = self.note(id)?;
        let modified = timestamp_ms();
        let previous = private.as_ref().map_or(current, |n| n.record.as_ref());
        check_edited_title(previous, title)?;
        let check_size;
        let mut private_update = None;
        let mut public;
        if let Some(note) = private {
            let old = current["sealed"].as_str().ok_or(BAD_NOTE)?;
            if !note.access.matches(self, id, old) {
                return Err(BAD_NOTE);
            }
            let (mut value, check) = update(&note.record)?;
            check_size = check;
            if current["links"].is_array() && current["links"] != value["links"] {
                value["links"].clone_from(&current["links"]);
            }
            let migrated_label = migrate_map_label(current, &mut value)?;
            value["modified"] = modified.into();
            let raw = Zeroizing::new(serde_json::to_vec(&value).map_err(|_| BAD_NOTE)?);
            let sealed = note.access.key.seal(NOTE, id, &raw)?;
            private_update = Some((note, Sha256::digest(&sealed), value));
            public = with_ciphertext(current, sealed, migrated_label)?;
        } else {
            if legacy_note::private(current) {
                return Err(BAD_NOTE);
            }
            (public, check_size) = update(current)?;
            crate::locked_note::validate(&public)?;
        }
        public["modified"] = modified.into();
        let index = self.original.index[id];
        let public = Arc::new(public);
        if check_size {
            self.check_note_size(index, &public, false)?;
        }
        // A failed size check must leave the handle bound to the old ciphertext.
        if let Some((note, token, value)) = private_update {
            note.access.token = token.into();
            note.record = Arc::new(value);
        }
        self.metrics.invalidate();
        self.pending = true;
        Arc::make_mut(&mut self.edits).insert(index, public);
        Ok(())
    }
    fn materialize(
        &self,
        current: &Layout,
        standalone: bool,
        edit: Option<catalog::Edit<'_>>,
    ) -> Result<Zeroizing<String>> {
        // Layout::apply is a no-op only for two equal, valid layouts. Compare
        // with the original, since a previously saved map patch still applies.
        let validate = edit.is_none();
        let unmodified_map = || self.removed.is_empty() && &self.original.layout == current;
        let raw = match edit {
            None if unmodified_map() => self.serialize_notes(standalone, None)?,
            // A new note is appended without mutating existing records. Reuse
            // the borrowed overlay and avoid cloning all inactive spaces,
            // attachments and protected payloads before each creation.
            Some(catalog::Edit::Note(insert)) if unmodified_map() => {
                let note = insert.record(self.original_space())?;
                self.serialize_notes(standalone, Some(&note))?
            }
            #[cfg(feature = "desktop")]
            Some(catalog::Edit::Paste(notes)) if unmodified_map() && notes.len() == 1 => {
                self.serialize_notes(standalone, notes.first())?
            }
            other => self.serialize_patched(current, standalone, other)?,
        };
        // A catalogue edit immediately projects its target before publishing it.
        if validate {
            legacy_workspace::read(&raw)?;
        }
        Ok(raw)
    }

    fn serialize_patched(
        &self,
        current: &Layout,
        standalone: bool,
        edit: Option<catalog::Edit<'_>>,
    ) -> Result<Zeroizing<String>> {
        let mut space = self.space_for_layout()?;
        self.original
            .layout
            .apply_removing(current, &mut space, &self.removed)?;
        self.metrics.patch_areas(&mut space["areas"])?;
        if !self.library() {
            if standalone {
                space.as_object_mut().ok_or(BAD)?.shift_remove(MARKER);
            } else if let Some(marker) = &self.marker {
                space[MARKER] = marker.clone()
            }
        }
        let Some(edit) = edit else {
            let notes: Vec<_> = space["notes"].as_array().ok_or(BAD)?.iter().collect();
            self.validate_notes(&self.original.document, Some(&notes))?;
            return self.serialize_space(space);
        };
        // Only a catalogue operation may mutate a second workspace.
        let mut document = if let Some(active) = self.active() {
            let mut library = self.original.document.clone();
            library["spaces"][active] = space;
            library
        } else {
            space
        };
        edit.apply(&mut document)?;
        self.validate_notes(&document, None)?;
        serde_json::to_string(&document)
            .map(Zeroizing::new)
            .map_err(|_| BAD)
    }

    fn encode(&self, payload: &str, key: Option<&Key>) -> Result<Zeroizing<String>> {
        if payload.len() > legacy_history::SIZE {
            return Err(LARGE);
        }
        if let Some(key) = key {
            return key
                .seal(
                    if self.library() { PROJECT } else { SPACE },
                    "",
                    payload.as_bytes(),
                )
                .map(Zeroizing::new);
        }
        if self.encrypted() {
            return Err(vault::INVALID);
        }
        let raw = if let Some(outer) = &self.original.outer {
            // Preserve any wrapper extensions, embedding the exact prepared
            // space. A parse/serialize pass here could change revision IDs.
            use std::fmt::Write;
            let mut raw = String::with_capacity(payload.len() + 128);
            raw.push('{');
            for (i, (name, value)) in outer.as_object().ok_or(BAD)?.iter().enumerate() {
                if i > 0 {
                    raw.push(',');
                }
                raw.push_str(&serde_json::to_string(name).map_err(|_| BAD)?);
                raw.push(':');
                if name == "space" {
                    raw.push_str(payload);
                } else {
                    write!(raw, "{value}").map_err(|_| BAD)?;
                }
            }
            raw.push('}');
            raw
        } else {
            payload.to_owned()
        };
        if raw.len() > legacy_history::SIZE {
            return Err(LARGE);
        }
        Ok(Zeroizing::new(raw))
    }

    /// The caller swaps the in-memory session only on success. A stale
    /// working copy cannot overwrite the document committed by another editor.
    pub fn save(&mut self, layout: &Layout) -> Result<Archive> {
        self.commit(layout, false, None).map(|(history, _)| history)
    }

    /// Build a completely new projection before publishing a protection change.
    /// The caller can discard the old projection (including cached titles and tags).
    pub fn protect_note(&self, id: &str, password: &str, layout: &Layout) -> Result<OpenFile> {
        let note = self.note(id)?;
        let mut record = if note["type"] == "data" {
            data::for_protection(note)?
        } else {
            quick::for_protection(note)?
        };
        // Older plain notes can omit empty lists. The protected Go payload
        // requires both fields. Keep existing values, including malformed
        // non-arrays, so validation still rejects a lossy conversion.
        for key in ["links", "tags"] {
            if record.get(key).is_none() && record["body"].is_array() {
                record.to_mut()[key] = Value::Array(Vec::new());
            }
        }
        let protected = crate::locked_note::protect(&record, password)?;
        self.commit_note_protection(id, protected, layout)
    }

    fn commit(
        &mut self,
        layout: &Layout,
        refresh: bool,
        edit: Option<catalog::Edit<'_>>,
    ) -> Result<(Archive, Option<OpenFile>)> {
        let raw = self.materialize(layout, false, edit)?;
        self.commit_payload(layout, refresh, raw, &|| Ok(()))
    }

    fn commit_payload(
        &mut self,
        layout: &Layout,
        refresh: bool,
        mut raw: Zeroizing<String>,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<(Archive, Option<OpenFile>)> {
        let _guard = SAVE.lock().map_err(|_| BAD)?;
        check()?;
        let tracked = !self.library() && self.marker.is_some();
        let marker = if tracked {
            raw = Zeroizing::new(history_write::prepare_checked(
                &self.path,
                self.digest,
                &raw,
                self.key.as_deref(),
                check,
            )?);
            Some(parse(raw.as_bytes())?.get(MARKER).ok_or(BAD)?.clone())
        } else {
            None
        };
        // Bare plaintext files already have their final bytes in the prepared
        // payload. Keep one zeroizing buffer alive through publication.
        let encoded;
        let output = if self.encrypted() || self.original.outer.is_some() {
            encoded = self.encode(&raw, self.key.as_deref())?;
            encoded.as_str()
        } else {
            if raw.len() > legacy_history::SIZE {
                return Err(LARGE);
            }
            raw.as_str()
        };
        let history = self.history(output.as_bytes(), &raw);
        if let Some(Err(e)) = &history {
            return Err(*e);
        }
        let mut fresh = if refresh {
            let scope = self
                .encrypted()
                .then_some(if self.library() { PROJECT } else { SPACE });
            let clear = if self.encrypted() {
                raw.as_bytes()
            } else {
                output.as_bytes()
            };
            Some(Self::project(
                self.path.clone(),
                output.as_bytes(),
                clear,
                scope,
                self.key.clone(),
            )?)
        } else {
            None
        };
        self.recovery_warning =
            self.publish_checked(output.as_bytes(), self.digest, None, || Ok(()), check)?;
        if let Some(opened) = &mut fresh {
            opened.store.recovery_warning = self.recovery_warning;
        }
        self.recovered = false;
        self.recovered_ids = None;
        self.rejected_checkpoint = None;
        self.marker = marker;
        self.saved_layout = Some(Arc::new(layout.clone()));
        self.saved_edits = self.edits.clone();
        self.saved_route_rows = self.route_rows.clone();
        self.metrics.saved();
        self.saved_removed = self.removed.clone();
        self.pending_repairs = false;
        self.pending = false;
        self.saved_bytes = if self.encrypted() {
            raw.len()
        } else {
            output.len()
        };
        self.digest = Sha256::digest(output.as_bytes()).into();
        Ok((history, fresh))
    }

    /// A portable export never reuses a sync lineage or includes the source
    /// history. Existing protected files cannot be exported unencrypted.
    pub fn encrypted_copy(
        &self,
        layout: &Layout,
        destination: &Path,
        password: Option<&str>,
    ) -> Result<()> {
        let new_key = password.map(Key::new).transpose()?;
        let key = new_key.as_ref().or(self.key.as_deref()).ok_or(LOCKED)?;
        let raw = self.materialize(layout, true, None)?;
        let output = self.encode(&raw, Some(key))?;
        atomic_file::write(destination, output.as_bytes(), None)
    }
}
