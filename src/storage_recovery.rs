//! A checkpoint is local to one canonical path and one exact version on disk.
//! It never advances the Go history head. Only a normal commit does that.
use super::*;
use crate::recovery_file::{Journal, Lease};
use std::{borrow::Cow, collections::BTreeSet};
use vault::RECOVERY;

const CONFLICT: &str = "Файл изменился. Открыта версия с диска, прежние правки сохранены отдельно";
const INVALID: &str = "Не удалось проверить черновик. Открыта исходная версия";
const RETRY: &str = "Есть более свежий черновик. Откройте файл заново";
const CLEANUP: &str = "Изменения записаны. Не удалось убрать файл восстановления";
pub(super) struct Pending {
    journal: Journal,
    _lease: Lease,
    token: [u8; 32],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Checkpoint {
    Clean,
    Staged,
}

// Unlike the layout, this records only explicit changes of membership since
// the last disk commit. A recovered projection is already missing the deleted
// records, so keep its difference from disk until the next successful commit.
#[derive(Clone, Default)]
pub(super) struct Membership {
    removed: BTreeSet<String>,
    restored: BTreeSet<String>,
}

impl Membership {
    fn pending(store: &Store) -> Self {
        let mut delta = store.recovered_ids.as_deref().cloned().unwrap_or_default();
        for id in store.removed.difference(&store.saved_removed) {
            if !delta.restored.remove(id) {
                delta.removed.insert(id.clone());
            }
        }
        for id in store.saved_removed.difference(&store.removed) {
            if !delta.removed.remove(id) {
                delta.restored.insert(id.clone());
            }
        }
        delta
    }

    fn between(disk: &Store, draft: &Store) -> Result<Self> {
        let mut delta = Self::default();
        for id in disk.original.index.keys() {
            if !draft.original.index.contains_key(id) {
                delta.removed.insert(id.clone());
            } else if disk.protected(id) != draft.protected(id)
                || legacy_note::private(disk.note(id)?) != legacy_note::private(draft.note(id)?)
            {
                return Err(INVALID);
            }
        }
        for id in draft.original.index.keys() {
            if !disk.original.index.contains_key(id) {
                delta.restored.insert(id.clone());
            }
        }
        Ok(delta)
    }

    // Keep the 32 MiB payload allowance even for a very large undo. The
    // sorted, length-prefixed IDs and the visibility of each restored record
    // are checked independently of the full snapshot. This is a consistency
    // check. Encrypted projects seal the entire checkpoint as before.
    fn fingerprint(&self, draft: &Store) -> Result<Option<[u8; 32]>> {
        if self.removed.is_empty() && self.restored.is_empty() {
            return Ok(None);
        }
        let mut hash = Sha256::new();
        for id in &self.removed {
            hash.update([0]);
            hash.update((id.len() as u64).to_le_bytes());
            hash.update(id.as_bytes());
        }
        for id in &self.restored {
            let private = legacy_note::private(draft.note(id)?);
            hash.update([1, private as u8, draft.protected(id) as u8]);
            hash.update((id.len() as u64).to_le_bytes());
            hash.update(id.as_bytes());
        }
        Ok(Some(hash.finalize().into()))
    }
}

fn same_except(a: &Value, b: &Value, skip: &[&str]) -> bool {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return false;
    };
    a.iter()
        .all(|(k, v)| skip.contains(&k.as_str()) || b.get(k) == Some(v))
        && b.keys()
            .all(|k| skip.contains(&k.as_str()) || a.contains_key(k))
}

// A checkpoint may only touch the active space. In particular removing a
// note must never change a note with the same ID in another project.
fn same_context(disk: &Store, draft: &Store) -> bool {
    if disk.active() != draft.active()
        || disk.marker != draft.marker
        || disk.original.outer != draft.original.outer
    {
        return false;
    }
    let (a, b) = (&disk.original.document, &draft.original.document);
    // A changed route list is always an array, including deletion of
    // the final route. Old files with untouched extension data still open.
    if disk.original_space().get("routes") != draft.original_space().get("routes")
        && !draft.original_space()["routes"].is_array()
    {
        return false;
    }
    let mutable = &["notes", "areas", "mapInk", "routes"];
    if let Some(id) = disk.active() {
        same_except(a, b, &["spaces"])
            && same_except(&a["spaces"], &b["spaces"], &[id])
            && same_except(&a["spaces"][id], &b["spaces"][id], mutable)
    } else {
        same_except(a, b, mutable)
    }
}

// Keep the journal independent of unrelated pictures, drawings and data notes.
// Old title-only journals omit body and links. Link-only edits do not copy
// the whole ciphertext of an unchanged protected note into the journal.
#[derive(serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteChange<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    modified: u64,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    value: Option<Cow<'a, str>>,
    sealed: bool,
    // Older journals replaced only the ciphertext and still need the old
    // alias on replay. A new journal records the removal without its contents.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    migrated_label: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    links: Option<Cow<'a, [Value]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    excerpt: Option<excerpt::Change>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    metric: Option<metrics::Change>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stamps: Option<Vec<(usize, String)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    body: Option<BlockEdit<'a>>,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    data: Option<data::Change<'a>>,
}

// Only the changed span is written on every keystroke. A line above or below
// a large pasted image must not write that image to the journal. Both indices
// refer to the committed body identified by the journal's exact disk digest.
#[derive(serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockEdit<'a> {
    start: usize,
    end: usize,
    insert: Cow<'a, [Value]>,
    // On a canvas the changed span refers to elements, not the empty
    // note body. Store the paper and other board fields separately.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    board: Option<Value>,
}

fn blocks(note: &Value) -> &[Value] {
    let items = if note["type"] == "canvas" {
        &note["board"]["elements"]
    } else {
        &note["body"]
    };
    items.as_array().map(Vec::as_slice).unwrap_or_default()
}

impl<'a> BlockEdit<'a> {
    fn between(base: &Value, current: &'a Value) -> Option<Self> {
        let (old, new) = (blocks(base), blocks(current));
        let (start, suffix) = editor::common_edges(old, new);
        let board_fields = |note: &Value| {
            note["board"].as_object().map(|o| {
                Value::Object(
                    o.iter()
                        .filter(|(k, _)| *k != "elements")
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                )
            })
        };
        let canvas = current["type"] == "canvas";
        if start == old.len()
            && start == new.len()
            && (!canvas || board_fields(base) == board_fields(current))
            && ["bodyVersion", "tags", "plain", "weight"]
                .iter()
                .all(|k| base.get(*k) == current.get(*k))
        {
            return None;
        }
        Some(Self {
            start,
            end: old.len() - suffix,
            insert: (&new[start..new.len() - suffix]).into(),
            board: if canvas { board_fields(current) } else { None },
        })
    }

    fn apply(self, base: &Value, title: &str) -> Result<Value> {
        let body = blocks(base);
        if self.start > self.end || self.end > body.len() {
            return Err(INVALID);
        }
        let updated = body[..self.start]
            .iter()
            .cloned()
            .chain(self.insert.into_owned())
            .chain(body[self.end..].iter().cloned())
            .collect();
        match self.board {
            Some(mut board) if board.is_object() && base["type"] == "canvas" => {
                board["elements"] = Value::Array(updated);
                editor::updated_canvas(base, title, board)
            }
            None if base["type"] == "quick" => editor::updated_quick(base, title, updated),
            None if base["type"] != "canvas" => {
                editor::updated(base, title, Some(Cow::Owned(updated)))
            }
            _ => Err(INVALID),
        }
    }
}

impl Store {
    /// Flush before a switch, lock, close or explicit save. The checkpoint
    /// stays intact if creating the immutable revision subsequently fails.
    pub fn flush(&mut self, layout: &Layout) -> Result<Archive> {
        if self.checkpoint(layout)? == Checkpoint::Clean {
            self.ensure_current()?;
            return Ok(None);
        }
        self.save(layout)
    }

    pub fn recovered(&self) -> bool {
        self.recovered
    }
    pub fn recovery_warning(&self) -> Option<&'static str> {
        self.recovery_warning
    }

    fn binding(&self) -> Result<String> {
        let hash = Sha256::new()
            .chain_update(self.identity()?.as_os_str().as_encoded_bytes())
            .chain_update(self.digest)
            .finalize();
        Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
    }

    fn recovery_data(&self, layout: &Layout) -> Result<Zeroizing<Vec<u8>>> {
        let mut bytes = Zeroizing::new(Vec::new());
        let changed = self.edits.iter().filter(|(index, n)| {
            !self
                .saved_edits
                .get(index)
                .is_some_and(|s| Arc::ptr_eq(s, n))
                && !n["id"].as_str().is_some_and(|id| self.removed.contains(id))
        });
        if !self.recovered
            && self.removed == self.saved_removed
            && self
                .saved_layout
                .as_deref()
                .unwrap_or(&self.original.layout)
                == layout
            // Removing and restoring a link can leave an old, untouched
            // source record with no timestamp. Preserve it in a full copy.
            && changed.clone().all(|(_, n)| n["modified"].is_u64())
        {
            let changes = changed
                .map(|(&index, n)| {
                    let sealed = legacy_note::private(n);
                    let base = self
                        .saved_edits
                        .get(&index)
                        .map(Arc::as_ref)
                        .unwrap_or_else(|| self.original_note(index));
                    let is_data = !sealed && n["type"] == "data";
                    let data = if is_data {
                        data::Change::between(base, n)
                    } else {
                        None
                    };
                    let body = if sealed || is_data {
                        None
                    } else {
                        BlockEdit::between(base, n)
                    };
                    let stamps = body
                        .as_ref()
                        .and_then(|b| metrics::stamps(base, n, b.start, b.end, &b.insert));
                    let body = if stamps.is_some() { None } else { body };
                    let field = if sealed { "sealed" } else { "title" };
                    let value =
                        if body.is_some() || data.is_some() || n.get(field) != base.get(field) {
                            Some(n[field].as_str().ok_or(BAD_NOTE)?.into())
                        } else {
                            None
                        };
                    let links = if n.get("links") != base.get("links") {
                        Some(n["links"].as_array().ok_or(BAD_NOTE)?.as_slice().into())
                    } else {
                        None
                    };
                    Ok(NoteChange {
                        id: n["id"].as_str().ok_or(BAD_NOTE)?.into(),
                        modified: n["modified"].as_u64().ok_or(BAD_NOTE)?,
                        value,
                        sealed,
                        migrated_label: sealed
                            && base.get("mapLabel").is_some()
                            && n.get("mapLabel").is_none(),
                        links,
                        excerpt: excerpt::Change::between(base, n),
                        metric: metrics::Change::between(base, n),
                        stamps,
                        body,
                        data,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            // Keep route-only edits independent of the size of attachments.
            // Kind 1 stays byte-compatible with the existing note journal.
            if let Some(areas) = self.metrics.area_changes() {
                bytes.push(5);
                serde_json::to_writer(&mut *bytes, &(changes, self.changed_routes(), areas))
                    .map_err(|_| BAD)?;
            } else if let Some(routes) = self.changed_routes() {
                bytes.push(4);
                serde_json::to_writer(&mut *bytes, &(changes, routes)).map_err(|_| BAD)?;
            } else {
                bytes.push(1);
                serde_json::to_writer(&mut *bytes, &changes).map_err(|_| BAD)?;
            }
        } else {
            // Map edits can span all folders, links and groups. Preserve the
            // Go representation including unknown fields and wrapper metadata.
            let raw = self.materialize(layout, false, None)?;
            if let Some(ids) = Membership::pending(self).fingerprint(self)? {
                bytes.push(3);
                bytes.extend_from_slice(&ids);
            } else {
                bytes.push(2);
            }
            if self.encrypted() {
                bytes.extend_from_slice(raw.as_bytes());
            } else {
                bytes.extend_from_slice(self.encode(&raw, None)?.as_bytes());
            }
        }
        let header = if bytes[0] == 3 { 33 } else { 1 };
        if bytes.len() > legacy_history::SIZE + header {
            return Err(LARGE);
        }
        if let Some(key) = &self.key {
            return Ok(Zeroizing::new(
                key.seal(RECOVERY, &self.binding()?, &bytes)?.into_bytes(),
            ));
        }
        Ok(bytes)
    }

    fn restore(&self, bytes: &[u8], disk: &[u8]) -> Result<OpenFile> {
        let clear;
        let bytes = if let Some(key) = self.key.as_ref() {
            clear = Envelope::parse(bytes, RECOVERY)?.open(key, &self.binding()?)?;
            clear.as_slice()
        } else {
            bytes
        };
        let (&kind, data) = bytes.split_first().ok_or(INVALID)?;
        let (expected, data) = if kind == 3 {
            let (ids, data) = data.split_first_chunk::<32>().ok_or(INVALID)?;
            (Some(*ids), data)
        } else {
            (None, data)
        };
        if data.len() > legacy_history::SIZE {
            return Err(LARGE);
        }
        let payload;
        let restored = match kind {
            1 | 4 | 5 => {
                let mut next = self.clone();
                let edits: Vec<NoteChange> = if kind == 5 {
                    let (changes, routes, areas): (
                        Vec<NoteChange>,
                        Option<Vec<Value>>,
                        metrics::AreaChanges,
                    ) = serde_json::from_slice(data).map_err(|_| INVALID)?;
                    next.route_rows = routes.map(Arc::new);
                    next.metrics.recover_areas(areas)?;
                    changes
                } else if kind == 4 {
                    let (changes, routes): (Vec<NoteChange>, Vec<Value>) =
                        serde_json::from_slice(data).map_err(|_| INVALID)?;
                    next.route_rows = Some(Arc::new(routes));
                    changes
                } else {
                    serde_json::from_slice(data).map_err(|_| INVALID)?
                };
                for edit in edits {
                    let previous = self.note(&edit.id)?;
                    if edit.sealed != legacy_note::private(previous) {
                        return Err(INVALID);
                    }
                    if edit.migrated_label
                        && (!edit.sealed
                            || previous.get("mapLabel").is_none()
                            || edit
                                .value
                                .as_deref()
                                .is_none_or(|s| previous["sealed"] == s))
                    {
                        return Err(INVALID);
                    }
                    if edit.data.is_some()
                        && (edit.sealed
                            || edit.body.is_some()
                            || edit.value.is_none()
                            || edit.stamps.is_some())
                    {
                        return Err(INVALID);
                    }
                    let mut n = match edit.value {
                        None if edit.body.is_none() => previous.clone(),
                        None => return Err(INVALID),
                        Some(value) if edit.sealed => {
                            if edit.body.is_some() {
                                return Err(INVALID);
                            }
                            Envelope::parse(value.as_bytes(), NOTE)?;
                            with_ciphertext(previous, value.into_owned(), edit.migrated_label)?
                        }
                        Some(value) => {
                            check_edited_title(previous, &value)?;
                            match (edit.body, edit.data) {
                                (Some(delta), None) => delta.apply(previous, &value)?,
                                (None, Some(data)) => data.apply(previous, &value)?,
                                (None, None) => editor::updated(previous, &value, None)?,
                                _ => return Err(INVALID),
                            }
                        }
                    };
                    if let Some(links) = edit.links {
                        if !links.iter().all(Value::is_string) {
                            return Err(INVALID);
                        }
                        n["links"] = Value::Array(links.into_owned());
                    }
                    if let Some(change) = edit.excerpt {
                        change.apply(&mut n).map_err(|_| INVALID)?;
                    }
                    if let Some(change) = edit.metric {
                        change.apply(&mut n).map_err(|_| INVALID)?;
                    }
                    if let Some(stamps) = edit.stamps {
                        metrics::restore_stamps(&mut n, stamps).map_err(|_| INVALID)?;
                    }
                    n["modified"] = edit.modified.into();
                    Arc::make_mut(&mut next.edits)
                        .insert(self.original.index[edit.id.as_ref()], Arc::new(n));
                }
                let raw = next.materialize(&next.original.layout, false, None)?;
                payload = if self.encrypted() {
                    raw
                } else {
                    next.encode(&raw, None)?
                };
                payload.as_bytes()
            }
            2 | 3 => data,
            _ => return Err(INVALID),
        };
        let scope = self
            .encrypted()
            .then_some(if self.library() { PROJECT } else { SPACE });
        let mut file = Self::project(self.path.clone(), disk, restored, scope, self.key.clone())?;
        if !same_context(self, &file.store) {
            return Err(INVALID);
        }
        file.store
            .validate_notes(&file.store.original.document, None)?;
        let delta = Membership::between(self, &file.store)?;
        // Legacy snapshots (1 and 2) must still have exactly the disk IDs.
        if delta.fingerprint(&file.store)? != expected {
            return Err(INVALID);
        }
        if expected.is_some() {
            file.store.recovered_ids = Some(Arc::new(delta));
        }
        Ok(file)
    }

    /// Keep a lease from the first checkpoint until publication or window
    /// teardown. Another live editor's checkpoint is never replayed.
    pub fn checkpoint(&self, layout: &Layout) -> Result<Checkpoint> {
        if !self.changed(layout) {
            self.discard_checkpoint()?;
            return Ok(Checkpoint::Clean);
        }
        let bytes = self.recovery_data(layout)?;
        let mut owner = self.journal.lock().map_err(|_| BAD)?;
        if let Some(pending) = owner.as_mut() {
            pending.token = pending
                .journal
                .put(self.digest, &bytes, Some(pending.token))?;
        } else {
            let journal = Journal::new(&self.path)?;
            let lease = journal.try_lease()?;
            self.ensure_current()?;
            self.clear_stale(&journal)?;
            let token = journal.put(self.digest, &bytes, None)?;
            *owner = Some(Pending {
                journal,
                _lease: lease,
                token,
            });
        }
        Ok(Checkpoint::Staged)
    }

    fn clear_stale(&self, journal: &Journal) -> Result<()> {
        if let Some(token) = self.rejected_checkpoint
            && journal.exists()?
        {
            return journal.preserve(token);
        }
        if let Some(other) = journal.load()? {
            if other.base == self.digest {
                return Err(RETRY);
            }
            journal.preserve(other.token)?;
        }
        Ok(())
    }

    pub fn discard_checkpoint(&self) -> Result<()> {
        let mut owner = self.journal.lock().map_err(|_| BAD)?;
        if let Some(p) = owner.as_ref() {
            p.journal.remove(p.token)?;
        }
        *owner = None;
        Ok(())
    }

    pub(super) fn publish(&self, output: &[u8]) -> Result<Option<&'static str>> {
        self.publish_from(output, self.digest, None, || Ok(()))
    }

    // Only sync can advance from a different, authenticated disk head. A
    // pending journal is still bound to the local editor's original digest.
    pub(super) fn pending_token(&self) -> Result<Option<[u8; 32]>> {
        Ok(self
            .journal
            .lock()
            .map_err(|_| BAD)?
            .as_ref()
            .map(|p| p.token))
    }
    pub(super) fn publish_from(
        &self,
        output: &[u8],
        disk: [u8; 32],
        expected: Option<Option<[u8; 32]>>,
        stage: impl FnOnce() -> Result<()>,
    ) -> Result<Option<&'static str>> {
        self.publish_checked(output, disk, expected, stage, &|| Ok(()))
    }
    pub(super) fn publish_checked(
        &self,
        output: &[u8],
        disk: [u8; 32],
        expected: Option<Option<[u8; 32]>>,
        stage: impl FnOnce() -> Result<()>,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<Option<&'static str>> {
        check()?;
        let mut owner = self.journal.lock().map_err(|_| BAD)?;
        if expected.is_some_and(|t| t != owner.as_ref().map(|p| p.token)) {
            return Err(RETRY);
        }
        let _lease;
        if let Some(pending) = owner.as_ref() {
            if !pending
                .journal
                .load()?
                .is_some_and(|r| r.token == pending.token && r.base == self.digest)
            {
                return Err(RETRY);
            }
        } else {
            let journal = Journal::new(&self.path)?;
            _lease = journal.try_lease()?;
            let mut observed = self.clone();
            observed.digest = disk;
            observed.ensure_current()?;
            if self.digest != disk && journal.exists()? {
                return Err(RETRY);
            }
            self.clear_stale(&journal)?;
        }
        stage()?;
        atomic_file::write_checked(
            &self.path,
            output,
            Some(disk),
            crate::legacy_history::ENVELOPE_SIZE,
            check,
        )?;
        // Never repeat a successful publication just because cleanup failed.
        Ok(owner
            .take()
            .and_then(|p| p.journal.remove(p.token).err().map(|_| CLEANUP)))
    }

    /// Carry forward the disk revision, not the whole background snapshot.
    /// A rename made while this snapshot was saving must stay in the queue.
    pub fn acknowledge(&mut self, saved: Self) -> Result<()> {
        if !Arc::ptr_eq(&self.original, &saved.original) || saved.has_pending_changes() {
            return Err(legacy_history::CHANGED);
        }
        self.pending_repairs = false;
        self.saved_route_rows = saved.saved_route_rows;
        self.metrics.acknowledge(saved.metrics);
        self.pending = !Arc::ptr_eq(&self.edits, &saved.edits)
            || self.removed != saved.saved_removed
            || self.changed_routes().is_some()
            || self.metrics.area_changes().is_some();
        self.digest = saved.digest;
        self.saved_bytes = saved.saved_bytes;
        self.marker = saved.marker;
        self.saved_layout = saved.saved_layout;
        self.saved_edits = saved.saved_edits;
        self.saved_removed = saved.saved_removed;
        self.recovered = false;
        self.recovered_ids = None;
        self.rejected_checkpoint = None;
        self.recovery_warning = saved.recovery_warning;
        Ok(())
    }
}

impl OpenFile {
    // Authenticate the original document before inspecting recovery data.
    // Failed authentication never consumes a checkpoint.
    pub(super) fn resume(mut self, disk: &[u8]) -> Self {
        match self.try_resume(disk) {
            Ok(Some(file)) => file,
            Ok(None) => self,
            Err(warning) => {
                self.store.recovery_warning = Some(warning);
                self
            }
        }
    }

    fn try_resume(&mut self, disk: &[u8]) -> Result<Option<Self>> {
        let journal = Journal::new(&self.store.path)?;
        if !journal.exists()? {
            return Ok(None);
        }
        let lease = journal.try_lease()?;
        let Some(record) = journal.load_for_recovery(&mut self.store.rejected_checkpoint)? else {
            return Ok(None);
        };
        if record.base != self.store.digest {
            return Err(CONFLICT);
        }
        let mut file = self.store.restore(&record.bytes, disk).map_err(|_| {
            self.store.rejected_checkpoint = Some(record.token);
            INVALID
        })?;
        self.store.ensure_current()?;
        file.store.recovered = true;
        file.store.pending = true;
        *file.store.journal.lock().map_err(|_| BAD)? = Some(Pending {
            journal,
            _lease: lease,
            token: record.token,
        });
        Ok(Some(file))
    }
}
// In-memory form, kept only while the UI is locked. No document or key
// travels with the form. A file encrypted by Videron also protects the draft.
pub struct PausedNote {
    active: Option<String>,
    sealed: bool,
    payload: Zeroizing<Vec<u8>>,
}
impl Store {
    pub fn pause_note(&self, folder: &str, title: &str, text: &str) -> Result<PausedNote> {
        let raw = Zeroizing::new(serde_json::to_vec(&(folder, title, text)).map_err(|_| BAD)?);
        let payload = match self.key.as_deref() {
            Some(key) => Zeroizing::new(key.seal(RECOVERY, "note-form", &raw)?.into_bytes()),
            None => raw,
        };
        Ok(PausedNote {
            active: self.active().map(str::to_owned),
            sealed: self.encrypted(),
            payload,
        })
    }
    pub fn resume_note_form(&self, draft: &PausedNote) -> Result<(String, String, String)> {
        if draft.active.as_deref() != self.active() || draft.sealed != self.encrypted() {
            return Err(legacy_history::CHANGED);
        }
        let raw;
        let bytes = if let Some(key) = self.key.as_deref() {
            raw = Envelope::parse(&draft.payload, RECOVERY)?.open(key, "note-form")?;
            raw.as_slice()
        } else {
            draft.payload.as_slice()
        };
        serde_json::from_slice(bytes).map_err(|_| BAD)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_map_label_moves_on_body_edit_and_stays_private_after_recovery() {
        const PASSWORD: &str = "document-fixture-only";
        const TITLE: &str = "Editor title";
        const ALIAS: &str = "Old map alias";
        const EXTENSION: &str = "Private extension";
        const PRIOR: &str = "Earlier protected alias";
        const BODY: &str = "Edited paragraph";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let mut wrapper = crate::locked_note::protect(
            &json!({
                "id":"a","title":TITLE,"body":[],"links":[],"tags":[],
                "mapLabel":EXTENSION,"legacyMapLabel":PRIOR
            }),
            PASSWORD,
        )
        .unwrap();
        wrapper["mapLabel"] = ALIAS.into();
        let disk = serde_json::to_vec(&json!({"areas":[],"notes":[wrapper]})).unwrap();
        std::fs::write(&path, &disk).unwrap();
        let mut file = Store::open(&path, None).unwrap();
        let layout = Layout::capture(&file.file.maps);

        // A pre-migration journal can contain a ciphertext replacement without
        // ever moving the old public label. Replaying one must keep that label.
        let journal = |edit: &Value| {
            let mut raw = vec![1];
            serde_json::to_writer(&mut raw, &[edit]).unwrap();
            raw
        };
        let mut old = json!({"id":"a","sealed":true,"modified":1,"value":wrapper["sealed"]});
        let replay = file.store.restore(&journal(&old), &disk).unwrap();
        assert_eq!(replay.store.note("a").unwrap()["mapLabel"], ALIAS);
        old["migrated_label"] = true.into();
        assert!(file.store.restore(&journal(&old), &disk).is_err());

        let mut private = file.store.unlock("a", PASSWORD).unwrap();
        let body = [json!({"type":"paragraph","runs":[{"text":BODY}]})];
        assert!(
            file.store
                .edit_private_note(&mut private, "bad\ntitle", &body)
                .is_err()
        );
        assert_eq!(file.store.note("a").unwrap(), &wrapper);
        assert!(!file.store.changed(&layout));
        file.store
            .edit_private_note(&mut private, TITLE, &body)
            .unwrap();
        assert!(file.store.note("a").unwrap().get("mapLabel").is_none());
        assert_eq!(private.record["legacyMapLabel"], PRIOR);
        assert_eq!(private.record["legacyMapLabel2"], ALIAS);
        assert_eq!(private.record["mapLabel"], EXTENSION);
        let check_private = |raw: &[u8]| {
            let text = String::from_utf8_lossy(raw);
            for value in [TITLE, ALIAS, EXTENSION, PRIOR, BODY] {
                assert!(!text.contains(value));
            }
        };
        let draft = file.store.recovery_data(&layout).unwrap();
        assert_eq!(draft[0], 1);
        check_private(&draft);
        file.store.checkpoint(&layout).unwrap();
        drop((file, private));
        assert_eq!(std::fs::read(&path).unwrap(), disk);
        let mut restored = Store::open(&path, None).unwrap();
        assert!(restored.store.recovered());
        assert!(restored.store.note("a").unwrap().get("mapLabel").is_none());
        restored.store.flush(&layout).unwrap();
        check_private(&std::fs::read(&path).unwrap());
        let reopened = Store::open(&path, None).unwrap();
        let saved = reopened.store.unlock("a", PASSWORD).unwrap();
        assert_eq!(saved.title(), TITLE);
        assert_eq!(saved.record["body"][0], body[0]);
        assert_eq!(saved.record["mapLabel"], EXTENSION);
        assert_eq!(saved.record["legacyMapLabel"], PRIOR);
        assert_eq!(saved.record["legacyMapLabel2"], ALIAS);
    }

    #[test]
    fn only_a_declared_change_to_the_active_space_can_change_membership() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let mut doc = json!({"version":3,"active":"personal","spaces":{
            "personal":{"areas":[],"notes":[{"id":"a"},{"id":"b"}]},
            "other":{"areas":[],"notes":[{"id":"b","title":"other"}]}
        }});
        let disk = serde_json::to_vec(&doc).unwrap();
        std::fs::write(&path, &disk).unwrap();
        let mut file = Store::open(&path, None).unwrap();
        let snapshot = |prefix: &[u8], doc: &Value| {
            let mut out = prefix.to_vec();
            serde_json::to_writer(&mut out, doc).unwrap();
            out
        };
        assert!(file.store.restore(&snapshot(&[2], &doc), &disk).is_ok());
        file.file
            .board
            .delete_notes(&mut file.file.maps, 0, &["b".into()], &mut file.store)
            .unwrap();
        let bytes = file
            .store
            .recovery_data(&Layout::capture(&file.file.maps))
            .unwrap();
        assert_eq!(bytes[0], 3);
        let original = Store::open(&path, None).unwrap().store;
        assert!(original.restore(&bytes, &disk).is_ok());
        doc["spaces"]["personal"]["notes"] = json!([{"id":"a"}]);
        assert!(original.restore(&snapshot(&[2], &doc), &disk).is_err());
        assert!(original.restore(&bytes[..22], &disk).is_err());
        let header = &bytes[..33];
        doc["spaces"]["personal"]["notes"] = json!([{"id":"b"}]);
        assert!(original.restore(&snapshot(header, &doc), &disk).is_err());
        doc["spaces"]["personal"]["notes"] = json!([{"id":"a","type":"credentials"}]);
        assert!(original.restore(&snapshot(header, &doc), &disk).is_err());
        doc["spaces"]["personal"]["notes"] = json!([{"id":"a"}]);
        doc["spaces"]["other"]["notes"] = json!([]);
        assert!(original.restore(&snapshot(header, &doc), &disk).is_err());
    }
}
