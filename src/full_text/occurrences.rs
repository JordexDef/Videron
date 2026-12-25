//! Search addresses are local to the original public field. A result page
//! stores neither a copy of the large field nor the preceding matches.
use super::{Budget, Field, Options, Query, REGEX_TIMEOUT, Snippet, fields, snippet};
use serde_json::Value;
use std::{ops::Range, sync::atomic::AtomicBool, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Title,
    Tag(usize),
    Plain,
    Data,
    Block(usize),
    Canvas {
        block: Option<usize>,
        element: usize,
        sub: Option<usize>,
        cell: Option<(usize, usize)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub field: Target,
    pub range: Range<usize>,
}

pub const OCCURRENCE_LIMIT: usize = 256;

#[derive(Clone, Debug)]
pub struct Occurrence {
    pub location: Location,
    pub excerpt: Snippet,
    /// One-based line number inside the matched field.
    pub line: usize,
    // Synthetic display strings ("Без названия", "#tag") can map several
    // positions onto the same source offset. Resume in the displayed field.
    display_range: Range<usize>,
}

impl fields::Part<'_> {
    fn original_offset(&self, at: usize) -> usize {
        let Some(raw) = self.original else {
            return at;
        };
        match self.target {
            Target::Title if raw.trim().is_empty() => 0,
            Target::Title => {
                // Title line separators are replaced by one space for display.
                let chars = self.text[..at].chars().count();
                raw.char_indices().nth(chars).map_or(raw.len(), |(i, _)| i)
            }
            Target::Tag(_) if at == 0 => 0,
            Target::Tag(_) => raw.len() - (self.text.len() - at),
            // Attachment paths are never searched, just the last component.
            _ => raw.len() - self.text.len() + at,
        }
    }

    fn location(&self, range: &Range<usize>) -> Location {
        Location {
            field: self.target,
            range: self.original_offset(range.start)..self.original_offset(range.end),
        }
    }
}

/// Count CR, LF and CRLF exactly once. Incremental offsets let a dense set
/// of results share one pass over the prefix, including between pages.
fn line_breaks(text: &str, mut start: usize, end: usize, budget: &Budget<'_>) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut breaks = 0;
    while start < end {
        budget.check().ok()?;
        let next = end.min(start + super::CHUNK);
        let chunk = &bytes[start..next];
        // Count LF with the platform's vectorized byte search. Only inspect
        // individual CR offsets for legacy line endings (including split CRLF).
        breaks += memchr::memchr_iter(b'\n', chunk).count();
        breaks += memchr::memchr_iter(b'\r', chunk)
            .filter(|i| bytes.get(start + i + 1) != Some(&b'\n'))
            .count();
        start = next;
    }
    Some(breaks)
}

// Match against the whole field even when resuming. After a zero-width
// regex hit, advance by a Unicode scalar and stop at the very last boundary.
fn resume(text: &str, previous: &Range<usize>) -> Option<usize> {
    text.get(previous.clone())?;
    if previous.is_empty() {
        Some(previous.end + text[previous.end..].chars().next()?.len_utf8())
    } else {
        Some(previous.end)
    }
}

impl Query {
    pub(super) fn scan(
        &self,
        note: fields::Visible<'_>,
        field: Field,
        budget: &Budget<'_>,
        mut after: Option<&Occurrence>,
        all_lines: bool,
        mut emit: impl FnMut(Location, &str, Range<usize>, usize) -> bool,
    ) {
        fields::each(
            note,
            field,
            after.map(|o| o.location.field),
            budget,
            |part| {
                if budget.check().is_err() {
                    return false;
                }
                let mut line = 1;
                let mut counted = 0;
                let mut from = 0;
                if let Some(cursor) = after {
                    if part.target != cursor.location.field {
                        return true;
                    }
                    after = None;
                    let Some(next) = resume(part.text, &cursor.display_range) else {
                        return true;
                    };
                    from = next;
                    line = cursor.line;
                    counted = cursor.display_range.start;
                }
                while let Some(range) = self.locate(part.text, from, budget) {
                    if all_lines
                        || matches!(part.target, Target::Data | Target::Plain | Target::Block(_))
                    {
                        let Some(extra) = line_breaks(part.text, counted, range.start, budget)
                        else {
                            return false;
                        };
                        line += extra;
                        counted = range.start;
                    }
                    if !emit(part.location(&range), part.text, range.clone(), line) {
                        return false;
                    }
                    let Some(next) = resume(part.text, &range) else {
                        break;
                    };
                    from = next;
                }
                budget.check().is_ok()
            },
        );
    }
}

/// First page of public, non-overlapping matches in the same order as find_with.
pub fn occurrences(
    note: &Value,
    query: &str,
    options: Options,
    cancelled: &AtomicBool,
) -> Result<Vec<Occurrence>, &'static str> {
    occurrence_page(note, query, options, cancelled, None)
}

/// Pass the previous page's last result with the same note snapshot and query.
pub fn occurrence_page(
    note: &Value,
    query: &str,
    options: Options,
    cancelled: &AtomicBool,
    after: Option<&Occurrence>,
) -> Result<Vec<Occurrence>, &'static str> {
    let query = if options.regex { query } else { query.trim() };
    let budget = Budget {
        cancelled,
        deadline: options.regex.then(|| Instant::now() + REGEX_TIMEOUT),
    };
    budget.check()?;
    let Some(visible) = fields::Visible::new(note) else {
        return Ok(vec![]);
    };
    if query.is_empty() || options.kind.is_some_and(|k| k != fields::kind(note)) {
        return Ok(vec![]);
    }
    let matcher = Query::compile(query, options)?;
    let mut page = Vec::new();
    matcher.scan(
        visible,
        options.field,
        &budget,
        after,
        true,
        |location, text, range, line| {
            page.push(Occurrence {
                location,
                excerpt: snippet(text, range.clone()),
                line,
                display_range: range,
            });
            page.len() < OCCURRENCE_LIMIT
        },
    );
    budget.check()?;
    Ok(page)
}

// Read only a small window around the exact byte address. Neither a million
// rows nor a single multi-megabyte line should block the render thread.
pub fn data_context(
    data: &str,
    location: &Location,
    line: usize,
    snippet: &Snippet,
) -> Vec<(usize, String)> {
    if location.field != Target::Data || line == 0 || data.get(location.range.clone()).is_none() {
        return Vec::new();
    }
    let span = &location.range;
    let Some((before, after)) = data.get(..span.start).zip(data.get(span.end..)) else {
        return vec![];
    };
    let mut rows = Vec::with_capacity(9);
    let from = before.ceil_char_boundary(before.len().saturating_sub(2048));
    let end = after.floor_char_boundary(after.len().min(2048));
    let prefix = before[from..].replace("\r\n", "\n").replace('\r', "\n");
    let suffix = after[..end].replace("\r\n", "\n").replace('\r', "\n");
    for (i, s) in prefix.rsplit('\n').skip(1).take(4).enumerate() {
        if let Some(previous) = line.checked_sub(i + 1).filter(|n| *n > 0) {
            rows.push((previous, s.chars().take(120).collect()));
        }
    }
    rows.reverse();
    rows.push((line, snippet.text.clone()));
    if span.len() < 2048
        && let Some(part) = data.get(span.clone())
    {
        let last = line + part.replace("\r\n", "\n").matches(['\r', '\n']).count();
        for (i, s) in suffix.split('\n').skip(1).take(4).enumerate() {
            rows.push((last + i + 1, s.chars().take(120).collect()));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::full_text::{CANCELLED, Kind, find_with};
    use serde_json::json;

    fn first_page(note: &Value, q: &str, options: Options) -> Vec<Occurrence> {
        let stop = AtomicBool::new(false);
        let first = find_with([(0, 0, note)], q, options, &stop)
            .unwrap()
            .pop()
            .unwrap();
        let hits = occurrences(note, q, options, &stop).unwrap();
        assert_eq!(first.first.as_ref(), Some(&hits[0].location));
        if first.kind == Kind::Data {
            assert_eq!(first.first_line, hits[0].line);
        }
        hits
    }

    fn next(note: &Value, q: &str, options: Options, cursor: &Occurrence) -> Vec<Occurrence> {
        occurrence_page(note, q, options, &AtomicBool::new(false), Some(cursor)).unwrap()
    }

    #[test]
    fn original_addresses_survive_normalization_and_nested_objects() {
        let path = "C:\\скрыто\\эхо.txt";
        let note = json!({"id":"n","title":"А\u{2028}Эхо","tags":[null,"эхо"],"body":[
            {"type":"heading","runs":[{"text":"🐠 э"},{"text":"хо","bold":true}]},
            {"type":"credentials","text":"эхо"},
            {"type":"drawing","board":{"elements":[
                {"type":"rect","label":"эхо","isDeleted":true},
                {"type":"diamond","label":"эхо"},
                {"type":"text","text":"старая копия эхо","body":[
                    {"type":"credentials","text":"эхо"},
                    {"type":"code","text":"0\r\nэхо"}
                ]},
                {"type":"table","name":"эхо","cells":{"$B$2":"=эхо","AA2":"эхо"}}
            ]}},
            {"type":"attachment","name":path}
        ]});
        let all = Options::default();
        let page = first_page(&note, "эхо", all);
        let targets = page
            .iter()
            .map(|hit| hit.location.field)
            .collect::<Vec<_>>();
        let canvas = |element, sub, cell| Target::Canvas {
            block: Some(2),
            element,
            sub,
            cell,
        };
        assert_eq!(
            targets,
            [
                Target::Title,
                Target::Block(0),
                canvas(1, None, None),
                canvas(2, Some(1), None),
                canvas(3, None, None),
                canvas(3, None, Some((1, 1))),
                Target::Block(3),
                Target::Tag(1)
            ]
        );
        assert_eq!(page[0].location.range, 5..11);
        assert_eq!(page[1].location.range, 5..11);
        assert_eq!(page[3].line, 2);
        assert_eq!(page[3].location.range, 3..9);
        assert_eq!(page[5].location.range, 1..7);
        assert_eq!(&path[page[6].location.range.clone()], "эхо");
        assert!(!page[6].excerpt.text.contains("скрыто"));
        assert_eq!(page[7].location.range, 0..6);
        for (i, cursor) in page.iter().enumerate() {
            let rest = next(&note, "эхо", all, cursor);
            assert_eq!(
                rest.iter()
                    .map(|hit| hit.location.field)
                    .collect::<Vec<_>>(),
                targets[i + 1..]
            );
        }
        let tags = Options {
            field: Field::Tags,
            ..all
        };
        assert_eq!(first_page(&note, "#эхо", tags)[0].location.range, 0..6);
        assert_eq!(first_page(&note, "#", tags)[0].location.range, 0..0);
        let unnamed = first_page(&json!({"id":"x"}), "названия", all);
        assert_eq!(unnamed[0].location.range, 0..0);
    }

    #[test]
    fn top_level_board_and_plain_fallback_do_not_share_targets() {
        let all = Options::default();
        let board = json!({"id":"b","type":"canvas","board":{"elements":[
            {"type":"text","text":"🪁 found"},
            {"type":"table","cells":{"C3":"found"}}
        ]}});
        let hits = first_page(&board, "found", all);
        assert_eq!(
            hits[0].location,
            Location {
                field: Target::Canvas {
                    block: None,
                    element: 0,
                    sub: None,
                    cell: None
                },
                range: 5..10
            }
        );
        assert_eq!(
            hits[1].location.field,
            Target::Canvas {
                block: None,
                element: 1,
                sub: None,
                cell: Some((2, 2))
            }
        );
        let plain = json!({"id":"p","plain":"found\rnext\rfound\nfound"});
        let page = first_page(&plain, "found", all);
        assert_eq!(page[0].location.field, Target::Plain);
        assert_eq!(page.iter().map(|o| o.line).collect::<Vec<_>>(), [1, 3, 4]);
    }

    #[test]
    fn millionth_line_and_following_page_reuse_the_cursor() {
        let data = format!(
            "{}{}",
            "\n".repeat(999_999),
            "abc,точка\r\n".repeat(OCCURRENCE_LIMIT + 3)
        );
        let note = json!({"id":"csv","type":"data","dataText":data});
        let options = Options::default();
        let page = first_page(&note, "точка", options);
        assert_eq!(page.len(), OCCURRENCE_LIMIT);
        assert_eq!(page[0].line, 1_000_000);
        assert_eq!(
            page[0].location,
            Location {
                field: Target::Data,
                range: 1_000_003..1_000_013
            }
        );
        let rest = next(&note, "точка", options, page.last().unwrap());
        assert_eq!(rest.len(), 3);
        assert_eq!(rest[0].line, 1_000_000 + OCCURRENCE_LIMIT);
        assert_eq!(rest[2].line, 1_000_002 + OCCURRENCE_LIMIT);
        assert!(next(&note, "точка", options, &rest[2]).is_empty());
    }

    #[test]
    fn line_numbers_and_context_include_mixed_line_endings() {
        let data = format!(
            "{}\r\nвторая\rтретья\n🎯 цель\nконец",
            "x".repeat(super::super::CHUNK - 1)
        );
        let note = json!({"id":"n","type":"data","dataText":data});
        let found = first_page(&note, "цель", Options::default()).remove(0);
        assert_eq!(found.line, 4);
        let rows = data_context(&data, &found.location, found.line, &found.excerpt);
        assert_eq!(rows.last().unwrap(), &(5, "конец".into()));
        assert!(rows.contains(&(4, "🎯 цель".into())));
        let quick = json!({"id":"q","type":"quick","plain":"один\nдва\nмаяк"});
        let hit = find_with(
            [(0, 0, &quick)],
            "маяк",
            Options::default(),
            &AtomicBool::new(false),
        )
        .unwrap()
        .remove(0);
        assert_eq!(hit.first_line, 3);
    }

    #[test]
    fn zero_width_and_anchored_regexes_resume_in_the_original_field() {
        let options = Options {
            regex: true,
            field: Field::Body,
            ..Options::default()
        };
        let note = json!({"id":"n","plain":"🐠".repeat(OCCURRENCE_LIMIT+1)});
        let page = first_page(&note, "(?:)", options);
        assert_eq!(page.len(), OCCURRENCE_LIMIT);
        let rest = next(&note, "(?:)", options, page.last().unwrap());
        assert_eq!(rest.len(), 2);
        assert_eq!(rest[0].location.range.start, OCCURRENCE_LIMIT * 4);
        assert_eq!(rest[1].location.range.end, (OCCURRENCE_LIMIT + 1) * 4);
        assert!(next(&note, "(?:)", options, &rest[1]).is_empty());
        let note = json!({"id":"n","plain":"a🐠b\r\n🐠💠"});
        let page = first_page(&note, "(?m)^", options);
        assert_eq!(page.len(), 2);
        let rest = next(&note, "(?m)^", options, &page[0]);
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].line, 2);
        assert_eq!(rest[0].location.range, 8..8);
        let page = first_page(&note, r"🐠b\r\n🐠|💠", options);
        assert_eq!(page.len(), 2);
        assert_eq!(next(&note, r"🐠b\r\n🐠|💠", options, &page[0])[0].line, 2);
    }

    #[test]
    fn restrictions_apply_even_with_an_existing_cursor() {
        let mut note = json!({"id":"n","title":"hit","body":[
            {"type":"credentials","text":"hit","entries":[{"password":"hit"}]},
            {"type":"code","text":"hit"}
        ]});
        let options = Options::default();
        let page = first_page(&note, "hit", options);
        assert_eq!(page.len(), 2);
        let cursor = &page[0];
        let stop = AtomicBool::new(true);
        assert_eq!(
            occurrence_page(&note, "hit", options, &stop, Some(cursor)).unwrap_err(),
            CANCELLED
        );
        assert!(
            next(
                &note,
                "hit",
                Options {
                    kind: Some(Kind::Quick),
                    ..options
                },
                cursor
            )
            .is_empty()
        );
        assert!(next(&note, "", options, cursor).is_empty());
        note["sealed"] = "ciphertext".into();
        assert!(next(&note, "hit", options, cursor).is_empty());
    }
}
