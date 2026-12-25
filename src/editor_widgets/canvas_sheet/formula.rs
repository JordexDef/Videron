//! Formula editing must also work on incomplete drafts that cannot be evaluated.
//! Positions and selections are always byte offsets in the original UTF-8 input.
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

const FUNCTIONS: [(&[&str], &str); 7] = [
    (&["SUM", "СУММ"], "Сумма чисел и диапазонов"),
    (&["AVERAGE", "СРЗНАЧ"], "Среднее арифметическое чисел"),
    (&["MIN", "МИН"], "Наименьшее число"),
    (&["MAX", "МАКС"], "Наибольшее число"),
    (&["COUNT", "СЧЁТ", "СЧЕТ"], "Количество числовых значений"),
    (&["ABS"], "Модуль числа"),
    (&["ROUND", "ОКРУГЛ"], "Округление до указанного разряда"),
];

#[derive(Clone, Copy, Debug)]
pub(super) struct Function {
    pub name: &'static str,
    pub description: &'static str,
}

fn functions(prefix: &str) -> impl Iterator<Item = Function> + '_ {
    FUNCTIONS
        .into_iter()
        .filter_map(move |(aliases, description)| {
            let &name = aliases.iter().find(|name| name.starts_with(prefix))?;
            Some(Function { name, description })
        })
}

impl Function {
    pub fn signature(self, separator: char) -> String {
        let args = match self.name {
            "ABS" => crate::tr_owned("число"),
            "ROUND" | "ОКРУГЛ" => format!(
                "{}{separator} {}",
                crate::tr("число"),
                crate::tr("[разряды]")
            ),
            _ => format!("{}{separator} …", crate::tr("значение")),
        };
        format!("{}({args})", self.name)
    }
}

// Doubled delimiters remain inside the quote, even when the caret sits
// between them. An unfinished quote protects the rest of the draft.
fn quoted(text: &str, start: usize) -> (usize, bool) {
    let quote = text.as_bytes()[start];
    let mut end = start + 1;
    while end < text.len() {
        let c = text.as_bytes()[end];
        end += 1;
        if c == quote {
            if text.as_bytes().get(end) == Some(&quote) {
                end += 1;
            } else {
                return (end, true);
            }
        }
    }
    (end, false)
}

pub(super) fn unquoted(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut until = 0;
    text.char_indices().filter(move |&(at, ch)| {
        if at < until {
            return false;
        }
        if matches!(ch, '\'' | '"') {
            until = quoted(text, at).0;
            return false;
        }
        true
    })
}

fn usable(text: &str, at: usize) -> bool {
    text.starts_with('=') && text.len() <= 32_768 && at > 0 && text.is_char_boundary(at)
}

pub(crate) fn skip_closing(text: &str, at: usize) -> bool {
    if !usable(text, at) || text.as_bytes().get(at) != Some(&b')') {
        return false;
    }
    let mut depth = 0;
    let mut paired = false;
    for (pos, ch) in unquoted(text) {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return false,
            ')' => {
                paired |= pos == at;
                depth -= 1;
            }
            _ => {}
        }
    }
    paired && depth == 0
}

struct Call {
    start: usize,
    function: Option<Function>,
    decimal: bool,
}

impl Call {
    fn new(text: &str, open: usize) -> Self {
        let left = text[..open].trim_end();
        let name = left.rsplit(|c: char| !c.is_alphabetic()).next().unwrap();
        let upper = name.to_uppercase();
        Self {
            start: if name.is_empty() {
                open
            } else {
                left.len() - name.len()
            },
            function: functions(&upper).find(|f| f.name == upper),
            decimal: name.is_empty() || upper == "ABS",
        }
    }
}

#[derive(Default)]
struct Syntax {
    hint: Option<Function>,
    word: Option<Range<usize>>,
    argument: Option<Range<usize>>,
    separator: Option<char>,
}

impl Syntax {
    fn at(text: &str, caret: usize) -> Self {
        static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?").unwrap()
        });
        static DECIMAL: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(?:[0-9]+(?:\.[0-9]*|,[0-9]+)?|[.,][0-9]+)(?:[eE][+-]?[0-9]+)?").unwrap()
        });
        static FAULT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)^#(?:REF!|CYCLE!|DIV/0!|VALUE!|NUM!|NAME\?|ERROR!)").unwrap()
        });
        let mut result = Self::default();
        let semi = unquoted(text).any(|(_, ch)| ch == ';');
        if semi {
            result.separator = Some(';');
        }
        let mut calls: Vec<Call> = Vec::new();
        let mut inside = false;
        let mut i = 1;
        while i < text.len() {
            let tail = &text[i..];
            let ch = tail.chars().next().unwrap();
            let mut end = i + ch.len_utf8();
            let mut argument = false;
            match ch {
                '"' | '\'' => {
                    let (stop, closed) = quoted(text, i);
                    end = stop;
                    inside |= i < caret && (caret < end || !closed);
                    argument = closed && ch == '"';
                }
                '(' => calls.push(Call::new(text, i)),
                ')' => {
                    if let Some(call) = calls.pop()
                        && caret == end
                    {
                        result.argument = Some(call.start..end);
                    }
                }
                '#' => {
                    if let Some(m) = FAULT.find(tail) {
                        end = i + m.end();
                        argument = true;
                    }
                }
                '0'..='9' | '.' | ',' => {
                    let decimal = semi || calls.last().is_none_or(|c| c.decimal);
                    let number = if decimal { &DECIMAL } else { &NUMBER };
                    if let Some(m) = number.find(tail) {
                        end = i + m.end();
                        argument = true;
                    } else if ch == ',' && !semi {
                        result.separator = Some(',');
                    }
                }
                c if c.is_alphabetic() || matches!(c, '_' | '$') => {
                    let suffix = tail.trim_start_matches(|c: char| {
                        c.is_alphanumeric() || matches!(c, '.' | '_' | '$')
                    });
                    end = text.len() - suffix.len();
                    if i <= caret && caret <= end && text[i..end].chars().all(char::is_alphabetic) {
                        let prev = text[..i].trim_end();
                        // A pending qualifier may still be missing its address.
                        let next = suffix
                            .trim_start_matches(|c: char| {
                                c.is_alphanumeric() || matches!(c, '.' | '_' | ' ' | '\t')
                            })
                            .trim_start();
                        if (prev == "=" || prev.ends_with(['(', '+', '-', '*', '/', '^', ';', ',']))
                            && !next.starts_with("::")
                            && !next.starts_with('!')
                        {
                            result.word = Some(i..end);
                        }
                    }
                }
                _ => {}
            }
            if argument && i <= caret && caret <= end {
                result.argument = Some(i..end);
            }
            // Scan the suffix too: its argument separator applies to the whole
            // expression, even while the caret is in the first argument.
            if i < caret && caret <= end && !inside {
                result.hint = calls.iter().rev().find_map(|call| call.function);
            }
            i = end;
        }
        result
    }
}

pub(super) struct Help {
    pub items: Vec<Function>,
    pub hint: Option<Function>,
    pub separator: char,
    word: Option<Range<usize>>,
    argument: Option<Range<usize>>,
}

impl Help {
    pub fn new(text: &str, selection: Range<usize>, catalog: bool, whole: bool) -> Option<Self> {
        let caret = selection.start;
        if !catalog && (!selection.is_empty() || !usable(text, caret)) {
            return None;
        }
        let syntax = if text.starts_with('=') && text.len() <= 32_768 {
            Syntax::at(text, caret)
        } else {
            Syntax::default()
        };
        let word = syntax.word.filter(|w| !whole && selection.end <= w.end);
        let items: Vec<_> = if catalog {
            functions("").collect()
        } else if let Some(w) = &word
            && w.start < caret
        {
            functions(&text[w.start..caret].to_uppercase()).collect()
        } else {
            Vec::new()
        };
        let hint = syntax.hint.filter(|_| items.is_empty());
        if items.is_empty() && hint.is_none() {
            return None;
        }
        let separator = syntax.separator.unwrap_or_else(|| {
            if crate::language_ui::russian() {
                ';'
            } else {
                ','
            }
        });
        let argument = if !text.starts_with('=') || word.is_some() {
            None
        } else if whole {
            Some(1..text.len())
        } else if !selection.is_empty() {
            Some(selection.start.max(1)..selection.end.max(1))
        } else if catalog {
            // Include the quoted sheet name and both ends of a range.
            let reference = super::references::ranges(text).find_map(|(first, last)| {
                let span = first.range.start..last.map_or(first.range.end, |r| r.range.end);
                (span.start <= caret && caret <= span.end).then_some(span)
            });
            let pos = caret.max(1);
            Some(reference.or(syntax.argument).unwrap_or(pos..pos))
        } else {
            None
        };
        Some(Self {
            items,
            hint,
            separator,
            word,
            argument,
        })
    }

    pub fn apply(&self, text: &str, index: usize) -> Option<(String, usize)> {
        let name = self.items.get(index)?.name;
        if let Some(word) = &self.word {
            let after = &text[word.end..];
            let rest = after.trim_start();
            let opening = rest.starts_with('(');
            let parentheses = if opening { "" } else { "()" };
            let spaces = if opening { after.len() - rest.len() } else { 0 };
            let value = format!("{}{name}{parentheses}{after}", &text[..word.start]);
            return Some((value, word.start + name.len() + spaces + 1));
        }
        let (before, argument, after) = if let Some(span) = &self.argument {
            (
                &text[..span.start],
                text[span.clone()].to_owned(),
                &text[span.end..],
            )
        } else {
            let number = text.trim().replace(',', ".");
            let literal = if text.is_empty()
                || (number
                    .bytes()
                    .all(|c| matches!(c, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'))
                    && number.parse::<f64>().is_ok())
            {
                number
            } else {
                format!("\"{}\"", text.replace('"', "\"\""))
            };
            ("=", literal, "")
        };
        let value = format!("{before}{name}({argument}){after}");
        let at = value.len() - after.len() - 1;
        Some((value, at))
    }
}

#[cfg(test)]
mod tests;
