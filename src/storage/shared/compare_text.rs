//! Borrow unchanged input. Only tokenize small regions, and bound the edit
//! history independently of the size of the document.
use super::{Comparison, LIMIT, fragment};
use std::ops::Range;

type Change = [Range<usize>; 2];
const EDIT_LIMIT: usize = 64;
const WIDTH: usize = EDIT_LIMIT * 2 + 3;
const ZERO: usize = EDIT_LIMIT + 1;

fn word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn tokens(s: &str) -> Vec<usize> {
    let mut offsets = vec![0];
    let mut last = None;
    for (i, c) in s.char_indices() {
        let class = if word(c) {
            1
        } else if c.is_whitespace() {
            2
        } else {
            0
        };
        if i > 0 && (class == 0 || last != Some(class)) {
            offsets.push(i);
        }
        last = Some(class);
    }
    offsets.push(s.len());
    offsets
}

// Myers's shortest edit path. Trace at most 64 insertions and removals.
// Reduce adjacent edits to one highlighted span on each side.
fn gaps(a: &str, b: &str) -> Option<Vec<Change>> {
    let (left, right) = (tokens(a), tokens(b));
    let (n, m) = (left.len() - 1, right.len() - 1);
    if n.abs_diff(m) > EDIT_LIMIT {
        return None;
    }
    let insert = |v: &[usize; WIDTH], k: usize, d: usize| {
        k == ZERO - d || (k != ZERO + d && v[k - 1] < v[k + 1])
    };
    let mut v = [0; WIDTH];
    let mut history = Vec::with_capacity(EDIT_LIMIT + 1);
    for d in 0..=EDIT_LIMIT {
        history.push(v);
        for k in (ZERO - d..=ZERO + d).step_by(2) {
            let mut x = if insert(&v, k, d) {
                v[k + 1]
            } else {
                v[k - 1] + 1
            };
            let mut y = x + ZERO - k;
            while x < n && y < m && a[left[x]..left[x + 1]] == b[right[y]..right[y + 1]] {
                x += 1;
                y += 1;
            }
            if x >= n && y >= m {
                let mut out: Vec<Change> = Vec::new();
                for step in (1..=d).rev() {
                    let k = x + ZERO - y;
                    let previous = &history[step];
                    let addition = insert(previous, k, step);
                    let before = if addition { k + 1 } else { k - 1 };
                    x = previous[before];
                    y = x + ZERO - before;
                    let ends = [
                        left[x + usize::from(!addition)],
                        right[y + usize::from(addition)],
                    ];
                    if let Some([l, r]) = out.last_mut()
                        && [l.start, r.start] == ends
                    {
                        l.start = left[x];
                        r.start = right[y];
                    } else {
                        out.push([left[x]..ends[0], right[y]..ends[1]]);
                    }
                }
                out.reverse();
                return Some(out);
            }
            v[k] = x;
        }
    }
    None
}

// Large data sheets and minified text often differ in only a few distant
// places. Look for an identical passage near the midpoint, in UTF-8 bytes.
fn anchor(a: &str, b: &str) -> Option<(usize, usize, usize)> {
    if a.len().min(b.len()) < 256 {
        return None;
    }
    // The edit itself can be centered, notably in evenly spaced CSV rows.
    // Probe on either side before giving up on a whole region.
    for offset in [0isize, 128, -128, 2048, -2048] {
        let i = a.floor_char_boundary((a.len() / 2).saturating_add_signed(offset).min(a.len()));
        if i < 32 || i + 96 > a.len() {
            continue;
        }
        let sample = &a[i..a.floor_char_boundary(i + 64)];
        let mid = (b.len() / 2).saturating_add_signed(offset).min(b.len());
        let found = |j| b.get(j..).is_some_and(|s: &str| s.starts_with(sample));
        for j in [i, b.len().saturating_sub(a.len() - i), mid] {
            if found(j) {
                return Some((i, j, sample.len()));
            }
        }
        let lo = b.floor_char_boundary(mid.saturating_sub(2048));
        let nearby = &b[lo..b.floor_char_boundary((mid + 2112).min(b.len()))];
        if let Some(j) = nearby.find(sample)
            && nearby.rfind(sample) == Some(j)
        {
            return Some((i, lo + j, sample.len()));
        }
    }
    None
}

fn edits(text: [&str; 2], spans: Change, depth: u8, out: &mut Vec<Change>) {
    if out.len() > LIMIT {
        return;
    }
    let [a, b] = [&text[0][spans[0].clone()], &text[1][spans[1].clone()]];
    let mut start = a
        .chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum::<usize>();
    let mut end = a[start..]
        .chars()
        .rev()
        .zip(b[start..].chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum::<usize>();
    if a.len() == start + end && b.len() == start + end {
        return;
    }
    let [left, right] = spans;
    let changed = |start, end| {
        [
            left.start + start..left.end - end,
            right.start + start..right.end - end,
        ]
    };
    if start + end == a.len().min(b.len()) {
        out.push(changed(start, end));
        return;
    }
    // Mark the whole changed word/number without consuming a long shared
    // prefix of a one-line file. Formulae use the separate scalar path.
    let [x, y] = [a, b].map(|s| &s[start..s.len() - end]);
    if [x, y].into_iter().all(|s| s.starts_with(word)) {
        start -= a[..start]
            .chars()
            .rev()
            .take(24)
            .take_while(|&c| word(c))
            .map(char::len_utf8)
            .sum::<usize>();
    }
    if [x, y].into_iter().all(|s| s.ends_with(word)) {
        end -= a[a.len() - end..]
            .chars()
            .take(24)
            .take_while(|&c| word(c))
            .map(char::len_utf8)
            .sum::<usize>();
    }
    let [a, b] = [a, b].map(|s| &s[start..s.len() - end]);
    let [l, r] = changed(start, end);
    if depth < 6
        && let Some((i, j, n)) = anchor(a, b)
    {
        edits(
            text,
            [l.start..l.start + i, r.start..r.start + j],
            depth + 1,
            out,
        );
        edits(
            text,
            [l.start + i + n..l.end, r.start + j + n..r.end],
            depth + 1,
            out,
        );
        return;
    }
    if a.len().max(b.len()) <= 32_768
        && let Some(parts) = gaps(a, b)
    {
        for [x, y] in parts {
            if out.len() > LIMIT {
                break;
            }
            out.push([
                l.start + x.start..l.start + x.end,
                r.start + y.start..r.start + y.end,
            ]);
        }
    } else {
        out.push([l, r]);
    }
}

// The line number already supplies context. Avoid displaying fragments of
// adjacent CSV records on either side of one changed field. A short search
// suffices since fragment() clips at 30 Unicode scalars in each direction.
fn line_fragment(value: Option<&str>, span: &Range<usize>) -> super::Fragment {
    let Some(s) = value else {
        return fragment(None, 0, 0);
    };
    let from = s.floor_char_boundary(span.start.saturating_sub(120));
    let to = s.floor_char_boundary((span.end + 120).min(s.len()));
    let start = s[from..span.start]
        .rfind(['\r', '\n'])
        .map_or(0, |i| from + i + 1);
    let end = s[span.end..to]
        .find(['\r', '\n'])
        .map_or(s.len(), |i| span.end + i);
    fragment(Some(&s[start..end]), span.start - start, end - span.end)
}

impl Comparison {
    pub(super) fn prose(&mut self, name: &'static str, at: &str, pair: [Option<&str>; 2]) {
        if pair[0] == pair[1] || self.full() {
            return;
        }
        let text = pair.map(Option::unwrap_or_default);
        let mut changes = Vec::new();
        edits(text, text.map(|s| 0..s.len()), 0, &mut changes);
        if changes.is_empty() {
            // absent vs. present but empty
            self.text(name, at, pair);
            return;
        }
        let numbered = matches!(name, "Данные" | "Код") || text.iter().any(|s| s.contains('\n'));
        let mut offsets = [0; 2];
        let mut lines = [1usize; 2];
        for change in changes {
            if self.full() {
                break;
            }
            let mut location = at.to_owned();
            if numbered {
                for i in 0..2 {
                    let start = change[i].start;
                    lines[i] +=
                        memchr::memchr_iter(b'\n', &text[i].as_bytes()[offsets[i]..start]).count();
                    offsets[i] = start;
                }
                if !location.is_empty() {
                    location.push_str(" · ");
                }
                location.push_str(&format!("#{}", lines[0]));
                if lines[0] != lines[1] {
                    location.push_str(&format!(" / #{}", lines[1]));
                }
            }
            self.push(
                name,
                &location,
                [0, 1].map(|i| {
                    let span = &change[i];
                    if numbered {
                        line_fragment(pair[i], span)
                    } else {
                        fragment(pair[i], span.start, text[i].len() - span.end)
                    }
                }),
            );
        }
    }
}
