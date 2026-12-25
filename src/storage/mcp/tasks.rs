//! Go-compatible mutations of direct agent tasks. The granting window supplies
//! the root. The caller can only give a task key within that root.
use super::{task_key, valid_id};
use crate::storage::{catalog::note_tags, extension_notes, timestamp_ms};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

mod placement;
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;
const MAX_TASKS: usize = 256;
const UNAVAILABLE: &str = "The idea or task is unavailable.";
const MANY: &str = "An idea can have up to 256 tasks.";
const INVALID_KEY: &str =
    "Each task needs a unique key of 1–64 letters, digits, underscores or hyphens.";
const WEIGHT: &str = "Task weight must be positive and no greater than 1000.";

#[derive(Clone, Debug, PartialEq)]
pub struct TaskInput {
    pub key: String,
    pub title: String,
    pub description: String,
    pub weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TaskEdit {
    Create(Vec<TaskInput>),
    Update {
        key: String,
        status: Option<String>,
        weight: Option<f64>,
        result: Option<String>,
    },
}

pub(super) fn shareable(note: &Value) -> bool {
    note["id"].as_str().is_some_and(valid_id)
        && match note.get("type") {
            None => true,
            Some(kind) if kind == "text" || kind == "quick" || kind == "canvas" => true,
            Some(kind) if kind == "data" => note["dataText"].is_string(),
            _ => false,
        }
        && !extension_notes::hidden(note)
}
pub(super) fn valid_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
pub(super) fn valid_weight(weight: f64) -> bool {
    weight > 0. && weight <= 1000.
}
pub(super) fn valid_status(status: &str) -> bool {
    matches!(
        status,
        "pending" | "working" | "done" | "blocked" | "cancelled"
    )
}

pub(super) fn within(text: &str, limit: usize) -> bool {
    text.len() <= limit || text.encode_utf16().take(limit + 1).count() <= limit
}
fn trimmed_title(text: &str) -> &str {
    // Match ECMAScript String.trim including the byte-order mark.
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

// Iterate borrowed records once. Include reserved keys from hidden children
// for collision checks but never return their contents to the caller.
pub(super) fn children<'a>(
    notes: impl Iterator<Item = &'a Value>,
    root: &str,
) -> Result<HashMap<&'a str, &'a Value>> {
    let mut found = HashMap::new();
    for note in notes {
        let task = &note["agentTask"];
        if task["rootId"] != root || note["id"] == root {
            continue;
        }
        let Some(key) = task["key"].as_str().filter(|k| valid_key(k)) else {
            continue;
        };
        if found.insert(key, note).is_some() {
            return Err(UNAVAILABLE);
        }
        if found.len() > MAX_TASKS {
            return Err(MANY);
        }
    }
    Ok(found)
}

pub(super) struct Pending<'a> {
    pub rows: Vec<(&'a TaskInput, String)>,
    count: usize,
}

pub(super) fn pending<'a>(
    tasks: &'a [TaskInput],
    root: &str,
    children: &HashMap<&str, &Value>,
    occupied: impl Fn(&str) -> bool,
) -> Result<Pending<'a>> {
    let count = children.len();
    let mut rows = Vec::with_capacity(tasks.len());
    for task in tasks {
        let id = task_id(root, &task.key)?;
        if let Some(note) = children.get(task.key.as_str()) {
            // Older clients may have assigned a different ID. Its derived ID
            // must still be free to avoid reviving a hidden original child.
            if (note["id"] != id && occupied(&id))
                || task_key(note, root) != Some(task.key.as_str())
                || !shareable(note)
            {
                return Err(UNAVAILABLE);
            }
            continue;
        }
        if occupied(&id) {
            return Err(UNAVAILABLE);
        }
        if count + rows.len() >= MAX_TASKS {
            return Err(MANY);
        }
        rows.push((task, id));
    }
    Ok(Pending { rows, count })
}

impl Pending<'_> {
    pub fn append(self, space: &mut Value, root: &str) -> Result<()> {
        // Resolve coordinates after the layout patch, including unsaved moves.
        let idea = space["notes"]
            .as_array()
            .and_then(|notes| notes.iter().find(|n| n["id"] == root))
            .ok_or(UNAVAILABLE)?;
        let now = timestamp_ms();
        let mut added: Vec<_> = self
            .rows
            .into_iter()
            .enumerate()
            .map(|(i, (task, id))| task.note(idea, id, self.count + i, now))
            .collect();
        placement::settle(space, idea, &mut added);
        space["notes"]
            .as_array_mut()
            .ok_or(UNAVAILABLE)?
            .extend(added);
        Ok(())
    }
}

impl TaskEdit {
    pub(crate) fn validate(&self) -> Result<()> {
        match self {
            Self::Create(tasks) => {
                if !(1..=64).contains(&tasks.len()) {
                    return Err("Provide between 1 and 64 tasks per request.");
                }
                let mut keys = HashSet::with_capacity(tasks.len());
                for task in tasks {
                    if !valid_key(&task.key) || !keys.insert(&task.key) {
                        return Err(INVALID_KEY);
                    }
                    if !within(&task.title, 256) || trimmed_title(&task.title).is_empty() {
                        return Err("Each task needs a non-empty title up to 256 UTF-16 units.");
                    }
                    if !within(&task.description, 16_000) {
                        return Err("Task descriptions cannot exceed 16000 UTF-16 units.");
                    }
                    if !valid_weight(task.weight) {
                        return Err(WEIGHT);
                    }
                }
            }
            Self::Update {
                key,
                status,
                weight,
                result,
            } => {
                if !valid_key(key) {
                    return Err(INVALID_KEY);
                }
                if status.as_deref().is_some_and(|s| !valid_status(s)) {
                    return Err("Unknown task status.");
                }
                if weight.is_some_and(|w| !valid_weight(w)) {
                    return Err(WEIGHT);
                }
                if result.as_deref().is_some_and(|r| !within(r, 32_000)) {
                    return Err("Task results cannot exceed 32000 UTF-16 units.");
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn apply(&self, space: &mut Value, root: &str) -> Result<bool> {
        self.validate()?;
        let notes = space["notes"].as_array().ok_or(UNAVAILABLE)?;
        let mut ids = HashMap::new();
        for (i, n) in notes.iter().enumerate() {
            if ids
                .insert(n["id"].as_str().ok_or(UNAVAILABLE)?, i)
                .is_some()
            {
                return Err(UNAVAILABLE);
            }
        }
        if !ids.get(root).is_some_and(|&i| shareable(&notes[i])) {
            return Err(UNAVAILABLE);
        }
        let children = children(notes.iter(), root)?;
        match self {
            Self::Create(tasks) => {
                let additions = pending(tasks, root, &children, |id| ids.contains_key(id))?;
                if additions.rows.is_empty() {
                    return Ok(false);
                }
                additions.append(space, root)?;
                Ok(true)
            }
            Self::Update { key, .. } => {
                let child = children.get(key.as_str()).ok_or(UNAVAILABLE)?;
                let i = ids[child["id"].as_str().ok_or(UNAVAILABLE)?];
                self.update(&mut space["notes"][i], root)
            }
        }
    }

    /// The caller validates the shared root and uniqueness against live notes.
    /// Keep writes local to the actual child and its three agent-owned fields.
    pub(super) fn update(&self, note: &mut Value, root: &str) -> Result<bool> {
        let Self::Update {
            key,
            status,
            weight,
            result,
        } = self
        else {
            return Err(UNAVAILABLE);
        };
        self.validate()?;
        if !valid_id(root) || task_key(note, root) != Some(key.as_str()) || !shareable(note) {
            return Err(UNAVAILABLE);
        }
        let task = &mut note["agentTask"];
        let mut changed = false;
        if let Some(value) = status
            && task["status"].as_str() != Some(value.as_str())
        {
            task["status"] = value.as_str().into();
            changed = true;
        }
        if let Some(value) = weight
            && task["weight"].as_f64() != Some(*value)
        {
            task["weight"] = number(*value);
            changed = true;
        }
        if let Some(value) = result
            && task["result"].as_str() != Some(value.as_str())
        {
            task["result"] = value.as_str().into();
            changed = true;
        }
        if !changed {
            return Ok(false);
        }
        note["modified"] = timestamp_ms().into();
        Ok(true)
    }
}

// JavaScript JSON.stringify encodes an integral weight or coordinate without
// a decimal point. Keep Go/Rust snapshots stable across clients.
fn number(n: f64) -> Value {
    if n.fract() == 0. && n.abs() < (1u64 << 53) as f64 {
        (n as i64).into()
    } else {
        n.into()
    }
}

fn task_id(root: &str, key: &str) -> Result<String> {
    // Same ID on both clients, including when a retry arrives after the
    // original child was encrypted and its key is no longer visible.
    let bytes =
        serde_json::to_vec(&["videron-agent-task-v1", root, key]).map_err(|_| UNAVAILABLE)?;
    let digest = Sha256::digest(bytes);
    let mut id = String::with_capacity(35);
    id.push_str("at-");
    for b in &digest[..16] {
        let _ = write!(id, "{b:02x}");
    }
    Ok(id)
}

impl TaskInput {
    fn note(&self, idea: &Value, id: String, index: usize, now: u64) -> Value {
        let title = trimmed_title(&self.title);
        let plain = self.description.replace("\r\n", "\n").replace('\r', "\n");
        let body: Vec<_> = plain
            .split('\n')
            .map(|line| {
                let runs = if line.is_empty() {
                    vec![]
                } else {
                    vec![json!({"text":line})]
                };
                json!({"type":"paragraph","runs":runs})
            })
            .collect();
        let root = &idea["id"];
        let angle = index as f64 * 2.399963;
        let radius = 100. + 30. * (index as f64).sqrt();
        let x = idea["x"].as_f64().unwrap_or_default() + radius * angle.cos();
        let y = idea["y"].as_f64().unwrap_or_default() + radius * angle.sin();
        let mut n = json!({
            "id":id,"title":title,"bodyVersion":1,"tags":note_tags(title,&plain),"links":[root],
            "x":number(x),"y":number(y),"pinned":false,"areaId":null,"opens":0,
            "weight":plain.encode_utf16().count(),"created":now,"modified":now,
            "agentTask":{"rootId":root,"key":self.key,"weight":number(self.weight),"status":"pending","result":""}
        });
        n["plain"] = plain.into();
        n["body"] = Value::Array(body);
        n
    }
}
