//! Projection for an MCP grant. Only a public record from the current space
//! and its direct agentTask children are in scope. Never follow note links,
//! tags, folders or a private editor handle.
use super::{Result, Store, legacy_note};
use serde_json::{Value, json};
use std::collections::HashSet;

mod panel;
pub use panel::AgentRow;
mod tasks;
#[cfg(test)]
mod tests;
mod transaction;
pub use tasks::{TaskEdit, TaskInput};
pub use transaction::{TaskPlan, TaskSaved};

const UNAVAILABLE: &str = "Выбранная заметка недоступна";
const INVALID: &str = "Не удалось подготовить заметку для агента";

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 512 * 3
        && id.trim() == id
        && !id.contains(['/', '\\'])
        && !id.bytes().any(|b| b.is_ascii_control())
        && id.encode_utf16().count() <= 512
}

impl Store {
    fn mcp_record(&self, id: &str) -> Result<&Value> {
        // Reject the whole record when any block is protected. A legacy
        // plain-text cache may contain text from before it was protected.
        let note = self.note(id).map_err(|_| UNAVAILABLE)?;
        tasks::shareable(note).then_some(note).ok_or(UNAVAILABLE)
    }

    pub fn mcp_allowed(&self, id: &str) -> bool {
        self.mcp_record(id).is_ok()
    }

    pub fn mcp_idea(&self, id: &str) -> Result<String> {
        crate::ai_copy::for_agent(self.mcp_record(id)?).map_err(|_| INVALID)
    }

    pub fn mcp_tasks(&self, id: &str) -> Result<Vec<Value>> {
        self.mcp_record(id)?;
        let mut keys = HashSet::new();
        let mut records = Vec::new();
        for note in self.agent_candidates(id) {
            let Some(key) = task_key(note, id) else {
                continue;
            };
            let Some(child) = note["id"].as_str().filter(|s| self.mcp_allowed(s)) else {
                continue;
            };
            if !keys.insert(key) {
                return Err("У задач этой заметки повторяются ключи");
            }
            // Go limits each idea to 256 children at creation. Don't build
            // an unbounded page cache for a malformed import.
            if records.len() >= 256 {
                return Err(INVALID);
            }
            records.push(task_snapshot(note, child, key));
        }
        Ok(records)
    }
}

// Go's frontend/agent-tasks.js validates the whole task, including result
// and weight, before considering its key. A backlink alone grants nothing.
fn task_key<'a>(note: &'a Value, root: &str) -> Option<&'a str> {
    let task = note.get("agentTask")?;
    if task["rootId"] != root
        || note["id"] == root
        || legacy_note::private(task)
        || task["locked"] == true
        || task["isDeleted"] == true
        || task.get("folderPath").is_some()
    {
        return None;
    }
    let key = task["key"].as_str()?;
    let weight = task["weight"].as_f64()?;
    (tasks::valid_key(key)
        && tasks::valid_weight(weight)
        && tasks::valid_status(task["status"].as_str()?)
        && tasks::within(task["result"].as_str()?, 32_000))
    .then_some(key)
}

// The wire limits count UTF-16 units. Stop on the first partial scalar,
// including when a task description spans many formatted runs.
fn prefix<'a>(text: &'a str, remaining: &mut usize) -> &'a str {
    for (offset, ch) in text.char_indices() {
        let Some(left) = remaining.checked_sub(ch.len_utf16()) else {
            return &text[..offset];
        };
        *remaining = left;
    }
    text
}

fn task_description(note: &Value) -> (String, bool) {
    let mut description = String::new();
    let mut remaining = 16_000;
    let mut append = |text: &str| {
        let part = prefix(text, &mut remaining);
        description.push_str(part);
        part.len() < text.len()
    };
    // Go creates tasks as paragraphs. Rebuild their visible text instead
    // of copying a potentially stale summary or embedding attachment names.
    let mut truncated = false;
    if note["type"] == "data" {
        truncated = append(note["dataText"].as_str().unwrap_or_default());
    } else if let Some(body) = note["body"].as_array().filter(|a| !a.is_empty()) {
        for (i, block) in body.iter().enumerate() {
            if i != 0 && append("\n") {
                truncated = true;
                break;
            }
            truncated = match block["type"].as_str() {
                Some("paragraph" | "heading" | "subheading" | "quote") => block["runs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|run| run.get("type").is_none_or(|t| t == "text"))
                    .filter_map(|run| run["text"].as_str())
                    .any(&mut append),
                Some("code") => append(block["text"].as_str().unwrap_or_default()),
                _ => false,
            };
            if truncated {
                break;
            }
        }
    } else if note.get("body").is_none_or(Value::is_array) && note.get("board").is_none() {
        truncated = append(note["plain"].as_str().unwrap_or_default());
    }
    (description, truncated)
}

fn task_snapshot(note: &Value, id: &str, key: &str) -> Value {
    let task = &note["agentTask"];
    let title = note["title"].as_str().unwrap_or_default();
    let short = prefix(title, &mut 256);
    let (description, truncated) = task_description(note);
    let mut record = json!({
        "id": id, "key": key, "title": short,
        "weight": task["weight"], "status": task["status"], "result": task["result"]
    });
    record["description"] = description.into();
    if short.len() < title.len() {
        record["titleTruncated"] = true.into();
    }
    if truncated {
        record["descriptionTruncated"] = true.into();
    }
    record
}

// Checking one visible grant on every frame must not walk its blocks, keep an
// old note alive or force unrelated edits to copy the entire index.
pub struct SharedRevision {
    original: std::sync::Weak<super::Original>,
    edit: Option<std::sync::Weak<Value>>,
}
impl Store {
    pub fn shared_revision(&self, id: &str) -> Option<SharedRevision> {
        let i = self.original.index.get(id)?;
        self.mcp_allowed(id).then(|| SharedRevision {
            original: std::sync::Arc::downgrade(&self.original),
            edit: self.edits.get(i).map(std::sync::Arc::downgrade),
        })
    }
}
impl SharedRevision {
    pub fn matches(&self, store: &Store, id: &str) -> bool {
        if self.original.as_ptr() != std::sync::Arc::as_ptr(&store.original)
            || store.removed.contains(id)
        {
            return false;
        }
        let Some(i) = store.original.index.get(id) else {
            return false;
        };
        self.edit.as_ref().map(std::sync::Weak::as_ptr)
            == store.edits.get(i).map(std::sync::Arc::as_ptr)
    }
}
