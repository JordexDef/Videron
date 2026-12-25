//! Native editor for version-1 note documents. The model keeps the original
//! blocks, including fields from other versions. Positions use UTF-8 bytes.
//!
//! * `selection` constrains the caret to valid text. `input`, `blocks`,
//!   `links` and `formatting` translate intent into document operations.
//! * `fragments` assembles rich text. `clipboard` and `whole_copy` decide
//!   which content can leave a selection.
//! * `undo` commits edits and records only displaced blocks. `timeline`
//!   restores history across sessions and `transfer` pairs document edits.
use serde_json::{Value, json};
use std::ops::Range;
use std::time::Instant;
use videron_map::note_find::with_runs;

mod blocks;
mod clipboard;
mod drawing_history;
mod formatting;
mod fragments;
mod history_merge;
mod input;
mod links;
mod quick;
mod replacement;
mod selection;
#[cfg(test)]
mod tests;
mod timeline;
mod transfer;
mod undo;
mod whole_copy;
pub(super) use clipboard::Fragment;
pub(crate) use replacement::PreparedEdit;

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
pub(super) struct Pos {
    pub row: usize,
    pub byte: usize,
}

type Selection = (Pos, Pos);

#[derive(serde::Serialize, serde::Deserialize)]
enum Change {
    Drawing {
        at: usize,
        edit: drawing_history::Edit,
    },
    Link {
        target: String,
        enabled: bool,
    },
    Replace {
        at: usize,
        len: usize,
        blocks: Vec<Value>,
    },
    Move {
        from: usize,
        to: usize,
    },
}

// Move one value without shifting the rest of the document twice. Adjacent
// moves (including keyboard repeats and undo) always touch just two values.
fn move_in_place(body: &mut [Value], from: usize, to: usize) {
    if from < to {
        body[from..=to].rotate_left(1);
    } else if from > to {
        body[to..=from].rotate_right(1);
    }
}

impl Change {
    fn invert(&mut self, body: &mut Vec<Value>, effect: &mut Option<(String, bool)>) {
        match self {
            Self::Drawing { at, edit } => edit.invert(&mut body[*at]),
            Self::Link { target, enabled } => {
                *effect = Some((target.clone(), *enabled));
                *enabled = !*enabled;
            }
            Self::Replace { at, len, blocks } => {
                let old = std::mem::take(blocks);
                let end = *at + *len;
                *len = old.len();
                *blocks = body.splice(*at..end, old).collect();
            }
            Self::Move { from, to } => {
                move_in_place(body, *from, *to);
                std::mem::swap(from, to);
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Step {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pair: Option<transfer::Pair>,
    changes: Vec<Change>,
    selection: Selection,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Typing {
    ContinueComposition,
    Insert,
    Backspace,
    Delete,
    Field(usize, u64),
    CanvasCell(u64),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Doc {
    pub body: Vec<Value>,
    #[serde(default)]
    quick: bool,
    pub anchor: Pos,
    pub caret: Pos,
    #[serde(skip)]
    marks: Option<Value>,
    #[serde(skip)]
    typing: Option<(Typing, Pos, Instant)>,
    #[serde(skip)]
    pub(crate) placements: crate::editor_location::Marks,
    past: Vec<Step>,
    truncated: bool,
    future: Vec<Step>,
    #[serde(skip)]
    revision: u64,
    #[serde(skip)]
    link_change: Option<(String, bool)>,
}

impl Doc {
    pub fn new(mut body: Vec<Value>) -> Self {
        if body.is_empty() {
            body.push(paragraph())
        }
        Self {
            body,
            quick: false,
            anchor: Pos::default(),
            caret: Pos::default(),
            marks: None,
            typing: None,
            placements: Default::default(),
            past: vec![],
            truncated: false,
            future: vec![],
            revision: 0,
            link_change: None,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn text(&self, row: usize) -> String {
        self.body.get(row).map(block_text).unwrap_or_default()
    }
    #[cfg(test)]
    fn plain(&self) -> String {
        videron_map::storage::editor_plain(&self.body)
    }
    fn ordered(&self) -> Selection {
        (self.anchor.min(self.caret), self.anchor.max(self.caret))
    }
}

fn paragraph() -> Value {
    json!({"type":"paragraph","runs":[]})
}
fn kind(block: &Value) -> &str {
    block["type"].as_str().unwrap_or_default()
}
fn prose(block: &Value) -> bool {
    matches!(
        kind(block),
        "paragraph" | "heading" | "subheading" | "quote"
    )
}
fn list(block: &Value) -> &str {
    if kind(block) == "paragraph" {
        block["listStyle"].as_str().unwrap_or_default()
    } else {
        ""
    }
}
fn depth(block: &Value) -> usize {
    block["indent"].as_u64().unwrap_or(0).min(8) as usize
}
fn drop_field(block: &mut Value, key: &str) {
    if let Some(fields) = block.as_object_mut() {
        fields.remove(key);
    }
}
fn set_style(block: &mut Value, style: &str) {
    let is_list = matches!(
        style,
        "bullet" | "decimal" | "parenthesis" | "task" | "task-choice"
    );
    if is_list {
        block["type"] = "paragraph".into();
        block["listStyle"] = style.into();
    } else {
        block["type"] = style.into();
        drop_field(block, "listStyle");
    }
    if !matches!(
        (style, block["taskState"].as_str()),
        ("task" | "task-choice", Some("done")) | ("task-choice", Some("cancelled"))
    ) {
        drop_field(block, "taskState");
    }
}

fn continued(block: &Value) -> Value {
    let mut next = paragraph();
    if depth(block) > 0 {
        next["indent"] = depth(block).into();
    }
    if !list(block).is_empty() {
        next["listStyle"] = list(block).into();
    }
    next
}

fn raw(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn runs(b: &Value) -> &[Value] {
    b["runs"].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Read text without materialising a complete paragraph for each cursor
/// position or selected fragment. Runs are individually valid UTF-8.
fn text_chunks(block: &Value) -> impl Iterator<Item = &str> {
    let parts = if prose(block) { runs(block) } else { &[] };
    parts
        .iter()
        .map(|run| raw(&run["text"]))
        .chain((kind(block) == "code").then(|| raw(&block["text"])))
}

pub(super) fn block_text(block: &Value) -> String {
    text_chunks(block).collect()
}

fn block_len(block: &Value) -> usize {
    text_chunks(block).map(str::len).sum()
}

fn clamp_byte(block: &Value, byte: usize) -> usize {
    let mut offset = 0;
    for text in text_chunks(block) {
        if byte <= offset + text.len() {
            return offset + text.floor_char_boundary(byte - offset);
        }
        offset += text.len();
    }
    offset
}

fn append_range(block: &Value, range: Range<usize>, output: &mut String) {
    if range.is_empty() {
        return;
    }
    let mut offset = 0;
    for text in text_chunks(block) {
        if offset >= range.end {
            break;
        }
        let start = range.start.saturating_sub(offset);
        let end = (range.end - offset).min(text.len());
        if start < end {
            output.push_str(&text[start..end]);
        }
        offset += text.len();
    }
}

/// Keep unknown properties and JSON key order. The caller immediately
/// replaces this field, so copying the displaced text or runs is wasteful.
fn metadata(record: &Value, field: &str) -> Value {
    let Some(fields) = record.as_object() else {
        return record.clone();
    };
    Value::Object(
        fields
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    if key == field {
                        Value::Null
                    } else {
                        value.clone()
                    },
                )
            })
            .collect(),
    )
}
// UTF-8 boundaries have already been validated by Doc::select.
fn slice(block: &Value, range: Range<usize>) -> Vec<Value> {
    let mut offset = 0;
    let mut out = vec![];
    for run in runs(block) {
        if offset >= range.end {
            break;
        }
        let text = raw(&run["text"]);
        let start = range.start.saturating_sub(offset);
        let end = range.end.saturating_sub(offset).min(text.len());
        if start < end {
            if start == 0 && end == text.len() {
                out.push(run.clone());
            } else {
                let mut part = metadata(run, "text");
                part["text"] = text[start..end].into();
                out.push(part);
            }
        }
        offset += text.len();
    }
    out
}

fn apply_mark(run: &mut Value, key: &str, value: &Value) {
    if key == "href" {
        drop_field(run, "folderPath")
    }
    if key == "folderPath" {
        drop_field(run, "href")
    }
    if value.is_null() || value == false || value == "" {
        drop_field(run, key);
    } else {
        run[key] = value.clone()
    }
}

fn span(a: Pos, b: Pos, row: usize) -> Range<usize> {
    let start = if row == a.row { a.byte } else { 0 };
    let end = if row == b.row { b.byte } else { usize::MAX };
    start..end
}
