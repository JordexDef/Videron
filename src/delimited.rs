//! Byte-preserving CSV/TSV index for the data editor.
//! The first record is row 0 even when the viewer treats it as a header.
//! Snapshots shared with background jobs are copy-on-write.
use crate::data_ops::Change;
use memchr::{memchr, memchr2, memchr3_iter};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

mod parser;
mod transform;
pub use parser::{ParseError, detect};
pub use transform::Operation;
#[cfg(test)]
mod parser_tests;

const LIMIT: usize = crate::legacy_history::SIZE;
const TOO_LARGE: &str = "Документ превышает 32 МиБ";
const PREVIEW: usize = 2048;

#[derive(Clone, Debug)]
pub struct Index {
    source: Arc<String>,
    // Starts plus the EOF sentinel. The document limit fits in a u32.
    offsets: Arc<Vec<u32>>,
    jumps: Arc<Vec<Jump>>,
    sep: u8,
    cols: usize,
}

// Typical tables need only the 4-byte offset per record. In very wide rows
// avoid rescanning from column 0 for each cell. A long field is indexed
// separately so even a preview of megabytes of escaped quotes stays bounded.
// Positions are row-relative; editing row 0 never invalidates later jumps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Jump {
    row: u32,
    col: u32,
    start: u32,
    end: u32,
}

impl Jump {
    const STRIDE: usize = 64;

    fn needed(col: usize, len: usize) -> bool {
        len >= 4096 || (col != 0 && col.is_multiple_of(Self::STRIDE))
    }
    fn new(row: usize, col: usize, start: usize, end: usize) -> Self {
        Self {
            row: row as u32,
            col: col as u32,
            start: start as u32,
            end: end as u32,
        }
    }
}

enum Target {
    Column(usize),
    Byte(usize),
}

impl Target {
    #[inline]
    fn reached(&self, col: usize, end: usize) -> bool {
        match *self {
            Self::Column(n) => n <= col,
            Self::Byte(pos) => pos <= end,
        }
    }
}

// Input has already been validated. No repeated validation or decoding of
// preceding cells when the viewport asks for just one column.
#[inline]
fn next_end(bytes: &[u8], start: usize, sep: u8) -> usize {
    if bytes.get(start) == Some(&b'"') {
        parser::quoted_end(bytes, start).unwrap_or(bytes.len())
    } else {
        memchr(sep, &bytes[start..]).map_or(bytes.len(), |i| start + i)
    }
}

fn decode(raw: &str, preview: bool) -> Cow<'_, str> {
    let quoted = raw.starts_with('"');
    let body = if quoted { &raw[1..raw.len() - 1] } else { raw };
    // A visible scalar uses at most four source bytes, even with "" escapes.
    let body = if preview {
        &body[..body.floor_char_boundary(PREVIEW * 4)]
    } else {
        body
    };
    let mut value = if quoted && memchr(b'"', body.as_bytes()).is_some() {
        Cow::Owned(body.replace("\"\"", "\""))
    } else {
        Cow::Borrowed(body)
    };
    if preview
        && value.len() > PREVIEW
        && let Some((end, _)) = value.char_indices().nth(PREVIEW)
    {
        match &mut value {
            Cow::Borrowed(s) => *s = &s[..end],
            Cow::Owned(s) => s.truncate(end),
        }
    }
    value
}

impl Index {
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn separator(&self) -> u8 {
        self.sep
    }
    pub fn rows(&self) -> usize {
        self.offsets.len() - 1
    }
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Raw record, without BOM or record separator.
    pub fn record(&self, row: usize) -> Range<usize> {
        if row >= self.rows() {
            return self.source.len()..self.source.len();
        }
        let start = self.offsets[row] as usize;
        let mut end = self.offsets[row + 1] as usize;
        let bytes = self.source.as_bytes();
        if bytes[end - 1] == b'\n' {
            end -= 1;
        }
        if end > start && bytes[end - 1] == b'\r' {
            end -= 1;
        }
        start..end
    }

    fn ending(&self, row: usize) -> &str {
        &self.source[self.record(row).end..self.offsets[row + 1] as usize]
    }

    fn fields(&self, row: usize) -> impl Iterator<Item = Cow<'_, str>> {
        let raw = &self.source[self.record(row)];
        let mut start = 0;
        std::iter::from_fn(move || {
            if start > raw.len() {
                return None;
            }
            let end = next_end(raw.as_bytes(), start, self.sep);
            let value = decode(&raw[start..end], false);
            start = end + 1;
            Some(value)
        })
    }

    /// Find a field or the last physically present field when the row is short.
    fn locate(&self, row: usize, target: Target) -> (usize, Range<usize>) {
        let record = self.record(row);
        let base = record.start;
        let bytes = &self.source.as_bytes()[..record.end];
        let mut start = base;
        let mut col = 0;
        if !self.jumps.is_empty() {
            let count = self.jumps.partition_point(|jump| {
                (jump.row as usize) < row
                    || (jump.row as usize == row
                        && match target {
                            Target::Column(n) => jump.col as usize <= n,
                            Target::Byte(pos) => base + jump.start as usize <= pos,
                        })
            });
            if count > 0 && self.jumps[count - 1].row as usize == row {
                let jump = self.jumps[count - 1];
                let end = base + jump.end as usize;
                col = jump.col as usize;
                if end == record.end || target.reached(col, end) {
                    return (col, base + jump.start as usize..end);
                }
                col += 1;
                start = end + 1;
            }
        }
        loop {
            let end = next_end(bytes, start, self.sep);
            if end == record.end || target.reached(col, end) {
                return (col, start..end);
            }
            start = end + 1;
            col += 1;
        }
    }

    /// Encoded field, including outer quotes. A missing field is a zero-length
    /// range at the end of its record.
    pub fn range(&self, row: usize, col: usize) -> Range<usize> {
        let (actual, range) = self.locate(row, Target::Column(col));
        if actual == col {
            range
        } else {
            range.end..range.end
        }
    }

    pub fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        decode(&self.source[self.range(row, col)], false)
    }

    pub fn preview(&self, row: usize, col: usize) -> String {
        let value = decode(&self.source[self.range(row, col)], true);
        if value.contains(['\r', '\n']) {
            value.replace("\r\n", "↵").replace(['\r', '\n'], "↵")
        } else {
            value.into_owned()
        }
    }

    /// Offsets on a delimiter belong to the preceding cell. EOF never creates
    /// a phantom row, including when the file ends in a newline.
    pub fn at(&self, offset: usize) -> (usize, usize) {
        if self.rows() == 0 {
            return (0, 0);
        }
        let row = self.offsets[..self.rows()]
            .partition_point(|&start| start as usize <= offset)
            .saturating_sub(1);
        (row, self.locate(row, Target::Byte(offset)).0)
    }

    /// A patch always edits exactly one cell. Physical newlines in the value
    /// are quoted, so all later record offsets move by the same byte delta.
    pub fn edit(
        &mut self,
        row: usize,
        col: usize,
        value: &str,
    ) -> Result<Option<Change>, &'static str> {
        if row >= self.rows() || col >= self.cols {
            return Err("Ячейка за пределами таблицы");
        }
        let (actual, mut range) = self.locate(row, Target::Column(col));
        let missing = col - actual;
        if missing != 0 {
            range.start = range.end;
        }
        let raw = &self.source[range.clone()];
        let original = decode(raw, false);
        if original == value
            || ((original.contains('\r') || value.contains('\r'))
                && normalized(&original).eq(normalized(value)))
        {
            return Ok(None);
        }
        let budget = LIMIT - (self.source.len() - range.len());
        let quote = raw.starts_with('"')
            || value.is_empty()
            || value.starts_with('\u{feff}')
            || memchr(self.sep, value.as_bytes()).is_some()
            || value.contains(['\r', '\n', '"']);
        let ending = if value.contains(['\n', '\r']) {
            newline(&original)
                .or_else(|| newline(&self.source))
                .unwrap_or("\n")
        } else {
            "\n"
        };
        let text = encode(value, self.sep, missing, quote, ending, budget)?;
        // Everything fallible is complete. The range is relative to the old
        // text so the rope and undo history need only this small replacement.
        let delta = (text.len() as u32).wrapping_sub(range.len() as u32);
        let at = range.start - self.offsets[row] as usize;
        self.patch_jumps(row, col, at, missing, text.len(), delta);
        let size = self.source.len() - range.len() + text.len();
        if let Some(source) = Arc::get_mut(&mut self.source)
            && source.capacity() >= size
        {
            source.replace_range(range.clone(), &text);
        } else {
            // A shared buffer or a reallocating replace_range would copy the
            // suffix twice. Assemble once and leave room for nearby edits.
            let mut source = String::with_capacity((size + 4096).min(LIMIT));
            source.push_str(&self.source[..range.start]);
            source.push_str(&text);
            source.push_str(&self.source[range.end..]);
            self.source = Arc::new(source);
        }
        if delta != 0 {
            for pos in &mut Arc::make_mut(&mut self.offsets)[row + 1..] {
                *pos = pos.wrapping_add(delta);
            }
        }
        Ok(Some(Change { range, text }))
    }

    fn patch_jumps(
        &mut self,
        row: usize,
        col: usize,
        at: usize,
        missing: usize,
        len: usize,
        delta: u32,
    ) {
        let start = self
            .jumps
            .partition_point(|j| (j.row, j.col) < (row as u32, col as u32));
        let exists = self
            .jumps
            .get(start)
            .is_some_and(|j| j.row as usize == row && j.col as usize == col);
        let tail = start + usize::from(exists);
        if delta != 0 && self.jumps.get(tail).is_some_and(|j| j.row as usize == row) {
            for jump in Arc::make_mut(&mut self.jumps)[tail..]
                .iter_mut()
                .take_while(|j| j.row as usize == row)
            {
                jump.start = jump.start.wrapping_add(delta);
                jump.end = jump.end.wrapping_add(delta);
            }
        }
        // Only a ragged row can add checkpoints for intermediate columns.
        let new_jump = Jump::needed(col, len - missing);
        let last = col - missing;
        let first_gap = (last + 1).next_multiple_of(Jump::STRIDE);
        if !exists && !new_jump && first_gap >= col {
            return;
        }
        let gaps = (first_gap..col).step_by(Jump::STRIDE).map(|column| {
            let pos = at + (column - last);
            Jump::new(row, column, pos, pos)
        });
        let field = new_jump.then(|| Jump::new(row, col, at + missing, at + len));
        Arc::make_mut(&mut self.jumps).splice(start..tail, gaps.chain(field));
    }
}

// Compare native textarea values and CSV values without allocating a second
// copy of a potentially very large multiline field.
fn normalized(text: &str) -> impl Iterator<Item = u8> {
    let mut bytes = text.bytes().peekable();
    std::iter::from_fn(move || {
        let b = bytes.next()?;
        if b == b'\r' {
            bytes.next_if_eq(&b'\n');
            Some(b'\n')
        } else {
            Some(b)
        }
    })
}

fn newline(text: &str) -> Option<&'static str> {
    let bytes = text.as_bytes();
    let at = memchr2(b'\n', b'\r', bytes)?;
    Some(match bytes[at] {
        b'\r' if bytes.get(at + 1) == Some(&b'\n') => "\r\n",
        b'\r' => "\r",
        _ => "\n",
    })
}

fn encode(
    value: &str,
    sep: u8,
    missing: usize,
    quote: bool,
    ending: &str,
    budget: usize,
) -> Result<String, &'static str> {
    if missing + 2 * usize::from(quote) > budget || value.len() > LIMIT {
        return Err(TOO_LARGE);
    }
    let mut out = String::with_capacity((missing + value.len() + 2).min(budget));
    out.extend(std::iter::repeat_n(char::from(sep), missing));
    if quote {
        out.push('"');
        let mut start = 0;
        for at in memchr3_iter(b'"', b'\r', b'\n', value.as_bytes()) {
            if at < start {
                continue;
            }
            if out.len() + at - start + 2 > budget {
                return Err(TOO_LARGE);
            }
            out.push_str(&value[start..at]);
            if value.as_bytes()[at] == b'"' {
                out.push_str("\"\"");
                start = at + 1;
            } else {
                out.push_str(ending);
                start = at
                    + if value[at..].starts_with("\r\n") {
                        2
                    } else {
                        1
                    };
            }
        }
        if out.len() + value.len() - start + 1 > budget {
            return Err(TOO_LARGE);
        }
        out.push_str(&value[start..]);
        out.push('"');
    } else {
        if missing + value.len() > budget {
            return Err(TOO_LARGE);
        }
        out.push_str(value);
    }
    Ok(out)
}
