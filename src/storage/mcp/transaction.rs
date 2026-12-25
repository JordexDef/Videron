//! Prepare on a snapshot. The window checks that both the record set and
//! geometry are still the same before serializing publication with autosave.
use super::{TaskEdit, tasks};
use crate::storage::{Archive, Layout, MARKER, OpenFile, Result, Store};
use std::sync::Arc;
use zeroize::Zeroizing;

const REJECTED: &str = "The idea or one of its tasks is unavailable.";
const FAILED: &str = "Could not save tasks. Check the workspace in Videron before retrying.";

pub struct TaskPlan {
    next: Store,
    layout: Layout,
    raw: Zeroizing<String>,
    create: bool,
}
pub enum TaskSaved {
    Added(Box<OpenFile>),
    Updated(Box<Store>, Archive),
}
impl TaskSaved {
    pub fn store(&self) -> &Store {
        match self {
            Self::Added(f) => &f.store,
            Self::Updated(s, _) => s,
        }
    }
}
impl Store {
    /// None means an idempotent retry. Don't reseal the library, advance its
    /// history or change modified timestamps if nothing changed.
    pub fn plan_agent_tasks(
        &self,
        layout: Layout,
        root: &str,
        edit: &TaskEdit,
    ) -> Result<Option<TaskPlan>> {
        edit.validate()?;
        if !self.mcp_allowed(root) {
            return Err(REJECTED);
        }
        let children = tasks::children(self.agent_candidates(root), root)?;
        let mut next = self.clone();
        let raw = match edit {
            TaskEdit::Create(batch) => {
                let pending = tasks::pending(batch, root, &children, |id| self.note(id).is_ok())?;
                if pending.rows.is_empty() {
                    return Ok(None);
                }
                let mut space = self.space_for_layout().map_err(|_| FAILED)?;
                self.original
                    .layout
                    .apply_removing(&layout, &mut space, &self.removed)
                    .map_err(|_| FAILED)?;
                self.metrics
                    .patch_areas(&mut space["areas"])
                    .map_err(|_| FAILED)?;
                if !self.library()
                    && let Some(marker) = &self.marker
                {
                    space[MARKER] = marker.clone();
                }
                pending.append(&mut space, root)?;
                let notes: Vec<_> = space["notes"].as_array().ok_or(FAILED)?.iter().collect();
                self.validate_notes(&self.original.document, Some(&notes))
                    .map_err(|_| FAILED)?;
                self.serialize_space(space).map_err(|_| FAILED)?
            }
            TaskEdit::Update { key, .. } => {
                let note = *children.get(key.as_str()).ok_or(REJECTED)?;
                let id = note["id"].as_str().ok_or(REJECTED)?;
                if !self.mcp_allowed(id) {
                    return Err(REJECTED);
                }
                let mut updated = note.clone();
                if !edit.update(&mut updated, root)? {
                    return Ok(None);
                }
                next.stage_note(id, None, note["title"].as_str().unwrap_or_default(), |_| {
                    Ok((updated, true))
                })
                .map_err(|_| FAILED)?;
                next.materialize(&layout, false, None).map_err(|_| FAILED)?
            }
        };
        Ok(Some(TaskPlan {
            next,
            layout,
            raw,
            create: matches!(edit, TaskEdit::Create(_)),
        }))
    }
}

impl TaskPlan {
    pub fn commit(self, check: &dyn Fn() -> Result<()>) -> Result<TaskSaved> {
        let Self {
            mut next,
            layout,
            raw,
            create,
        } = self;
        check()?;
        let (history, file) = next
            .commit_payload(&layout, create, raw, check)
            .map_err(|_| FAILED)?;
        if let Some(mut file) = file {
            // Same file, same key, only new public children. Retain the identity
            // used to validate an existing private editor's ciphertext token.
            Arc::get_mut(&mut file.store.original)
                .expect("fresh projection")
                .session = next.original.session.clone();
            file.store.sync_cache = next.sync_cache;
            Ok(TaskSaved::Added(Box::new(file)))
        } else {
            Ok(TaskSaved::Updated(Box::new(next), history))
        }
    }
}

#[cfg(test)]
mod tests;
