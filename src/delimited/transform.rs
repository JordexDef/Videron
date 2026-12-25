//! Table transforms operate on immutable records. Only the permutation or
//! survivors change, so the editor can accept or undo the result as one edit.
use super::{Index, LIMIT, TOO_LARGE};
use crate::data_ops::{
    check,
    sort::{self, Span},
};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::atomic::AtomicBool;

const CHUNK: usize = 4096;
const INVALID: &str = "Нет такого столбца";
#[derive(Clone, Debug)]
pub enum Operation {
    Sort {
        column: usize,
        descending: bool,
    },
    /// The empty set means compare all columns.
    Unique(Vec<usize>),
}

impl Index {
    pub fn transform(
        &self,
        header: bool,
        op: Operation,
        cancel: &AtomicBool,
    ) -> Result<Option<String>, &'static str> {
        check(cancel)?;
        let first = usize::from(header && self.rows() > 0);
        let sorting = matches!(op, Operation::Sort { .. });
        let order = match op {
            Operation::Sort { column, descending } => {
                if column >= self.cols() {
                    return Err(INVALID);
                }
                if self.rows() - first < 2 {
                    return Ok(None);
                }
                self.sort_rows(first, column, descending, cancel)?
            }
            Operation::Unique(mut cols) => {
                if cols.iter().any(|&col| col >= self.cols()) {
                    return Err(INVALID);
                }
                if self.rows() - first < 2 {
                    return Ok(None);
                }
                cols.sort_unstable();
                cols.dedup();
                self.unique_rows(first, &cols, cancel)?
            }
        };
        check(cancel)?;
        if order.len() == self.rows() - first
            && order
                .iter()
                .enumerate()
                .all(|(i, &r)| r as usize == first + i)
        {
            return Ok(None);
        }

        // Sorting keeps the separators in their old positions. Filtering keeps
        // each retained record's separator, except for the final EOL policy.
        let source = self.source();
        let trailing = !self.ending(self.rows() - 1).is_empty();
        let mut out = String::with_capacity(source.len());
        out.push_str(&source[..self.record(first).start]);
        let mut prior_cr = out.ends_with('\r');
        for (i, &row) in order.iter().enumerate() {
            if i.is_multiple_of(CHUNK) {
                check(cancel)?;
            }
            let row = row as usize;
            let position = if sorting { first + i } else { row };
            let ending = if i + 1 == order.len() && !trailing {
                ""
            } else {
                self.ending(position)
            };
            let raw = &source[self.record(row)];
            if raw.is_empty() && (ending.is_empty() || (prior_cr && ending == "\n")) {
                // A bare CR + empty record + LF would otherwise become CRLF.
                out.push_str("\"\"");
            } else if out.is_empty() && raw.starts_with('\u{feff}') {
                // A non-initial U+FEFF is data, even when moved to row zero.
                let first = &source[self.range(row, 0)];
                out.push('"');
                out.push_str(first);
                out.push('"');
                out.push_str(&raw[first.len()..]);
            } else {
                out.push_str(raw);
            }
            out.push_str(ending);
            prior_cr = ending == "\r";
        }
        check(cancel)?;
        if out.len() > LIMIT {
            return Err(TOO_LARGE);
        }
        Ok(Some(out))
    }

    fn sort_rows(
        &self,
        first: usize,
        column: usize,
        descending: bool,
        cancel: &AtomicBool,
    ) -> Result<Vec<u32>, &'static str> {
        // Pack decoded key bytes in one allocation. Sorting never reparses CSV
        // or copies records. Empty cells sort last in both directions.
        let count = self.rows() - first;
        let mut keys = String::new();
        let mut spans = Vec::with_capacity(count);
        let mut ids = Vec::with_capacity(count);
        let mut blanks = Vec::new();
        let mut integers = true;
        for row in first..self.rows() {
            if row.is_multiple_of(CHUNK) {
                check(cancel)?;
            }
            let value = self.cell(row, column);
            if value.is_empty() {
                blanks.push(row as u32);
                continue;
            }
            integers = integers && value.bytes().all(|c| c.is_ascii_digit());
            let start = keys.len() as u32;
            keys.push_str(&value);
            spans.push(Span {
                start,
                end: keys.len() as u32,
            });
            ids.push(row as u32);
        }
        let mut order: Vec<u32> = (0..spans.len() as u32).collect();
        // Do not rank signed or exponent forms by trailing digits.
        if spans.len() > 1
            && !(integers && sort::numbered(&keys, &spans, &mut order, descending, cancel)?)
        {
            if let Some(rank) = ranks(&keys, &spans, cancel)? {
                sort::stable_by(&mut order, cancel, |&a, &b| {
                    let (a, b) = if descending {
                        (b as usize, a as usize)
                    } else {
                        (a as usize, b as usize)
                    };
                    rank[a].partial_cmp(&rank[b]).unwrap().then_with(|| {
                        let (x, y) = (spans[a].get(&keys), spans[b].get(&keys));
                        if x == y { Ordering::Equal } else { exact(x, y) }
                    })
                })?;
            } else if !sort::numbered(&keys, &spans, &mut order, descending, cancel)? {
                sort::general(&keys, &spans, &mut order, descending, cancel)?;
            }
        }
        for r in &mut order {
            *r = ids[*r as usize];
        }
        order.extend(blanks);
        Ok(order)
    }

    fn unique_rows(
        &self,
        first: usize,
        columns: &[usize],
        cancel: &AtomicBool,
    ) -> Result<Vec<u32>, &'static str> {
        // Keep only borrowed cells or row handles in the set. Quoted and
        // unquoted spellings of the same value compare equal.
        if let [col] = columns {
            unique(first, self.rows(), cancel, |row| self.cell(row, *col))
        } else {
            unique(first, self.rows(), cancel, |row| Row {
                table: self,
                row,
                columns,
            })
        }
    }
}

fn unique<T: Eq + Hash>(
    first: usize,
    end: usize,
    cancel: &AtomicBool,
    key: impl Fn(usize) -> T,
) -> Result<Vec<u32>, &'static str> {
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    for row in first..end {
        if (row - first).is_multiple_of(CHUNK) {
            check(cancel)?;
            // Avoid repeated table growth and rehashing a million parsed
            // rows. Low-cardinality columns need only the small initial set.
            if row - first == CHUNK && seen.len() >= CHUNK / 4 {
                seen.reserve((end - row).min(1 << 20));
            }
        }
        if seen.insert(key(row)) {
            order.push(row as u32);
        }
    }
    Ok(order)
}

/// Including only populated positions makes missing fields equivalent to empty
/// strings, without padding short records to the width of the longest record.
struct Row<'a> {
    table: &'a Index,
    row: usize,
    columns: &'a [usize],
}
impl Row<'_> {
    fn key(&self) -> impl Iterator<Item = (usize, Cow<'_, str>)> {
        let mut selected = self.columns.iter().copied().peekable();
        self.table
            .fields(self.row)
            .take(self.columns.last().map_or(usize::MAX, |last| last + 1))
            .enumerate()
            .filter(move |(col, value)| {
                (self.columns.is_empty() || selected.next_if_eq(col).is_some()) && !value.is_empty()
            })
    }
}
impl Hash for Row<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for field in self.key() {
            field.hash(state);
        }
    }
}
impl PartialEq for Row<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.key().eq(other.key())
    }
}
impl Eq for Row<'_> {}

fn ranks(
    keys: &str,
    spans: &[Span],
    cancel: &AtomicBool,
) -> Result<Option<Vec<f64>>, &'static str> {
    let mut rank = Vec::with_capacity(spans.len());
    for (i, &span) in spans.iter().enumerate() {
        if i.is_multiple_of(CHUNK) {
            check(cancel)?;
        }
        let key = span.get(keys);
        // Rust also accepts inf and NaN. Only decimal syntax is numeric here.
        if !key
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'+' | b'-' | b'e' | b'E' | b'.'))
        {
            return Ok(None);
        }
        let Ok(value) = key.parse::<f64>() else {
            return Ok(None);
        };
        rank.push(value);
    }
    Ok(Some(rank))
}

// Distinct decimal values can round to the same f64, including zero and
// infinity. Break only those ties using the original significant digits.
fn exact(a: &str, b: &str) -> Ordering {
    fn digits(s: &str) -> (i8, &str, i64, Cow<'_, str>) {
        let sign = if s.starts_with('-') { -1 } else { 1 };
        let unsigned = s.trim_start_matches(['+', '-']);
        let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
        let (whole, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let digits = if frac.is_empty() {
            Cow::Borrowed(whole)
        } else {
            Cow::Owned(format!("{whole}{frac}"))
        };
        let leading = digits.len() - digits.trim_start_matches('0').len();
        let sign = if leading == digits.len() { 0 } else { sign };
        (sign, exponent, whole.len() as i64 - leading as i64, digits)
    }
    let (sa, ea, da, a) = digits(a);
    let (sb, eb, db, b) = digits(b);
    if sa != sb || sa == 0 {
        return sa.cmp(&sb);
    }
    let order = if ea == eb {
        da.cmp(&db)
    } else if let (Some(x), Some(y)) = (
        ea.parse::<i64>().ok().and_then(|e| e.checked_add(da)),
        eb.parse::<i64>().ok().and_then(|e| e.checked_add(db)),
    ) {
        x.cmp(&y)
    } else {
        wide_order(ea, da).cmp(&wide_order(eb, db))
    };
    let order = order.then_with(|| a.trim_matches('0').cmp(b.trim_matches('0')));
    if sa < 0 { order.reverse() } else { order }
}

// The rare exponent outside i64 still needs exact ordering. Bias is bounded
// by the file size. Use decimal carry instead of allocating a huge power of 10.
fn wide_order(exponent: &str, bias: i64) -> (i8, i64, Vec<u8>) {
    let sign = if exponent.starts_with('-') { -1i64 } else { 1 };
    let raw = exponent
        .trim_start_matches(['+', '-'])
        .trim_start_matches('0');
    // One side of a comparison may still be a small, opposite-signed value.
    let number = if raw.len() < 18 {
        Some(raw.parse::<i64>().unwrap_or(0) * sign + bias)
    } else {
        None
    };
    let (sign, mut digits) = if let Some(n) = number {
        (n.signum(), n.unsigned_abs().to_string().into_bytes())
    } else {
        let mut digits = raw.as_bytes().to_vec();
        let mut carry = bias * sign;
        for digit in digits.iter_mut().rev() {
            if carry == 0 {
                break;
            }
            let v = i64::from(*digit - b'0') + carry;
            *digit = b'0' + v.rem_euclid(10) as u8;
            carry = v.div_euclid(10);
        }
        if carry > 0 {
            digits.insert(0, b'1');
        }
        if digits[0] == b'0' {
            digits.remove(0);
        }
        (sign, digits)
    };
    if sign < 0 {
        for d in &mut digits {
            *d = !*d;
        }
    }
    (sign as i8, sign * digits.len() as i64, digits)
}

#[cfg(test)]
mod tests {
    use super::{Index, Operation};
    use crate::data_ops::CANCELLED;
    use std::sync::atomic::AtomicBool;

    static ACTIVE: AtomicBool = AtomicBool::new(false);
    const RUN: &AtomicBool = &ACTIVE;
    fn table(text: &str, separator: u8) -> Index {
        Index::parse(text.to_owned(), separator, RUN).unwrap()
    }
    fn sort(column: usize, descending: bool) -> Operation {
        Operation::Sort { column, descending }
    }
    fn apply(index: &Index, header: bool, op: Operation) -> String {
        index.transform(header, op, RUN).unwrap().unwrap()
    }

    #[test]
    fn header_quoting_and_position_eols_survive_stable_sort() {
        let text = "\u{FEFF}label\tvalue\r\n\"second\"\t02\rfirst\t-1.5\nthird\t2\r\nsmall\t0.01\n";
        let t = table(text, b'\t');
        assert_eq!(
            apply(&t, true, sort(1, false)),
            "\u{FEFF}label\tvalue\r\nfirst\t-1.5\rsmall\t0.01\n\"second\"\t02\r\nthird\t2\n"
        );
        assert_eq!(
            apply(&t, true, sort(1, true)),
            "\u{FEFF}label\tvalue\r\n\"second\"\t02\rthird\t2\nsmall\t0.01\r\nfirst\t-1.5\n"
        );
        assert_eq!(t.source(), text);
    }

    #[test]
    fn numbers_are_exact_in_both_directions_even_if_float_rounds_them_together() {
        let text = "h,k\nA,-3\nB,-10000000000000001\nC,9007199254740993\nD,-2\nE,9007199254740992\nF,\"\"\nG\nH,9e-10000\nI,-1e-9999\nJ,0\nK,100e600\nL,1e603\nM,90.07199254740993e14\nN,.03";
        let t = table(text, b',');
        for (desc, expected) in [(false, "BADIJHNECMKLFG"), (true, "LKCMENHJIDABFG")] {
            let out = apply(&t, true, sort(1, desc));
            assert_eq!(
                out.lines()
                    .skip(1)
                    .map(|s| s.chars().next().unwrap())
                    .collect::<String>(),
                expected
            );
        }
        let huge = table(
            "1e100000000000000000001\n10e99999999999999999999\n1e100000000000000000000\n1e-100000000000000000000\n1e-100000000000000000001",
            b',',
        );
        assert_eq!(
            apply(&huge, false, sort(0, false)),
            "1e-100000000000000000001\n1e-100000000000000000000\n10e99999999999999999999\n1e100000000000000000000\n1e100000000000000000001"
        );
    }

    #[test]
    fn natural_text_keeps_equal_numbered_suffixes_stable_and_empties_last() {
        let t = table("x1\nx2\nx02\nx10\n\"\"", b',');
        assert_eq!(t.transform(false, sort(0, false), RUN), Ok(None));
        assert_eq!(apply(&t, false, sort(0, true)), "x10\nx2\nx02\nx1\n\"\"");
        let t = table("Пример10\nпрИмер2\nПример02\n10\nalpha3\nalpha2", b',');
        assert_eq!(
            apply(&t, false, sort(0, false)),
            "10\nпрИмер2\nПример02\nПример10\nalpha2\nalpha3"
        );
    }

    #[test]
    fn decoded_tuples_keep_first_raw_record_and_distinguish_positions() {
        let text = "a,b,c\r\n\"ab\",c,first\na,bc,second\rab,\"c\",removed\na,c,third\na,bc,removed\n\"a\nb\",c,fourth";
        let t = table(text, b',');
        assert_eq!(
            apply(&t, true, Operation::Unique(vec![1, 0, 1])),
            "a,b,c\r\n\"ab\",c,first\na,bc,second\ra,c,third\n\"a\nb\",c,fourth"
        );
        let text =
            "id,value,note\n1,\"a,b\",\n\"1\",\"a,b\"\n1,,b\n1,b\n1,0:1:a\n1,0:1:a,\n2,\"a\nb\"";
        let t = table(text, b',');
        for columns in [vec![], vec![0, 1, 2]] {
            assert_eq!(
                apply(&t, true, Operation::Unique(columns)),
                "id,value,note\n1,\"a,b\",\n1,,b\n1,b\n1,0:1:a\n2,\"a\nb\""
            );
        }
        let t = table("x,x\nx,x\nx,\"x\"", b',');
        assert_eq!(apply(&t, true, Operation::Unique(vec![1])), "x,x\nx,x");
        let t = table("x,\nx", b',');
        assert_eq!(apply(&t, false, Operation::Unique(vec![1])), "x,");
    }

    #[test]
    fn blank_records_and_leading_bom_data_remain_distinct() {
        let t = table("\nx", b',');
        assert_eq!(apply(&t, false, sort(0, true)), "x\n\"\"");
        let t = table("b\rb\r\n\nc", b',');
        let out = apply(&t, false, Operation::Unique(vec![]));
        assert_eq!(out, "b\r\"\"\nc");
        assert_eq!(table(&out, b',').rows(), 3);
        let t = table("b,2\n\u{feff}x,1", b',');
        let out = apply(&t, false, sort(1, false));
        assert_eq!(table(&out, b',').cell(0, 0), "\u{feff}x");
    }

    #[test]
    fn invalid_columns_and_cancel_never_modify_source() {
        let t = table("b\na\na", b',');
        for op in [sort(1, false), Operation::Unique(vec![0, 99])] {
            assert!(t.transform(false, op, RUN).is_err());
        }
        for op in [sort(0, false), Operation::Unique(vec![])] {
            assert_eq!(
                t.transform(false, op, &AtomicBool::new(true)),
                Err(CANCELLED)
            );
        }
        assert_eq!(t.source(), "b\na\na");
    }
}
