//! Connections are stored as directed links on the public note record. The
//! scene folds reverse links and shared tags into a single visual edge.
use super::*;
use crate::{board::Board, folders::FolderMap};
use std::collections::HashSet;

impl Store {
    pub(super) fn live_notes(&self) -> impl Iterator<Item = &Value> {
        // Use the source order, not the hash index or current folder order.
        // This keeps tag rings stable when a member moves between folders.
        // Resolve spaces[active].notes once per scan, including the case
        // where a newly added note exists only in the edit overlay.
        let original = &self.original_space()["notes"];
        (0..self.original.index.len())
            .map(move |i| {
                self.edits
                    .get(&i)
                    .map(Arc::as_ref)
                    .unwrap_or_else(|| &original[i])
            })
            .filter(|n| {
                self.removed.is_empty()
                    || !self.removed.contains(n["id"].as_str().unwrap_or_default())
            })
    }

    pub fn public_notes(&self) -> impl Iterator<Item = &Value> {
        self.live_notes().filter(|n| !legacy_note::private_note(n))
    }

    pub fn public_note(&self, id: &str) -> Option<&Value> {
        self.note(id).ok().filter(|n| !legacy_note::private_note(n))
    }

    pub fn public_tags(&self, id: &str) -> Vec<String> {
        let Some(n) = self.public_note(id) else {
            return vec![];
        };
        let mut seen = HashSet::new();
        n["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(crate::note_tags::canonical)
            .filter(|tag| !tag.is_empty() && seen.insert(tag.clone()))
            .collect()
    }

    /// Only touch the source wrapper. Its public map links remain editable
    /// while locked, without reopening or rewriting the encrypted body.
    pub fn set_link(&mut self, from: &str, to: &str, enabled: bool) -> Result<bool> {
        if from == to || from.is_empty() || to.is_empty() {
            return Err("Выберите другую заметку");
        }
        let current = self.note(from)?;
        self.note(to)?;
        if self.public_links(from).any(|s| s == to) == enabled {
            return Ok(false);
        }
        crate::locked_note::validate(current)?;
        let mut next = current.clone();
        if next.get("links").is_none() {
            next["links"] = json!([]);
        }
        let links = next["links"].as_array_mut().ok_or(BAD_NOTE)?;
        if enabled {
            links.push(to.into());
        } else {
            links.retain(|id| id != to);
        }
        next["modified"] = timestamp_ms().into();
        Arc::make_mut(&mut self.edits).insert(self.original.index[from], Arc::new(next));
        self.pending = true;
        Ok(true)
    }

    /// Rebuild after a manual edit or a change to materialized tags. Only
    /// replace the projection once validation of the whole graph succeeds.
    pub fn refresh_connections(&self, board: &mut Board, maps: &mut [FolderMap]) -> Result<()> {
        board.replace_connections(maps, self.projection()?);
        Ok(())
    }

    pub(crate) fn projection(&self) -> Result<crate::folders::Projection> {
        let mut links = legacy_workspace::Links::default();
        for n in self.live_notes() {
            links.add(n, n["id"].as_str().ok_or(BAD_NOTE)?)?;
        }
        Ok(links.projection())
    }
}
