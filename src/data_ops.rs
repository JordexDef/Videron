//! Operations on an immutable source snapshot. Offsets and replacement ranges
//! are UTF-8 bytes. The editor installs a complete change in one undo step.
use memchr::{memchr2, memrchr2};
use std::collections::HashSet;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

mod files;
pub(crate) mod sort;
pub use files::{guess_format, read_file};
#[cfg(test)]
mod tests;

pub const CANCELLED: &str = "Операция отменена";
const LIMIT: usize = crate::legacy_history::SIZE;
const TOO_LARGE: &str = "Данные превышают доступный размер документа";
const INVALID: &str = "Выделение не соответствует тексту";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operation {
    Ascending,
    Descending,
    Unique,
    NonEmpty,
    Trim,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
}

pub(crate) fn check(cancel: &AtomicBool) -> Result<(), &'static str> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED);
    }
    Ok(())
}

// The final terminator belongs to the preceding record. A selection that
// ends at the beginning of a line must leave that line alone.
fn line_span(text: &str, selection: Range<usize>) -> Result<Range<usize>, &'static str> {
    text.get(selection.clone()).ok_or(INVALID)?;
    if selection.is_empty() {
        return Ok(0..text.len());
    }
    let bytes = text.as_bytes();
    let mut start = selection.start;
    if bytes.get(start) == Some(&b'\n') && text[..start].ends_with('\r') {
        start -= 1;
    }
    let start = memrchr2(b'\n', b'\r', &bytes[..start]).map_or(0, |p| p + 1);
    let mut end = selection.end;
    if bytes.get(end) == Some(&b'\n') && bytes[end - 1] == b'\r' {
        end += 1;
    } else if !matches!(bytes[end - 1], b'\n' | b'\r') {
        end = memchr2(b'\n', b'\r', &bytes[end..]).map_or(bytes.len(), |p| {
            let at = end + p;
            at + if bytes[at..].starts_with(b"\r\n") {
                2
            } else {
                1
            }
        });
    }
    Ok(start..end)
}

struct Rows<'a>(&'a str);
impl<'a> Iterator for Rows<'a> {
    type Item = (&'a str, &'a str);
    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let bytes = self.0.as_bytes();
        // Most records here are short IDs. Keep their delimiter search inline
        // and switch to vectorized scanning for longer fields.
        let head = bytes.len().min(24);
        let end = bytes[..head]
            .iter()
            .position(|&b| matches!(b, b'\n' | b'\r'))
            .unwrap_or_else(|| {
                if head == bytes.len() {
                    head
                } else {
                    memchr2(b'\n', b'\r', &bytes[head..]).map_or(bytes.len(), |i| head + i)
                }
            });
        let (row, rest) = self.0.split_at(end);
        let width = if rest.starts_with("\r\n") {
            2
        } else {
            usize::from(!rest.is_empty())
        };
        let (sep, rest) = rest.split_at(width);
        self.0 = rest;
        Some((row, sep))
    }
}

// Trim and remove-empty follow ECMAScript whitespace, including U+FEFF.
fn whitespace(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

struct Output {
    value: String,
    prev_cr: bool,
    content_end: usize,
}

impl Output {
    fn push(&mut self, row: &str, sep: &str) {
        self.value.push_str(row);
        self.content_end = self.value.len();
        // Otherwise removing the middle text in "a\r  \nb" would turn
        // two separate line breaks into a single CRLF.
        if self.prev_cr && row.is_empty() && sep == "\n" {
            self.value.push('\r');
        }
        self.value.push_str(sep);
        self.prev_cr = sep == "\r";
    }
}

pub fn transform(
    text: &str,
    selection: Range<usize>,
    op: Operation,
    cancel: &AtomicBool,
) -> Result<Option<Change>, &'static str> {
    check(cancel)?;
    let range = line_span(text, selection)?;
    let input = &text[range.clone()];
    if input.len() > LIMIT {
        return Err(TOO_LARGE);
    }
    if input.is_empty() {
        return Ok(None);
    }
    let prefix_cr = text[..range.start].ends_with('\r');
    let mut out = Output {
        value: String::with_capacity(input.len()),
        prev_cr: prefix_cr,
        content_end: 0,
    };
    match op {
        Operation::Ascending | Operation::Descending => {
            if input.trim_matches(['\r', '\n']).is_empty() {
                return Ok(None);
            }
            sort::run(input, op == Operation::Descending, cancel, &mut out)?;
        }
        _ => {
            let mut seen = HashSet::new();
            for (i, (row, sep)) in Rows(input).enumerate() {
                if i.is_multiple_of(4096) {
                    check(cancel)?;
                }
                // Reserve once for long columns of distinct IDs. Repeated
                // values stay in the small set that already absorbed them.
                if i == 4096 && seen.len() >= 1024 {
                    seen.reserve((input.len() / 20).min(1 << 20));
                }
                let row = match op {
                    Operation::Unique if !seen.insert(row) => continue,
                    Operation::NonEmpty if row.trim_matches(whitespace).is_empty() => continue,
                    Operation::Trim => row.trim_matches(whitespace),
                    _ => row,
                };
                out.push(row, sep);
            }
        }
    }
    // A surviving row may have had a separator that the removed final
    // record did not. Keep the original end-of-file state.
    if !input.ends_with(['\r', '\n']) {
        out.value.truncate(out.content_end);
    }
    if text[range.end..].starts_with('\n')
        && (out.value.ends_with('\r') || out.value.is_empty() && prefix_cr)
    {
        out.value.push('\r');
    }
    check(cancel)?;
    if out.value == input {
        return Ok(None);
    }
    if text.len() - input.len() + out.value.len() > LIMIT {
        return Err(TOO_LARGE);
    }
    Ok(Some(Change {
        range,
        text: out.value,
    }))
}
