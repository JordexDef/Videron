//! Append a Go-compatible immutable revision to a working copy. The caller
//! keeps the write lock and replaces the main file with the returned payload.
//! No cursor, sync credentials or files in unrelated lineages are touched.
use crate::{
    legacy_history::{
        CHANGED, Directory, ENVELOPE_SIZE, INVALID, LIMIT, MISSING, Marker, SIZE, UNSAFE,
        checked_path, decode_record, parents, record_id, valid_id,
    },
    vault::{Envelope, Key, SPACE, SYNC},
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, ffi::OsStr, io::Write, path::Path};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, &'static str>;
type Fields<'a> = BTreeMap<String, &'a RawValue>;
const MARKER: &str = "_videronSync";
const SEPARATE: usize = 32 * 1024;
const WRITE: &str = "Не удалось записать историю пространства";

#[derive(Deserialize)]
struct Wrapper<'a> {
    format: String,
    version: u8,
    #[serde(borrow)]
    space: &'a RawValue,
}

// As in workspacestore, nil parents encode as null in a root manifest.
// Field order matters here and in the two object encodings below.
#[derive(Serialize, PartialEq)]
struct Manifest {
    parents: Option<Vec<String>>,
    values: BTreeMap<String, String>,
    lists: BTreeMap<String, Vec<String>>,
}

#[derive(Serialize)]
struct Split<'a> {
    text: Vec<&'a str>,
    refs: Vec<String>,
    size: usize,
}

// Go encoding/json escapes HTML and the two JavaScript line separators.
pub(crate) fn encode<T: Serialize + ?Sized>(value: &T) -> Result<Zeroizing<String>> {
    let json = Zeroizing::new(serde_json::to_string(value).map_err(|_| INVALID)?);
    let mut out = Zeroizing::new(String::new());
    let mut start = 0;
    for (i, c) in json.match_indices(['<', '>', '&', '\u{2028}', '\u{2029}']) {
        out.push_str(&json[start..i]);
        out.push_str(match c {
            "<" => "\\u003c",
            ">" => "\\u003e",
            "&" => "\\u0026",
            "\u{2028}" => "\\u2028",
            _ => "\\u2029",
        });
        start = i + c.len();
    }
    if start == 0 {
        return Ok(json);
    }
    out.push_str(&json[start..]);
    Ok(out)
}

// Reproduce Go's UseNumber + Marshal. Routing through a floating-point JSON
// value would change e.g. 1.00 or 1e+15, producing another head on next open.
fn canonical(raw: &RawValue, out: &mut String, depth: usize) -> Result<()> {
    if depth > 125 {
        return Err(LIMIT);
    }
    let s = raw.get();
    match s.as_bytes()[0] {
        b'{' => {
            out.push('{');
            let fields: Fields = serde_json::from_str(s).map_err(|_| INVALID)?;
            for (i, (k, v)) in fields.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&encode(&k)?);
                out.push(':');
                canonical(v, out, depth + 1)?;
            }
            out.push('}');
        }
        b'[' => {
            out.push('[');
            let items: Vec<&RawValue> = serde_json::from_str(s).map_err(|_| INVALID)?;
            for (i, item) in items.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(item, out, depth + 1)?;
            }
            out.push(']');
        }
        b'"' => {
            let value = Zeroizing::new(serde_json::from_str::<String>(s).map_err(|_| INVALID)?);
            out.push_str(&encode(value.as_str())?);
        }
        _ => out.push_str(s),
    }
    if out.len() > SIZE {
        return Err(LIMIT);
    }
    Ok(())
}

struct Objects<'a> {
    prefix: String,
    key: Option<&'a Key>,
    pending: BTreeMap<String, Zeroizing<String>>,
    remaining: usize,
}

impl Objects<'_> {
    fn stage(&mut self, data: Zeroizing<String>) -> Result<String> {
        let id = record_id(self.key, &self.prefix, data.as_bytes());
        if !self.pending.contains_key(&id) {
            self.remaining = self.remaining.checked_sub(data.len() + 64).ok_or(LIMIT)?;
            self.pending.insert(id.clone(), data);
        }
        Ok(id)
    }

    fn cell(&mut self, input: &RawValue) -> Result<String> {
        let mut raw = Zeroizing::new(String::new());
        canonical(input, &mut raw, 0)?;
        let mut split = Split {
            text: Vec::new(),
            refs: Vec::new(),
            size: raw.len(),
        };
        if raw.len() >= SEPARATE {
            // Fragment boundaries are encoded UTF-8 bytes, including both
            // quotes. An escaped quote inside an image or code is not an end.
            let bytes = raw.as_bytes();
            let mut start = 0;
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] != b'"' {
                    i += 1;
                    continue;
                }
                let quote = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                if i >= bytes.len() {
                    return Err(INVALID);
                }
                if i - quote >= SEPARATE {
                    split.text.push(&raw[start..quote]);
                    split
                        .refs
                        .push(self.stage(Zeroizing::new(raw[quote..=i].to_owned()))?);
                    start = i + 1;
                }
                i += 1;
            }
            if start > 0 {
                split.text.push(&raw[start..]);
                return self.stage(encode(&split)?);
            }
        }
        self.stage(Zeroizing::new(format!(r#"{{"value":{}}}"#, raw.as_str())))
    }

    // Even a single insertion verifies the immutable records for both
    // revisions. Bound both verification and exclusive creation to four
    // workers. Every worker must finish before we publish either revision.
    fn write_cells(self, dir: &Directory) -> Result<()> {
        let Self {
            key,
            prefix,
            pending,
            ..
        } = self;
        if !cfg!(windows)
            || pending.len() < 128
            || pending.values().any(|data| data.len() > 256 * 1024)
        {
            for (id, raw) in pending {
                put(dir, key, &prefix, &id, &raw)?;
            }
            return Ok(());
        }
        let cells: Vec<_> = pending.into_iter().collect();
        let write = |part: &[(String, Zeroizing<String>)]| {
            for (id, raw) in part {
                put(dir, key, &prefix, id, raw)?;
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let mut chunks = cells.chunks(cells.len().div_ceil(4));
            let first = chunks.next().ok_or(INVALID)?;
            let mut workers = Vec::with_capacity(3);
            for chunk in chunks {
                match std::thread::Builder::new().spawn_scoped(scope, move || write(chunk)) {
                    Ok(worker) => workers.push(worker),
                    Err(_) => write(chunk)?,
                }
            }
            let mut result = write(first);
            for worker in workers {
                result = result.and(worker.join().unwrap_or(Err(WRITE)));
            }
            result
        })
    }

    fn manifest(&mut self, fields: &Fields, parents: Option<Vec<String>>) -> Result<Manifest> {
        let mut revision = Manifest {
            parents,
            values: BTreeMap::new(),
            lists: BTreeMap::new(),
        };
        for (k, v) in fields {
            if matches!(k.as_str(), "notes" | "areas" | "mapInk" | "routes")
                && v.get().starts_with('[')
            {
                let cells: Vec<&RawValue> = serde_json::from_str(v.get()).map_err(|_| INVALID)?;
                let ids = cells
                    .into_iter()
                    .map(|cell| self.cell(cell))
                    .collect::<Result<Vec<_>>>()?;
                revision.lists.insert(k.clone(), ids);
            } else {
                revision.values.insert(k.clone(), self.cell(v)?);
            }
        }
        Ok(revision)
    }
}

fn split(payload: &str) -> Result<(Fields<'_>, Marker)> {
    if payload.len() > SIZE {
        return Err(LIMIT);
    }
    let mut fields: Fields = serde_json::from_str(payload).map_err(|_| INVALID)?;
    let marker: Marker =
        serde_json::from_str(fields.remove(MARKER).ok_or(INVALID)?.get()).map_err(|_| INVALID)?;
    let name: String =
        serde_json::from_str(fields.get("name").ok_or(INVALID)?.get()).map_err(|_| INVALID)?;
    if !valid_id(&marker.lineage)
        || (!marker.head.is_empty() && !valid_id(&marker.head))
        || (marker.head.is_empty() && marker.parents.as_ref().is_some_and(|p| !p.is_empty()))
        || name.trim().is_empty()
        || name.chars().count() > 80
        || [
            "folder", "vault", "format", "version", "space", "spaces", "active",
        ]
        .iter()
        .any(|&k| fields.contains_key(k))
        || ["notes", "areas"]
            .iter()
            .any(|&k| !fields.get(k).is_some_and(|v| v.get().starts_with('[')))
    {
        return Err(INVALID);
    }
    parents(marker.parents.clone())?;
    Ok((fields, marker))
}

/// Publish the objects and manifest before the working file points to them.
/// Requires the original marker even when it contains only a lineage (new
/// Go workspaces can be saved before the very first sync poll).
pub fn prepare(
    path: &Path,
    expected_digest: [u8; 32],
    payload: &str,
    key: Option<&Key>,
) -> Result<String> {
    prepare_checked(path, expected_digest, payload, key, &|| Ok(()))
}

pub(crate) fn prepare_checked(
    path: &Path,
    expected_digest: [u8; 32],
    payload: &str,
    key: Option<&Key>,
    check: &dyn Fn() -> Result<()>,
) -> Result<String> {
    let path = checked_path(path)?;
    let root = Directory::root(path.parent().ok_or(UNSAFE)?)?;
    let read_current = || {
        let raw = root.bytes(path.file_name().ok_or(UNSAFE)?, ENVELOPE_SIZE)?;
        if <[u8; 32]>::from(Sha256::digest(&raw)) != expected_digest {
            return Err(CHANGED);
        }
        Ok(raw)
    };
    let original = read_current()?;
    let plain;
    let before = if let Some(key) = key {
        let bytes = original.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&original);
        plain = Envelope::parse(bytes, SPACE)?.open(key, "")?;
        std::str::from_utf8(&plain).map_err(|_| INVALID)?
    } else {
        let json = std::str::from_utf8(&original)
            .map_err(|_| INVALID)?
            .trim_start_matches('\u{feff}');
        match serde_json::from_str::<Wrapper>(json) {
            Ok(doc) if doc.format == "videron.space" && doc.version == 1 => doc.space.get(),
            Ok(_) => return Err(INVALID),
            Err(_) => json,
        }
    };
    let (old, marker) = split(before)?;
    let (mut new, new_marker) = split(payload)?;
    if marker != new_marker {
        return Err(CHANGED);
    }
    let rev_prefix = format!("{}/revisions/", marker.lineage);
    let mut objects = Objects {
        key,
        prefix: format!("{}/objects/", marker.lineage),
        pending: BTreeMap::new(),
        remaining: SIZE * 3,
    };
    let base = objects.manifest(&old, marker.parents.filter(|p| !p.is_empty()))?;
    let base_json = encode(&base)?;
    let base_id = record_id(key, &rev_prefix, base_json.as_bytes());
    if !marker.head.is_empty() && base_id != marker.head {
        return Err(CHANGED);
    }
    let mut next = objects.manifest(&new, None)?;
    let changed = base.values != next.values || base.lists != next.lists;
    next.parents = if changed {
        Some(vec![base_id.clone()])
    } else {
        base.parents
    };
    let next_json = encode(&next)?;
    let head = record_id(key, &rev_prefix, next_json.as_bytes());
    let mut stamp = serde_json::json!({"lineage":marker.lineage,"head":head});
    if let Some(p) = next.parents {
        stamp["parents"] = p.into();
    }
    let stamp = serde_json::value::to_raw_value(&stamp).map_err(|_| INVALID)?;
    new.insert(MARKER.to_owned(), &stamp);
    let result = serde_json::to_string(&new).map_err(|_| INVALID)?;
    if result.len() > SIZE || base_json.len() > SIZE || next_json.len() > SIZE {
        return Err(LIMIT);
    }

    let state = ensure_child(&root, ".videron-sync")?;
    let graph = ensure_child(&state, &marker.lineage)?;
    let cells = ensure_child(&graph, "objects")?;
    let revisions = ensure_child(&graph, "revisions")?;
    check()?;
    objects.write_cells(&cells)?;
    read_current()?;
    check()?;
    put(&revisions, key, &rev_prefix, &base_id, &base_json)?;
    if changed {
        put(&revisions, key, &rev_prefix, &head, &next_json)?;
    }
    Ok(result)
}
pub(crate) fn ensure_child(parent: &Directory, name: &str) -> Result<Directory> {
    match parent.child(name) {
        Err(MISSING) => {}
        result => return result,
    }
    #[cfg(windows)]
    let created = std::fs::create_dir(parent.path.join(name));
    #[cfg(unix)]
    let created = rustix::fs::mkdirat(
        &parent.handle,
        name,
        rustix::fs::Mode::from_bits_truncate(0o700),
    )
    .map_err(std::io::Error::from);
    if let Err(e) = created
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(WRITE);
    }
    parent.child(name)
}

// Never overwrite an immutable record. If another client wrote it while
// we were staging the file, authenticate that client's version before use.
pub(crate) fn put(
    dir: &Directory,
    key: Option<&Key>,
    prefix: &str,
    id: &str,
    data: &str,
) -> Result<()> {
    let name = format!("{id}.json");
    let verify = || {
        let bytes = dir.bytes(OsStr::new(&name), ENVELOPE_SIZE)?;
        let decoded = decode_record(key, prefix, id, bytes)?;
        if decoded.as_str() != data {
            return Err(INVALID);
        }
        Ok(())
    };
    match verify() {
        Err(MISSING) => {}
        result => return result,
    }
    let sealed;
    let out = if let Some(key) = key {
        sealed = key.seal(SYNC, &format!("{prefix}{id}"), data.as_bytes())?;
        sealed.as_bytes()
    } else {
        data.as_bytes()
    };
    match publish(dir, &name, out) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => verify(),
        Err(_) => Err(WRITE),
    }
}

#[cfg(windows)]
pub(crate) fn publish(dir: &Directory, name: &str, data: &[u8]) -> std::io::Result<()> {
    let mut temp = tempfile::Builder::new()
        .prefix(".sync-")
        .suffix(".tmp")
        .tempfile_in(&dir.path)?;
    temp.write_all(data)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dir.path.join(name))
        .map_err(|e| e.error)?;
    Ok(())
}

#[cfg(unix)]
pub(crate) fn publish(dir: &Directory, name: &str, data: &[u8]) -> std::io::Result<()> {
    use rustix::fs::{AtFlags, Mode, OFlags, linkat, openat, unlinkat};
    use std::{fs::File, io::Error};
    // All operations stay relative to the verified, open directory descriptor.
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| Error::other(WRITE))?;
    let temp = format!(".sync-{:032x}.tmp", u128::from_le_bytes(random));
    let file = openat(
        &dir.handle,
        temp.as_str(),
        OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::WRONLY | OFlags::CLOEXEC,
        Mode::from_bits_truncate(0o600),
    )?;
    let mut file = File::from(file);
    let result = (|| -> std::io::Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        linkat(
            &dir.handle,
            temp.as_str(),
            &dir.handle,
            name,
            AtFlags::empty(),
        )?;
        Ok(())
    })();
    let cleanup = unlinkat(&dir.handle, temp.as_str(), AtFlags::empty());
    result?;
    cleanup?;
    dir.handle.sync_all()
}

/// Staged immutable records for a sync commit. Computing the IDs and
/// formatting large objects must not hold up the editor or mutate history.
pub(crate) struct Snapshot {
    lineage: String,
    pub head: String,
    pub parents: Vec<String>,
    pub(crate) revision: Zeroizing<String>,
    pub data: BTreeMap<String, Zeroizing<String>>,
}

impl Snapshot {
    pub fn from_payload(raw: &str, key: Option<&Key>, links: Option<Vec<String>>) -> Result<Self> {
        let (fields, marker) = split(raw)?;
        let mut objects = Objects {
            key,
            prefix: format!("{}/objects/", marker.lineage),
            pending: BTreeMap::new(),
            remaining: SIZE * 3,
        };
        let parents = parents(links.or(marker.parents))?;
        let manifest = objects.manifest(&fields, (!parents.is_empty()).then(|| parents.clone()))?;
        let revision = encode(&manifest)?;
        if revision.len() > SIZE {
            return Err(LIMIT);
        }
        let head = record_id(
            key,
            &format!("{}/revisions/", marker.lineage),
            revision.as_bytes(),
        );
        Ok(Self {
            lineage: marker.lineage,
            head,
            parents,
            revision,
            data: objects.pending,
        })
    }
    pub fn publish(&self, path: &Path, key: Option<&Key>) -> Result<()> {
        let root = Directory::root(path.parent().ok_or(UNSAFE)?)?;
        let state = ensure_child(&root, ".videron-sync")?;
        let graph = ensure_child(&state, &self.lineage)?;
        let cells = ensure_child(&graph, "objects")?;
        let revisions = ensure_child(&graph, "revisions")?;
        let prefix = format!("{}/objects/", self.lineage);
        for (id, value) in &self.data {
            put(&cells, key, &prefix, id, value)?;
        }
        put(
            &revisions,
            key,
            &format!("{}/revisions/", self.lineage),
            &self.head,
            &self.revision,
        )
    }
}
