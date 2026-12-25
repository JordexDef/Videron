//! Search only the canvas's user-visible text fields, never its serialized JSON.
//! Ranges are UTF-8 bytes in the original strings. A single replace call edits
//! the caller's working board, leaving the editor in control of undo and save.
use crate::{
    legacy_note::private,
    legacy_table::{column, coordinates},
};
use serde_json::Value;
use std::{
    borrow::Cow,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// Keep one extra result to distinguish an exact count from a truncated search.
pub const LIMIT: usize = 100_000;
pub const MAX_INSERT_BYTES: usize = crate::legacy_history::SIZE;
// Keep new values inside the bounds of legacy_table and the caption editor.
const CELL_BYTES: usize = 32_768;
const CAPTION_CHARS: usize = 2048;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Field {
    Body(usize),
    Text,
    Label,
    Cell(usize, usize),
}

/// Frozen at panel open. Axes are sorted, including any disjoint headers.
/// Keep O(rows + columns) indices, not one entry for each selected cell.
pub struct CellScope {
    pub index: usize,
    pub rows: Vec<usize>,
    pub columns: Vec<usize>,
}

impl CellScope {
    fn contains(&self, field: Field) -> bool {
        matches!(field, Field::Cell(r, c) if self.rows.binary_search(&r).is_ok()
            && self.columns.binary_search(&c).is_ok())
    }
}

pub enum Scope<'a> {
    Objects(&'a [usize]),
    Cells(&'a CellScope),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hit {
    pub index: usize,
    pub field: Field,
    pub range: Range<usize>,
    pub read_only: bool,
}

/// Search a literal needle lowercased once by the caller. Return false from
/// the callback to stop. Project offsets in one forward pass instead of
/// allocating a byte-offset table per character of every matching block.
pub fn for_matches(text: &str, lowercase_needle: &str, mut emit: impl FnMut(Range<usize>) -> bool) {
    if text.is_empty() || lowercase_needle.is_empty() {
        return;
    }
    let ascii = text.is_ascii();
    let lower = if ascii && !text.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(text.to_lowercase())
    };
    let (mut original, mut folded) = (0, 0);
    let mut project = |offset: usize| {
        if ascii {
            return Some(offset);
        }
        while folded < offset {
            let ch = text[original..].chars().next()?;
            original += ch.len_utf8();
            folded += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        }
        // A partial match in a lowercased expansion (e.g. İ) has no
        // corresponding whole character in the original.
        (offset == folded).then_some(original)
    };
    for (start, matched) in lower.match_indices(lowercase_needle) {
        if let Some(a) = project(start)
            && let Some(b) = project(start + matched.len())
            && !emit(a..b)
        {
            break;
        }
    }
}

fn hidden(v: &Value) -> bool {
    private(v) || v["isDeleted"] == true || v.get("folderPath").is_some()
}

fn block_text(block: &Value) -> Option<Cow<'_, str>> {
    if hidden(block) {
        return None;
    }
    match block["type"].as_str()? {
        "code" => Some(Cow::Borrowed(block["text"].as_str()?)),
        "paragraph" | "heading" | "subheading" | "quote" => {
            let runs = block["runs"].as_array()?;
            if runs.iter().any(private) {
                return None;
            }
            if let [r] = runs.as_slice() {
                return Some(Cow::Borrowed(r["text"].as_str()?));
            }
            let mut text = String::new();
            for run in runs {
                text.push_str(run["text"].as_str()?)
            }
            Some(Cow::Owned(text))
        }
        _ => None,
    }
}

fn plain_field(e: &Value) -> Option<Field> {
    match e["type"].as_str()? {
        "text" if e["body"].is_null() || e["body"].as_array().is_some_and(Vec::is_empty) => {
            Some(Field::Text)
        }
        "rect" | "ellipse" | "diamond" => Some(Field::Label),
        _ => None,
    }
}

fn cell_text(cell: &Value) -> Option<Cow<'_, str>> {
    match cell {
        Value::String(s) if !s.is_empty() => Some(Cow::Borrowed(s)),
        Value::Number(n) => Some(Cow::Owned(n.to_string())),
        _ => None,
    }
}

fn dimensions(e: &Value) -> (usize, usize) {
    let rows = e["rows"].as_f64().unwrap_or(5.).clamp(1., 500.) as usize;
    let cols = e["cols"].as_f64().unwrap_or(4.).clamp(1., 52.) as usize;
    (rows, cols)
}

/// Remember storage order to preserve lowercase and absolute addresses. If a
/// malformed sheet has two values for the same cell, don't edit either one:
/// the legacy renderer and the input field can show different values there.
fn cells(e: &Value) -> Vec<(Field, usize, &Value)> {
    let Some(raw) = e["cells"].as_object() else {
        return Vec::new();
    };
    let (rows, cols) = dimensions(e);
    // In a newly filled table the cells are already in row-major order.
    // Keep references together and only sort sheets edited out of sequence.
    let mut entries = Vec::with_capacity(raw.len().min(rows * cols));
    for (slot, (addr, v)) in raw.iter().enumerate() {
        if let Some((r, c)) = coordinates(addr)
            && r < rows
            && c < cols
            && (v.is_number() || v.as_str().is_some_and(|s| !s.is_empty()))
        {
            entries.push((Field::Cell(r, c), slot, v));
        }
    }
    if !entries.is_sorted_by_key(|e| e.0) {
        entries.sort_unstable_by_key(|e| e.0);
    }
    entries.dedup_by(|a, b| {
        if a.0 != b.0 {
            return false;
        }
        b.1 = usize::MAX;
        true
    });
    entries.retain(|(_, slot, _)| *slot != usize::MAX);
    entries
}

fn read_only(e: &Value, field: Field, text: &str) -> bool {
    e["locked"] == true
        || match field {
            Field::Cell(..) => text.trim_start().starts_with('='),
            Field::Body(i) => e["body"][i]["locked"] == true,
            _ => false,
        }
}

mod replace;
pub use replace::{Outcome, replace};
/// Keep the fast literal search for the default mode. Advanced modes share
/// the exact word assertions, regex flags and group syntax with the editor.
pub struct Query {
    matcher: Matcher,
    expand: bool,
}
enum Matcher {
    Literal(String),
    Compiled(regex::Regex),
}

impl Query {
    pub fn new(query: &str, options: crate::note_find::Options) -> Result<Self, &'static str> {
        if query.is_empty() {
            return Err("Введите запрос");
        }
        let matcher = if options == Default::default() {
            Matcher::Literal(query.to_lowercase())
        } else {
            Matcher::Compiled(options.compile(query)?)
        };
        Ok(Self {
            matcher,
            expand: options.regex,
        })
    }

    fn visit(&self, text: &str, mut emit: impl FnMut(Range<usize>) -> bool) {
        match &self.matcher {
            Matcher::Literal(needle) => for_matches(text, needle, emit),
            Matcher::Compiled(re) => {
                for m in re.find_iter(text) {
                    if !emit(m.range()) {
                        break;
                    }
                }
            }
        }
    }

    pub fn find(&self, board: &Value) -> Result<Vec<Hit>, &'static str> {
        self.find_in(board, None)
    }

    // Filter before touching an element's fields. An empty selection never
    // falls back to global replacement, even on an oversized board.
    pub fn find_in(
        &self,
        board: &Value,
        selection: Option<Scope<'_>>,
    ) -> Result<Vec<Hit>, &'static str> {
        let cancel = AtomicBool::new(false);
        let mut scan = Scan::new(self, &cancel, Instant::now() + Duration::from_millis(500));
        visit_fields(board, selection, |index, field, text, read_only| {
            scan.add(index, field, text, read_only)
        });
        scan.finish()
    }
}

// Use the same visibility, selection and formula rules both for immediate
// search and for an owned projection passed to the desktop worker.
fn visit_fields(
    board: &Value,
    selection: Option<Scope<'_>>,
    mut visit: impl FnMut(usize, Field, &str, bool) -> bool,
) {
    if private(board) {
        return;
    }
    let (selected, sheet) = match selection {
        None => (None, None),
        Some(Scope::Objects(ids)) => (
            Some(
                ids.iter()
                    .copied()
                    .collect::<std::collections::HashSet<_>>(),
            ),
            None,
        ),
        Some(Scope::Cells(cells)) => (None, Some(cells)),
    };
    for (index, e) in board["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if sheet.is_some_and(|s| s.index != index || e["type"] != "table")
            || selected.as_ref().is_some_and(|ids| !ids.contains(&index))
            || hidden(e)
        {
            continue;
        }
        let mut scan = |field, text: &str| visit(index, field, text, read_only(e, field, text));
        if let Some(field) = plain_field(e) {
            let key = if field == Field::Text {
                "text"
            } else {
                "label"
            };
            if let Some(text) = e[key].as_str()
                && !text.is_empty()
                && !scan(field, text)
            {
                return;
            }
        } else if e["type"] == "text" {
            for (i, b) in e["body"].as_array().into_iter().flatten().enumerate() {
                if let Some(text) = block_text(b)
                    && !scan(Field::Body(i), &text)
                {
                    return;
                }
            }
        } else if e["type"] == "table" {
            for (field, _, value) in cells(e) {
                if sheet.is_some_and(|s| !s.contains(field)) {
                    continue;
                }
                if let Some(text) = cell_text(value)
                    && !scan(field, &text)
                {
                    return;
                }
            }
        }
    }
}

struct Record {
    index: usize,
    field: Field,
    text: zeroize::Zeroizing<String>,
    read_only: bool,
}

/// An immutable list of visible fields. Includes neither board JSON nor
/// credentials, media, links or inaccessible field contents.
pub struct Snapshot(Vec<Record>);

impl Snapshot {
    pub fn new(board: &Value, selection: Option<Scope<'_>>) -> Self {
        let mut fields = Vec::new();
        visit_fields(board, selection, |index, field, text, read_only| {
            fields.push(Record {
                index,
                field,
                text: zeroize::Zeroizing::new(text.to_owned()),
                read_only,
            });
            true
        });
        Self(fields)
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> + Clone {
        self.0.iter().map(|record| record.text.as_str())
    }

    pub fn find(
        &self,
        query: &Query,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> Result<Vec<Hit>, &'static str> {
        let mut scan = Scan::new(query, cancel, deadline);
        for r in &self.0 {
            if !scan.add(r.index, r.field, &r.text, r.read_only) {
                break;
            }
        }
        scan.finish()
    }
}

struct Scan<'a> {
    query: &'a Query,
    cancel: &'a AtomicBool,
    deadline: Instant,
    hits: Vec<Hit>,
}

impl<'a> Scan<'a> {
    fn new(query: &'a Query, cancel: &'a AtomicBool, deadline: Instant) -> Self {
        Self {
            query,
            cancel,
            deadline,
            hits: Vec::new(),
        }
    }

    fn live(&self) -> bool {
        !self.cancel.load(Ordering::Relaxed) && Instant::now() < self.deadline
    }

    fn add(&mut self, index: usize, field: Field, text: &str, read_only: bool) -> bool {
        if !self.live() {
            return false;
        }
        self.query.visit(text, |range| {
            self.hits.push(Hit {
                index,
                field,
                range,
                read_only,
            });
            self.hits.len() <= LIMIT && (self.hits.len() % 64 != 0 || self.live())
        });
        self.hits.len() <= LIMIT && self.live()
    }

    fn finish(self) -> Result<Vec<Hit>, &'static str> {
        if !self.live() {
            return Err("Поиск занял слишком много времени. Уточните запрос");
        }
        Ok(self.hits)
    }
}

pub fn find(board: &Value, query: &str) -> Vec<Hit> {
    Query::new(query, Default::default())
        .and_then(|q| q.find(board))
        .unwrap_or_default()
}
/// The source of a hit, e.g. for displaying a formula rather than its result.
pub fn source<'a>(board: &'a Value, hit: &Hit) -> Option<Cow<'a, str>> {
    let e = board["elements"].get(hit.index)?;
    if private(board) || hidden(e) {
        return None;
    }
    match hit.field {
        Field::Cell(r, c) if e["type"] == "table" => {
            let (rows, cols) = dimensions(e);
            if r >= rows || c >= cols {
                return None;
            }
            // Most tables use A1. Avoid rebuilding the sorted cell index
            // on each navigation step. Only old spellings require a scan.
            let raw = e["cells"].as_object()?;
            let key = format!("{}{}", column(c), r + 1);
            if let Some(text) = raw.get(&key).and_then(cell_text) {
                return Some(text);
            }
            raw.iter().find_map(|(addr, v)| {
                (coordinates(addr) == Some((r, c)))
                    .then(|| cell_text(v))
                    .flatten()
            })
        }
        Field::Body(row) if e["type"] == "text" => block_text(&e["body"][row]),
        Field::Text if plain_field(e) == Some(Field::Text) => {
            Some(Cow::Borrowed(e["text"].as_str()?))
        }
        Field::Label if plain_field(e) == Some(Field::Label) => {
            Some(Cow::Borrowed(e["label"].as_str()?))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn worker_snapshot_is_scoped_and_excludes_private_or_mirrored_fields() {
        let board = json!({"elements":[
            {"type":"text","text":"old mirror","body":[
                {"type":"paragraph","runs":[{"text":"ко"},{"text":"т"}]},
                {"type":"paragraph","runs":[{"text":"secret","password":"secret"}]}
            ]},
            {"type":"rect","label":"кот","locked":true},
            {"type":"table","rows":2,"cols":2,"cells":{"B2":"=кот","A1":"кот","Z9":"outside"}},
            {"type":"text","text":"deleted","isDeleted":true},
            {"type":"text","text":"secret","sealed":{}},
            {"type":"rect","label":"hidden","folderPath":"hidden"}
        ]});
        let snapshot = Snapshot::new(&board, None);
        assert_eq!(
            snapshot.texts().collect::<Vec<_>>(),
            ["кот", "кот", "кот", "=кот"]
        );
        let query = Query::new(
            "к[о]т",
            crate::note_find::Options {
                regex: true,
                ..Default::default()
            },
        )
        .unwrap();
        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + Duration::from_secs(2);
        let hits = snapshot.find(&query, &cancel, deadline).unwrap();
        assert_eq!(hits, query.find(&board).unwrap());
        assert_eq!(
            hits.iter().map(|h| h.read_only).collect::<Vec<_>>(),
            [false, true, false, true]
        );
        let scope = CellScope {
            index: 2,
            rows: vec![1],
            columns: vec![1],
        };
        let cell = Snapshot::new(&board, Some(Scope::Cells(&scope)));
        assert_eq!(cell.find(&query, &cancel, deadline).unwrap(), hits[3..]);
        assert!(
            Snapshot::new(&board, Some(Scope::Objects(&[])))
                .texts()
                .next()
                .is_none()
        );
        assert!(snapshot.find(&query, &cancel, Instant::now()).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(snapshot.find(&query, &cancel, deadline).is_err());
    }

    #[test]
    fn unicode_matches_are_in_original_utf8_bytes_and_stop_on_request() {
        let s = "☀ İ Kİ КиТ кит КИТ";
        let mut words = vec![];
        for_matches(s, "кит", |range| {
            words.push(&s[range]);
            words.len() < 2
        });
        assert_eq!(words, ["КиТ", "кит"]);
        for_matches(s, "i", |_| {
            panic!("cannot replace half of a lowercase expansion")
        });
        let mut dot = vec![];
        for_matches(s, "i\u{307}", |r| {
            dot.push(&s[r]);
            true
        });
        assert_eq!(dot, ["İ", "İ"]);
        let mut b = json!({"elements":[{"type":"text","text":"İ🙂 МИР\nмир"}]});
        let hits = find(&b, "МиР");
        assert_eq!(hits.len(), 2);
        assert_eq!(replace(&mut b, &hits[1..], "Мир", "земля"), 1);
        assert_eq!(b["elements"][0]["text"], "İ🙂 МИР\nземля");
        assert_eq!(replace(&mut b, &hits[1..], "Мир", "ещё"), 0);
    }

    #[test]
    fn a_hit_across_runs_keeps_formatting_and_updates_only_plain_text_mirror() {
        let mut b = json!({"elements":[
            {"type":"text","angle":33,"text":"stale","body":[
                {"type":"paragraph","listStyle":"task","taskState":"done","runs":[
                    {"text":"✦ Ма","bold":true,"color":"#b9b9b9"},
                    {"text":"я","italic":true},
                    {"text":"к и МАЯК","href":"https://example.org/маяк","custom":3}
                ]},
                {"type":"code","language":"py","text":"# маяк\r\nx = 1"}
            ]},
            {"type":"rect","label":"маяк"},
            {"type":"text","text":"маяк"},
            {"type":"ellipse","label":"Маяк","locked":true}
        ]});
        let hits = find(&b, "маяк");
        assert_eq!(hits.len(), 6);
        assert_eq!(hits[0].field, Field::Body(0));
        assert_eq!(source(&b, &hits[0]).as_deref(), Some("✦ Маяк и МАЯК"));
        assert_eq!(hits[2].field, Field::Body(1));
        assert_eq!(hits[3].field, Field::Label);
        assert_eq!(hits[4].field, Field::Text);
        assert!(hits[5].read_only);
        assert_eq!(replace(&mut b, &hits, "маяк", "дом"), 5);
        let frame = &b["elements"][0];
        assert_eq!(frame["angle"], 33);
        assert_eq!(frame["body"][0]["taskState"], "done");
        assert_eq!(
            frame["body"][0]["runs"],
            json!([
                {"text":"✦ дом","bold":true,"color":"#b9b9b9"},
                {"text":" и дом","href":"https://example.org/маяк","custom":3}
            ])
        );
        assert_eq!(frame["body"][1]["text"], "# дом\r\nx = 1");
        assert_eq!(frame["text"], "✦ дом и дом\n# дом\r\nx = 1");
        assert_eq!(b["elements"][1]["label"], "дом");
        assert_eq!(b["elements"][2]["text"], "дом");
        assert_eq!(b["elements"][3]["label"], "Маяк");
        assert!(find(&b, "stale").is_empty());
    }

    #[test]
    fn ignores_private_payloads_metadata_and_paths() {
        let mut b = json!({"elements":[
            {"type":"credentials","text":"private","password":"private"},
            {"type":"text","folderPath":"private","text":"private"},
            {"type":"text","sealed":"private","text":"private"},
            {"type":"text","body":[
                {"type":"credentials","runs":[{"text":"private"}]},
                {"type":"heading","runs":[{"text":"visible","href":"private"}]},
                {"type":"quote","runs":[{"text":"private","vault":true}]},
                {"type":"code","text":"private","password":"private"}
            ],"text":"private"},
            {"type":"image","src":"private","alt":"private"},
            {"type":"table","name":"private","cells":{"A1":{"text":"private"}}},
            {"type":"diamond","label":"private","vault":{}}
        ]});
        assert!(find(&b, "private").is_empty());
        let hits = find(&b, "visible");
        assert_eq!(hits.len(), 1);
        b["elements"][3]["locked"] = true.into();
        let original = b.clone();
        assert_eq!(replace(&mut b, &hits, "visible", "changed"), 0);
        assert_eq!(b, original);
        b["sealed"] = "redacted".into();
        assert!(find(&b, "visible").is_empty());
        assert_eq!(source(&b, &hits[0]), None);
    }

    #[test]
    fn cells_are_sparse_ordered_and_formula_safe() {
        let mut b = json!({"elements":[
            {"type":"table","rows":3,"cols":2,"cells":{
                "b2":"10","A1":10,"$A$2":"=SUM(A1,10)","B1":"drop=A10",
                "A4":"10","C1":"10","A3":{},"not an address":"10"
            }}
        ]});
        let hits = find(&b, "10");
        assert_eq!(
            hits.iter().map(|h| h.field).collect::<Vec<_>>(),
            [
                Field::Cell(0, 0),
                Field::Cell(0, 1),
                Field::Cell(1, 0),
                Field::Cell(1, 1)
            ]
        );
        assert_eq!(source(&b, &hits[0]).as_deref(), Some("10"));
        assert_eq!(source(&b, &hits[2]).as_deref(), Some("=SUM(A1,10)"));
        assert_eq!(source(&b, &hits[3]).as_deref(), Some("10"));
        assert!(hits[2].read_only);
        assert_eq!(replace(&mut b, &hits, "10", "20"), 3);
        let raw = &b["elements"][0]["cells"];
        assert_eq!(raw["A1"], "20");
        assert_eq!(raw["$A$2"], "=SUM(A1,10)");
        assert_eq!(raw["b2"], "20");
        assert_eq!(raw["C1"], "10");
        assert_eq!(raw["A4"], "10");
        for (needle, replacement) in [("drop", ""), ("20", " =A1")] {
            let hits = find(&b, needle);
            assert_eq!(replace(&mut b, &hits[..1], needle, replacement), 0);
        }
        let hits = find(&b, "20");
        assert_eq!(replace(&mut b, &hits, "20", ""), 3);
        let raw = &b["elements"][0]["cells"];
        assert!(raw.get("A1").is_none() && raw.get("b2").is_none());
        assert_eq!(raw["$A$2"], "=SUM(A1,10)");
        assert_eq!(raw["B1"], "drop=A");
    }

    #[test]
    fn overlong_changes_and_ambiguous_cells_do_not_mask_stored_values() {
        let mut b = json!({"elements":[
            {"type":"rect","label":format!("{}x", "Я".repeat(CAPTION_CHARS-1))},
            {"type":"table","cells":{
                "A1":format!("{}x", "a".repeat(CELL_BYTES-2)),
                "A2":"x", "$a$2":"=x()"
            }}
        ]});
        let hits = find(&b, "x");
        assert_eq!(hits.len(), 2);
        let original = b.clone();
        assert_eq!(replace(&mut b, &hits, "x", "яя"), 0);
        assert_eq!(b, original);
        assert_eq!(replace(&mut b, &hits, "x", "я"), 2);
        assert_eq!(
            b["elements"][0]["label"],
            "Я".repeat(CAPTION_CHARS - 1) + "я"
        );
        let cells = &b["elements"][1]["cells"];
        assert_eq!(cells["A1"].as_str().unwrap().len(), CELL_BYTES);
        assert_eq!(cells["A2"], "x");
        assert_eq!(cells["$a$2"], "=x()");
        b["elements"][1]["rows"] = 1.into();
        b["elements"][1]["cols"] = 1.into();
        let outside = Hit {
            field: Field::Cell(1, 0),
            ..hits[1].clone()
        };
        assert!(source(&b, &outside).is_none());
    }

    #[test]
    fn rejects_truncated_bulk_edits_and_malformed_offsets_without_splitting_runs() {
        let mut b = json!({"elements":[
            {"type":"text","body":[{"type":"subheading","runs":[{"text":"Ма"},{"text":"як"}]}]},
            {"type":"rect","label":"a".repeat(LIMIT+10)}
        ]});
        let original = b.clone();
        let hits = find(&b, "a");
        assert_eq!(hits.len(), LIMIT + 1);
        assert_eq!(replace(&mut b, &hits, "a", "b"), 0);
        assert_eq!(replace(&mut b, &hits[..LIMIT], "a", &"b".repeat(512)), 0);
        let mut hits = find(&b, "маяк");
        assert_eq!(replace(&mut b, &hits, "маяк", "Маяк"), 0);
        hits[0].range = 1..4;
        assert_eq!(replace(&mut b, &hits, "маяк", "X"), 0);
        assert_eq!(b, original);
    }
}

#[cfg(test)]
mod advanced_tests;
