//! Apply case to the expanded replacement, once per match. The first
//! character is a Unicode scalar (not the first letter after punctuation).
use super::{ReplacementPart, TOO_BIG};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Upper,
    Lower,
    Initial,
    Keep,
}

impl Case {
    pub fn of(source: &str) -> Self {
        // Compare full case mappings, not is_uppercase/is_lowercase. Numbers,
        // symbols and scripts without case must leave the replacement alone.
        let mut upper = true;
        let mut lower = true;
        let mut initial = false;
        for (i, c) in source.chars().enumerate() {
            let (same_upper, same_lower) = if c.is_ascii() {
                (!c.is_ascii_lowercase(), !c.is_ascii_uppercase())
            } else {
                (c.to_uppercase().eq([c]), c.to_lowercase().eq([c]))
            };
            upper &= same_upper;
            lower &= same_lower;
            initial = if i == 0 {
                !same_lower
            } else {
                initial && same_lower
            };
            if !upper && !lower && !initial {
                return Self::Keep;
            }
        }
        match (upper, lower, initial) {
            (true, false, _) => Self::Upper,
            (false, true, _) => Self::Lower,
            (false, false, true) => Self::Initial,
            _ => Self::Keep,
        }
    }

    // Context changes Greek sigma's spelling, but not its UTF-8 width.
    // Count exact bytes without allocating a temporary string per run.
    fn bytes(self, input: &str, at_start: bool) -> usize {
        if self == Self::Keep || input.is_ascii() {
            return input.len();
        }
        input
            .char_indices()
            .map(|(i, c)| {
                if self == Self::Upper || (self == Self::Initial && at_start && i == 0) {
                    c.to_uppercase().map(char::len_utf8).sum::<usize>()
                } else {
                    c.to_lowercase().map(char::len_utf8).sum::<usize>()
                }
            })
            .sum()
    }

    pub fn convert(self, input: &str, budget: usize) -> Result<String, &'static str> {
        // Even a single scalar can grow during casing (e.g. İ -> i + dot).
        // At most three scalars of at most four bytes each. Check the
        // exact length before allocating an unusually large replacement.
        if input.len() > budget / 12 && self.bytes(input, true) > budget {
            return Err(TOO_BIG);
        }
        let converted = match self {
            Self::Keep => input.to_owned(),
            Self::Upper => input.to_uppercase(),
            Self::Lower => input.to_lowercase(),
            Self::Initial => {
                let mut chars = input.chars();
                let mut out = String::with_capacity(input.len());
                if let Some(first) = chars.next() {
                    out.extend(first.to_uppercase());
                    out.push_str(&chars.as_str().to_lowercase());
                }
                out
            }
        };
        if converted.len() > budget {
            return Err(TOO_BIG);
        }
        Ok(converted)
    }

    pub fn apply(
        self,
        text: &str,
        parts: &mut [ReplacementPart],
        original_len: usize,
        budget: usize,
    ) -> Result<usize, &'static str> {
        use ReplacementPart::*;
        // Full Unicode lowercasing requires context across tokens, e.g.
        // final sigma in "$1Σ". Neither capture nor styling cuts the word.
        if self != Self::Initial && parts.iter().all(|p| matches!(p, Capture(_))) {
            return Ok(original_len);
        }
        let mut raw = String::with_capacity(original_len);
        for part in parts.iter() {
            raw.push_str(match part {
                Literal(s) => s,
                Capture(range) => &text[range.clone()],
                Recased(_) => unreachable!(),
            });
        }
        let converted = self.convert(&raw, budget)?;
        if converted == raw {
            return Ok(converted.len());
        }
        let mut offset = 0;
        for part in parts {
            let original = match &*part {
                Literal(s) => s.as_str(),
                Capture(range) => &text[range.clone()],
                Recased(_) => unreachable!(),
            };
            let end = offset + self.bytes(original, offset == 0);
            let value = converted.get(offset..end).ok_or("Повторите поиск")?;
            offset = end;
            if original == value {
                continue;
            }
            *part = match &*part {
                Literal(_) => Literal(value.to_owned()),
                Capture(range) => {
                    // Upper/lower matches already contain only canonical
                    // captures. In an initial-capital match, only a moved
                    // capture's first scalar can change. Keep the rest as a
                    // reference into the original differently styled runs.
                    let suffix = &original[original.chars().next().unwrap().len_utf8()..];
                    let head = value.strip_suffix(suffix).ok_or("Повторите поиск")?;
                    Recased(Box::new((range.clone(), head.to_owned())))
                }
                Recased(_) => unreachable!(),
            };
        }
        Ok(converted.len())
    }
}
