use super::{Index, Jump, LIMIT, TOO_LARGE};
use crate::data_ops::CANCELLED;
use memchr::memchr;
use std::fmt;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Debug)]
pub struct ParseError {
    /// Zero-based record, independent of quoted physical line breaks.
    pub row: usize,
    /// UTF-8 byte in the original document, including a possible BOM.
    pub offset: usize,
    reason: &'static str,
}

impl ParseError {
    pub fn reason(&self) -> &'static str {
        self.reason
    }

    /// Only a malformed record has a meaningful location. Document-level
    /// failures (size, delimiter or cancellation) don't point to an input byte.
    pub fn has_location(&self) -> bool {
        self.reason == QUOTES
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.has_location() {
            write!(
                f,
                "{} в записи {} (байт {})",
                self.reason,
                self.row + 1,
                self.offset + 1
            )
        } else {
            f.write_str(self.reason)
        }
    }
}

impl std::error::Error for ParseError {}

const QUOTES: &str = "Некорректные кавычки";

// Skip escaped pairs. CR, LF and field delimiters inside the pair of outer
// quotes are just data. The caller validates the byte following the close.
#[inline]
pub(super) fn quoted_end(source: &[u8], start: usize) -> Option<usize> {
    let mut at = start + 1;
    loop {
        if source.get(at) != Some(&b'"') {
            at += memchr(b'"', &source[at..])?;
        }
        at += 1;
        if source.get(at) != Some(&b'"') {
            return Some(at);
        }
        at += 1;
    }
}

impl Index {
    /// Validate once without decoding or allocating the individual fields.
    pub fn parse(source: String, sep: u8, cancel: &AtomicBool) -> Result<Self, ParseError> {
        if !matches!(sep, b',' | b'\t') || source.len() > LIMIT {
            let reason = if source.len() > LIMIT {
                TOO_LARGE
            } else {
                "Выберите запятую или табуляцию"
            };
            return Err(ParseError {
                row: 0,
                offset: 0,
                reason,
            });
        }
        let bytes = source.as_bytes();
        let mut at = if source.starts_with('\u{feff}') { 3 } else { 0 };
        let mut offsets = Vec::with_capacity((source.len() + 1).min(1024));
        let mut jumps = Vec::new();
        let mut cols = 0;
        offsets.push(at as u32);
        while at < bytes.len() {
            let row = offsets.len() - 1;
            let base = at;
            let error = |offset, reason| ParseError {
                row,
                offset,
                reason,
            };
            let mut col = 0;
            loop {
                // Check at row boundaries and within very wide records.
                if col & 4095 == 0 && cancel.load(Ordering::Relaxed) {
                    return Err(error(at, CANCELLED));
                }
                let field = at;
                if bytes.get(at) == Some(&b'"') {
                    at = quoted_end(bytes, at).ok_or_else(|| error(bytes.len(), QUOTES))?;
                } else {
                    while at < bytes.len() {
                        let b = bytes[at];
                        if b == sep || matches!(b, b'\n' | b'\r' | b'"') {
                            break;
                        }
                        at += 1;
                    }
                }
                if Jump::needed(col, at - field) {
                    jumps.push(Jump::new(row, col, field - base, at - base));
                }
                col += 1;
                if bytes.get(at) != Some(&sep) {
                    break;
                }
                at += 1;
            }
            cols = cols.max(col);
            at += match bytes.get(at) {
                Some(b'\r') if bytes.get(at + 1) == Some(&b'\n') => 2,
                Some(b'\n' | b'\r') => 1,
                None => 0,
                _ => return Err(error(at, QUOTES)),
            };
            offsets.push(at as u32);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(ParseError {
                row: offsets.len() - 1,
                offset: at,
                reason: CANCELLED,
            });
        }
        Ok(Self {
            source: Arc::new(source),
            offsets: Arc::new(offsets),
            jumps: Arc::new(jumps),
            sep,
            cols,
        })
    }
}

/// Suggest a table format only if at least two complete, nonempty records
/// agree. Inspect no more than eight records or 8192 UTF-16 units (Go UI).
pub fn detect(sample: &str) -> Option<&'static str> {
    let mut rows = [[0usize; 2]; 8];
    let mut count = 0;
    let mut quoted = false;
    let mut lengths = [0; 2];
    let mut units = 0;
    let mut content = false;
    let mut chars = sample.chars().peekable();
    while count < rows.len() {
        let Some(ch) = chars.next() else {
            if content && !quoted {
                rows[count] = lengths;
                count += 1;
            }
            break;
        };
        units += ch.len_utf16();
        if units > 8192 {
            break;
        }
        if ch == '"' {
            quoted = !quoted;
        }
        if !quoted {
            match ch {
                ',' => lengths[0] += 1,
                '\t' => lengths[1] += 1,
                '\r' | '\n' => {
                    if ch == '\r' && chars.next_if_eq(&'\n').is_some() {
                        units += 1;
                    }
                    if content {
                        rows[count] = lengths;
                        count += 1;
                    }
                    content = false;
                    lengths = [0; 2];
                    continue;
                }
                _ => {}
            }
        }
        content = true;
    }
    let consistent = |col: usize| {
        count >= 2 && rows[0][col] > 0 && rows[..count].iter().all(|r| r[col] == rows[0][col])
    };
    match (consistent(0), consistent(1)) {
        (true, false) => Some("csv"),
        (false, true) => Some("tsv"),
        _ => None,
    }
}
