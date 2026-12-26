//! Read the ancestry of one explicitly opened Go workspace.
//! Preview follows only the selected ancestry. Folder sync also checks for
//! immutable sibling branches, loading note objects only on demand.
pub(crate) mod protection;
#[cfg(feature = "server")]
pub(crate) mod restore;
mod shared;
pub(crate) mod window;
use crate::vault::{Envelope, Key, SYNC};
use serde::{Deserialize, Deserializer, de::IgnoredAny};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
pub(crate) use shared::{ParentCache, sync_payload_cached};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zeroize::Zeroizing;

pub(crate) const INVALID: &str = "Повреждена запись истории пространства";
pub(crate) const MISSING: &str = "Часть истории отсутствует. Проверьте папку .videron-sync";
pub(crate) const LIMIT: &str = "История слишком велика для предпросмотра";
const LOCKED: &str = "История зашифрована. Откройте её в основной версии Videron";
pub(crate) const UNSAFE: &str = "Не удалось безопасно открыть файл истории";
/// A stale local snapshot must be reconciled before another save.
pub const CHANGED: &str = "Файл пространства изменился. Откройте его заново";
pub(crate) const SIZE: usize = 32 * 1024 * 1024;
pub(crate) const ENVELOPE_SIZE: usize = SIZE * 4 / 3 + 1024;
const MAX_REVISIONS: usize = 1_000;
const MAX_MANIFESTS: usize = 96 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub base: String,
    pub tip: String,
    pub parents: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct History {
    path: PathBuf,
    fingerprint: [u8; 32],
    key: Option<Arc<Key>>,
    lineage: String,
    head: String,
    protected: Arc<HashSet<String>>,
}

#[derive(Debug, Clone)]
pub struct List {
    pub revisions: Vec<Revision>,
    /// A broken or very long branch does not hide verified entries.
    pub warning: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct Revision {
    pub id: String,
    pub notes: usize,
    /// Maximum of added and removed note records, relative to the saved head.
    /// Includes position changes. A different list order alone is not an edit.
    pub different: usize,
    /// Number of edges from the saved head. The Go manifest has no timestamp.
    pub depth: usize,
    pub parents: Vec<String>,
    selection: [u8; 32],
}

fn present<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<bool, D::Error> {
    IgnoredAny::deserialize(d).map(|_| true)
}

#[derive(Deserialize)]
struct Header<'a> {
    #[serde(default, deserialize_with = "present")]
    vault: bool,
    #[serde(default)]
    encrypted: bool,
    format: Option<String>,
    version: Option<u8>,
    #[serde(borrow)]
    space: Option<&'a RawValue>,
    #[serde(rename = "_videronSync")]
    marker: Option<Marker>,
    #[serde(borrow)]
    notes: Option<&'a RawValue>,
}

#[derive(Deserialize, PartialEq)]
pub(crate) struct Marker {
    pub lineage: String,
    #[serde(default)]
    pub head: String,
    pub parents: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Identity {
    id: String,
    #[serde(default, deserialize_with = "present")]
    sealed: bool,
    #[serde(default, deserialize_with = "present")]
    vault: bool,
    #[serde(default, deserialize_with = "present")]
    password: bool,
    #[serde(rename = "type")]
    kind: Option<String>,
}

fn protected_ids(notes: Option<&RawValue>) -> Result<HashSet<String>> {
    let Some(notes) = notes else {
        return Ok(HashSet::new());
    };
    let items: Vec<Identity> = serde_json::from_str(notes.get()).map_err(|_| INVALID)?;
    Ok(items
        .into_iter()
        .filter(|n| n.sealed || n.vault || n.password || n.kind.as_deref() == Some("credentials"))
        .map(|n| n.id)
        .collect())
}

// A note may have been sealed *after* this revision. Project its old geometry
// but never return the previous title, body, links, tags or attachments.
fn hide_locked(out: &mut String, start: usize, protected: &HashSet<String>) -> Result<()> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Layout {
        x: Option<f64>,
        y: Option<f64>,
        area_id: Option<String>,
        slot: Option<u64>,
        map_group_id: Option<String>,
        pinned: Option<bool>,
    }
    let raw = &out[start..];
    let row: Identity = serde_json::from_str(raw).map_err(|_| INVALID)?;
    if protected.contains(&row.id) {
        let map: Layout = serde_json::from_str(raw).map_err(|_| INVALID)?;
        let stub = serde_json::json!({
            "id":row.id,"sealed":true,"x":map.x,"y":map.y,
            "areaId":map.area_id,"slot":map.slot,"mapGroupId":map.map_group_id,
            "pinned":map.pinned.unwrap_or(false)
        });
        out.truncate(start);
        push(out, &stub.to_string())?;
    }
    Ok(())
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|n| n.is_ascii_digit() || (b'a'..=b'f').contains(&n))
}

pub(crate) fn parents(raw: Option<Vec<String>>) -> Result<Vec<String>> {
    let ids = raw.unwrap_or_default();
    if ids.len() > 2 || (ids.len() == 2 && ids[0] >= ids[1]) || !ids.iter().all(|id| valid_id(id)) {
        return Err(INVALID);
    }
    Ok(ids)
}

// Sorted hashes form a multiset. The history index never has to open an
// attachment or a protected note to compare two versions.
fn differences(saved: &[String], notes: &[String]) -> usize {
    let mut previous = saved.iter().peekable();
    let mut common = 0;
    for id in notes {
        while previous.next_if(|item| *item < id).is_some() {}
        if previous.next_if_eq(&id).is_some() {
            common += 1;
        }
    }
    saved.len().max(notes.len()) - common
}

pub(crate) fn checked_path(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path).map_err(|_| UNSAFE)?;
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut parts = path.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return Err(UNSAFE);
        };
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
            || parts.any(|part| part.as_os_str().as_encoded_bytes().contains(&b':'))
        {
            return Err(UNSAFE);
        }
    }
    Ok(path)
}

impl History {
    /// Identify history without opening any additional file. The path comes
    /// from the picker, never from a folder reference inside a library.
    pub fn from_document(path: &Path, json: &str) -> Result<Option<Self>> {
        Self::inspect(path, json.as_bytes(), json, None)
    }

    /// The caller authenticated the main file with this key. Fingerprint the
    /// actual on-disk bytes, not the decrypted JSON sitting in memory.
    pub fn from_unlocked(
        path: &Path,
        original_bytes: &[u8],
        payload: &str,
        key: Arc<Key>,
    ) -> Result<Option<Self>> {
        Self::inspect(path, original_bytes, payload, Some(key))
    }

    fn inspect(
        path: &Path,
        disk: &[u8],
        json: &str,
        key: Option<Arc<Key>>,
    ) -> Result<Option<Self>> {
        if json.len() > SIZE || disk.len() > ENVELOPE_SIZE {
            return Err(LIMIT);
        }
        let doc: Header =
            serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|_| INVALID)?;
        if doc.vault || doc.encrypted {
            return Err(LOCKED);
        }
        let content = match (doc.format.as_deref(), doc.version, doc.space) {
            (Some("videron.space"), Some(1), Some(space)) => {
                serde_json::from_str::<Header>(space.get()).map_err(|_| INVALID)?
            }
            (None, None, None) => doc,
            _ => return Ok(None),
        };
        if content.vault || content.encrypted {
            return Err(LOCKED);
        }
        let Some(meta) = content.marker else {
            return Ok(None);
        };
        if !valid_id(&meta.lineage) {
            return Err(INVALID);
        }
        parents(meta.parents)?;
        // A newly created working copy can have a lineage but no saved head.
        if meta.head.is_empty() {
            return Ok(None);
        }
        if !valid_id(&meta.head) {
            return Err(INVALID);
        }
        let path = checked_path(path)?;
        Ok(Some(Self {
            path,
            fingerprint: Sha256::digest(disk).into(),
            key,
            lineage: meta.lineage,
            head: meta.head,
            protected: Arc::new(protected_ids(content.notes)?),
        }))
    }

    fn selection(&self, id: &str) -> [u8; 32] {
        Sha256::new()
            .chain_update(self.fingerprint)
            .chain_update(id)
            .finalize()
            .into()
    }

    fn graph(&self) -> Result<Graph> {
        let root = Directory::root(self.path.parent().ok_or(UNSAFE)?)?;
        let source = root.bytes(self.path.file_name().ok_or(UNSAFE)?, ENVELOPE_SIZE)?;
        if <[u8; 32]>::from(Sha256::digest(&source)) != self.fingerprint {
            return Err(CHANGED);
        }
        let state = root.child(".videron-sync")?;
        let graph = state.child(&self.lineage)?;
        Ok(Graph {
            key: self.key.clone(),
            _root: root,
            _state: state,
            graph,
        })
    }

    /// Breadth-first traversal of both parents of a merge. Unrelated or
    /// uncommitted heads in the directory are not part of this document.
    pub fn list(&self) -> Result<List> {
        let graph = self.graph()?;
        let window = window::Window::read(&graph, &self.lineage)?;
        let mut reader = Records::new(&graph, &self.lineage, "revisions", MAX_MANIFESTS)?;
        let mut seen = HashSet::new();
        let mut queue = VecDeque::from([(self.head.clone(), 0)]);
        let mut revisions = Vec::new();
        let mut saved = Vec::new();
        let mut warning = None;
        while let Some((id, depth)) = queue.pop_front() {
            if !seen.insert(id.clone()) {
                continue;
            }
            if seen.len() > MAX_REVISIONS {
                warning = Some(LIMIT);
                break;
            }
            let mut manifest = match reader.manifest(&id) {
                Ok(m) => m,
                Err(e) if depth == 0 => return Err(e),
                Err(e) => {
                    warning.get_or_insert(e);
                    continue;
                }
            };
            let mut parents = manifest.parents.unwrap_or_default();
            if let Some(window) = &window {
                parents = window.live_parents(parents);
            }
            queue.extend(parents.iter().map(|p| (p.clone(), depth + 1)));
            let mut hashes = manifest.lists.remove("notes").ok_or(INVALID)?;
            hashes.sort_unstable();
            let notes = hashes.len();
            let different = if depth == 0 {
                saved = hashes;
                0
            } else {
                differences(&saved, &hashes)
            };
            revisions.push(Revision {
                selection: self.selection(&id),
                id,
                notes,
                different,
                depth,
                parents,
            });
        }
        Ok(List { revisions, warning })
    }

    /// Re-verify the selected manifest and all its objects. Return a bare
    /// workspace for legacy_workspace::read, not another sync-enabled copy.
    pub fn read(&self, revision: &Revision) -> Result<String> {
        if revision.selection != self.selection(&revision.id) {
            return Err(CHANGED);
        }
        let graph = self.graph()?;
        let mut json = graph.payload(
            &self.lineage,
            &revision.id,
            &self.protected,
            &ObjectCache::new(),
        )?;
        Ok(std::mem::take(&mut *json))
    }
}

impl Graph {
    fn payload(
        &self,
        lineage: &str,
        head: &str,
        protected: &HashSet<String>,
        cache: &ObjectCache,
    ) -> Result<Zeroizing<String>> {
        let manifest = Records::new(self, lineage, "revisions", SIZE)?.manifest(head)?;
        let mut objects = Records::new(self, lineage, "objects", SIZE * 3)?;
        let mut json = Zeroizing::new(String::from("{"));
        for (key, id) in manifest.values {
            field(&mut json, &key)?;
            objects.value(&id, &mut json, cache)?;
        }
        for (key, ids) in manifest.lists {
            field(&mut json, &key)?;
            push(&mut json, "[")?;
            for (i, id) in ids.iter().enumerate() {
                if i != 0 {
                    push(&mut json, ",")?;
                }
                let start = json.len();
                objects.value(id, &mut json, cache)?;
                if key == "notes" && !protected.is_empty() {
                    hide_locked(&mut json, start, protected)?;
                }
            }
            push(&mut json, "]")?;
        }
        push(&mut json, "}")?;
        Ok(json)
    }
}

fn field(out: &mut String, name: &str) -> Result<()> {
    if out.len() > 1 {
        push(out, ",")?;
    }
    push(out, &serde_json::to_string(name).map_err(|_| INVALID)?)?;
    push(out, ":")
}

fn push(out: &mut String, raw: &str) -> Result<()> {
    if raw.len() > SIZE - out.len() {
        return Err(LIMIT);
    }
    out.push_str(raw);
    Ok(())
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    parents: Option<Vec<String>>,
    values: BTreeMap<String, String>,
    lists: BTreeMap<String, Vec<String>>,
}

// Explicit null is a legitimate value, distinct from a missing field.
fn value<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<&'de RawValue>, D::Error> {
    <&RawValue>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archived<'a> {
    #[serde(borrow, default, deserialize_with = "value")]
    value: Option<&'a RawValue>,
    text: Option<Vec<String>>,
    refs: Option<Vec<String>>,
    size: Option<usize>,
}

/// Go records use a plain digest for unencrypted workspaces and a keyed
/// digest for encrypted ones. Both bind the record type and lineage.
pub(crate) fn record_id(key: Option<&Key>, prefix: &str, raw: &[u8]) -> String {
    use std::fmt::Write as _;
    let digest = match key {
        Some(key) => key.record_mac(prefix, raw),
        None => Sha256::new()
            .chain_update(prefix)
            .chain_update(raw)
            .finalize()
            .into(),
    };
    let mut id = String::with_capacity(64);
    for b in digest {
        write!(id, "{b:02x}").unwrap();
    }
    id
}

pub(crate) fn decode_record(
    key: Option<&Key>,
    prefix: &str,
    id: &str,
    raw: Vec<u8>,
) -> Result<Zeroizing<String>> {
    let mut plain = if let Some(key) = key {
        Envelope::parse(&raw, SYNC)?.open(key, &format!("{prefix}{id}"))?
    } else {
        Zeroizing::new(raw)
    };
    if record_id(key, prefix, &plain) != id {
        if key.is_none() && plain.starts_with(br#"{"vault":"videron.space.sync""#) {
            return Err(LOCKED);
        }
        return Err(INVALID);
    }
    std::str::from_utf8(&plain).map_err(|_| INVALID)?;
    Ok(Zeroizing::new(
        String::from_utf8(std::mem::take(&mut plain)).map_err(|_| INVALID)?,
    ))
}

type ObjectCache = BTreeMap<String, Zeroizing<String>>;

// Borrow even large cached attachment fragments. A cache miss keeps the
// existing zeroizing owner until parsing or fragment reassembly completes.
enum ObjectData<'a> {
    Cached(&'a str),
    Read(Zeroizing<String>),
}
impl std::ops::Deref for ObjectData<'_> {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Self::Cached(s) => s,
            Self::Read(s) => s,
        }
    }
}

struct Records {
    dir: Directory,
    key: Option<Arc<Key>>,
    prefix: String,
    budget: usize,
}

impl Records {
    fn new(graph: &Graph, lineage: &str, kind: &'static str, budget: usize) -> Result<Self> {
        Ok(Self {
            dir: graph.graph.child(kind)?,
            key: graph.key.clone(),
            prefix: format!("{lineage}/{kind}/"),
            budget,
        })
    }

    fn record(&mut self, id: &str) -> Result<Zeroizing<String>> {
        if !valid_id(id) {
            return Err(INVALID);
        }
        let limit = self.budget.min(SIZE + 1024);
        let max = if self.key.is_some() {
            limit * 4 / 3 + 1024
        } else {
            limit
        };
        let raw = self.dir.bytes(OsStr::new(&format!("{id}.json")), max)?;
        let plain = decode_record(self.key.as_deref(), &self.prefix, id, raw)?;
        self.charge(plain.len())?;
        Ok(plain)
    }

    fn charge(&mut self, len: usize) -> Result<()> {
        self.budget = self.budget.checked_sub(len).ok_or(LIMIT)?;
        Ok(())
    }

    fn object<'a>(&mut self, id: &str, cache: &'a ObjectCache) -> Result<ObjectData<'a>> {
        if let Some(data) = cache.get(id) {
            if !valid_id(id) {
                return Err(INVALID);
            }
            if data.len() > SIZE + 1024 {
                return Err(LIMIT);
            }
            self.charge(data.len())?;
            return Ok(ObjectData::Cached(data));
        }
        self.record(id).map(ObjectData::Read)
    }
}

// The same decoder validates the live archive and a downloaded, staged
// archive. Only the live archive has an object cache and per-read budget.
impl RecordReader for Records {
    fn record(&mut self, id: &str) -> Result<Zeroizing<String>> {
        Records::record(self, id)
    }
    fn object<'a>(&mut self, id: &str, cache: &'a ObjectCache) -> Result<ObjectData<'a>> {
        Records::object(self, id, cache)
    }
}

trait RecordReader {
    fn record(&mut self, id: &str) -> Result<Zeroizing<String>>;
    fn object<'a>(&mut self, id: &str, _cache: &'a ObjectCache) -> Result<ObjectData<'a>> {
        self.record(id).map(ObjectData::Read)
    }
    fn manifest(&mut self, id: &str) -> Result<Manifest> {
        let raw = self.record(id)?;
        let mut m: Manifest = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        m.parents = Some(parents(m.parents)?);
        if !m.values.contains_key("name")
            || !m.lists.contains_key("notes")
            || !m.lists.contains_key("areas")
            || m.values.iter().any(|(key, id)| {
                !valid_id(id)
                    || m.lists.contains_key(key)
                    || matches!(
                        key.as_str(),
                        "_videronSync"
                            | "folder"
                            | "vault"
                            | "format"
                            | "version"
                            | "space"
                            | "spaces"
                            | "active"
                    )
            })
            || m.lists.iter().any(|(key, ids)| {
                !matches!(key.as_str(), "notes" | "areas" | "mapInk" | "routes")
                    || ids.iter().any(|id| !valid_id(id))
            })
        {
            return Err(INVALID);
        }
        Ok(m)
    }

    // archive.go splits long JSON strings into independent, reusable objects.
    // Reassemble the encoded fragments before deserializing. No Base64,
    // escapes or numeric literals are re-encoded in the process.
    fn value(&mut self, id: &str, out: &mut String, cache: &ObjectCache) -> Result<()> {
        let raw = self.object(id, cache)?;
        let item: Archived = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        let (text, refs, size) = match (item.value, item.text, item.refs, item.size) {
            (Some(v), None, None, None) => return push(out, v.get()),
            (None, Some(text), Some(refs), Some(size))
                if !refs.is_empty() && refs.len() + 1 == text.len() && size > 0 =>
            {
                (text, refs, size)
            }
            _ => return Err(INVALID),
        };
        let start = out.len();
        if size > SIZE - start {
            return Err(LIMIT);
        }
        for (i, section) in text.into_iter().enumerate() {
            if section.len() > size - (out.len() - start) {
                return Err(INVALID);
            }
            out.push_str(&section);
            if let Some(id) = refs.get(i) {
                let part = self.object(id, cache)?;
                if part.len() > size - (out.len() - start)
                    || !part.starts_with('"')
                    || !part.ends_with('"')
                    || serde_json::from_str::<&RawValue>(&part).is_err()
                {
                    return Err(INVALID);
                }
                out.push_str(&part);
            }
        }
        if out.len() - start != size || serde_json::from_str::<&RawValue>(&out[start..]).is_err() {
            return Err(INVALID);
        }
        Ok(())
    }
}

// Keep ancestor handles alive until the operation finishes. Each component
// below the selected directory is a literal or a validated lowercase hash.
struct Graph {
    key: Option<Arc<Key>>,
    _root: Directory,
    _state: Directory,
    graph: Directory,
}

pub(crate) struct Directory {
    #[cfg(unix)]
    pub(crate) handle: File,
    #[cfg(windows)]
    _guard: File,
    #[cfg(windows)]
    pub(crate) path: PathBuf,
}

fn io_error(error: io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::NotFound => MISSING,
        _ => UNSAFE,
    }
}

impl Directory {
    pub(crate) fn bytes(&self, name: &OsStr, limit: usize) -> Result<Vec<u8>> {
        let file = self.file(name).map_err(io_error)?;
        let info = file.metadata().map_err(io_error)?;
        if !info.is_file() {
            return Err(UNSAFE);
        }
        if info.len() > limit as u64 {
            return Err(LIMIT);
        }
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() > limit {
            return Err(LIMIT);
        }
        Ok(bytes)
    }
}

#[cfg(windows)]
impl Directory {
    fn open(path: &Path) -> io::Result<File> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        // Open the reparse point itself. Deny rename/deletion while a
        // directory is in use, including between checking and opening a child.
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const REPARSE: u32 = 0x400;
        let file = File::options()
            .read(true)
            .share_mode(3)
            .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
            .open(path)?;
        if file.metadata()?.file_attributes() & REPARSE != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(file)
    }

    pub(crate) fn root(path: &Path) -> Result<Self> {
        let handle = Self::open(path).map_err(io_error)?;
        if !handle.metadata().map_err(io_error)?.is_dir() {
            return Err(UNSAFE);
        }
        Ok(Self {
            path: path.to_path_buf(),
            _guard: handle,
        })
    }
    pub(crate) fn child(&self, name: &str) -> Result<Self> {
        Self::root(&self.path.join(name))
    }
    fn file(&self, name: &OsStr) -> io::Result<File> {
        Self::open(&self.path.join(name))
    }
}

#[cfg(unix)]
impl Directory {
    pub(crate) fn root(path: &Path) -> Result<Self> {
        use rustix::fs::{Mode, OFlags, open};
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let handle = open(path, flags, Mode::empty()).map_err(|e| io_error(e.into()))?;
        Ok(Self {
            handle: handle.into(),
        })
    }

    pub(crate) fn child(&self, name: &str) -> Result<Self> {
        use rustix::fs::{Mode, OFlags, openat};
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let handle =
            openat(&self.handle, name, flags, Mode::empty()).map_err(|e| io_error(e.into()))?;
        Ok(Self {
            handle: handle.into(),
        })
    }

    fn file(&self, name: &OsStr) -> io::Result<File> {
        use rustix::fs::{Mode, OFlags, openat};
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        Ok(openat(&self.handle, name, flags, Mode::empty())?.into())
    }
}
