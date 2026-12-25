//! Reconcile the immutable Go revision graph transported by a folder provider.
//! The working file is a pointer, not a last-writer-wins authority. Preparing a
//! merge runs off the UI thread, applying it requires the same document epoch.
use super::*;
use crate::{
    history_write::Snapshot,
    legacy_history::{CHANGED, INVALID, Marker, valid_id},
    profile::Profile,
};
use std::borrow::Cow;
use std::time::SystemTime;

mod compare;
pub(crate) mod preview;
pub use compare::{Comparison, Difference, Fragment};

#[cfg(test)]
mod deferred;
#[cfg(test)]
mod phases;

const IDENTITY: &str = "В папке другое пространство или изменён пароль. Проверьте рабочую копию";
const RETRY: &str = "Версии изменились. Сверьте папку ещё раз";
const DEFERRED: &str = "deferred-sync.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderStamp {
    written: SystemTime,
    size: u64,
    revisions: Option<SystemTime>,
}

#[derive(Clone, Default)]
pub struct SharedChoices {
    token: [u8; 32],
    // Only the confirmed prefix participates in a merge. The tail holds
    // radio selections for revisiting this exact pair of revisions.
    trail: Vec<Decision>,
    cursor: usize,
}

#[derive(Clone)]
struct Decision {
    key: String,
    remote: bool,
    deletes: bool,
}
#[derive(Clone)]
pub struct SharedConflict {
    pub key: String,
    pub(crate) preview: Option<preview::LockedVersions>,
    incoming: String,
    /// Borrowed labels belong to the interface. Owned text belongs to the
    /// user, even when a note literally says "Удалено".
    pub local: Cow<'static, str>,
    pub remote: Cow<'static, str>,
    pub comparison: Comparison,
    pub choices: SharedChoices,
    pub count: usize,
}
impl SharedConflict {
    pub fn incoming_revision(&self) -> &str {
        &self.incoming
    }

    pub fn same_step(&self, other: &Self) -> bool {
        self.choices.token == other.choices.token
            && self.position() == other.position()
            && self.key == other.key
    }

    pub fn position(&self) -> usize {
        self.choices.cursor
    }

    pub fn selected(&self) -> Option<bool> {
        self.choices
            .trail
            .get(self.position())
            .filter(|choice| choice.key == self.key)
            .map(|choice| choice.remote)
    }

    pub fn select(&mut self, remote: bool) {
        let deleted = self.comparison.deleted[remote as usize];
        self.choices.mark(&self.key, remote, deleted)
    }

    /// The trail may contain a saved tail after going back. Only decisions
    /// through the currently selected item can enter this confirmation.
    pub fn deletion_count(&self) -> usize {
        self.choices.trail[..self.position()]
            .iter()
            .filter(|choice| choice.deletes)
            .count()
            + usize::from(
                self.selected()
                    .is_some_and(|remote| self.comparison.deleted[remote as usize]),
            )
    }

    pub fn previous(&self) -> Option<SharedChoices> {
        let cursor = self.position().checked_sub(1)?;
        Some(SharedChoices {
            cursor,
            ..self.choices.clone()
        })
    }

    pub fn choose(&self, remote: bool) -> SharedChoices {
        let mut next = self.choices.clone();
        next.mark(&self.key, remote, self.comparison.deleted[remote as usize]);
        next.cursor += 1;
        next
    }
}
impl SharedChoices {
    fn mark(&mut self, key: &str, remote: bool, deletes: bool) {
        if let Some(choice) = self.trail.get_mut(self.cursor)
            && choice.key == key
        {
            choice.remote = remote;
            choice.deletes = deletes;
            return;
        }
        self.trail.truncate(self.cursor);
        self.trail.push(Decision {
            key: key.to_owned(),
            remote,
            deletes,
        });
    }
}
pub enum SharedUpdate {
    Current,
    Conflict(SharedConflict),
    Applied(Box<OpenFile>),
}
pub enum FolderPlan {
    Current,
    Conflict(SharedConflict),
    Ready(Box<FolderCommit>),
}

pub struct FolderCommit {
    source: Store,
    disk: [u8; 32],
    pending: Option<[u8; 32]>,
    records: Vec<Snapshot>,
    bytes: Zeroizing<String>,
    opened: Box<OpenFile>,
}
impl FolderCommit {
    /// Navigation may change while this plan is being computed. Compare the
    /// currently displayed note just before applying an automatic update.
    pub fn changes_note(&self, id: &str) -> bool {
        self.source.note(id).ok() != self.opened.store.note(id).ok()
    }

    pub fn commit(mut self) -> Result<Box<OpenFile>> {
        let store = &self.source;
        if canonical_path(store.path())? != store.identity()?
            || <[u8; 32]>::from(Sha256::digest(atomic_file::read(store.path())?)) != self.disk
        {
            return Err(CHANGED);
        }
        if self.pending != store.pending_token()? {
            return Err(RETRY);
        }
        if self.opened.store.digest != self.disk
            || !self.records.is_empty()
            || self.pending.is_some()
        {
            self.opened.store.recovery_warning =
                store.publish_from(self.bytes.as_bytes(), self.disk, Some(self.pending), || {
                    for snapshot in &self.records {
                        snapshot.publish(store.path(), store.key.as_deref())?;
                    }
                    Ok(())
                })?;
        }
        Ok(self.opened)
    }
}

fn stamp(value: &mut Value, lineage: &str, head: &str, parents: &[String]) {
    let mut marker = json!({"lineage":lineage,"head":head});
    if !parents.is_empty() {
        marker["parents"] = json!(parents);
    }
    value[MARKER] = marker;
}
fn without_marker(mut value: Value) -> Result<Value> {
    value.as_object_mut().ok_or(BAD)?.shift_remove(MARKER);
    Ok(value)
}
fn serialize(value: &Value) -> Result<Zeroizing<String>> {
    serde_json::to_string(value)
        .map(Zeroizing::new)
        .map_err(|_| BAD)
}

impl Store {
    // The local profile stores only an opaque file/space key and the incoming
    // revision ID. Never serialize SharedChoices, a preview, or conflict keys.
    fn deferred_key(&self) -> Option<(String, String)> {
        let lineage = self.lineage().filter(|id| valid_id(id))?;
        Some((
            camera::file_id(self.identity().ok()?),
            camera::digest(format!("{lineage}:{}", self.active().unwrap_or_default())),
        ))
    }

    pub fn deferred_revision(&self, profile: &Profile) -> Option<String> {
        let (file, space) = self.deferred_key()?;
        profile
            .view_data(DEFERRED, &file, &space)
            .filter(|tip| valid_id(tip))
    }

    pub fn save_deferred_revision(&self, profile: &Profile, tip: Option<&str>) -> Result<()> {
        if tip.is_some_and(|id| !valid_id(id)) {
            return Err(INVALID);
        }
        let (file, space) = self.deferred_key().ok_or(IDENTITY)?;
        CameraWrite::new(profile, DEFERRED, file, space, tip.map(str::to_owned)).finish()
    }

    pub fn same_snapshot(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.original, &other.original)
            && self.digest == other.digest
            && Arc::ptr_eq(&self.edits, &other.edits)
            && Arc::ptr_eq(&self.removed, &other.removed)
            && self.routes_revision == other.routes_revision
            && self.metrics_revision() == other.metrics_revision()
    }
    pub fn can_start_history(&self) -> bool {
        !self.library()
            && self.marker.is_none()
            && self.path.file_name().is_some_and(|s| s == "Videron.space")
    }

    /// An old portable space is deliberately detached. Never silently join it
    /// to another archive just because the folder contains a .videron-sync.
    pub fn start_history(&self, layout: &Layout) -> Result<FolderPlan> {
        if !self.can_start_history() {
            return Err(IDENTITY);
        }
        self.ensure_current()?;
        let pending = self.pending_token()?;
        // Go upgrades an unstamped legacy file from its original on-disk
        // bytes. Two offline replicas must choose the same graph even before
        // either can see the other. New workspaces already have a random ID.
        let lineage: String = self.digest.iter().map(|b| format!("{b:02x}")).collect();
        let mut value = parse(self.materialize(layout, false, None)?.as_bytes())?;
        value[MARKER] = json!({"lineage":lineage});
        let root = Snapshot::from_payload(&serialize(&value)?, self.key.as_deref(), None)?;
        stamp(&mut value, &lineage, &root.head, &[]);
        let raw = serialize(&value)?;
        let bytes = self.encode(&raw, self.key.as_deref())?;
        self.ready_history(self.digest, pending, vec![root], raw, bytes)
    }

    pub fn shared_folder(&self) -> bool {
        self.lineage().is_some_and(valid_id)
    }
    /// The common idle path only touches two metadata entries. The UI also
    /// forces an occasional complete pass for preserved or coarse timestamps.
    pub fn folder_stamp(&self) -> Result<Option<FolderStamp>> {
        let Some(lineage) = self.lineage() else {
            return Ok(None);
        };
        if !valid_id(lineage) {
            return Err(INVALID);
        }
        let meta = std::fs::symlink_metadata(self.path()).map_err(|_| legacy_history::MISSING)?;
        if !meta.is_file() {
            return Err(legacy_history::UNSAFE);
        }
        let dir = self
            .path
            .parent()
            .ok_or(BAD)?
            .join(".videron-sync")
            .join(lineage)
            .join("revisions");
        let revisions = match std::fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() => Some(m.modified().map_err(|_| BAD)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            _ => return Err(legacy_history::UNSAFE),
        };
        Ok(Some(FolderStamp {
            written: meta.modified().map_err(|_| BAD)?,
            size: meta.len(),
            revisions,
        }))
    }

    pub fn sync_folder(
        &self,
        layout: &Layout,
        choices: Option<&SharedChoices>,
    ) -> Result<SharedUpdate> {
        Ok(match self.plan_folder(layout, choices)? {
            FolderPlan::Current => SharedUpdate::Current,
            FolderPlan::Conflict(c) => SharedUpdate::Conflict(c),
            FolderPlan::Ready(p) => SharedUpdate::Applied(p.commit()?),
        })
    }

    // Only the marker in the actual working file is accepted. A different
    // lineage, protection mode, wrapper extension or forged head aborts sync.
    fn observed_head(&self, disk: &[u8], lineage: &str) -> Result<String> {
        let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(disk);
        let clear;
        let mut space = if let Some(key) = self.key.as_deref() {
            clear = Envelope::parse(bytes, SPACE)?
                .open(key, "")
                .map_err(|_| IDENTITY)?;
            parse(&clear)?
        } else {
            parse(bytes)?
        };
        if let Some(outer) = &self.original.outer {
            let inner = space["space"].take();
            if &space != outer {
                return Err(IDENTITY);
            }
            space = inner;
        }
        let meta: Marker = serde_json::from_value(space[MARKER].clone()).map_err(|_| IDENTITY)?;
        if meta.lineage != lineage {
            return Err(IDENTITY);
        }
        let snapshot = Snapshot::from_payload(&serialize(&space)?, self.key.as_deref(), None)?;
        if !meta.head.is_empty() && snapshot.head != meta.head {
            return Err(CHANGED);
        }
        Ok(snapshot.head)
    }

    pub fn plan_folder(
        &self,
        layout: &Layout,
        choices: Option<&SharedChoices>,
    ) -> Result<FolderPlan> {
        self.plan_comparison(layout, choices, false, None)
    }

    /// A parked choice is never a request to commit. Rebuild the comparison
    /// from the verified graph, discarding the trail on a different pair.
    pub fn resume_folder(
        &self,
        layout: &Layout,
        draft: Option<&SharedChoices>,
        deferred: Option<&str>,
    ) -> Result<FolderPlan> {
        self.plan_comparison(layout, draft, true, deferred)
    }

    fn plan_comparison(
        &self,
        layout: &Layout,
        choices: Option<&SharedChoices>,
        resume: bool,
        deferred: Option<&str>,
    ) -> Result<FolderPlan> {
        let Some(lineage) = self.lineage() else {
            return Ok(FolderPlan::Current);
        };
        if !valid_id(lineage) || canonical_path(&self.path)? != self.identity()? {
            return Err(IDENTITY);
        }
        let pending = self.pending_token()?;
        let disk = atomic_file::read(self.path())?;
        let digest: [u8; 32] = Sha256::digest(&disk).into();
        let marker: Marker =
            serde_json::from_value(self.marker.clone().ok_or(BAD)?).map_err(|_| INVALID)?;
        let key = self.key.as_deref();
        let initial = marker.head.is_empty();
        let head = if initial {
            // A just-created Go space has a lineage but no revision yet. Its
            // deterministic root is safe to share with a concurrent first edit.
            let root = Snapshot::from_payload(&serialize(&self.original.document)?, key, None)?;
            let other = if self.digest != digest {
                Some(self.observed_head(&disk, lineage)?)
            } else {
                None
            };
            if other.is_some() && self.recovered {
                return Err(CHANGED);
            }
            root.publish(self.path(), key)?;
            root.head
        } else {
            marker.head
        };
        let observed = if self.digest == digest {
            head.clone()
        } else {
            self.observed_head(&disk, lineage)?
        };
        #[cfg(test)]
        phases::mark("working copy");
        let candidate =
            self.sync_cache
                .candidate(self.path(), self.key.clone(), lineage, &head, &observed)?;
        #[cfg(test)]
        phases::mark("revisions");
        let dirty = self.changed(layout);
        if !resume
            && choices.is_some()
            && candidate.as_ref().is_none_or(|c| !dirty && c.base == head)
        {
            return Err(RETRY);
        }
        if candidate.is_none() && self.digest == digest && !dirty && !initial {
            // A provider can temporarily remove only the incoming manifest.
            // Confirm the deferred head is present in our validated ancestry
            // before reporting a clean folder and forgetting the marker.
            if let Some(tip) = deferred
                && self
                    .sync_cache
                    .candidate(self.path(), self.key.clone(), lineage, &head, tip)?
                    .is_some()
            {
                return Err(RETRY);
            }
            return Ok(FolderPlan::Current);
        }

        let raw = self.materialize(layout, false, None)?;
        let current = Snapshot::from_payload(&raw, key, dirty.then(|| vec![head.clone()]))?;
        if !dirty && current.head != head {
            return Err(CHANGED);
        }
        if dirty && !initial {
            if self.digest == digest {
                if self.observed_head(&disk, lineage)? != head {
                    return Err(CHANGED);
                }
            } else if !self.recovered
                && self.saved_layout.is_none()
                && Snapshot::from_payload(&serialize(&self.original.document)?, key, None)?.head
                    != head
            {
                return Err(CHANGED);
            }
        }
        let load = |id: &str| -> Result<Value> {
            let raw = legacy_history::sync_payload_cached(
                self.path(),
                self.key.clone(),
                lineage,
                id,
                &current.data,
            )?;
            let value = parse(raw.as_bytes())?;
            self.validate_notes(&value, None)?;
            Ok(value)
        };
        let mut records = Vec::new();
        let mut local = parse(raw.as_bytes())?;
        let mut local_head = head.clone();
        let mut local_parents = marker.parents.unwrap_or_default();
        if dirty {
            local_head = current.head.clone();
            local_parents = current.parents.clone();
        }
        local = without_marker(local)?;
        let output = if let Some(other) = candidate {
            #[cfg(test)]
            phases::mark("local snapshot");
            let mut remote = load(&other.tip)?;
            #[cfg(test)]
            phases::mark("incoming snapshot");
            if !dirty && head == other.base {
                stamp(&mut remote, lineage, &other.tip, &other.parents);
                remote
            } else {
                let base = load(&other.base)?;
                let token: [u8; 32] = Sha256::new()
                    .chain_update(camera::file_id(self.identity()?))
                    .chain_update(camera::digest(self.active().unwrap_or_default()))
                    .chain_update(lineage)
                    .chain_update(&local_head)
                    .chain_update(&other.base)
                    .chain_update(&other.tip)
                    .chain_update(digest)
                    .finalize()
                    .into();
                let empty = SharedChoices {
                    token,
                    ..Default::default()
                };
                let answers = match choices {
                    Some(answers) if answers.token == token => answers,
                    Some(_) if !resume => return Err(RETRY),
                    _ => &empty,
                };
                let confirmed = answers.trail[..answers.cursor]
                    .iter()
                    .map(|choice| (choice.key.clone(), choice.remote))
                    .collect();
                let merged = crate::shared_merge::merge(&base, &local, &remote, &confirmed)?;
                if let Some(c) = merged.conflicts.first() {
                    let (local, remote, comparison) = compare::summarize(c, [&local, &remote]);
                    return Ok(FolderPlan::Conflict(SharedConflict {
                        key: c.key.clone(),
                        preview: preview::capture(c),
                        incoming: other.tip,
                        local,
                        remote,
                        comparison,
                        choices: answers.clone(),
                        count: merged.conflicts.len(),
                    }));
                }
                if resume && answers.cursor != 0 {
                    return Err(RETRY);
                }
                let mut value = merged.value;
                let mut parents = vec![local_head, other.tip];
                parents.sort_unstable();
                parents.dedup();
                if parents.len() == 1 {
                    stamp(&mut value, lineage, &parents[0], &other.parents);
                } else {
                    value[MARKER] = json!({"lineage":lineage});
                    let snapshot = Snapshot::from_payload(&serialize(&value)?, key, Some(parents))?;
                    stamp(&mut value, lineage, &snapshot.head, &snapshot.parents);
                    records.push(snapshot);
                }
                value
            }
        } else {
            stamp(&mut local, lineage, &local_head, &local_parents);
            local
        };
        if dirty {
            records.insert(0, current)
        }
        self.validate_notes(&output, None)?;
        let raw = serialize(&output)?;
        // Reuse the exact bytes (and nonce) of an incoming head. Writing a
        // new envelope on each device would cause endless provider uploads.
        let bytes =
            if output[MARKER]["head"].as_str() == Some(&observed) && !initial && records.is_empty()
            {
                Zeroizing::new(String::from_utf8(disk).map_err(|_| BAD)?)
            } else {
                self.encode(&raw, key)?
            };
        self.ready_history(digest, pending, records, raw, bytes)
    }

    fn ready_history(
        &self,
        digest: [u8; 32],
        pending: Option<[u8; 32]>,
        records: Vec<Snapshot>,
        raw: Zeroizing<String>,
        bytes: Zeroizing<String>,
    ) -> Result<FolderPlan> {
        let clear = if self.encrypted() {
            raw.as_bytes()
        } else {
            bytes
                .as_bytes()
                .strip_prefix(b"\xef\xbb\xbf")
                .unwrap_or(bytes.as_bytes())
        };
        let mut opened = Self::project(
            self.path.clone(),
            bytes.as_bytes(),
            clear,
            self.encrypted().then_some(SPACE),
            self.key.clone(),
        )?;
        if let Some(Err(e)) = &opened.history {
            return Err(*e);
        }
        opened.store.sync_cache = self.sync_cache.clone();
        Ok(FolderPlan::Ready(Box::new(FolderCommit {
            source: self.clone(),
            disk: digest,
            pending,
            records,
            bytes,
            opened: Box::new(opened),
        })))
    }
}
