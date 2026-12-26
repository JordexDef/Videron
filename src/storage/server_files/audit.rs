//! Classify the immutable files in a measured server inventory using a
//! matching, unlocked working copy. Only aggregate counts leave this module.
use super::*;
use crate::{
    legacy_history::window::{Ledger, Window},
    storage::{parse, protection},
    sync_server::{Audit, AuditFile},
    vault::SPACE,
};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub files: usize,
    pub bytes: u64,
}

impl Usage {
    fn add(&mut self, file: &AuditFile) -> Result<()> {
        self.files += 1;
        self.bytes = self
            .bytes
            .checked_add(file.bytes.ok_or(INVALID)?)
            .ok_or(LIMIT)?;
        Ok(())
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Breakdown {
    /// Logical counts. The five usage rows below count disjoint logical sync records.
    pub notes: usize,
    pub previous: usize,
    pub note_data: Usage,
    pub history: Usage,
    pub fragments: Usage,
    pub map: Usage,
    pub other: Usage,
}

#[derive(Deserialize)]
struct Head {
    values: BTreeMap<String, String>,
    lists: BTreeMap<String, Vec<String>>,
}

impl ServerFiles {
    // Match inventory in both directions. Enumerate relative to checked
    // directory handles, just like list(). Never use a remote path on disk.
    fn matches_inventory(&self, kind: &str, rows: &[AuditFile]) -> Result<()> {
        let mut expected = HashMap::with_capacity(rows.len());
        for row in rows {
            if !valid_id(&row.id)
                || expected
                    .insert(row.id.as_str(), row.bytes.ok_or(INVALID)?)
                    .is_some()
            {
                return Err(INVALID);
            }
        }
        with_dir(&self.identity, self.lineage(), kind, false, |dir| {
            list_records(dir, |id, size| {
                if expected.remove(id) != Some(size) {
                    return Err(CHANGED);
                }
                Ok(())
            })
        })?;
        if !expected.is_empty() {
            return Err(CHANGED);
        }
        Ok(())
    }

    fn saved_head(&self, head: &str) -> Result<Head> {
        // A file can have a valid marker pointing to a different snapshot.
        // Check the whole saved space before assigning its records to a row.
        let raw = self.main()?;
        let space = match self.key.as_deref() {
            Some(key) => {
                let bytes = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
                parse(&Envelope::parse(bytes, SPACE)?.open(key, "")?)?
            }
            None => protection::unwrap_space(&raw)?,
        };
        let snapshot = protection::snapshot(&space, self.lineage(), self.key.as_deref())?;
        if snapshot.head != head {
            return Err(CHANGED);
        }
        serde_json::from_str(&snapshot.revision).map_err(|_| INVALID)
    }
}

impl Store {
    /// All byte counts come from the server. Its bootstrap may still be the
    /// very first document, so its size is independent of the current head.
    pub fn audit_breakdown(
        &self,
        audit: &Audit,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Breakdown> {
        let total = audit.bytes.ok_or(INVALID)?;
        let head = self.server_head().ok_or(MISSING)?;
        if cancelled() || self.server_lineage() != Some(&audit.lineage) {
            return Err(CHANGED);
        }
        let files = self.server_files()?;
        files.matches_inventory("revisions", &audit.revisions)?;
        files.matches_inventory("objects", &audit.objects)?;
        let revisions: HashSet<_> = audit.revisions.iter().map(|r| r.id.as_str()).collect();
        if !revisions.contains(head) || cancelled() {
            return Err(CHANGED);
        }

        let snapshot = files.saved_head(head)?;
        let window = Window::load(files.path(), files.lineage())?.unwrap_or_else(|| Window {
            lineage: audit.lineage.clone(),
            version: String::new(),
            retired: BTreeMap::new(),
        });
        let mut ledger = Ledger::default();
        files.inspect_history(&mut ledger, &revisions, cancelled)?;
        if !ledger.complete(head, &revisions, &window) {
            return Err(CHANGED); // An incoming or divergent version is still unresolved.
        }
        let active = ledger.refs(&HashSet::from([head]))?;
        let mut referenced = ledger.refs(&revisions)?;
        let notes = snapshot.lists.get("notes").ok_or(INVALID)?;
        let mut result = Breakdown {
            notes: notes.len(),
            previous: revisions.len() - 1,
            ..Default::default()
        };
        let note_ids: HashSet<_> = notes.iter().collect();
        let map: HashSet<_> = ["areas", "mapInk", "routes"]
            .iter()
            .filter_map(|k| snapshot.lists.get(*k))
            .flatten()
            .chain(snapshot.values.get("view"))
            .collect();
        let values: HashSet<_> = snapshot.values.values().collect();

        result.other.add(audit.main.as_ref().ok_or(MISSING)?)?;
        for row in &audit.revisions {
            if row.id == head {
                result.other.add(row)?;
            } else {
                result.history.add(row)?;
            }
        }
        for row in &audit.objects {
            if cancelled() {
                return Err(CHANGED);
            }
            let id = &row.id;
            let category = if !referenced.remove(id) {
                // In-flight, unclaimed uploads are not previous note versions.
                files.read(&format!("{ROOT}/{}/objects/{id}.json", files.lineage()))?;
                &mut result.other
            } else if !active.contains(id) {
                &mut result.history
            } else if note_ids.contains(id) {
                &mut result.note_data
            } else if map.contains(id) {
                &mut result.map
            } else if values.contains(id) {
                &mut result.other
            } else {
                // Only current split-value references remain. They may hold
                // images, long text or other data, and can be shared by notes.
                &mut result.fragments
            };
            category.add(row)?;
        }
        let accounted = [
            result.note_data,
            result.history,
            result.map,
            result.fragments,
            result.other,
        ]
        .iter()
        .try_fold(0u64, |n, r| n.checked_add(r.bytes));
        if !referenced.is_empty() || accounted != Some(total) || cancelled() {
            return Err(CHANGED);
        }
        files.current()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
