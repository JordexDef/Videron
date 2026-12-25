//! Search the same in-memory JSON fields as the worker. No GUI dispatch,
//! debounce, file I/O or fixture construction in these measurements.
use serde_json::{Value, json};
use std::{
    hint::black_box,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use videron_map::full_text::{
    Field, Kind, OCCURRENCE_LIMIT, Options, data_context, find, find_with, occurrence_page,
    occurrences,
};

const NOTES: usize = 5_000;

fn library() -> Vec<Value> {
    let intro = "Встреча в пятницу, проверить итог и сверить суммы ".repeat(11);
    (0..NOTES)
        .map(|i| {
            // A broad first letter narrows to five notes at the end of each
            // thousand. All matches lie in the final bytes of a 1 KiB body.
            let tail = match (i + 1) % 1_000 {
                0 => "Договор",
                n if n % 100 == 0 => "Догонять",
                n if n % 10 == 0 => "Дом",
                _ => "День",
            };
            let width = 1024 - intro.len() - tail.len() - 1;
            let text = format!("{intro}{i:0width$} {tail}");
            assert_eq!(text.len(), 1024);
            json!({"id":format!("n{i}"),"title":format!("Note {i}"),"modified":i + 1,
                "body":[{"type":"paragraph","runs":[{"text":text}]}]})
        })
        .collect()
}

fn timed(notes: &[Value], query: &str, expected: usize) -> Duration {
    timed_with(notes, query, expected, Options::default())
}

fn timed_with(notes: &[Value], query: &str, expected: usize, options: Options) -> Duration {
    let cancelled = AtomicBool::new(false);
    let rows = black_box(notes).iter().enumerate().map(|(i, n)| (0, i, n));
    let start = Instant::now();
    let hits = find_with(rows, black_box(query), options, &cancelled).unwrap();
    let elapsed = start.elapsed();
    assert_eq!(hits.len(), expected, "query {query:?}");
    if query.is_empty() {
        assert_eq!(hits.first().unwrap().id, "n4999");
        assert_eq!(hits.last().unwrap().id, "n0");
    } else if expected == 5 && notes.len() == NOTES {
        for id in ["n999", "n1999", "n2999", "n3999", "n4999"] {
            assert!(hits.iter().any(|h| h.id == id));
        }
    }
    elapsed
}

fn cancel(notes: &[Value]) -> Duration {
    // Cancel deterministically while consuming rows, without a race with
    // another thread. This includes time spent on the initial 64 notes.
    let cancelled = AtomicBool::new(false);
    let mut consumed = 0;
    let rows = notes.iter().enumerate().map(|(i, n)| {
        if i == 64 {
            cancelled.store(true, Ordering::Relaxed);
        }
        consumed += 1;
        (0, i, n)
    });
    let start = Instant::now();
    let result = find(rows, "д", &cancelled);
    let elapsed = start.elapsed();
    assert!(result.is_err() && consumed < notes.len());
    elapsed
}

fn detail_timings(csv: &Value) -> [Duration; 3] {
    let stop = AtomicBool::new(false);
    let options = Options::default();
    let raw = csv["dataText"].as_str().unwrap();
    let start = Instant::now();
    let matches = occurrences(csv, "договор", options, &stop).unwrap();
    let found = &matches[0];
    let search_to_line = start.elapsed();
    assert_eq!(found.line, 1_000_000);
    let start = Instant::now();
    let context = data_context(black_box(raw), &found.location, found.line, &found.excerpt);
    let prepare = start.elapsed();
    assert!(
        context
            .iter()
            .any(|(i, s)| *i == 1_000_000 && s.contains("Договор"))
    );
    let first = occurrences(csv, "sample", options, &stop).unwrap();
    assert_eq!(first.len(), OCCURRENCE_LIMIT);
    let start = Instant::now();
    let next = occurrence_page(csv, "sample", options, &stop, first.last()).unwrap();
    let next_page = start.elapsed();
    assert_eq!(next.len(), OCCURRENCE_LIMIT);
    assert_eq!(next[0].line, OCCURRENCE_LIMIT + 1);
    [search_to_line, prepare, next_page]
}

fn main() {
    let notes = library();
    let mut csv = "101,sample,42\n".repeat(999_999);
    csv.push_str("102,Договор,65\n");
    let data = [json!({"id":"csv","type":"data","dataText":csv,"plain":"preview"})];
    let title = Options {
        field: Field::Title,
        ..Options::default()
    };
    let body_pattern = Options {
        field: Field::Body,
        regex: true,
        case_sensitive: true,
        ..Options::default()
    };
    let data_only = Options {
        kind: Some(Kind::Data),
        ..Options::default()
    };
    let mut samples = [[0.; 31]; 15];
    for pass in 0..33 {
        // Simulate each prefix reaching the search engine. Report both the
        // cost of a complete sequence and its slowest individual query.
        let mut total = Duration::ZERO;
        let mut slowest = Duration::ZERO;
        let mut tail = Duration::ZERO;
        for (prefix, expected) in [
            ("д", NOTES),
            ("до", 500),
            ("дог", 50),
            ("дого", 50),
            ("догов", 5),
            ("догово", 5),
            ("договор", 5),
        ] {
            tail = timed(&notes, prefix, expected);
            total += tail;
            slowest = slowest.max(tail);
        }
        let [last_line, prepare, next_page] = detail_timings(&data[0]);
        let timings = [
            total,
            slowest,
            tail,
            timed(&notes, "", NOTES),
            timed(&notes, "договоры", 0),
            cancel(&notes),
            timed(&data, "договор", 1),
            timed(&data, "договоры", 0),
            timed_with(&notes, "договор", 0, title),
            timed_with(&notes, "договор", 0, data_only),
            timed_with(&notes, r"Договор$", 5, body_pattern),
            timed_with(&data, r"(?m)^102,Договор,[0-9]+$", 1, body_pattern),
            last_line,
            prepare,
            next_page,
        ];
        if pass >= 2 {
            for (bucket, time) in samples.iter_mut().zip(timings) {
                bucket[pass - 2] = time.as_secs_f64() * 1000.;
            }
        }
    }
    for (name, mut values) in [
        "5000 7 prefixes total",
        "5000 7 prefixes slowest",
        "5000 tail match",
        "5000 clear",
        "5000 no match",
        "5000 cancel at 64",
        "1M lines tail match",
        "1M lines no match",
        "5000 title only",
        "5000 other kind",
        "5000 body regex",
        "1M lines regex",
        "1M detail line 1000000",
        "1M context at result",
        "1M next 256 matches",
    ]
    .into_iter()
    .zip(samples)
    {
        values.sort_by(f64::total_cmp);
        println!(
            "{name:24} ms p50 {:.5} p95 {:.5} max {:.5}",
            values[15], values[29], values[30]
        );
    }
}
