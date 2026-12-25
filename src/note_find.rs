//! Match against an entire block. Byte offsets must still refer to that block
//! after case folding, word-boundary checks and expansion of capture groups.
use crate::canvas_find::MAX_INSERT_BYTES;
mod case;
mod row;
#[cfg(test)]
mod tests;
use case::Case;
use regex::{Regex, RegexBuilder};
pub use row::{ReplacementPart, Row, with_runs};
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

impl Options {
    pub fn compile(self, query: &str) -> Result<Regex, &'static str> {
        if query.chars().nth(1024).is_some() {
            return Err("Сократите запрос до 1024 символов");
        }
        let build = |source: &str| {
            RegexBuilder::new(source)
                .case_insensitive(!self.case_sensitive)
                .multi_line(true)
                .crlf(true)
                .nest_limit(64)
                .size_limit(1024 * 1024)
                .dfa_size_limit(2 * 1024 * 1024)
                .build()
                .map_err(|e| match e {
                    regex::Error::CompiledTooBig(_) => "Слишком сложное регулярное выражение",
                    _ => "Некорректное регулярное выражение",
                })
        };
        let source = if self.regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        if !self.whole_word {
            return build(&source);
        }
        // Validate before grouping. Otherwise an unmatched ')' in a user
        // expression could close our wrapper and bypass a boundary.
        if self.regex {
            build(&source)?;
        }
        // Only test *outside* the match, so "#tag" and "C++" also work.
        // Include both assertions in the engine to retry longer alternatives.
        build(&format!(r"\b{{start-half}}(?:{source})\b{{end-half}}"))
    }
}

pub const TOO_BIG: &str = "Слишком большая замена. Уточните запрос";
enum Token<'a> {
    Literal(&'a str),
    Group(usize),
}

// Keep the desktop app's replacement syntax, plus braced references as
// in the data editor. Parse once, even for thousands of matches.
fn tokens<'a>(re: &Regex, template: &'a str) -> Vec<Token<'a>> {
    use Token::*;
    static TOKEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\[nrt\\]|\$(?:[$&]|[0-9]{1,2}|<[^>]+>|\{[^}]+\})").unwrap());
    let mut parts = Vec::new();
    let mut end = 0;
    for m in TOKEN.find_iter(template) {
        if m.start() > end {
            parts.push(Literal(&template[end..m.start()]));
        }
        end = m.end();
        let s = m.as_str();
        let value = match s {
            r"\n" => Literal("\n"),
            r"\t" => Literal("\t"),
            r"\r" => Literal("\r"),
            r"\\" => Literal("\\"),
            "$$" => Literal("$"),
            "$0" | "$&" => Group(0),
            _ if matches!(s.as_bytes()[1], b'<' | b'{') => {
                let name = &s[2..s.len() - 1];
                name.parse::<usize>()
                    .ok()
                    .or_else(|| re.capture_names().position(|v| v == Some(name)))
                    .filter(|&n| n < re.captures_len())
                    .map_or(Literal(s), Group)
            }
            _ => {
                let n = s[1..].parse::<usize>().unwrap();
                if n != 0 && n < re.captures_len() {
                    Group(n)
                } else if n >= 10 && n / 10 < re.captures_len() {
                    parts.push(Group(n / 10));
                    Literal(&s[2..])
                } else {
                    Literal(s)
                }
            }
        };
        parts.push(value);
    }
    if end < template.len() {
        parts.push(Literal(&template[end..]));
    }
    parts
}

/// A template belongs to one transaction. Reuse its capture offsets for each
/// field and debit the entire expansion before any changes reach the document.
pub struct Template<'a> {
    literal: Option<&'a str>,
    tokens: Vec<Token<'a>>,
    groups: Option<(&'a Regex, regex::CaptureLocations)>,
    remaining: usize,
    preserve: bool,
    literal_cases: [Option<String>; 3],
}

impl<'a> Template<'a> {
    pub fn new(
        pattern: Option<&'a Regex>,
        value: &'a str,
        count: usize,
    ) -> Result<Self, &'static str> {
        let Some(re) = pattern.filter(|_| value.contains(['$', '\\'])) else {
            if count.saturating_mul(value.len()) > MAX_INSERT_BYTES {
                return Err(TOO_BIG);
            }
            return Ok(Self {
                literal: Some(value),
                tokens: vec![],
                groups: None,
                remaining: MAX_INSERT_BYTES,
                preserve: false,
                literal_cases: Default::default(),
            });
        };
        if value.len() > 64 * 1024 {
            return Err(TOO_BIG);
        }
        let tokens = tokens(re, value);
        if tokens.len().saturating_mul(count) > MAX_INSERT_BYTES / size_of::<ReplacementPart>() {
            return Err(TOO_BIG);
        }
        let groups = tokens
            .iter()
            .any(|t| matches!(t, Token::Group(n) if *n != 0))
            .then(|| (re, re.capture_locations()));
        Ok(Self {
            literal: None,
            tokens,
            groups,
            remaining: MAX_INSERT_BYTES,
            preserve: false,
            literal_cases: Default::default(),
        })
    }

    pub fn preserve_case(mut self, enabled: bool) -> Self {
        self.preserve = enabled && self.literal != Some("");
        self
    }

    pub fn literal(&self) -> Option<&str> {
        self.literal.filter(|_| !self.preserve)
    }
    pub fn needs_context(&self) -> bool {
        self.preserve || self.groups.is_some()
    }

    fn casing(&self, text: &str, span: std::ops::Range<usize>) -> Result<Case, &'static str> {
        if self.preserve {
            Ok(Case::of(text.get(span).ok_or("Повторите поиск")?))
        } else {
            Ok(Case::Keep)
        }
    }

    // Case-independent literal replacements retain the original fast path.
    // With preservation on, convert the same literal at most three times
    // across a large replace-all, charging every occurrence to the budget.
    fn mapped_literal(&mut self, case: Case, value: &'a str) -> Result<&str, &'static str> {
        let converted = if case == Case::Keep {
            value
        } else {
            let slot = &mut self.literal_cases[case as usize];
            if slot.is_none() {
                *slot = Some(case.convert(value, self.remaining)?);
            }
            slot.as_deref().unwrap()
        };
        self.remaining = self.remaining.checked_sub(converted.len()).ok_or(TOO_BIG)?;
        Ok(converted)
    }

    fn emit(
        &mut self,
        text: &str,
        span: std::ops::Range<usize>,
        mut add: impl FnMut(TokenValue<'_>),
    ) -> Result<(), &'static str> {
        if let Some(s) = self.literal {
            add(TokenValue::Text(s));
            return Ok(());
        }
        // Never slice to the match. Doing so changes ^, $ and the word
        // boundaries seen by alternatives containing capture groups.
        if let Some((re, loc)) = &mut self.groups
            && re
                .captures_read_at(loc, text, span.start)
                .is_none_or(|m| m.range() != span)
        {
            return Err("Повторите поиск");
        }
        for token in &self.tokens {
            let item = match token {
                Token::Literal(s) => TokenValue::Text(s),
                Token::Group(0) => TokenValue::Capture(span.clone()),
                Token::Group(n) => {
                    let Some((a, b)) = self.groups.as_ref().and_then(|(_, loc)| loc.get(*n)) else {
                        continue;
                    };
                    TokenValue::Capture(a..b)
                }
            };
            let bytes = match &item {
                TokenValue::Text(s) => s.len(),
                TokenValue::Capture(r) => r.len(),
            };
            self.remaining = self.remaining.checked_sub(bytes).ok_or(TOO_BIG)?;
            add(item);
        }
        Ok(())
    }

    pub fn expand(
        &mut self,
        text: &str,
        span: std::ops::Range<usize>,
    ) -> Result<Vec<ReplacementPart>, &'static str> {
        let case = self.casing(text, span.clone())?;
        let budget = self.remaining;
        if self.preserve
            && let Some(s) = self.literal
        {
            let value = self.mapped_literal(case, s)?;
            return Ok(vec![ReplacementPart::Literal(value.to_owned())]);
        }
        let mut out = Vec::with_capacity(self.tokens.len().max(1));
        self.emit(text, span, |part| {
            out.push(match part {
                TokenValue::Text(s) => ReplacementPart::Literal(s.to_owned()),
                TokenValue::Capture(r) => ReplacementPart::Capture(r),
            })
        })?;
        if case != Case::Keep {
            let original_len = budget - self.remaining;
            self.remaining = budget - case.apply(text, &mut out, original_len, budget)?;
        }
        Ok(out)
    }

    // Plain captions and cells need no intermediate copy of each capture.
    pub(crate) fn append(
        &mut self,
        text: &str,
        span: std::ops::Range<usize>,
        out: &mut String,
    ) -> Result<(), &'static str> {
        let case = self.casing(text, span.clone())?;
        if self.preserve
            && let Some(s) = self.literal
        {
            out.push_str(self.mapped_literal(case, s)?);
            return Ok(());
        }
        let budget = self.remaining;
        let start = out.len();
        let emitted = self.emit(text, span, |part| {
            out.push_str(match part {
                TokenValue::Text(s) => s,
                TokenValue::Capture(r) => &text[r],
            })
        });
        if let Err(e) = emitted {
            out.truncate(start);
            return Err(e);
        }
        if case != Case::Keep {
            let converted = case.convert(&out[start..], budget);
            out.truncate(start);
            let converted = converted?;
            self.remaining = budget - converted.len();
            out.push_str(&converted);
        }
        Ok(())
    }
}

enum TokenValue<'a> {
    Text(&'a str),
    Capture(std::ops::Range<usize>),
}
