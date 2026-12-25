//! Use source block indices. Plain-text prefixes, code and credentials are
//! never checkboxes. Only feed this module Store's public, live note records.
use crate::{document_paint::TaskLine, editor_doc::block_text};
use gpui::SharedString;
use serde_json::Value;
use std::hash::{DefaultHasher, Hash, Hasher};
use videron_map::legacy_note::private;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Eq, PartialEq)]
enum Target {
    Idea,
    Body,
    Canvas {
        drawing: Option<usize>,
        element: SharedString,
    },
}

pub(super) struct Row {
    pub id: SharedString,
    pub label: SharedString,
    pub source: SharedString,
    pub status: Option<&'static str>,
    target: Target,
    index: usize,
}

impl Row {
    pub(super) fn source_filter(&self) -> super::Filter {
        match self.target {
            Target::Idea => super::Filter::Agent,
            Target::Body => super::Filter::Notes,
            Target::Canvas { .. } => super::Filter::Canvas,
        }
    }

    pub fn block(&self) -> Option<usize> {
        match self.target {
            Target::Idea => None,
            Target::Body => Some(self.index),
            Target::Canvas { drawing, .. } => drawing,
        }
    }

    pub fn canvas_line(&self, note: &Value) -> Option<TaskLine> {
        let Target::Canvas { drawing, element } = &self.target else {
            return None;
        };
        let board = match drawing {
            Some(i) => drawing_board(&note["body"][*i]),
            None => &note["board"],
        };
        let elements = items(&board["elements"]);
        let frame = elements
            .iter()
            .position(|e| e["id"].as_str() == Some(element.as_ref()))?;
        let body = items(&elements[frame]["body"]);
        let before = videron_map::legacy_note::block_text(body.get(..self.index)?);
        let first = if before.is_empty() {
            0
        } else {
            before.split('\n').count()
        };
        let label = videron_map::legacy_note::block_text(body.get(self.index..=self.index)?);
        Some(TaskLine {
            frame,
            block: self.index,
            count: elements.len(),
            first,
            lines: label.lines().count().max(1),
            label: label.into(),
        })
    }

    pub fn bookmark(&self) -> Bookmark {
        Bookmark {
            id: self.id.clone(),
            target: self.target.clone(),
            index: self.index,
            label: Some(fingerprint(&self.label)),
        }
    }
}

fn fingerprint(label: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    label.hash(&mut hasher);
    hasher.finish()
}

// Discard the actual rows, including their text, on close. A task may have
// shifted after the insertion of another block before it in the editor.
pub(super) struct Bookmark {
    pub id: SharedString,
    target: Target,
    index: usize,
    label: Option<u64>,
}

impl Bookmark {
    pub fn new_checklist(id: &str) -> Self {
        Self {
            id: id.to_owned().into(),
            target: Target::Body,
            index: 0,
            label: None,
        }
    }

    fn body<'a>(&self, note: &'a Value) -> Option<&'a Value> {
        match &self.target {
            Target::Idea => None,
            Target::Body => Some(&note["body"]),
            Target::Canvas { drawing, element } => {
                let board = match drawing {
                    Some(i) => drawing_board(&note["body"][*i]),
                    None => &note["board"],
                };
                items(&board["elements"])
                    .iter()
                    .find(|e| e["id"].as_str() == Some(element.as_ref()))
                    .map(|e| &e["body"])
            }
        }
    }

    pub fn find(&self, rows: &[Row], note: &Value) -> Option<usize> {
        let mut wanted = self.index;
        if let Some(label) = self.label
            && let Some(body) = self.body(note)
            && fingerprint(block_text(&body[self.index]).trim()) != label
        {
            // If the original row was checked, the next task takes its place.
            // Only look for an identical label if the original text moved.
            if let Some(nearest) = rows
                .iter()
                .filter(|r| {
                    r.id == self.id && r.target == self.target && fingerprint(&r.label) == label
                })
                .min_by_key(|r| r.index.abs_diff(self.index))
            {
                wanted = nearest.index;
            }
        }
        rows.iter()
            .position(|r| r.id == self.id && r.target == self.target && r.index == wanted)
    }
}

fn drawing_board(block: &Value) -> &Value {
    block
        .get("board")
        .filter(|b| b.is_object())
        .unwrap_or(block)
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn title(note: &Value) -> SharedString {
    match note["title"].as_str().map(str::trim) {
        Some(s) if !s.is_empty() => s.to_owned().into(),
        _ => crate::tr("Без названия"),
    }
}

// Read the validated subset of agentTask used by the Go app's task list.
// Neither the private result nor the idea body is projected into the list.
fn linked_task(note: &Value) -> Option<(&str, &'static str)> {
    let task = videron_map::storage::AgentRow::from_note(note)?;
    let status = match task.status {
        "pending" => "В очереди",
        "working" => "В работе",
        "blocked" => "Нужна помощь",
        _ => return None,
    };
    Some((task.root, status))
}

struct Checklist<'a> {
    rows: &'a mut Vec<Row>,
    note: &'a Value,
    id: &'a str,
    header: Option<(SharedString, SharedString)>,
}

impl Checklist<'_> {
    // Don't allocate a title and id for notes with no open tasks.
    fn header(&mut self) -> (SharedString, SharedString) {
        self.header
            .get_or_insert_with(|| (self.id.to_owned().into(), title(self.note)))
            .clone()
    }

    fn canvas(&mut self, board: &Value, drawing: Option<usize>) {
        if private(board) {
            return;
        }
        for item in items(&board["elements"]) {
            if !private(item)
                && item["isDeleted"] != true
                && item["type"] == "text"
                && let Some(element) = item["id"].as_str().filter(|s| !s.is_empty())
            {
                self.read(
                    &item["body"],
                    Target::Canvas {
                        drawing,
                        element: element.to_owned().into(),
                    },
                );
            }
        }
    }

    fn read(&mut self, body: &Value, target: Target) {
        for (index, block) in items(body).iter().enumerate() {
            match block["type"].as_str() {
                Some("drawing") if target == Target::Body && !private(block) => {
                    self.canvas(drawing_board(block), Some(index));
                    continue;
                }
                Some("paragraph") => {}
                _ => continue,
            }
            let style = block["listStyle"].as_str();
            if !matches!(style, Some("task" | "task-choice")) {
                continue;
            }
            let state = block["taskState"].as_str();
            if state == Some("done")
                || (style == Some("task-choice") && state == Some("cancelled"))
                || private(block)
            {
                continue;
            }
            let runs = items(&block["runs"]);
            if runs.iter().any(private) {
                continue;
            }
            // Borrow the common single-run label until its final allocation.
            let joined;
            let text = if let [run] = runs {
                run["text"].as_str().unwrap_or_default()
            } else {
                joined = block_text(block);
                &joined
            };
            let label = text.trim();
            if !label.is_empty() {
                let (id, source) = self.header();
                self.rows.push(Row {
                    id,
                    label: label.to_owned().into(),
                    source,
                    status: None,
                    target: target.clone(),
                    index,
                });
            }
        }
    }
}

pub(super) fn collect<'a>(
    notes: impl Iterator<Item = &'a Value>,
    public_note: impl Fn(&str) -> Option<&'a Value>,
) -> Vec<Row> {
    let mut rows = vec![];
    for note in notes {
        if note["locked"] == true || note["isDeleted"] == true {
            continue;
        }
        let Some(id) = note["id"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let mut checklist = Checklist {
            rows: &mut rows,
            note,
            id,
            header: None,
        };
        if let Some((root, status)) = linked_task(note)
            && let Some(idea) = public_note(root)
            && !private(idea)
            && idea["locked"] != true
            && idea["isDeleted"] != true
        {
            let (id, label) = checklist.header();
            checklist.rows.push(Row {
                id,
                label,
                source: crate::tr_format("Идея «{name}»", &[("name", &title(idea))]).into(),
                status: Some(status),
                target: Target::Idea,
                index: 0,
            });
        }
        match note["type"].as_str() {
            Some("data" | "quick") => (),
            Some("canvas") => checklist.canvas(&note["board"], None),
            _ => checklist.read(&note["body"], Target::Body),
        }
    }
    rows
}
