//! Validate each requested match against its original field, then publish
//! only after expansion of the whole transaction has succeeded.
use super::*;
use crate::note_find::{Row, Template};

#[derive(Debug, Default)]
pub struct Outcome {
    pub count: usize,
    pub skipped: usize,
    /// End in the new field for a single replacement, in UTF-8 bytes.
    pub next: Option<usize>,
}

enum Update {
    Text(usize, &'static str, String),
    Block(usize, usize, Value),
    Sheet(usize, Vec<(usize, String)>),
}

#[derive(Default)]
struct Plan {
    edits: Vec<Update>,
    outcome: Outcome,
}

impl Plan {
    fn apply(self, board: &mut Value) -> Outcome {
        let mut frames = Vec::new();
        for edit in self.edits {
            let elements = &mut board["elements"];
            match edit {
                Update::Text(i, key, text) => elements[i][key] = text.into(),
                Update::Block(i, row, block) => {
                    elements[i]["body"][row] = block;
                    if frames.last() != Some(&i) {
                        frames.push(i);
                    }
                }
                Update::Sheet(i, mut edits) => {
                    // A dense sheet can have 26,000 edits. Walk it just once
                    // in storage order, with no copied keys or extra lookups.
                    if !edits.is_sorted_by_key(|e| e.0) {
                        edits.sort_unstable_by_key(|e| e.0);
                    }
                    let mut changes = edits.into_iter().peekable();
                    let mut slot = 0;
                    elements[i]["cells"]
                        .as_object_mut()
                        .unwrap()
                        .retain(|_, value| {
                            let edit = changes.next_if(|e| e.0 == slot);
                            slot += 1;
                            if let Some((_, text)) = edit {
                                if text.is_empty() {
                                    return false;
                                }
                                *value = Value::String(text);
                            }
                            true
                        });
                }
            }
        }
        // The text mirror must agree with the formatted body after reopen.
        for i in frames {
            let e = &mut board["elements"][i];
            let mut plain = String::new();
            for (row, b) in e["body"].as_array().unwrap().iter().enumerate() {
                if row > 0 {
                    plain.push('\n');
                }
                if let Some(text) = block_text(b) {
                    plain.push_str(&text);
                }
            }
            e["text"] = plain.into();
        }
        self.outcome
    }
}

impl Query {
    // Match on the complete source again. This also handles formerly valid
    // ranges whose neighboring word characters or anchors have changed.
    fn rewrite(
        &self,
        source: &str,
        group: &[Hit],
        template: &mut Template<'_>,
        block: Option<&Value>,
    ) -> Result<Option<(Value, usize, usize)>, &'static str> {
        let mut requested = group.iter().peekable();
        let mut row = block.map(|b| Row::new(b, source));
        let mut out = if block.is_none() {
            String::with_capacity(source.len().max(template.literal().map_or(0, str::len)))
        } else {
            String::new()
        };
        let mut last = 0;
        let mut count = 0;
        let mut next = 0;
        let mut error = None;
        self.visit(source, |range| {
            while requested
                .peek()
                .is_some_and(|h| h.range.start < range.start)
            {
                requested.next();
            }
            if let Some(h) = requested.next_if(|h| h.range == range)
                && !h.read_only
            {
                if let Some(r) = &mut row {
                    if template.literal() != Some(&source[range.clone()]) {
                        let parts = match template.expand(source, range.clone()) {
                            Ok(p) => p,
                            Err(e) => {
                                error = Some(e);
                                return false;
                            }
                        };
                        // Case conversion may reconstruct the source exactly. Leave
                        // the original runs intact, even inside a mixed batch.
                        if let [crate::note_find::ReplacementPart::Literal(s)] = parts.as_slice()
                            && s == &source[range.clone()]
                        {
                            return requested.peek().is_some();
                        }
                        let Some(end) = r.edit(range, &parts) else {
                            error = Some("Повторите поиск");
                            return false;
                        };
                        next = end;
                        count += 1;
                    }
                } else {
                    out.push_str(&source[last..range.start]);
                    let before = out.len();
                    if let Err(e) = template.append(source, range.clone(), &mut out) {
                        error = Some(e);
                        return false;
                    }
                    if out[before..] != source[range.clone()] {
                        count += 1;
                        next = out.len();
                    }
                    last = range.end;
                }
            }
            requested.peek().is_some()
        });
        if let Some(e) = error {
            return Err(e);
        }
        if count == 0 {
            return Ok(None);
        }
        let result = if let Some(row) = row {
            let Some(changed) = row.finish(block.unwrap()) else {
                return Ok(None);
            };
            changed
        } else {
            out.push_str(&source[last..]);
            if out == source {
                return Ok(None);
            }
            Value::String(out)
        };
        Ok(Some((result, count, next)))
    }

    pub fn replace(
        &self,
        board: &mut Value,
        hits: &[Hit],
        value: &str,
    ) -> Result<Outcome, &'static str> {
        self.replace_with_case(board, hits, value, false)
    }

    pub fn replace_with_case(
        &self,
        board: &mut Value,
        hits: &[Hit],
        value: &str,
        preserve_case: bool,
    ) -> Result<Outcome, &'static str> {
        if hits.is_empty() || private(board) {
            return Ok(Outcome::default());
        }
        if hits.len() > LIMIT {
            return Err("Слишком много совпадений. Уточните запрос");
        }
        let re = match &self.matcher {
            Matcher::Compiled(re) if self.expand => Some(re),
            _ => None,
        };
        let mut template = Template::new(re, value, hits.iter().filter(|h| !h.read_only).count())?
            .preserve_case(preserve_case);
        let mut plan = Plan::default();
        for group in hits.chunk_by(|a, b| a.index == b.index) {
            let i = group[0].index;
            let Some(e) = board["elements"].get(i) else {
                continue;
            };
            if hidden(e) || e["locked"] == true {
                continue;
            }
            if e["type"] == "table" {
                // Both sequences are ordered. Resolve sparse/legacy addresses once.
                let mut keys = cells(e).into_iter().peekable();
                let mut edits = Vec::new();
                for slice in group.chunk_by(|a, b| a.field == b.field) {
                    let field = slice[0].field;
                    if slice[0].read_only {
                        continue;
                    }
                    while keys.peek().is_some_and(|v| v.0 < field) {
                        keys.next();
                    }
                    let Some((_, slot, cell)) = keys.next_if(|v| v.0 == field) else {
                        continue;
                    };
                    let Some(text) = cell_text(cell) else {
                        continue;
                    };
                    if read_only(e, field, &text) {
                        continue;
                    }
                    if let Some((Value::String(s), n, end)) =
                        self.rewrite(&text, slice, &mut template, None)?
                    {
                        // Never turn a data cell into executable spreadsheet syntax,
                        // even via a capture group or deletion of a leading prefix.
                        if s.trim_start().starts_with('=') || s.len() > CELL_BYTES.max(text.len()) {
                            plan.outcome.skipped += n;
                            continue;
                        }
                        edits.push((slot, s));
                        plan.outcome.count += n;
                        plan.outcome.next = Some(end);
                    }
                }
                if !edits.is_empty() {
                    plan.edits.push(Update::Sheet(i, edits));
                }
            } else if let Some(field) = plain_field(e) {
                if group[0].field != field {
                    continue;
                }
                let key = if field == Field::Text {
                    "text"
                } else {
                    "label"
                };
                let Some(text) = e[key].as_str() else {
                    continue;
                };
                if let Some((Value::String(s), n, end)) =
                    self.rewrite(text, group, &mut template, None)?
                {
                    if field == Field::Label
                        && s.len() > CAPTION_CHARS
                        && s.chars().count() > CAPTION_CHARS.max(text.chars().count())
                    {
                        plan.outcome.skipped += n;
                        continue;
                    }
                    plan.edits.push(Update::Text(i, key, s));
                    plan.outcome.count += n;
                    plan.outcome.next = Some(end);
                }
            } else if e["type"] == "text" {
                for slice in group.chunk_by(|a, b| a.field == b.field) {
                    let Field::Body(j) = slice[0].field else {
                        continue;
                    };
                    let Some(block) = e["body"].get(j) else {
                        continue;
                    };
                    if block["locked"] == true {
                        continue;
                    }
                    let Some(text) = block_text(block) else {
                        continue;
                    };
                    if let Some((b, n, end)) =
                        self.rewrite(&text, slice, &mut template, Some(block))?
                    {
                        plan.edits.push(Update::Block(i, j, b));
                        plan.outcome.count += n;
                        plan.outcome.next = Some(end);
                    }
                }
            }
        }
        Ok(plan.apply(board))
    }
}

/// Compatibility entry point for callers that search for literal text.
pub fn replace(board: &mut Value, hits: &[Hit], query: &str, value: &str) -> usize {
    Query::new(query, Default::default())
        .and_then(|q| q.replace(board, hits, value))
        .map_or(0, |v| v.count)
}
