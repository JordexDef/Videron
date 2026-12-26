//! Workspace protection migrates all immutable records, including unreferenced
//! objects and sibling tips. Only edges and the mapping of record IDs remain
//! resident between records. Long histories never recurse or retain every note.
use super::*;
use crate::history_write::{encode, ensure_child, publish, put};
use serde::Serialize;
use std::collections::HashMap;
use std::io::ErrorKind;

#[cfg(feature = "server")]
mod retention;
#[cfg(feature = "server")]
pub(crate) use retention::BUDGET as HISTORY_BUDGET;

pub(super) enum Cursor<'a> {
    Saved(&'a str),
    #[cfg(feature = "server")]
    Descendant(&'a str),
    #[cfg(feature = "server")]
    OnlyTip(&'a str),
}

pub(super) const MAX_RECORDS: usize = 1_000_000;
const ROOT: &str = ".videron-sync";
const OBJECTS: &str = "objects";
const REVISIONS: &str = "revisions";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Inventory {
    pub lineage: String,
    objects: Vec<String>,
    revisions: Vec<String>,
}

pub(super) fn create(path: &Path, lineage: &str, key: Option<Arc<Key>>) -> Result<Graph> {
    if !valid_id(lineage) {
        return Err(INVALID);
    }
    let root = Directory::root(path.parent().ok_or(UNSAFE)?)?;
    let state = ensure_child(&root, ROOT)?;
    let graph = ensure_child(&state, lineage)?;
    ensure_child(&graph, OBJECTS)?;
    ensure_child(&graph, REVISIONS)?;
    Ok(Graph {
        key,
        _root: root,
        _state: state,
        graph,
    })
}

fn marker(lineage: &str) -> String {
    format!(r#"{{"value":{{"_videronProtectedFrom":"{lineage}"}}}}"#)
}

fn check_marker(src: &Graph, lineage: &str, old: &str) -> Result<()> {
    if !valid_id(old) || old == lineage {
        return Err(INVALID);
    }
    let mut objects = Records::new(src, lineage, OBJECTS, usize::MAX)?;
    let data = marker(old);
    let id = record_id(src.key.as_deref(), &objects.prefix, data.as_bytes());
    if objects.record(&id)?.as_str() != data {
        return Err(INVALID);
    }
    Ok(())
}

#[cfg(feature = "server")]
pub(crate) fn verify_backup_marker(
    path: &Path,
    key: Arc<Key>,
    lineage: &str,
    old: &str,
) -> Result<()> {
    check_marker(&shared::archive(path, Some(key), lineage)?, lineage, old)
}

impl Inventory {
    pub fn read(path: &Path, lineage: &str) -> Result<Self> {
        let graph = shared::archive(path, None, lineage)?;
        // Read revisions first so a racing writer cannot leave us with a
        // new revision pointing to an object invisible during enumeration.
        let revisions = graph.graph.child(REVISIONS)?.ids(MAX_RECORDS)?;
        let objects = graph
            .graph
            .child(OBJECTS)?
            .ids(MAX_RECORDS - revisions.len())?;
        if revisions.is_empty() || objects.is_empty() {
            return Err(MISSING);
        }
        Ok(Self {
            lineage: lineage.into(),
            objects,
            revisions,
        })
    }

    fn sets(&self) -> [(&'static str, &[String]); 2] {
        [(OBJECTS, &self.objects), (REVISIONS, &self.revisions)]
    }

    // Each digest contributes 64 hex digits, quotes and a delimiter to the
    // JSON receipt. The fixed allowance covers lineage, keys and brackets.
    pub fn receipt_bound(&self) -> usize {
        256 + 67 * (self.objects.len() + self.revisions.len())
    }

    fn validate(&self) -> Result<()> {
        if !valid_id(&self.lineage) || self.objects.len() + self.revisions.len() > MAX_RECORDS {
            return Err(INVALID);
        }
        for (_, ids) in self.sets() {
            if ids.is_empty()
                || ids.iter().any(|id| !valid_id(id))
                || ids.windows(2).any(|p| p[0] >= p[1])
            {
                return Err(INVALID);
            }
        }
        Ok(())
    }

    // During cleanup, new encrypted records can safely have arrived in
    // addition to the complete set recorded at migration time.
    pub fn verify(&self, path: &Path, key: Option<Arc<Key>>, exact: bool) -> Result<()> {
        self.validate()?;
        let graph = shared::archive(path, key, &self.lineage)?;
        for (kind, ids) in self.sets() {
            let mut reader = Records::new(&graph, &self.lineage, kind, usize::MAX)?;
            for id in ids {
                reader.record(id)?;
            }
        }
        if exact && Self::read(path, &self.lineage)? != *self {
            return Err(CHANGED);
        }
        Ok(())
    }

    // Only copy sealed bytes. If another attempt has already installed an
    // immutable record, authenticate that copy rather than overwriting it.
    pub fn install(&self, from: &Path, to: &Path, key: Arc<Key>) -> Result<()> {
        self.validate()?;
        let src = shared::archive(from, None, &self.lineage)?;
        let dst = create(to, &self.lineage, Some(key.clone()))?;
        for (kind, ids) in self.sets() {
            let input = src.graph.child(kind)?;
            let output = dst.graph.child(kind)?;
            for id in ids {
                let name = format!("{id}.json");
                let sealed = input.bytes(OsStr::new(&name), ENVELOPE_SIZE)?;
                match publish(&output, &name, &sealed) {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                    Err(_) => return Err(UNSAFE),
                }
            }
            #[cfg(unix)]
            output.handle.sync_all().map_err(io_error)?;
        }
        #[cfg(unix)]
        for d in [&dst.graph, &dst._state, &dst._root] {
            d.handle.sync_all().map_err(io_error)?;
        }
        self.verify(to, Some(key), true)
    }

    /// The original workspace identity must be authenticated *before* any
    /// local content is added. A similar name or an identical empty space is
    /// not proof of ancestry.
    pub fn verify_adoption(&self, path: &Path, key: Arc<Key>, old: &str, head: &str) -> Result<()> {
        if self.lineage == old || !valid_id(old) {
            return Err(INVALID);
        }
        let src = shared::archive(path, Some(key), &self.lineage)?;
        check_marker(&src, &self.lineage, old)?;
        self.walk(&src, None, head)?;
        Ok(())
    }

    /// Rewrite bottom-up so a merged revision references both of its new
    /// parent IDs. The cursor is mapped independently of the newest tip.
    pub fn rewrite(
        &self,
        path: &Path,
        head: &str,
        target: &Path,
        lineage: &str,
        key: Arc<Key>,
    ) -> Result<Marker> {
        let src = shared::archive(path, None, &self.lineage)?;
        let dst = create(target, lineage, Some(key))?;
        let mut values = Records::new(&dst, lineage, OBJECTS, usize::MAX)?;
        values.store(&marker(&self.lineage))?;
        let revisions = Records::new(&dst, lineage, REVISIONS, usize::MAX)?;
        let (head, parents) = self.walk(&src, Some((&mut values, revisions)), head)?;
        Ok(Marker {
            lineage: lineage.into(),
            head,
            parents,
        })
    }

    fn walk(
        &self,
        archive: &Graph,
        dst: Option<(&mut Records, Records)>,
        head: &str,
    ) -> Result<(String, Option<Vec<String>>)> {
        Self::walk_from(
            &self.objects,
            &self.revisions,
            Records::new(archive, &self.lineage, OBJECTS, usize::MAX)?,
            Records::new(archive, &self.lineage, REVISIONS, usize::MAX)?,
            dst,
            Cursor::Saved(head),
        )
    }

    /// A valid record ID alone cannot prove that all of a revision's
    /// parents, note bodies and attachment fragments arrived. Check every
    /// branch, including work that has never been sent to a server.
    #[cfg(feature = "server")]
    pub(crate) fn verify_relocation(
        &self,
        path: &Path,
        key: Option<Arc<Key>>,
        head: Option<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        struct Reader<'a>(Records, &'a dyn Fn() -> bool);
        impl RecordReader for Reader<'_> {
            fn record(&mut self, id: &str) -> Result<Zeroizing<String>> {
                if (self.1)() {
                    return Err(CHANGED);
                }
                self.0.record(id)
            }
        }
        let graph = shared::archive(path, key, &self.lineage)?;
        let reader = |kind| {
            Records::new(&graph, &self.lineage, kind, usize::MAX).map(|r| Reader(r, cancelled))
        };
        // A newly created space can have a lineage but no saved pointer yet.
        let cursor = head.unwrap_or(self.revisions.first().ok_or(MISSING)?);
        Self::walk_from(
            &self.objects,
            &self.revisions,
            reader(OBJECTS)?,
            window::Live(
                reader(REVISIONS)?,
                window::Window::read(&graph, &self.lineage)?.as_ref(),
            ),
            None,
            Cursor::Saved(cursor),
        )
        .map(drop)
    }

    // Borrow IDs directly from the on-disk inventory or the streaming
    // restore index, avoiding another owned copy of every 64-byte ID.
    pub(super) fn walk_from<'a>(
        object_ids: impl IntoIterator<Item = &'a String>,
        revision_ids: impl IntoIterator<Item = &'a String>,
        mut objects: impl RecordReader,
        mut revisions: impl RecordReader,
        mut dst: Option<(&mut Records, Records)>,
        cursor: Cursor<'_>,
    ) -> Result<(String, Option<Vec<String>>)> {
        let mut values = HashMap::new();
        let mut chunks = HashMap::new();
        for id in object_ids {
            if chunks.contains_key(id) {
                continue;
            }
            let raw = objects.record(id)?;
            let out = dst.as_mut().map(|(o, _)| &mut **o);
            if raw.starts_with('"') {
                chunks.insert(id.clone(), fragment(id, &raw, out)?);
                continue;
            }
            let item: Archived = serde_json::from_str(&raw).map_err(|_| INVALID)?;
            let value = match (item.value, item.text, item.refs, item.size) {
                (Some(_), None, None, None) => remap(id, &raw, out)?,
                (None, Some(text), Some(mut refs), Some(size)) => {
                    // Verify reassembly before remapping references, including
                    // the literal JSON between fragments and the declared size.
                    let mut joined = Zeroizing::new(String::new());
                    objects.value(id, &mut joined, &ObjectCache::new())?;
                    if let Some(to) = out {
                        #[derive(Serialize)]
                        struct Parts {
                            text: Vec<String>,
                            refs: Vec<String>,
                            size: usize,
                        }
                        for old in &mut refs {
                            if !chunks.contains_key(old) {
                                let data = objects.record(old)?;
                                let mapped = fragment(old, &data, Some(to))?;
                                chunks.insert(old.clone(), mapped);
                            }
                            *old = chunks[old].clone();
                        }
                        to.store(&encode(&Parts { text, refs, size })?)?
                    } else {
                        id.clone()
                    }
                }
                _ => return Err(INVALID),
            };
            values.insert(id.as_str(), value);
        }

        drop(chunks);
        let mut children = HashMap::<String, Vec<&str>>::new();
        let mut pending = HashMap::<&str, usize>::new();
        let mut ready = Vec::new();
        for id in revision_ids {
            let parents = revisions.manifest(id)?.parents.unwrap_or_default();
            pending.insert(id, parents.len());
            if parents.is_empty() {
                ready.push(id.as_str());
            }
            for parent in parents {
                children.entry(parent).or_default().push(id);
            }
        }
        // A server snapshot contains the original bootstrap, even if newer
        // revisions exist. Follow a deterministic branch to its current tip.
        // Leave sibling tips intact for the ordinary conflict UI.
        let tip = match cursor {
            Cursor::Saved(head) => head,
            #[cfg(feature = "server")]
            Cursor::OnlyTip(head) => {
                // Every revision except the saved head must have a child.
                // The walk below separately rejects cycles and missing parents.
                if ready.is_empty()
                    || children.contains_key(head)
                    || children.len() + 1 != pending.len()
                {
                    return Err("Сначала сверьте все изменения и объедините ветви истории");
                }
                head
            }
            #[cfg(feature = "server")]
            Cursor::Descendant(mut tip) => {
                // A previous restore can have cut through a merge and
                // re-keyed both parents as independent roots. Accept these
                // only when they converge to a single tip. The complete
                // walk below still rejects cycles and unverified parents.
                if ready.is_empty() || (ready.len() > 1 && children.len() + 1 != pending.len()) {
                    return Err(INVALID);
                }
                let mut steps = 0;
                while let Some(&next) = children.get(tip).and_then(|v| v.iter().min()) {
                    steps += 1;
                    if steps > pending.len() {
                        return Err(INVALID);
                    }
                    tip = next;
                }
                tip
            }
        };
        let mut mapped = HashMap::<&str, String>::new();
        let mut cursor = None;
        while let Some(id) = ready.pop() {
            let mut rev = revisions.manifest(id)?;
            let mut parents = rev.parents.take().unwrap_or_default();
            for parent in &mut parents {
                *parent = mapped.get(parent.as_str()).ok_or(MISSING)?.clone();
            }
            parents.sort_unstable();
            // Removing different retired ancestors can make two identical
            // documents acquire the same new ID. Keep one valid edge.
            parents.dedup();
            rev.parents = (!parents.is_empty()).then_some(parents);
            for old in rev
                .values
                .values_mut()
                .chain(rev.lists.values_mut().flatten())
            {
                *old = values.get(old.as_str()).ok_or(MISSING)?.clone();
            }
            let new = if let Some((_, to)) = &mut dst {
                to.store(&encode(&rev)?)?
            } else {
                id.to_owned()
            };
            if id == tip {
                cursor = Some((new.clone(), rev.parents));
            }
            mapped.insert(id, new);
            for child in children.remove(id).unwrap_or_default() {
                let count = pending.get_mut(child).ok_or(INVALID)?;
                *count = count.checked_sub(1).ok_or(INVALID)?;
                if *count == 0 {
                    ready.push(child);
                }
            }
        }
        if mapped.len() != pending.len() {
            return Err(MISSING);
        }
        cursor.ok_or(MISSING)
    }
}

fn fragment(id: &str, data: &str, out: Option<&mut Records>) -> Result<String> {
    if !data.starts_with('"')
        || !data.ends_with('"')
        || serde_json::from_str::<&RawValue>(data).is_err()
    {
        return Err(INVALID);
    }
    remap(id, data, out)
}

fn remap(id: &str, data: &str, out: Option<&mut Records>) -> Result<String> {
    match out {
        None => Ok(id.to_owned()),
        Some(dst) => dst.store(data),
    }
}

impl Records {
    fn store(&mut self, data: &str) -> Result<String> {
        if data.len() > SIZE {
            return Err(LIMIT);
        }
        let id = record_id(self.key.as_deref(), &self.prefix, data.as_bytes());
        put(&self.dir, self.key.as_deref(), &self.prefix, &id, data)?;
        Ok(id)
    }
}

impl Inventory {
    pub fn ensure_related(
        &self,
        path: &Path,
        key: Arc<Key>,
        lineage: &str,
        local: &str,
        remote: &str,
    ) -> Result<()> {
        if self.lineage == lineage {
            return Err(INVALID);
        }
        let graph = shared::archive(path, Some(key), lineage)?;
        let mut history = Records::new(&graph, lineage, REVISIONS, usize::MAX)?;
        let mut ancestors = HashSet::new();
        for (start, second) in [(local, false), (remote, true)] {
            let mut queue = vec![start.to_owned()];
            let mut seen = HashSet::new();
            while let Some(id) = queue.pop() {
                if second && ancestors.contains(&id) {
                    return Ok(());
                }
                if seen.insert(id.clone()) {
                    if seen.len() > MAX_RECORDS {
                        return Err(LIMIT);
                    }
                    queue.extend(history.manifest(&id)?.parents.unwrap_or_default());
                }
            }
            ancestors = seen;
        }
        Err(MISSING)
    }

    /// The caller has authenticated every replacement record and the receipt.
    /// No recursive directory deletes: a new branch or a foreign file must
    /// survive, even when it arrived after an interrupted migration.
    pub fn retire(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let graph = match shared::archive(path, None, &self.lineage) {
            Err(MISSING) => return Ok(()),
            result => result?,
        };
        let mut remaining = Vec::new();
        for (kind, ids) in self.sets().into_iter().rev() {
            let dir = match graph.graph.child(kind) {
                Err(MISSING) => continue,
                result => result?,
            };
            let current = dir.ids(MAX_RECORDS)?;
            if current.iter().any(|id| ids.binary_search(id).is_err()) {
                return Err(CHANGED);
            }
            remaining.push((kind, dir, current));
        }
        for (kind, dir, ids) in remaining {
            let prefix = format!("{}/{kind}/", self.lineage);
            #[cfg(windows)]
            for id in ids {
                retire_record(&dir, &id, &prefix)?;
            }
            #[cfg(unix)]
            {
                // Capture first, then check the captured inode. This also
                // resumes a crash between the rename and unlink operations.
                let holding = ensure_child(&dir, ".retiring")?;
                let expected = if kind == OBJECTS {
                    &self.objects
                } else {
                    &self.revisions
                };
                for id in holding.ids(MAX_RECORDS)? {
                    if expected.binary_search(&id).is_err() {
                        return Err(CHANGED);
                    }
                    retire_record(&holding, &id, &prefix, None)?;
                }
                for id in ids {
                    retire_record(&dir, &id, &prefix, Some(&holding))?;
                }
                holding.handle.sync_all().map_err(io_error)?;
                drop(holding);
                remove_empty(&dir, ".retiring");
                dir.handle.sync_all().map_err(io_error)?;
            }
            if !dir.ids(MAX_RECORDS)?.is_empty() {
                return Err(CHANGED);
            }
            drop(dir);
            remove_empty(&graph.graph, kind);
        }
        drop(graph.graph);
        remove_empty(&graph._state, &self.lineage);
        Ok(())
    }
}

pub(crate) fn remove_empty(parent: &Directory, name: &str) {
    #[cfg(windows)]
    let _ = std::fs::remove_dir(parent.path.join(name));
    #[cfg(unix)]
    let _ = rustix::fs::unlinkat(&parent.handle, name, rustix::fs::AtFlags::REMOVEDIR);
}

fn retire_record(
    dir: &Directory,
    id: &str,
    prefix: &str,
    #[cfg(unix)] holding: Option<&Directory>,
) -> Result<()> {
    remove_checked(
        dir,
        format!("{id}.json"),
        SIZE,
        |raw| record_id(None, prefix, raw) == id,
        #[cfg(unix)]
        holding,
    )
}

/// Roll back a file installed by this operation only if its exact bytes
/// still match. Use the same handle checks as plaintext history retirement.
#[cfg(feature = "server")]
pub(crate) fn remove_copy(dir: &Directory, name: &str, digest: &[u8; 32]) -> Result<()> {
    #[cfg(unix)]
    let holding = ensure_child(dir, ".retiring")?;
    remove_checked(
        dir,
        name.to_owned(),
        ENVELOPE_SIZE,
        |raw| <[u8; 32]>::from(Sha256::digest(raw)) == *digest,
        #[cfg(unix)]
        Some(&holding),
    )?;
    #[cfg(unix)]
    {
        drop(holding);
        remove_empty(dir, ".retiring");
    }
    Ok(())
}

fn remove_checked(
    dir: &Directory,
    name: String,
    limit: usize,
    matches: impl FnOnce(&[u8]) -> bool,
    #[cfg(unix)] holding: Option<&Directory>,
) -> Result<()> {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        // Open the file itself for read+delete, denying concurrent rename,
        // deletion and writes until the validated handle is closed.
        let file = File::options()
            .access_mode(0x8001_0000)
            .share_mode(1)
            .custom_flags(0x0020_0000)
            .open(dir.path.join(&name))
            .map_err(io_error)?;
        if file.metadata().map_err(io_error)?.file_attributes() & 0x400 != 0 {
            return Err(UNSAFE);
        }
        file
    };
    #[cfg(unix)]
    let file = dir.file(OsStr::new(&name)).map_err(io_error)?;
    let meta = file.metadata().map_err(io_error)?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(UNSAFE);
    }
    let mut raw = Zeroizing::new(Vec::new());
    (&file)
        .take(limit as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(io_error)?;
    if raw.len() as u64 != meta.len() || !matches(&raw) {
        return Err(CHANGED);
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
        };
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: the live file handle and disposition buffer remain valid
        // for the synchronous call. The API takes the size in bytes.
        let ok = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                std::ptr::from_ref(&info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(UNSAFE);
        }
    }
    #[cfg(unix)]
    {
        use rustix::fs::{AtFlags, statat, unlinkat};
        use std::os::unix::fs::MetadataExt;
        let dir = if let Some(holding) = holding {
            #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
            rustix::fs::renameat_with(
                &dir.handle,
                name.as_str(),
                &holding.handle,
                name.as_str(),
                rustix::fs::RenameFlags::NOREPLACE,
            )
            .map_err(|e| io_error(e.into()))?;
            #[cfg(not(any(
                target_vendor = "apple",
                target_os = "linux",
                target_os = "android"
            )))]
            return Err(UNSAFE);
            holding
        } else {
            dir
        };
        let now = statat(&dir.handle, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|e| io_error(e.into()))?;
        if now.st_dev as u64 != meta.dev() || now.st_ino as u64 != meta.ino() {
            return Err(CHANGED);
        }
        unlinkat(&dir.handle, name.as_str(), AtFlags::empty()).map_err(|e| io_error(e.into()))?;
    }
    Ok(())
}
