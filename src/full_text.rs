//! Workspace search. Only one hit per public note, with byte offsets in
//! display text (never offsets in a lowercased copy or in serialized JSON).
mod fields;
mod occurrences;
pub use occurrences::{
    Location, OCCURRENCE_LIMIT, Occurrence, Target, data_context, occurrence_page, occurrences,
};

use regex::{Regex, RegexBuilder};
use serde_json::Value;
use std::{
    cmp::Reverse,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Canvas,
    Data,
    Quick,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Field {
    #[default]
    All,
    Title,
    Body,
    Tags,
}

/// Folder membership and pinning are properties of the live map, so callers
/// filter the input rows on those criteria before opening any records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub field: Field,
    pub kind: Option<Kind>,
    pub case_sensitive: bool,
    pub regex: bool,
}

#[derive(Clone, Debug)]
pub struct Snippet {
    pub text: String,
    pub highlight: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub page: usize,
    pub index: usize,
    pub id: String,
    pub kind: Kind,
    pub title: Option<Range<usize>>,
    pub excerpt: Option<Snippet>,
    pub first: Option<Location>,
    pub first_line: usize,
}

impl Hit {
    fn empty(page: usize, index: usize, kind: Kind) -> Self {
        Self {
            page,
            index,
            id: String::new(),
            kind,
            title: None,
            excerpt: None,
            first: None,
            first_line: 1,
        }
    }

    /// Map projections that have already filtered their records need only
    /// the address and identity. Don't search, sort, or copy any note content.
    pub fn map_target(page: usize, index: usize, note: &Value) -> Option<Self> {
        fields::Visible::new(note)?;
        let mut hit = Self::empty(page, index, fields::kind(note));
        hit.id = note["id"].as_str()?.to_owned();
        Some(hit)
    }
}

const CHUNK: usize = 64 * 1024;
const CANCELLED: &str = "Поиск отменён";
pub const REGEX_TIMEOUT: Duration = Duration::from_millis(1200);
pub const TIMEOUT: &str = "Поиск занял слишком много времени";
const COMPLEX: &str = "Слишком сложное регулярное выражение";
const INVALID: &str = "Некорректное регулярное выражение";

struct Budget<'a> {
    cancelled: &'a AtomicBool,
    deadline: Option<Instant>,
}

impl Budget<'_> {
    fn check(&self) -> Result<(), &'static str> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err(CANCELLED)
        } else if self.deadline.is_some_and(|limit| Instant::now() >= limit) {
            Err(TIMEOUT)
        } else {
            Ok(())
        }
    }
}

struct Query {
    pattern: Regex,
    literal_overlap: Option<usize>,
}

impl Query {
    fn compile(query: &str, options: Options) -> Result<Self, &'static str> {
        let length = query.chars().take(1025).count();
        if length > 1024 {
            return Err("Сократите запрос до 1024 символов");
        }
        let escaped;
        let source = if options.regex {
            query
        } else {
            escaped = regex::escape(query);
            &escaped
        };
        let pattern = RegexBuilder::new(source)
            .case_insensitive(!options.case_sensitive)
            .nest_limit(64)
            .size_limit(512 * 1024)
            .dfa_size_limit(2 * 1024 * 1024)
            .build()
            .map_err(|error| match error {
                _ if !options.regex => "Слишком длинный запрос",
                regex::Error::CompiledTooBig(_) => COMPLEX,
                _ => INVALID,
            })?;
        Ok(Self {
            pattern,
            literal_overlap: (!options.regex).then_some(length * 4),
        })
    }

    fn locate(&self, text: &str, from: usize, budget: &Budget<'_>) -> Option<Range<usize>> {
        // A regex can span any number of chunks. Slicing would also create
        // false anchors and word boundaries. Poll between fields instead.
        let Some(overlap) = self.literal_overlap else {
            budget.check().ok()?;
            return self.pattern.find_at(text, from).map(|m| m.range());
        };
        // The literal can match characters of a different UTF-8 width.
        // Match across chunk boundaries, but stop quickly after a new key.
        let mut start = from;
        while start < text.len() && budget.check().is_ok() {
            let next = text.ceil_char_boundary((start + CHUNK).min(text.len()));
            let end = text.ceil_char_boundary((next + overlap).min(text.len()));
            if let Some(m) = self.pattern.find(&text[start..end]) {
                return Some(start + m.start()..start + m.end());
            }
            if end == text.len() {
                break;
            }
            start = next;
        }
        None
    }
}

fn snippet(text: &str, range: Range<usize>) -> Snippet {
    // Walk backwards only through the short context. A match on line
    // 1,000,000 must not rescan all preceding lines to compute its offset.
    let before = text[..range.start]
        .char_indices()
        .rev()
        .nth(21)
        .map_or(0, |(at, _)| at);
    let after = text[range.end..]
        .char_indices()
        .nth(64)
        .map_or(text.len(), |(at, _)| range.end + at);
    let before = text[before..range.start]
        .rfind(['\n', '\r'])
        .map_or(before, |at| before + at + 1);
    let after = text[range.end..after]
        .find(['\n', '\r'])
        .map_or(after, |at| range.end + at);
    let clipped = before > 0 && !text[..before].ends_with(['\n', '\r']);
    let before = if clipped && !text[..before].ends_with(char::is_whitespace) {
        text[before..range.start]
            .char_indices()
            .take(10)
            .find(|(_, c)| c.is_whitespace())
            .map_or(before, |(at, c)| before + at + c.len_utf8())
    } else {
        before
    };
    let clean = |c: char| {
        if c.is_whitespace() || c.is_control() {
            ' '
        } else {
            c
        }
    };
    let mut line = String::new();
    if clipped {
        line.push('…');
    }
    line.extend(text[before..range.start].chars().map(clean));
    let start = line.len();
    line.extend(text[range.clone()].chars().take(80).map(clean));
    let end = line.len();
    if text[range.clone()].chars().nth(80).is_some() {
        line.push('…');
    } else {
        line.extend(text[range.end..after].chars().map(clean));
        if after < text.len() && !text[after..].starts_with(['\n', '\r']) {
            line.push('…');
        }
    }
    Snippet {
        text: line,
        highlight: start..end,
    }
}

/// Empty queries read metadata alone. A cancelled search never returns
/// partial results. The owner additionally checks identity on publication.
pub fn find<'a>(
    rows: impl IntoIterator<Item = (usize, usize, &'a Value)>,
    query: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<Hit>, &'static str> {
    find_with(rows, query, Options::default(), cancelled)
}

pub fn find_with<'a>(
    rows: impl IntoIterator<Item = (usize, usize, &'a Value)>,
    query: &str,
    options: Options,
    cancelled: &AtomicBool,
) -> Result<Vec<Hit>, &'static str> {
    refresh_with(rows, query, options, cancelled, |_| None)
}

/// The caller must use an identical query and filters. A cached miss is
/// distinct from a new row. Re-rank in current map order, not old hit order.
pub fn refresh_with<'a, 'h>(
    rows: impl IntoIterator<Item = (usize, usize, &'a Value)>,
    query: &str,
    options: Options,
    cancelled: &AtomicBool,
    reuse: impl FnMut(&str) -> Option<Option<&'h Hit>>,
) -> Result<Vec<Hit>, &'static str> {
    let mut scan = Refresh::new(query, options, cancelled)?;
    scan.extend(rows, reuse)?;
    scan.finish()
}

fn title_rank(options: Options, range: &Range<usize>, len: usize) -> u8 {
    if options.regex || range.start != 0 {
        2
    } else if range.end == len {
        0
    } else {
        1
    }
}

type RankedHit = ((u8, Reverse<u64>), Hit);

/// One query and one deadline across all batches. Only finish exposes the
/// results, with the same stable ranking as a single pass in map order.
pub struct Refresh<'c> {
    matcher: Option<Query>,
    options: Options,
    budget: Budget<'c>,
    hits: Vec<RankedHit>,
}

impl<'c> Refresh<'c> {
    pub fn new(
        query: &str,
        options: Options,
        cancelled: &'c AtomicBool,
    ) -> Result<Self, &'static str> {
        let query = if options.regex { query } else { query.trim() };
        let budget = Budget {
            cancelled,
            deadline: (options.regex && !query.is_empty()).then(|| Instant::now() + REGEX_TIMEOUT),
        };
        budget.check()?;
        let matcher = (!query.is_empty())
            .then(|| Query::compile(query, options))
            .transpose()?;
        Ok(Self {
            matcher,
            options,
            budget,
            hits: Vec::new(),
        })
    }

    pub fn extend<'a, 'h>(
        &mut self,
        rows: impl IntoIterator<Item = (usize, usize, &'a Value)>,
        mut reuse: impl FnMut(&str) -> Option<Option<&'h Hit>>,
    ) -> Result<(), &'static str> {
        let options = self.options;
        let matcher = &self.matcher;
        let hits = &mut self.hits;
        let budget = &self.budget;
        for (page, index, note) in rows {
            budget.check()?;
            let Some(visible) = fields::Visible::new(note) else {
                continue;
            };
            let kind = fields::kind(note);
            if options.kind.is_some_and(|wanted| wanted != kind) {
                continue;
            }
            let Some(id) = note["id"].as_str() else {
                continue;
            };
            let modified = note["modified"].as_u64().unwrap_or_default();
            if let Some(known) = reuse(id) {
                if let Some(previous) = known {
                    let mut hit = previous.clone();
                    hit.page = page;
                    hit.index = index;
                    let rank = if matcher.is_none() {
                        0
                    } else if let Some(range) = &hit.title {
                        title_rank(
                            options,
                            range,
                            crate::legacy_note::display_title(note).len(),
                        )
                    } else {
                        3
                    };
                    hits.push(((rank, Reverse(modified)), hit));
                }
                continue;
            }
            let mut hit = Hit::empty(page, index, kind);
            let mut rank = 0;
            if let Some(matcher) = matcher {
                matcher.scan(
                    visible,
                    options.field,
                    budget,
                    None,
                    false,
                    |location, text, range, line| {
                        if location.field == Target::Title {
                            rank = title_rank(options, &range, text.len());
                            hit.title = Some(range);
                        } else {
                            rank = 3;
                            hit.excerpt = Some(snippet(text, range));
                        }
                        hit.first = Some(location);
                        hit.first_line = line;
                        false
                    },
                );
                if hit.first.is_none() {
                    continue;
                }
            }
            hit.id = id.to_owned();
            hits.push(((rank, Reverse(modified)), hit));
        }
        budget.check()
    }

    pub fn finish(mut self) -> Result<Vec<Hit>, &'static str> {
        self.budget.check()?;
        self.hits.sort_by_key(|(key, _)| *key);
        let ordered = self.hits.into_iter().map(|(_, hit)| hit).collect();
        self.budget.check()?;
        Ok(ordered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(rows: &[Value], q: &str) -> Vec<Hit> {
        find(
            rows.iter().enumerate().map(|(i, n)| (0, i, n)),
            q,
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    #[test]
    fn map_incremental_rank_excludes_locked_reuses_misses_and_matches_a_full_scan() {
        let old = [
            json!({"id":"cat","title":"Cat"}),
            json!({"id":"prefix","title":"Cat video"}),
            json!({"id":"infix","title":"A cat"}),
            json!({"id":"body","plain":"bobcat"}),
            json!({"id":"hidden","title":"Cat"}),
            json!({"id":"gone","title":"Cat"}),
            json!({"id":"added","title":"Dog"}),
            json!({"id":"miss","title":"Dog"}),
        ];
        for regex in [false, true] {
            let options = Options {
                regex,
                ..Options::default()
            };
            let saved = filtered(&old, "cat", options).unwrap();
            let current = [
                old[3].clone(),
                old[7].clone(),
                old[0].clone(),
                old[2].clone(),
                json!({"id":"added","title":"Cat","modified":112}),
                old[1].clone(),
                json!({"id":"hidden","title":"Cat","sealed":"protected"}),
            ];
            let mut scanned = 0;
            let actual = refresh_with(
                current.iter().enumerate().map(|(i, row)| (5, i, row)),
                "cat",
                options,
                &AtomicBool::new(false),
                |id| {
                    assert_ne!(id, "hidden");
                    if id == "added" {
                        scanned += 1;
                        None
                    } else {
                        Some(saved.iter().find(|h| h.id == id))
                    }
                },
            )
            .unwrap();
            let expected = filtered(&current, "cat", options).unwrap();
            assert_eq!(scanned, 1);
            assert_eq!(actual.len(), 5);
            for (hit, expected) in actual.iter().zip(expected) {
                assert_eq!(
                    (&hit.id, hit.page, hit.index, &hit.title),
                    (&expected.id, 5, expected.index, &expected.title)
                );
                assert_eq!(
                    hit.excerpt.as_ref().map(|s| &s.text),
                    expected.excerpt.as_ref().map(|s| &s.text)
                );
            }
        }
        let cancelled = AtomicBool::new(true);
        assert!(refresh_with([], "cat", Options::default(), &cancelled, |_| None).is_err());
    }

    #[test]
    fn ranking_recency_and_visibility() {
        let rows = [
            json!({"id":"a","title":"A cat","modified":20}),
            json!({"id":"b","title":"Cat","modified":10}),
            json!({"id":"c","title":"Cats","modified":10}),
            json!({"id":"d","tags":["Cat","Cat"],"modified":40}),
            json!({"id":"e","title":"Cat","sealed":null,"modified":60}),
            json!({"id":"f","title":"Cat","locked":true}),
            json!({"id":"g","plain":"bobcat","modified":80}),
        ];
        let ids = |q| run(&rows, q).into_iter().map(|h| h.id).collect::<Vec<_>>();
        assert_eq!(ids(""), ["g", "d", "a", "b", "c"]);
        assert_eq!(ids("cat"), ["b", "c", "a", "g", "d"]);
        assert_eq!(ids("#CAT"), ["d"]);
        assert!(ids("c.t").is_empty());
    }

    #[test]
    fn follows_display_names_and_highlights_normalized_title_bytes() {
        let rows = [
            json!({"id":"empty","title":"  "}),
            json!({"id":"old","title":"А\u{2028}Б"}),
        ];
        assert_eq!(run(&rows, "Без названия")[0].id, "empty");
        assert_eq!(run(&rows, "а б")[0].title, Some(0..5));
    }

    #[test]
    fn bounded_unicode_excerpt_across_chunks() {
        let rows = [
            json!({"id":"one","type":"data","dataText":format!("{}⌛ТЕСТ.[]\n🟠 хвост", "x".repeat(CHUNK-6))}),
        ];
        let h = run(&rows, "тест.[]").pop().unwrap().excerpt.unwrap();
        assert_eq!(&h.text[h.highlight], "ТЕСТ.[]");
        assert!(h.text.starts_with('…') && h.text.ends_with("ТЕСТ.[]"));
        assert_eq!(snippet("A\r\nFoo\nB", 3..6).text, "Foo");
        let text = "ß\u{2002}я 🖊";
        let s = snippet(text, 5..7);
        assert_eq!(&s.text[s.highlight], "я");
    }

    #[test]
    fn interrupted_scans_return_no_partial_hits() {
        let stop = AtomicBool::new(false);
        let note = json!({"id":"first","plain":"a"});
        let rows = (0..100).map(|i| {
            assert!(i <= 3);
            if i == 3 {
                stop.store(true, Ordering::Relaxed);
            }
            (0, i, &note)
        });
        assert_eq!(find(rows, "a", &stop).unwrap_err(), CANCELLED);
        assert_eq!(find([], "", &stop).unwrap_err(), CANCELLED);
    }

    fn filtered(notes: &[Value], q: &str, options: Options) -> Result<Vec<Hit>, &'static str> {
        find_with(
            notes.iter().enumerate().map(|(i, n)| (7, i, n)),
            q,
            options,
            &AtomicBool::new(false),
        )
    }

    #[test]
    fn field_filter_limits_both_matches_and_snippets() {
        let notes = [
            json!({"id":"title", "title":"Маяк", "tags":["совещание"]}),
            json!({"id":"body", "type":"quick", "plain":"Курс на маяк"}),
            json!({"id":"tags", "tags":["#маяк"]}),
            json!({"id":"hidden", "title":"Маяк", "plain":"маяк", "tags":["маяк"], "sealed":"..."}),
            json!({"id":"block", "body":[{"type":"credentials","text":"маяк"}]}),
        ];
        for (index, field) in [Field::Title, Field::Body, Field::Tags]
            .into_iter()
            .enumerate()
        {
            let options = Options {
                field,
                ..Options::default()
            };
            let hits = filtered(&notes, "МАЯК", options).unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!((hits[0].page, hits[0].index), (7, index));
            if field == Field::Title {
                assert_eq!(hits[0].title, Some(0.."Маяк".len()));
                assert!(hits[0].excerpt.is_none());
            } else {
                assert!(hits[0].title.is_none());
                let part = hits[0].excerpt.as_ref().unwrap();
                assert_eq!(&part.text[part.highlight.clone()], "маяк");
                assert_eq!(part.text.starts_with('#'), field == Field::Tags);
            }
        }
    }

    #[test]
    fn kind_applies_to_recent_and_composes_with_case_and_field() {
        let notes = [
            json!({"id":"data", "type":"data","dataText":"Точка 12"}),
            json!({"id":"quick", "type":"quick","title":"Точка 12","plain":"точка 12"}),
            json!({"id":"canvas", "type":"canvas","board":{"elements":[{"type":"rect","label":"Точка 12"}]}}),
            json!({"id":"text", "plain":"Точка 12"}),
        ];
        for (i, kind) in [Kind::Data, Kind::Quick, Kind::Canvas, Kind::Text]
            .into_iter()
            .enumerate()
        {
            let mut options = Options {
                field: Field::Body,
                kind: Some(kind),
                case_sensitive: true,
                regex: false,
            };
            for q in [
                "",
                if kind == Kind::Quick {
                    "точка"
                } else {
                    "Точка"
                },
            ] {
                let hits = filtered(&notes, q, options).unwrap();
                assert_eq!(hits.len(), 1);
                assert_eq!((hits[0].index, hits[0].kind), (i, kind));
            }
            assert!(filtered(&notes, "ТОЧКА", options).unwrap().is_empty());
            options.regex = true;
            assert!(
                filtered(&notes, r"^ТОЧКА \d+$", options)
                    .unwrap()
                    .is_empty()
            );
            options.case_sensitive = false;
            assert_eq!(
                filtered(&notes, r"^ТОЧКА \d+$", options).unwrap()[0].index,
                i
            );
        }
    }

    #[test]
    fn regex_preserves_anchors_unicode_and_long_matches() {
        let notes = [
            json!({"id":"data","type":"data","dataText":format!("{}Ж{}!🐚\nМоре\n","x".repeat(CHUNK),"я".repeat(CHUNK))}),
        ];
        let options = Options {
            field: Field::Body,
            regex: true,
            ..Options::default()
        };
        assert!(filtered(&notes, "^Ж", options).unwrap().is_empty());
        assert!(filtered(&notes, "x$", options).unwrap().is_empty());
        let hit = filtered(&notes, "жя+!", options)
            .unwrap()
            .pop()
            .unwrap()
            .excerpt
            .unwrap();
        assert_eq!(&hit.text[hit.highlight], format!("Ж{}", "я".repeat(79)));
        let hit = filtered(&notes, "🐚\\nморе", options)
            .unwrap()
            .pop()
            .unwrap()
            .excerpt
            .unwrap();
        assert_eq!(&hit.text[hit.highlight], "🐚 Море");
        let hit = filtered(&notes, "(?m)^море$", options)
            .unwrap()
            .pop()
            .unwrap()
            .excerpt
            .unwrap();
        assert_eq!(hit.text, "Море");
        let hit = filtered(&notes, "$", options)
            .unwrap()
            .pop()
            .unwrap()
            .excerpt
            .unwrap();
        assert!(hit.highlight.is_empty());
    }

    #[test]
    fn regex_errors_and_limits_allow_retry_as_text() {
        let notes = [json!({"id":"a","title":"[скобка"})];
        let options = Options {
            regex: true,
            ..Options::default()
        };
        assert_eq!(filtered(&notes, "[", options).unwrap_err(), INVALID);
        assert_eq!(
            filtered(&notes, r"a{400000}", options).unwrap_err(),
            COMPLEX
        );
        assert!(filtered(&notes, &"ж".repeat(1025), options).is_err());
        assert_eq!(filtered(&notes, "[", Options::default()).unwrap().len(), 1);
        assert!(filtered(&notes, " скобка", options).unwrap().is_empty());
    }

    #[test]
    fn batched_refresh_ranks_across_slices_and_discards_cancelled_results() {
        let rows = [
            json!({"id":"body","plain":"порт"}),
            json!({"id":"one","title":"Порт у реки","modified":3}),
            json!({"id":"hidden","title":"Порт","locked":true}),
            json!({"id":"two","title":"Порт на море","modified":3}),
            json!({"id":"new","title":"Порт на острове","modified":4}),
            json!({"id":"exact","title":"Порт"}),
        ];
        let stop = AtomicBool::new(false);
        let mut scan = Refresh::new(" порт ", Options::default(), &stop).unwrap();
        for (i, row) in rows.iter().enumerate() {
            scan.extend([(4, i, row)], |_| None).unwrap();
        }
        let hits = scan.finish().unwrap();
        assert_eq!(
            hits.iter().map(|hit| hit.id.as_str()).collect::<Vec<_>>(),
            ["exact", "new", "one", "two", "body"]
        );
        let mut scan = Refresh::new("порт", Options::default(), &stop).unwrap();
        scan.extend([(4, 0, &rows[0])], |_| Some(hits.last()))
            .unwrap();
        stop.store(true, Ordering::Relaxed);
        assert_eq!(scan.finish().unwrap_err(), CANCELLED);
    }

    #[test]
    fn deadline_and_cancellation_reject_the_whole_search() {
        let options = Options {
            regex: true,
            ..Options::default()
        };
        let stop = AtomicBool::new(false);
        let note = json!({"id":"n","title":"aa"});
        let mut scan = Refresh::new("a", options, &stop).unwrap();
        scan.extend([(0, 0, &note)], |_| None).unwrap();
        scan.budget.deadline = Some(Instant::now());
        assert_eq!(scan.extend([], |_| None).unwrap_err(), TIMEOUT);
        assert_eq!(scan.finish().unwrap_err(), TIMEOUT);
        // Stop after a hit has been accumulated but before publishing it.
        let rows = std::iter::once((0, 0, &note)).chain(std::iter::from_fn(|| {
            stop.store(true, Ordering::Relaxed);
            None
        }));
        assert_eq!(
            find_with(rows, "a+", options, &stop).unwrap_err(),
            CANCELLED
        );
    }
}
