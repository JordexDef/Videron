//! Rearrange row indexes, not the underlying bytes or separators. Even
//! variable-width records therefore need only a u32 in each merge buffer.
use super::{Output, Rows, check};
use crate::folder_layout::natural;
use std::cmp::Ordering;
use std::sync::atomic::AtomicBool;

const CHUNK: usize = 8192;

#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub(crate) start: u32,
    pub(crate) end: u32,
}

impl Span {
    pub(crate) fn get(self, s: &str) -> &str {
        &s[self.start as usize..self.end as usize]
    }
}

pub(super) fn run(
    input: &str,
    descending: bool,
    cancel: &AtomicBool,
    out: &mut Output,
) -> Result<(), &'static str> {
    let mut rows = Vec::new();
    let mut start = 0;
    for (i, (value, sep)) in Rows(input).enumerate() {
        if i.is_multiple_of(CHUNK) {
            check(cancel)?;
        }
        let end = start + value.len();
        rows.push(Span {
            start: start as u32,
            end: end as u32,
        });
        start = end + sep.len();
    }
    let mut order: Vec<u32> = (0..rows.len() as u32).collect();
    if !numbered(input, &rows, &mut order, descending, cancel)? {
        general(input, &rows, &mut order, descending, cancel)?;
    }
    for (i, &which) in order.iter().enumerate() {
        if i.is_multiple_of(CHUNK) {
            check(cancel)?;
        }
        let next = rows.get(i + 1).map_or(input.len(), |r| r.start as usize);
        let sep = &input[rows[i].end as usize..next];
        out.push(rows[which as usize].get(input), sep);
    }
    Ok(())
}

// The Go worker treats columns with a common prefix and 1–15 ASCII
// digits as integer keys. Stable radix passes cost O(rows × varied bytes)
// and preserve the original order of 2, 02, 0002 in both directions.
pub(crate) fn numbered(
    input: &str,
    rows: &[Span],
    order: &mut [u32],
    descending: bool,
    cancel: &AtomicBool,
) -> Result<bool, &'static str> {
    if rows.len() < CHUNK {
        return Ok(false);
    }
    let first = rows[0].get(input);
    // A fixed extension such as ".txt" is also safe to ignore, provided
    // every row has it and no digit run is split by the boundary.
    let base = first.trim_end_matches(|c: char| !c.is_ascii_digit());
    let extension = &first[base.len()..];
    let prefix = base.trim_end_matches(|c: char| c.is_ascii_digit());
    if !(1..=15).contains(&(base.len() - prefix.len()))
        || prefix.ends_with(char::is_numeric)
        || extension.starts_with(char::is_numeric)
    {
        return Ok(false);
    }
    let mut keys = Vec::with_capacity(rows.len());
    let mut varied = 0;
    let (mut min, mut max) = (u64::MAX, 0);
    let mut sorted = true;
    for (i, row) in rows.iter().enumerate() {
        if i.is_multiple_of(CHUNK) {
            check(cancel)?;
        }
        let Some(suffix) = row
            .get(input)
            .strip_prefix(prefix)
            .and_then(|v| v.strip_suffix(extension))
        else {
            return Ok(false);
        };
        if !(1..=15).contains(&suffix.len()) || !suffix.as_bytes()[0].is_ascii_digit() {
            return Ok(false);
        }
        let Ok(value) = suffix.parse::<u64>() else {
            return Ok(false);
        };
        let key = if descending { !value } else { value };
        if i > 0 {
            varied |= key ^ keys[0];
            sorted &= key >= keys[i - 1];
        }
        keys.push(key);
        min = min.min(key);
        max = max.max(key);
    }
    if sorted {
        return Ok(true);
    }
    // For dense ID ranges, a direct histogram uses at most as much
    // temporary storage as the scratch permutation for the sparse case.
    if max - min < order.len() as u64 {
        let mut offsets = vec![0u32; (max - min + 1) as usize];
        for chunk in keys.chunks(CHUNK) {
            check(cancel)?;
            for &key in chunk {
                offsets[(key - min) as usize] += 1;
            }
        }
        let mut sum = 0;
        for offset in &mut offsets {
            let count = *offset;
            *offset = sum;
            sum += count;
        }
        for (i, &key) in keys.iter().enumerate() {
            if i.is_multiple_of(CHUNK) {
                check(cancel)?;
            }
            let offset = &mut offsets[(key - min) as usize];
            order[*offset as usize] = i as u32;
            *offset += 1;
        }
        return Ok(true);
    }
    let mut scratch = vec![0u32; order.len()];
    let (mut src, mut dst) = (&mut *order, scratch.as_mut_slice());
    let mut swapped = false;
    for shift in (0..56).step_by(8) {
        if (varied >> shift) & 0xff == 0 {
            continue;
        }
        let bin = |row: u32| ((keys[row as usize] >> shift) & 0xff) as usize;
        let mut offsets = [0usize; 256];
        for chunk in src.chunks(CHUNK) {
            check(cancel)?;
            for &row in chunk {
                offsets[bin(row)] += 1;
            }
        }
        let mut sum = 0;
        for pos in &mut offsets {
            let count = *pos;
            *pos = sum;
            sum += count;
        }
        for chunk in src.chunks(CHUNK) {
            check(cancel)?;
            for &row in chunk {
                let pos = &mut offsets[bin(row)];
                dst[*pos] = row;
                *pos += 1;
            }
        }
        std::mem::swap(&mut src, &mut dst);
        swapped = !swapped;
    }
    if swapped {
        dst.copy_from_slice(src);
    }
    Ok(true)
}

// Use the same Russian primary order as folder titles. Resolve equal
// primary keys by the Е/Ё distinction, then by lower-before-upper case.
// Different amounts of numeric zero padding never become a tie breaker.
fn tie(a: &str, b: &str) -> Ordering {
    let letters = |c: &char| c.is_alphabetic();
    let pairs = a.chars().filter(letters).zip(b.chars().filter(letters));
    let mut case = Ordering::Equal;
    for (x, y) in pairs {
        if x == y {
            continue;
        }
        let accent = matches!(x, 'ё' | 'Ё').cmp(&matches!(y, 'ё' | 'Ё'));
        if accent != Ordering::Equal {
            return accent;
        }
        case = case.then_with(|| x.is_uppercase().cmp(&y.is_uppercase()));
    }
    case
}

pub(crate) fn general(
    input: &str,
    rows: &[Span],
    order: &mut [u32],
    descending: bool,
    cancel: &AtomicBool,
) -> Result<(), &'static str> {
    // Keep case-folded keys in a single packed buffer when needed. Byte
    // positions can differ for Unicode case mappings, so index it separately.
    let mut normalized = String::new();
    let mut spans = Vec::new();
    if input.chars().any(|c| c == 'ё' || c.is_uppercase()) {
        normalized.reserve(input.len());
        spans.reserve(rows.len());
        for (i, row) in rows.iter().enumerate() {
            if i.is_multiple_of(CHUNK) {
                check(cancel)?;
            }
            let start = normalized.len() as u32;
            for c in row.get(input).chars() {
                if c == 'ё' || c == 'Ё' {
                    normalized.push('е');
                } else {
                    normalized.extend(c.to_lowercase());
                }
            }
            spans.push(Span {
                start,
                end: normalized.len() as u32,
            });
        }
    }
    let (source, keys) = if spans.is_empty() {
        (input, rows)
    } else {
        (normalized.as_str(), spans.as_slice())
    };
    let compare = |&a: &u32, &b: &u32| {
        let (a, b) = if descending {
            (b as usize, a as usize)
        } else {
            (a as usize, b as usize)
        };
        natural(keys[a].get(source), keys[b].get(source)).then_with(|| {
            if spans.is_empty() {
                Ordering::Equal
            } else {
                tie(rows[a].get(input), rows[b].get(input))
            }
        })
    };
    stable_by(order, cancel, compare)
}

pub(crate) fn stable_by(
    order: &mut [u32],
    cancel: &AtomicBool,
    compare: impl Fn(&u32, &u32) -> Ordering + Copy,
) -> Result<(), &'static str> {
    // Only the small native sorts are uninterruptible. Checking cancellation
    // inside an ordinary comparator could break its ordering guarantees.
    for run in order.chunks_mut(CHUNK) {
        check(cancel)?;
        run.sort_by(compare);
    }
    if order.len() <= CHUNK {
        return Ok(());
    }
    let mut tmp = vec![0u32; order.len()];
    let mut width = CHUNK;
    while width < order.len() {
        for run in order.chunks_mut(width * 2) {
            check(cancel)?;
            if run.len() <= width || compare(&run[width - 1], &run[width]) != Ordering::Greater {
                continue;
            }
            let (left, right) = run.split_at(width);
            let (mut a, mut b) = (0, 0);
            let output = &mut tmp[..run.len()];
            for (i, dest) in output.iter_mut().enumerate() {
                if i.is_multiple_of(CHUNK) {
                    check(cancel)?;
                }
                if b == right.len()
                    || (a < left.len() && compare(&left[a], &right[b]) != Ordering::Greater)
                {
                    *dest = left[a];
                    a += 1;
                } else {
                    *dest = right[b];
                    b += 1;
                }
            }
            run.copy_from_slice(output);
        }
        width *= 2;
    }
    Ok(())
}
