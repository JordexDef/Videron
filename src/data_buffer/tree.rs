//! Persistent AVL rope. Only the two touched paths and the leaves straddling
//! an edit need rebuilding. No absolute line offsets survive in the tree.
use memchr::memchr2_iter;
use std::{
    ops::{Add, Range},
    sync::Arc,
};
use zeroize::Zeroizing;

const LEAF_BYTES: usize = 4096;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Metrics {
    pub bytes: usize,
    pub breaks: usize,
    pub chars: usize,
    pub utf16: usize,
    pub columns: usize,
}

impl Add for Metrics {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self {
            bytes: self.bytes + rhs.bytes,
            breaks: self.breaks + rhs.breaks,
            chars: self.chars + rhs.chars,
            utf16: self.utf16 + rhs.utf16,
            columns: self.columns + rhs.columns,
        }
    }
}

// The text canvas expands each tab to four spaces, independent of its position.
#[derive(Clone, Copy)]
pub(super) enum Unit {
    Scalar,
    Utf16,
    Display,
}

impl Unit {
    pub fn total(self, metrics: Metrics) -> usize {
        match self {
            Self::Scalar => metrics.chars,
            Self::Utf16 => metrics.utf16,
            Self::Display => metrics.columns,
        }
    }
}

pub(super) struct Leaf {
    pub text: Zeroizing<String>,
    /// Byte offset immediately following each complete physical newline.
    pub starts: Box<[u16]>,
    /// Cumulative counts in Unit order at each 256-byte step.
    /// Empty for ordinary ASCII leaves or leaves shorter than one step.
    samples: Box<[[u16; 3]]>,
    plain: bool,
}

impl Leaf {
    const STEP: usize = 256;

    fn checkpoint(&self, n: usize, unit: Unit) -> (usize, usize) {
        if n == 0 {
            return (0, 0);
        }
        (
            self.text.floor_char_boundary(n * Self::STEP),
            self.samples[n - 1][unit as usize] as usize,
        )
    }

    pub fn count(&self, byte: usize, unit: Unit) -> usize {
        if self.plain {
            return byte;
        }
        let (start, prior) = self.checkpoint(byte / Self::STEP, unit);
        let part = &self.text[start..self.text.floor_char_boundary(byte)];
        prior
            + match unit {
                Unit::Scalar => part.chars().count(),
                Unit::Utf16 => part.encode_utf16().count(),
                Unit::Display => {
                    part.chars().count() + 3 * memchr::memchr_iter(b'\t', part.as_bytes()).count()
                }
            }
    }

    pub fn byte(&self, target: usize, unit: Unit) -> usize {
        if self.plain {
            return target;
        }
        let n = self
            .samples
            .partition_point(|v| usize::from(v[unit as usize]) <= target);
        let (start, prior) = self.checkpoint(n, unit);
        let mut left = target - prior;
        for (i, c) in self.text[start..].char_indices() {
            let width = match unit {
                Unit::Utf16 => c.len_utf16(),
                Unit::Display if c == '\t' => 4,
                _ => 1,
            };
            if left < width {
                return start + i;
            }
            left -= width;
        }
        self.text.len()
    }
}

type Link = Arc<Node>;

enum Contents {
    Leaf(Leaf),
    Pair(Link, Link),
}

pub(super) struct Node {
    pub size: Metrics,
    height: u8,
    contents: Contents,
}

impl Node {
    fn halves(s: &str) -> (&str, &str) {
        let mut k = s.ceil_char_boundary(s.len() / 2);
        if s.as_bytes()[k - 1] == b'\r' && s.as_bytes()[k] == b'\n' {
            k += 1;
        }
        s.split_at(k)
    }

    pub fn from_str(s: &str) -> Link {
        if s.len() > LEAF_BYTES {
            let (a, b) = Self::halves(s);
            return Self::join(Self::from_str(a), Self::from_str(b));
        }
        Self::leaf(Zeroizing::new(s.to_owned()))
    }

    fn leaf(s: Zeroizing<String>) -> Link {
        let bytes = s.as_bytes();
        let starts = memchr2_iter(b'\r', b'\n', bytes)
            .filter(|&i| bytes[i] != b'\r' || bytes.get(i + 1) != Some(&b'\n'))
            .map(|i| (i + 1) as u16)
            .collect::<Box<[_]>>();
        let plain = s.is_ascii() && memchr::memchr(b'\t', bytes).is_none();
        let (mut chars, mut utf16, mut columns) = (0, 0, 0);
        let mut samples = Vec::new();
        if plain {
            chars = s.len();
            utf16 = chars;
            columns = chars;
        } else {
            let count = s.len() / Leaf::STEP;
            samples.reserve_exact(count);
            let mut start = 0;
            for step in 1..=count + 1 {
                let end = s.floor_char_boundary((step * Leaf::STEP).min(s.len()));
                let part = &s[start..end];
                let add = part.chars().count();
                chars += add;
                // Each four-byte scalar contributes an additional UTF-16 unit.
                utf16 += add + part.as_bytes().iter().filter(|&&b| b >= 0xf0).count();
                columns += add + 3 * memchr::memchr_iter(b'\t', part.as_bytes()).count();
                if step <= count {
                    samples.push([chars as u16, utf16 as u16, columns as u16]);
                }
                start = end;
            }
        }
        Arc::new(Self {
            size: Metrics {
                bytes: bytes.len(),
                breaks: starts.len(),
                chars,
                utf16,
                columns,
            },
            height: 0,
            contents: Contents::Leaf(Leaf {
                text: s,
                starts,
                samples: samples.into_boxed_slice(),
                plain,
            }),
        })
    }

    fn pair(a: Link, b: Link) -> Link {
        debug_assert!(a.height.abs_diff(b.height) <= 1);
        debug_assert!(a.size.bytes != 0 && b.size.bytes != 0);
        Arc::new(Self {
            size: a.size + b.size,
            height: 1 + a.height.max(b.height),
            contents: Contents::Pair(a, b),
        })
    }

    fn children(&self) -> (&Link, &Link) {
        let Contents::Pair(a, b) = &self.contents else {
            unreachable!("rotation requires a branch")
        };
        (a, b)
    }

    fn balance(a: Link, b: Link) -> Link {
        if a.height > b.height + 1 {
            let (l, r) = a.children();
            if l.height >= r.height {
                return Self::pair(l.clone(), Self::pair(r.clone(), b));
            }
            let (x, y) = r.children();
            Self::pair(Self::pair(l.clone(), x.clone()), Self::pair(y.clone(), b))
        } else if b.height > a.height + 1 {
            let (l, r) = b.children();
            if r.height >= l.height {
                return Self::pair(Self::pair(a, l.clone()), r.clone());
            }
            let (x, y) = l.children();
            Self::pair(Self::pair(a, x.clone()), Self::pair(y.clone(), r.clone()))
        } else {
            Self::pair(a, b)
        }
    }

    fn join(a: Link, b: Link) -> Link {
        if a.height > b.height + 1 {
            let (l, r) = a.children();
            Self::balance(l.clone(), Self::join(r.clone(), b))
        } else if b.height > a.height + 1 {
            let (l, r) = b.children();
            Self::balance(Self::join(a, l.clone()), r.clone())
        } else {
            Self::pair(a, b)
        }
    }

    /// Keep a prefix, pulling its last leaf into the edit. In particular
    /// take the leaf *before* a boundary when 'at' falls between two leaves.
    fn prefix(&self, at: usize) -> (Option<Link>, &str) {
        match &self.contents {
            Contents::Leaf(s) => (None, &s.text[..at]),
            Contents::Pair(l, _) if at <= l.size.bytes => l.prefix(at),
            Contents::Pair(l, r) => {
                let (prior, tail) = r.prefix(at - l.size.bytes);
                let kept = prior.map_or_else(|| l.clone(), |x| Self::join(l.clone(), x));
                (Some(kept), tail)
            }
        }
    }

    fn suffix(&self, at: usize) -> (&str, Option<Link>) {
        match &self.contents {
            Contents::Leaf(s) => (&s.text[at..], None),
            Contents::Pair(l, r) if at >= l.size.bytes => r.suffix(at - l.size.bytes),
            Contents::Pair(l, r) => {
                let (head, next) = l.suffix(at);
                let kept = next.map_or_else(|| r.clone(), |x| Self::join(x, r.clone()));
                (head, Some(kept))
            }
        }
    }

    /// A large paste can be indexed directly from its borrowed source.
    /// Only assemble a scratch string for the two partial edge leaves.
    fn stitch(head: &str, text: &str, tail: &str) -> Link {
        if head.is_empty() && tail.is_empty() {
            return Self::from_str(text);
        }
        if text.len() > LEAF_BYTES {
            let (a, b) = Self::halves(text);
            return Self::join(Self::stitch(head, a, ""), Self::stitch("", b, tail));
        }
        let mut middle =
            Zeroizing::new(String::with_capacity(head.len() + text.len() + tail.len()));
        middle.push_str(head);
        middle.push_str(text);
        middle.push_str(tail);
        if middle.len() <= LEAF_BYTES {
            Self::leaf(middle)
        } else {
            Self::from_str(&middle)
        }
    }

    pub fn replace(&self, range: Range<usize>, text: &str) -> Link {
        if range == (0..self.size.bytes) {
            return Self::from_str(text);
        }
        let (left, head) = self.prefix(range.start);
        let (tail, right) = self.suffix(range.end);
        // Re-segment both joins. Inserting a LF after a lone CR, deleting
        // text between two terminators, and undo must all recompute CRLF.
        let mut joined = Self::stitch(head, text, tail);
        if let Some(left) = left {
            joined = Self::join(left, joined);
        }
        if let Some(right) = right {
            joined = Self::join(joined, right);
        }
        joined
    }

    /// Seek by bytes, newlines, scalars or UTF-16 units. The prefix metrics
    /// give absolute coordinates in the other systems at the same time.
    pub fn seek(&self, mut offset: usize, units: impl Fn(Metrics) -> usize) -> (Metrics, &Leaf) {
        let mut node = self;
        let mut prefix = Metrics::default();
        loop {
            match &node.contents {
                Contents::Leaf(leaf) => return (prefix, leaf),
                Contents::Pair(a, b) => {
                    let skip = units(a.size);
                    if offset < skip {
                        node = a;
                    } else {
                        offset -= skip;
                        prefix = prefix + a.size;
                        node = b;
                    }
                }
            }
        }
    }

    pub fn visit(&self, range: Range<usize>, visit: &mut impl FnMut(&str) -> bool) -> bool {
        match &self.contents {
            Contents::Leaf(leaf) => visit(&leaf.text[range]),
            Contents::Pair(a, b) => {
                let split = a.size.bytes;
                (range.start >= split || a.visit(range.start..range.end.min(split), visit))
                    && (range.end <= split
                        || b.visit(range.start.saturating_sub(split)..range.end - split, visit))
            }
        }
    }

    #[cfg(test)]
    pub fn check(&self) {
        match &self.contents {
            Contents::Leaf(leaf) => {
                assert!(leaf.text.len() <= LEAF_BYTES);
                assert_eq!(self.height, 0);
                assert_eq!(self.size.bytes, leaf.text.len());
                assert_eq!(self.size.chars, leaf.text.chars().count());
                assert_eq!(self.size.utf16, leaf.text.encode_utf16().count());
                assert_eq!(
                    self.size.columns,
                    leaf.text
                        .chars()
                        .map(|c| if c == '\t' { 4usize } else { 1 })
                        .sum::<usize>()
                );
            }
            Contents::Pair(a, b) => {
                assert_eq!(self.size, a.size + b.size);
                assert!(a.height.abs_diff(b.height) <= 1);
                assert_eq!(self.height, 1 + a.height.max(b.height));
                assert!(a.size.bytes > 0 && b.size.bytes > 0);
                let (_, end) = a.seek(a.size.bytes, |m| m.bytes);
                let (_, start) = b.seek(0, |m| m.bytes);
                assert!(!(end.text.ends_with('\r') && start.text.starts_with('\n')));
                a.check();
                b.check();
            }
        }
    }
}
