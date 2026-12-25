//! Indexed text for data notes. Byte ranges are UTF-8, coordinates are
//! zero-based Unicode scalar positions, and native input uses UTF-16.
//! Cloning a buffer just retains its root, including for background work.
#[cfg(test)]
mod tests;
mod tree;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{borrow::Cow, fmt, ops::Range, sync::Arc};
use tree::{Leaf, Metrics, Node, Unit};
use zeroize::Zeroizing;

#[derive(Clone)]
pub struct Buffer(Arc<Node>);

impl fmt::Debug for Buffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Buffer")
            .field("bytes", &self.len())
            .field("lines", &self.line_count())
            .finish()
    }
}

impl Default for Buffer {
    fn default() -> Self {
        Self::from("")
    }
}

impl From<&str> for Buffer {
    fn from(s: &str) -> Self {
        Self(Node::from_str(s))
    }
}

impl Serialize for Buffer {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.slice(0..self.len()) {
            Cow::Borrowed(s) => serializer.serialize_str(s),
            Cow::Owned(s) => serializer.serialize_str(&Zeroizing::new(s)),
        }
    }
}

impl<'de> Deserialize<'de> for Buffer {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::new)
    }
}

impl Buffer {
    pub fn new(text: String) -> Self {
        Self::from(Zeroizing::new(text).as_str())
    }

    pub fn len(&self) -> usize {
        self.0.size.bytes
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn line_count(&self) -> usize {
        self.0.size.breaks + 1
    }

    fn at(&self, byte: usize) -> (Metrics, &Leaf, usize) {
        let byte = byte.min(self.len());
        let (prefix, leaf) = self.0.seek(byte, |m| m.bytes);
        (prefix, leaf, byte - prefix.bytes)
    }

    pub fn is_char_boundary(&self, byte: usize) -> bool {
        if byte > self.len() {
            return false;
        }
        let (_, leaf, i) = self.at(byte);
        leaf.text.is_char_boundary(i)
    }

    pub fn char_at(&self, byte: usize) -> Option<char> {
        let (_, leaf, i) = self.at(byte);
        leaf.text.get(i..)?.chars().next()
    }

    /// The preceding cursor position. A CRLF is one editing unit.
    pub fn prev(&self, byte: usize) -> usize {
        let Some(byte) = byte.min(self.len()).checked_sub(1) else {
            return 0;
        };
        let (prefix, leaf, i) = self.at(byte);
        let s = &leaf.text;
        if i > 0 && s.as_bytes()[i] == b'\n' && s.as_bytes()[i - 1] == b'\r' {
            byte - 1
        } else {
            prefix.bytes + s.floor_char_boundary(i)
        }
    }

    pub fn next(&self, byte: usize) -> usize {
        if byte >= self.len() {
            return self.len();
        }
        let (prefix, leaf, i) = self.at(byte);
        let s = &leaf.text;
        if s.as_bytes()[i..].starts_with(b"\r\n") {
            byte + 2
        } else {
            prefix.bytes + s.ceil_char_boundary(i + 1)
        }
    }

    /// Byte offset after the requested break and the original terminator.
    fn ending(&self, index: usize) -> (usize, &'static str) {
        let (prefix, leaf) = self.0.seek(index, |m| m.breaks);
        let end = leaf.starts[index - prefix.breaks] as usize;
        let bytes = leaf.text.as_bytes();
        let sep = if bytes[end - 1] == b'\r' {
            "\r"
        } else if end >= 2 && bytes[end - 2] == b'\r' {
            "\r\n"
        } else {
            "\n"
        };
        (prefix.bytes + end, sep)
    }

    /// Enter in the Go client prefers the first line's separator. For a
    /// particular row this also exposes the physical original terminator.
    pub fn newline(&self, line: usize) -> &'static str {
        match self.0.size.breaks.checked_sub(1) {
            Some(last) => self.ending(line.min(last)).1,
            None => "\n",
        }
    }

    pub fn line_start(&self, line: usize) -> usize {
        if line == 0 {
            0
        } else if line > self.0.size.breaks {
            self.len()
        } else {
            self.ending(line - 1).0
        }
    }

    pub fn line_end(&self, line: usize) -> usize {
        if line >= self.0.size.breaks {
            return self.len();
        }
        let (end, sep) = self.ending(line);
        end - sep.len()
    }

    pub fn line_range(&self, line: usize) -> Range<usize> {
        self.line_start(line)..self.line_end(line)
    }

    pub fn line(&self, line: usize) -> Cow<'_, str> {
        self.slice(self.line_range(line))
    }

    pub fn line_of(&self, byte: usize) -> usize {
        let (prefix, leaf, i) = self.at(byte);
        prefix.breaks + leaf.starts.partition_point(|&n| n as usize <= i)
    }

    fn unit_index(&self, byte: usize, unit: Unit) -> usize {
        let (prefix, leaf, i) = self.at(byte);
        unit.total(prefix) + leaf.count(i, unit)
    }

    fn unit_to_byte(&self, offset: usize, unit: Unit) -> usize {
        if offset >= unit.total(self.0.size) {
            return self.len();
        }
        let (prefix, leaf) = self.0.seek(offset, |m| unit.total(m));
        prefix.bytes + leaf.byte(offset - unit.total(prefix), unit)
    }

    pub fn byte_to_utf16(&self, byte: usize) -> usize {
        self.unit_index(byte, Unit::Utf16)
    }

    /// A UTF-16 offset between two surrogates rounds down.
    pub fn utf16_to_byte(&self, units: usize) -> usize {
        self.unit_to_byte(units, Unit::Utf16)
    }

    fn coordinates(&self, byte: usize, unit: Unit) -> (usize, usize) {
        let line = self.line_of(byte);
        let range = self.line_range(line);
        let column =
            self.unit_index(byte.min(range.end), unit) - self.unit_index(range.start, unit);
        (line, column)
    }

    pub fn position(&self, byte: usize) -> (usize, usize) {
        self.coordinates(byte, Unit::Scalar)
    }

    /// Horizontal layout column after expanding each tab to four spaces.
    pub fn display_column(&self, byte: usize) -> usize {
        self.coordinates(byte, Unit::Display).1
    }

    fn row_offset(&self, line: usize, col: usize, unit: Unit) -> usize {
        let range = self.line_range(line);
        if col == 0 {
            return range.start;
        }
        let target = self.unit_index(range.start, unit).saturating_add(col);
        if target >= self.unit_index(range.end, unit) {
            return range.end;
        }
        self.unit_to_byte(target, unit)
    }

    pub fn offset(&self, line: usize, col: usize) -> usize {
        self.row_offset(line, col, Unit::Scalar)
    }

    /// A clipped tab must be included in the visible slice, so a coordinate
    /// inside it resolves to its leading edge.
    pub fn display_offset(&self, line: usize, col: usize) -> usize {
        self.row_offset(line, col, Unit::Display)
    }

    fn valid(&self, range: &Range<usize>) -> bool {
        range.start <= range.end
            && self.is_char_boundary(range.start)
            && self.is_char_boundary(range.end)
    }

    /// Visible single-leaf lines are borrowed, even in a very large file.
    pub fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        if range.is_empty() || range.end > self.len() {
            return Cow::Borrowed("");
        }
        let (_, leaf, i) = self.at(range.start);
        if let Some(text) = leaf.text.get(i..i + range.len()) {
            return Cow::Borrowed(text);
        }
        if !self.valid(&range) {
            return Cow::Borrowed("");
        }
        let mut result = String::with_capacity(range.len());
        self.0.visit(range, &mut |s| {
            result.push_str(s);
            true
        });
        Cow::Owned(result)
    }

    /// Stream complete UTF-8 fragments in document order, e.g. for checksums.
    pub fn for_each_chunk(&self, mut visit: impl FnMut(&str)) {
        if self.is_empty() {
            return;
        }
        self.0.visit(0..self.len(), &mut |s| {
            visit(s);
            true
        });
    }

    pub fn text(&self) -> String {
        self.slice(0..self.len()).into_owned()
    }

    pub fn range_eq(&self, range: Range<usize>, text: &str) -> bool {
        if range.len() != text.len() || !self.valid(&range) {
            return false;
        }
        let mut i = 0;
        self.0.visit(range, &mut |s| {
            let start = i;
            i += s.len();
            s.as_bytes() == &text.as_bytes()[start..i]
        })
    }

    /// Edits use exact bytes. Keep CR, LF and CRLF intact for Go round trips.
    /// A malformed range or identical replacement leaves the root unchanged.
    pub fn replace(&mut self, range: Range<usize>, text: &str) -> bool {
        if !self.valid(&range) || (range.len() == text.len() && self.range_eq(range.clone(), text))
        {
            return false;
        }
        self.0 = self.0.replace(range, text);
        true
    }
}
