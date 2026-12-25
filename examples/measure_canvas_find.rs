//! Run with cargo run --release --example measure_canvas_find.
//! Measures the model only. UI frame layout, undo and disk writes are excluded.
use serde_json::{Map, Value, json};
use std::hint::black_box;
use std::time::Instant;
use videron_map::{
    canvas_find::{Query, find, replace, source},
    legacy_table::column,
    note_find::Options,
};

fn measure(name: &str, mut work: impl FnMut()) {
    work();
    let mut samples = [0.; 15];
    for sample in &mut samples {
        let start = Instant::now();
        work();
        *sample = start.elapsed().as_secs_f64() * 1000.;
    }
    samples.sort_by(f64::total_cmp);
    println!("{name:28}  median {:8.3} ms", samples[samples.len() / 2]);
}

fn main() {
    let mut cells = Map::new();
    for row in 1..=500 {
        for col in 0..52 {
            let at = format!("{}{row}", column(col));
            cells.insert(at.clone(), Value::String(format!("Тираж {at}")));
        }
    }
    let board = json!({"elements":[{"type":"table","rows":500,"cols":52,"cells":cells}]});
    let hits = find(&board, "тираж");
    assert_eq!(hits.len(), 26000);
    measure("26k cells, 0 hits", || {
        assert!(find(black_box(&board), "маяк").is_empty())
    });
    measure("26k cells, 26k hits", || {
        assert_eq!(find(black_box(&board), "тираж").len(), hits.len())
    });
    measure("1000 cell lookups", || {
        for hit in hits.iter().step_by(26) {
            black_box(source(black_box(&board), hit).unwrap());
        }
    });
    let mut changed = board.clone();
    measure("clone and replace 26k", || {
        changed = black_box(&board).clone();
        assert_eq!(replace(&mut changed, &hits, "тираж", "Выпуск"), hits.len());
    });
    assert!(find(&changed, "тираж").is_empty());
    assert_eq!(find(&changed, "выпуск").len(), hits.len());
    let pattern = Query::new(
        r"Тираж ([A-Z]+)(\d+)",
        Options {
            case_sensitive: true,
            regex: true,
            whole_word: true,
        },
    )
    .unwrap();
    let matches = pattern.find(&board).unwrap();
    assert_eq!(matches.len(), hits.len());
    measure("26k cells, word regex", || {
        assert_eq!(
            pattern.find(black_box(&board)).unwrap().len(),
            matches.len()
        );
    });
    measure("clone and expand groups 26k", || {
        changed = black_box(&board).clone();
        assert_eq!(
            pattern
                .replace(&mut changed, &matches, "№$2-$1")
                .unwrap()
                .count,
            matches.len()
        );
    });
    assert_eq!(changed["elements"][0]["cells"]["AZ500"], "№500-AZ");

    // Many alternatives, near the input length limit. Include compilation
    // because this is the latency after the user edits the search field.
    let terms = (0..100)
        .map(|i| format!("Special{i:02}"))
        .collect::<Vec<_>>()
        .join("|");
    let opts = Options {
        regex: true,
        case_sensitive: true,
        whole_word: false,
    };
    measure("999 chars, compile plus scan", || {
        let q = Query::new(black_box(&terms), opts).unwrap();
        assert!(q.find(&board).unwrap().is_empty());
    });
    let count = videron_map::canvas_find::LIMIT + 1;
    let dense = json!({"elements":[{"type":"text","text":"а".repeat(count)}]});
    let q = Query::new("а+", opts).unwrap();
    measure("single long UTF-8 match", || {
        let hits = q.find(black_box(&dense)).unwrap();
        assert_eq!(hits[0].range.len(), count * 2);
    });
    let q = Query::new(".", opts).unwrap();
    measure("100001 hits and stop", || {
        assert_eq!(q.find(black_box(&dense)).unwrap().len(), count);
    });
}
