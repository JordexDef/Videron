//! Rebuild formatted runs in source order without flattening captured spans.
use serde_json::{Value, json};
use std::ops::Range;

fn runs(block: &Value) -> &[Value] {
    block["runs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
fn raw(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

pub fn with_runs(mut block: Value, parts: Vec<Value>) -> Value {
    // Keep runs compact during character-by-character input, including
    // unrecognised format attributes written by newer versions of Videron.
    let mut merged: Vec<Value> = Vec::new();
    for run in parts {
        if let Some(prev) = merged.last_mut()
            && let (Some(a), Some(b)) = (prev.as_object(), run.as_object())
            && a.len() == b.len()
            && a.iter().all(|(k, v)| k == "text" || Some(v) == b.get(k))
            && let Value::String(text) = &mut prev["text"]
        {
            text.push_str(raw(&run["text"]));
        } else {
            merged.push(run)
        }
    }
    block["runs"] = Value::Array(merged);
    block
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplacementPart {
    Literal(String),
    Capture(Range<usize>),
    /// A capture with the first Unicode scalar replaced, retaining its
    /// original run's attributes for every character of the new head.
    // Keep this uncommon case out-of-line so normal matches retain
    // their previous token budget and memory footprint.
    Recased(Box<(Range<usize>, String)>),
}

// Index the run boundaries once per block. A repeated capture can be copied
// without scanning all preceding runs or cloning the source string each time.
pub struct Row<'a> {
    text: &'a str,
    ends: Vec<usize>,
    output: Vec<(usize, String)>,
    written: usize,
    cursor: usize,
    style: usize,
}

impl<'a> Row<'a> {
    pub fn new(block: &Value, text: &'a str) -> Self {
        let ends = if block["type"] != "code" {
            runs(block)
                .iter()
                .scan(0, |end, run| {
                    *end += raw(&run["text"]).len();
                    Some(*end)
                })
                .collect()
        } else {
            vec![text.len()]
        };
        Self {
            text,
            ends,
            output: Vec::new(),
            written: 0,
            cursor: 0,
            style: 0,
        }
    }

    fn push(&mut self, style: usize, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some((prev, buffer)) = self.output.last_mut()
            && *prev == style
        {
            buffer.push_str(text);
        } else {
            self.output.push((style, text.to_owned()));
        }
        self.written += text.len();
    }

    fn next_style(&self, mut i: usize, pos: usize) -> usize {
        while self.ends.get(i).is_some_and(|&end| end <= pos) {
            i += 1;
        }
        i
    }

    fn copy(&mut self, mut i: usize, mut start: usize, end: usize) {
        let text = self.text;
        while start < end {
            let stop = end.min(self.ends[i]);
            self.push(i, &text[start..stop]);
            start = stop;
            i += 1;
        }
    }

    /// Consume the next disjoint range, returning its new end offset.
    pub fn edit(&mut self, range: Range<usize>, parts: &[ReplacementPart]) -> Option<usize> {
        let (from, to) = (range.start, range.end);
        if from < self.cursor || self.text.get(range).is_none() {
            return None;
        }
        // The run cursor advances monotonically across the block.
        // Reordered captures need only look inside this match.
        self.copy(self.style, self.cursor, from);
        let first = self.next_style(self.style, from);
        self.style = self.next_style(first, to);
        // At the end of a block a zero-width match inherits the last
        // run. Inside a block it uses the next character's formatting.
        let inherited = first.min(self.ends.len().saturating_sub(1));
        for part in parts {
            let (range, head) = match part {
                ReplacementPart::Literal(value) => {
                    // An identical literal must not flatten mixed styles.
                    if parts.len() == 1 && value == &self.text[from..to] {
                        self.copy(first, from, to);
                    } else {
                        self.push(inherited, value);
                    }
                    continue;
                }
                ReplacementPart::Capture(range) => (range, None),
                ReplacementPart::Recased(value) => (&value.0, Some(value.1.as_str())),
            };
            if range.start < from || range.end > to || self.text.get(range.clone()).is_none() {
                return None;
            }
            let idx =
                first + self.ends[first..self.style].partition_point(|&end| end <= range.start);
            if let Some(head) = head {
                let after = range.start + self.text[range.clone()].chars().next()?.len_utf8();
                self.push(idx, head);
                self.copy(self.next_style(idx, after), after, range.end);
            } else {
                self.copy(idx, range.start, range.end);
            }
        }

        self.cursor = to;
        Some(self.written)
    }
    pub fn finish(mut self, block: &Value) -> Option<Value> {
        self.copy(self.style, self.cursor, self.text.len());
        if block["type"] == "code" {
            let text = self.output.pop().map(|(_, text)| text).unwrap_or_default();
            if text == self.text {
                return None;
            }
            let mut next = block.clone();
            next["text"] = text.into();
            return Some(next);
        }
        let source = runs(block);
        let parts: Vec<_> = self
            .output
            .into_iter()
            .map(|(style, text)| {
                // Copy metadata only. One long formatted run may be referenced
                // by thousands of small, nonadjacent backreferences.
                let mut part = json!({"text": text});
                // An anchor can also insert into a completely empty paragraph.
                if let Some(attrs) = source.get(style).and_then(Value::as_object) {
                    for (key, value) in attrs {
                        if key != "text" {
                            part[key] = value.clone();
                        }
                    }
                }
                part
            })
            .collect();
        if source
            .iter()
            .filter(|r| !raw(&r["text"]).is_empty())
            .eq(&parts)
        {
            return None;
        }
        let next = with_runs(block.clone(), parts);
        (&next != block).then_some(next)
    }
}
