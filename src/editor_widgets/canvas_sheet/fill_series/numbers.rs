//! Parse decimal input exactly once. Detect a ratio by cross-multiplication,
//! never by comparing rounded display strings or adjacent binary floats.
use super::Series;
use num_bigint::{BigInt, Sign};
use std::cell::OnceCell;

fn ten(places: usize) -> BigInt {
    BigInt::from(10u8).pow(places as u32)
}

fn width(whole: &str) -> usize {
    if whole.starts_with('0') {
        whole.len()
    } else {
        0
    }
}

#[derive(Default)]
struct Format {
    width: usize,
    places: usize,
    plus: bool,
    separator: Option<char>,
    grouping: Option<char>,
}

impl Format {
    fn parse(&mut self, raw: &str) -> Option<(BigInt, usize)> {
        let s = raw.trim();
        if s.len() > 384 || s.chars().count() > 128 {
            return None;
        }
        let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
        let (num, exponent) = match unsigned.split_once(['e', 'E']) {
            Some((n, e)) => (n, e.parse::<i32>().ok()?),
            None => (unsigned, 0),
        };
        if !(-324..=324).contains(&exponent) {
            return None;
        }
        let (whole, frac) = num.split_once(['.', ',']).unwrap_or((num, ""));
        if !frac.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let spaces = [' ', '\u{a0}', '\u{202f}'];
        let mut digits = String::with_capacity(num.len());
        if let Some(ch) = whole.chars().find(|c| spaces.contains(c)) {
            if unsigned.contains(['e', 'E']) || (num != whole && frac.is_empty()) {
                return None;
            }
            self.grouping.get_or_insert(ch);
            for (i, group) in whole.split(spaces).enumerate() {
                if group.is_empty() || group.len() > 3 || (i > 0 && group.len() != 3) {
                    return None;
                }
                digits.push_str(group);
            }
        } else {
            digits.push_str(whole);
        }
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        self.width = self.width.max(width(&digits));
        self.places = self.places.min(if exponent == 0 { frac.len() } else { 0 });
        self.plus &= s.starts_with('+');
        if self.separator.is_none() {
            self.separator = num.chars().find(|c| matches!(c, '.' | ','));
        }
        digits.push_str(frac);
        let mut n = BigInt::parse_bytes(digits.as_bytes(), 10)?;
        if s.starts_with('-') {
            n = -n;
        }
        let scale = frac.len() as i32 - exponent;
        if scale < 0 {
            n *= ten((-scale) as usize);
        }
        // Non-finite inputs remain literal, as in the original importer.
        if exponent > 0
            && !s
                .replace(spaces, "")
                .replace(',', ".")
                .parse::<f64>()
                .ok()?
                .is_finite()
        {
            return None;
        }
        Some((n, scale.max(0) as usize))
    }

    fn format(&self, n: &BigInt, scale: usize) -> String {
        let mut digits = n.magnitude().to_str_radix(10);
        let len = digits.len().max(scale + self.width.max(1));
        if digits.len() < len {
            digits = format!("{digits:0>len$}")
        }
        let (whole, frac) = digits.split_at(len - scale);
        let mut out = String::with_capacity(len + 2);
        if n.sign() == Sign::Minus {
            out.push('-')
        } else if self.plus {
            out.push('+')
        }
        if let Some(ch) = self.grouping {
            for (i, c) in whole.char_indices() {
                if i > 0 && (whole.len() - i).is_multiple_of(3) {
                    out.push(ch)
                }
                out.push(c);
            }
        } else {
            out.push_str(whole)
        }
        let trimmed = frac.trim_end_matches('0');
        if !trimmed.is_empty() || self.places != 0 {
            out.push(self.separator.unwrap_or('.'));
            out.push_str(trimmed);
            out.extend(std::iter::repeat_n(
                '0',
                self.places.saturating_sub(trimmed.len()),
            ));
        }
        out
    }
}

// Decimal coefficient with guard digits. Keep the exponent separate to bound
// working memory even when a 500-cell series reaches 10^150000 or 10^-150000.
struct Scientific {
    n: BigInt,
    exp: i32,
}
impl Scientific {
    fn quotient(a: &BigInt, b: &BigInt) -> Self {
        let mut n = BigInt::from(a.magnitude().clone());
        let mut d = BigInt::from(b.magnitude().clone());
        let places = 28 + d.to_string().len() as i32 - n.to_string().len() as i32;
        if places >= 0 {
            n *= ten(places as usize)
        } else {
            d *= ten((-places) as usize)
        }
        n = (n + &d / 2u8) / d;
        if a.sign() != b.sign() {
            n = -n
        }
        Self { n, exp: -places }
    }
    fn multiply(&self, b: &Self) -> Self {
        let mut v = Self::quotient(&(&self.n * &b.n), &BigInt::from(1u8));
        v.exp += self.exp + b.exp;
        v
    }
    fn format(self, fmt: &Format) -> String {
        let trim = self.n.magnitude().to_str_radix(10).len().saturating_sub(15);
        let divisor = ten(trim);
        let mut n = (BigInt::from(self.n.magnitude().clone()) + &divisor / 2u8) / divisor;
        if self.n.sign() == Sign::Minus {
            n = -n;
        }
        let exp = self.exp + trim as i32;
        let order = exp + n.magnitude().to_str_radix(10).len() as i32 - 1;
        if !(-307..308).contains(&order) {
            let mut s = n.magnitude().to_str_radix(10);
            if self.n.sign() == Sign::Minus {
                s.insert(0, '-')
            } else if fmt.plus {
                s.insert(0, '+')
            }
            let first = if s.starts_with(['-', '+']) { 2 } else { 1 };
            let len = s.trim_end_matches('0').len().max(first);
            s.truncate(len);
            if s.len() > first {
                s.insert(first, fmt.separator.unwrap_or('.'))
            }
            return format!("{s}e{order}");
        }
        if exp > 0 {
            n *= ten(exp as usize);
        }
        fmt.format(&n, (-exp).max(0) as usize)
    }
}

// Reduce finite decimal ratios once. The extrapolated exact part is bounded
// to 128 fractional places and 512 factor digits before scientific fallback.
fn exact_factor(n: &BigInt, d: &BigInt) -> Option<(BigInt, usize, usize)> {
    let v = n * ten(32);
    if (&v % d).sign() != Sign::NoSign {
        return None;
    }
    let mut factor = v / d;
    let digits = factor.to_string();
    let zeros = digits
        .bytes()
        .rev()
        .take_while(|&b| b == b'0')
        .count()
        .min(32);
    factor /= ten(zeros);
    Some((factor, 32 - zeros, digits.len() - zeros))
}

pub(super) fn numeric(raw: &[String]) -> Option<Series> {
    if raw.len() < 2 {
        return None;
    }
    let mut fmt = Format {
        plus: true,
        places: usize::MAX,
        ..Default::default()
    };
    let parsed = raw
        .iter()
        .map(|s| fmt.parse(s))
        .collect::<Option<Vec<_>>>()?;
    let scale = parsed.iter().map(|v| v.1).max()?;
    let values = parsed
        .into_iter()
        .map(|(n, q)| if q == scale { n } else { n * ten(scale - q) })
        .collect::<Vec<_>>();
    let step = &values[1] - &values[0];
    if values.windows(2).all(|p| &p[1] - &p[0] == step) {
        let base = values.into_iter().next()?;
        return Some(Box::new(move |i| {
            Some(fmt.format(&(&base + &step * i), scale))
        }));
    }
    let a = &values[0];
    let b = &values[1];
    if values.len() < 3
        || a.sign() == Sign::NoSign
        || b.sign() == Sign::NoSign
        || !values.windows(2).all(|p| &p[1] * a == &p[0] * b)
    {
        return None;
    }

    let edge = values.len() as i32 - 1;
    let start = a.clone();
    let end = values.last()?.clone();
    let exact = [exact_factor(b, a), exact_factor(a, b)];
    let ratio = [Scientific::quotient(b, a), Scientific::quotient(a, b)];
    // Each lane extends in one direction. Reuse its squared multipliers.
    let factors: [OnceCell<Vec<Scientific>>; 2] = Default::default();
    Some(Box::new(move |i| {
        let reverse = usize::from(i < 0);
        let (base, steps) = if i < 0 {
            (&start, i.unsigned_abs() as usize)
        } else {
            (&end, i.abs_diff(edge) as usize)
        };
        if let Some((factor, places, digits)) = &exact[reverse]
            && places * steps <= 128
            && digits * steps <= 512
        {
            return Some(fmt.format(&(base * factor.pow(steps as u32)), scale + places * steps));
        }
        let powers = factors[reverse].get_or_init(|| {
            let mut squares = Vec::new();
            let mut k = 1;
            let mut prev = &ratio[reverse];
            while k < super::MAX_ROWS {
                squares.push(prev.multiply(prev));
                prev = squares.last().unwrap();
                k *= 2;
            }
            squares
        });
        let mut result = Scientific {
            n: base.clone(),
            exp: -(scale as i32),
        };
        let mut mask = steps;
        let mut bits = std::iter::once(&ratio[reverse]).chain(powers.iter());
        while mask != 0 {
            let f = bits.next()?;
            if mask & 1 != 0 {
                result = result.multiply(f)
            }
            mask >>= 1;
        }
        Some(result.format(&fmt))
    }))
}

pub(super) fn labels(raw: &[String]) -> Option<Series> {
    let s = &raw[0];
    if matches!(
        s.as_bytes().first()?,
        b'0'..=b'9' | b'\'' | b'=' | b'+' | b'-'
    ) || s.contains(['\n', '\r'])
    {
        return None;
    }
    let prefix = s.trim_end_matches(|c: char| c.is_ascii_digit());
    if prefix.trim().is_empty() {
        return None;
    }
    let mut fmt = Format::default();
    let mut parts = raw.iter().map(|s| {
        let tail = s.strip_prefix(prefix)?;
        if tail.is_empty() || tail.len() > 64 || !tail.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        fmt.width = fmt.width.max(width(tail));
        BigInt::parse_bytes(tail.as_bytes(), 10)
    });
    let base = parts.next()??;
    let step = match parts.next() {
        Some(second) => second? - &base,
        None => BigInt::from(1u8),
    };
    for (i, n) in parts.enumerate() {
        if n? != &base + &step * (i + 2) {
            return None;
        }
    }
    let prefix = prefix.to_owned();
    Some(Box::new(move |i| {
        Some(format!("{prefix}{}", fmt.format(&(&base + &step * i), 0)))
    }))
}
