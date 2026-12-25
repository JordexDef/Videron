//! Bind map overlays to the original Videron table format. Cache the entries
//! of an open source note together so that every target shares one calculation.
use crate::{
    canvas_model::{table_name, unique_table_name},
    legacy_note::private,
    legacy_table::{self, Projection, Table},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{borrow::Cow, collections::HashSet};

/// Persist only the reference. Values, titles and body indices can all change.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub source_id: String,
    pub table_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    pub range: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub table_id: String,
    /// Position in the original body. None denotes a canvas note.
    pub block: Option<usize>,
    pub block_id: Option<String>,
    pub table: Table,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    pub row: usize,
    pub col: usize,
    pub end_row: usize,
    pub end_col: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Metric {
    Series(Vec<Option<f64>>),
    Progress { value: f64, goal: f64, ratio: f64 },
}

struct Board<'a> {
    index: Option<usize>,
    id: Option<&'a str>,
    elements: &'a [Value],
}

fn boards(note: &Value) -> impl Iterator<Item = Board<'_>> {
    let canvas = note["type"] == "canvas";
    let body = note["body"]
        .as_array()
        .filter(|_| !canvas)
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, b)| b["type"] == "drawing")
        .map(|(i, b)| (Some(i), b));
    canvas
        .then_some((None, note))
        .into_iter()
        .chain(body)
        .filter_map(|(index, block)| {
            let board = block.get("board").unwrap_or(block);
            if private(block) || private(board) {
                return None;
            }
            Some(Board {
                index,
                id: index
                    .and_then(|_| block["mapMetricSource"].as_str())
                    .filter(|s| !s.is_empty()),
                elements: board["elements"].as_array()?,
            })
        })
}

fn table_id(raw: &Value) -> Option<&str> {
    if raw["type"] != "table" || private(raw) {
        return None;
    }
    raw["id"].as_str().filter(|s| !s.is_empty())
}

/// Cheap prefilter for the source menu. No formula work, image decoding or
/// traversal of cell contents for notes that the user never selects.
pub fn has_tables(note: &Value) -> bool {
    !private(note) && boards(note).any(|b| b.elements.iter().any(|e| table_id(e).is_some()))
}

/// The table engine already accepts borrowed boards. Keep that path for
/// normal files. Imported duplicate names and IDs need a board-local repair
/// before evaluating references, without mutating the note or copying images.
fn sheets(elements: &[Value], headers_only: bool) -> Option<Cow<'_, [Value]>> {
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut normalized = Vec::new();
    let mut repair = false;
    for raw in elements.iter().filter(|e| e["type"] == "table") {
        if !table_id(raw).is_some_and(|id| ids.insert(id)) {
            repair = true;
            continue;
        }
        let name = table_name(raw);
        let short = name.chars().take(80).collect::<String>();
        let unique = unique_table_name(&mut names, &short);
        repair |= name != unique;
        normalized.push((raw, unique));
    }
    if normalized.is_empty() {
        return None;
    }
    if !repair {
        return Some(Cow::Borrowed(elements));
    }
    Some(Cow::Owned(
        normalized
            .into_iter()
            .map(|(raw, name)| {
                let mut table = Value::Object(
                    raw.as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(k, _)| !headers_only || *k != "cells")
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                );
                table["name"] = name.into();
                table
            })
            .collect(),
    ))
}

/// Only call this for the selected source or when its revision changes.
/// Keep inline boards separate to preserve local formula name resolution.
pub fn tables(note: &Value) -> Vec<Entry> {
    entries(note, Projection::Display)
}

/// For overlays only. Use tables() when the user needs formatted cell text.
pub fn numeric_tables(note: &Value) -> Vec<Entry> {
    entries(note, Projection::Numbers)
}

/// Identical positions, names and bounds without evaluating any formulas.
pub fn table_headers(note: &Value) -> Vec<Entry> {
    entries(note, Projection::Headers)
}

fn entries(note: &Value, mode: Projection) -> Vec<Entry> {
    if private(note) {
        return Vec::new();
    }
    let inputs: Vec<_> = boards(note)
        .filter_map(|b| {
            Some((
                b.index,
                b.id,
                sheets(b.elements, mode == Projection::Headers)?,
            ))
        })
        .collect();
    let refs: Vec<_> = inputs.iter().map(|(_, _, e)| e.as_ref()).collect();
    let books = legacy_table::project(&refs, mode);
    let mut entries = Vec::new();
    for ((block, id, elements), projected) in inputs.iter().zip(books) {
        for (raw, table) in elements.iter().zip(projected) {
            if let (Some(table), Some(table_id)) = (table, table_id(raw)) {
                entries.push(Entry {
                    table_id: table_id.to_owned(),
                    block: *block,
                    block_id: id.map(str::to_owned),
                    table,
                });
            }
        }
    }
    entries
}

/// Resolve against the source note's entries. Never fall back to another
/// block when a recorded block ID disappears or an old ID becomes ambiguous.
pub fn source(entries: &[Entry], binding: &Binding) -> Option<usize> {
    let block = binding.block_id.as_deref().filter(|s| !s.is_empty());
    let mut found = entries.iter().enumerate().filter(|(_, e)| {
        e.table_id == binding.table_id
            && (block.is_none() || e.block.is_some() && e.block_id.as_deref() == block)
    });
    let (index, _) = found.next()?;
    found.next().is_none().then_some(index)
}

pub fn address(row: usize, col: usize) -> String {
    let label = legacy_table::column(col);
    if row >= 500 || label.is_empty() {
        return String::new();
    }
    format!("{label}{}", row + 1)
}

fn span(row: usize, col: usize, end_row: usize, end_col: usize) -> String {
    let first = address(row, col);
    if row == end_row && col == end_col {
        first
    } else {
        format!("{first}:{}", address(end_row, end_col))
    }
}

/// A note binds one row or column. A folder or grid binds exactly one cell.
pub fn parse_range(text: &str, table: &Table, area: bool) -> Option<Range> {
    let mut parts = text.split(':').map(|s| legacy_table::coordinates(s.trim()));
    let (r, c) = parts.next()??;
    let (y, x) = match parts.next() {
        None => (r, c),
        Some(other) if !area => other?,
        _ => return None,
    };
    if parts.next().is_some()
        || r != y && c != x
        || r.max(y) >= table.rows
        || c.max(x) >= table.cols
    {
        return None;
    }
    let (row, col, end_row, end_col) = (r.min(y), c.min(x), r.max(y), c.max(x));
    Some(Range {
        row,
        col,
        end_row,
        end_col,
        text: span(row, col, end_row, end_col),
    })
}

pub fn cell(entry: &Entry, row: usize, col: usize) -> String {
    entry.table.cell(row, col).text.clone()
}

pub fn suggested(entry: &Entry, area: bool) -> String {
    let table = &entry.table;
    let first = (0..table.rows)
        .flat_map(|r| (0..table.cols).map(move |c| (r, c)))
        .find(|&(r, c)| {
            let cell = table.cell(r, c);
            !cell.header && cell.number.is_some_and(f64::is_finite)
        });
    let Some((r, c)) = first else {
        return if area {
            "A1".into()
        } else {
            format!("A1:A{}", table.rows.min(5))
        };
    };
    if area {
        return address(r, c);
    }
    let filled = |r, c| {
        let cell = table.cell(r, c);
        !cell.header && !cell.text.is_empty()
    };
    // Match the source picker: the axis with more occupied cells wins,
    // preferring vertical series on ties. Interior gaps remain in the range.
    let mut across = (0, r, c);
    let mut down = (0, r, c);
    for x in c..table.cols {
        if filled(r, x) {
            across = (across.0 + 1, r, x);
        }
    }
    for y in r..table.rows {
        if filled(y, c) {
            down = (down.0 + 1, y, c);
        }
    }
    let (_, y, x) = if across.0 > down.0 { across } else { down };
    span(r, c, y, x)
}

/// Read from previously evaluated numeric cells. Localized text, errors and
/// missing values must never be treated as zero.
pub fn read(binding: &Binding, area: bool, entry: &Entry) -> Option<Metric> {
    let table = &entry.table;
    let range = parse_range(&binding.range, table, area)?;
    let number = |r, c| table.cell(r, c).number.filter(|n| n.is_finite());
    if area {
        let goal = binding.goal.filter(|g| g.is_finite() && *g > 0.)?;
        let value = number(range.row, range.col)?;
        return Some(Metric::Progress {
            value,
            goal,
            ratio: (value / goal).clamp(0., 1.),
        });
    }
    let count = 1 + (range.end_row - range.row) + (range.end_col - range.col);
    let mut data = Vec::with_capacity(count);
    for row in range.row..=range.end_row {
        for col in range.col..=range.end_col {
            data.push(number(row, col));
        }
    }
    data.iter()
        .any(Option::is_some)
        .then_some(Metric::Series(data))
}
