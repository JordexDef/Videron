//! Borrow view data only. MCP still checks the entire record for any
//! sensitive blocks before sharing or editing a note on behalf of an agent.
use super::{Result, Store, UNAVAILABLE, legacy_note, task_key, tasks, valid_id};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentRow<'a> {
    pub id: &'a str,
    pub root: &'a str,
    pub key: &'a str,
    pub status: &'a str,
    pub title: &'a str,
    pub result: &'a str,
    pub weight: f64,
}

fn visible(note: &Value) -> bool {
    !legacy_note::private(note) && note["locked"] != true && note["isDeleted"] != true
}

impl<'a> AgentRow<'a> {
    pub fn from_note(note: &'a Value) -> Option<Self> {
        let task = note.get("agentTask")?;
        let root = task["rootId"].as_str()?;
        let id = note["id"].as_str()?;
        if !valid_id(id) || !valid_id(root) || !visible(note) {
            return None;
        }
        Some(Self {
            id,
            root,
            key: task_key(note, root)?,
            status: task["status"].as_str()?,
            title: note["title"].as_str().unwrap_or_default(),
            result: task["result"].as_str()?,
            weight: task["weight"].as_f64()?,
        })
    }
}

impl Store {
    // Include reserved keys from inaccessible children in collision checks.
    // Always resolve the current overlay, never the previous saved task.
    pub(super) fn agent_candidates(&self, root: &str) -> impl Iterator<Item = &Value> {
        self.original
            .agent_slots
            .get(root)
            .into_iter()
            .flatten()
            .filter_map(|&i| {
                let note = self
                    .edits
                    .get(&i)
                    .map(|v| v.as_ref())
                    .unwrap_or_else(|| self.original_note(i));
                (!self.removed.contains(note["id"].as_str()?)).then_some(note)
            })
    }

    pub fn public_agent_tasks(&self) -> impl Iterator<Item = AgentRow<'_>> {
        self.original
            .agent_slots
            .keys()
            .flat_map(|id| self.idea_tasks(id))
    }

    pub fn idea_tasks(&self, root: &str) -> impl Iterator<Item = AgentRow<'_>> {
        let available = self.original.agent_slots.contains_key(root)
            && self.public_note(root).is_some_and(visible);
        self.agent_candidates(root)
            .filter(move |_| available)
            .filter_map(AgentRow::from_note)
    }

    pub fn agent_parent(&self, id: &str) -> Option<(AgentRow<'_>, &str)> {
        let own = AgentRow::from_note(self.note(id).ok()?)?;
        let parent = self.public_note(own.root).filter(|n| visible(n))?;
        Some((own, parent["title"].as_str().unwrap_or_default()))
    }

    /// The local user addresses a particular note by ID, even if an old file
    /// contains duplicate task keys. An earlier click cannot rewrite a newer
    /// status or replace a result just received from a second computer.
    pub fn set_agent_status(
        &mut self,
        id: &str,
        root: &str,
        key: &str,
        expected: &str,
        status: &str,
    ) -> Result<bool> {
        let (task, _) = self.agent_parent(id).ok_or(UNAVAILABLE)?;
        if task.root != root || task.key != key || !tasks::valid_status(status) {
            return Err(UNAVAILABLE);
        }
        if task.status == status {
            return Ok(false);
        }
        if task.status != expected {
            return Err("Статус задачи изменился. Проверьте его и повторите действие.");
        }
        let title = task.title.to_owned();
        self.stage_note(id, None, &title, |previous| {
            let mut next = previous.clone();
            next["agentTask"]["status"] = status.into();
            Ok((next, true))
        })?;
        Ok(true)
    }
}
