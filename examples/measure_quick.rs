//! cargo run --release --no-default-features --example measure_quick
//! Measure capture and a one-character correction in a quick note. No disk, UI,
//! fixture construction, verification or snapshot teardown inside the timers.
use serde_json::{Value, json};
use std::{
    fs,
    hint::black_box,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
use videron_map::{
    full_text::{self, Kind, Target},
    storage::Store,
};

const ID: &str = "journal";
const INPUT: &str = "  Вечером обсудить итоги 🌅 #Встреча\r\nСверить прогноз #ПОГОДА  ";
const ENTRY: &str = "Вечером обсудить итоги 🌅 #Встреча\nСверить прогноз #ПОГОДА";
const SAMPLES: usize = 31;
const WARMUP: usize = 2;

fn fixture(count: usize) -> Value {
    let mut plain = String::new();
    let mut body = Vec::with_capacity(count);
    for i in 0..count {
        let tag = if i % 10 == 0 { " #Погода" } else { "" };
        let text =
            format!("Наблюдение {i:05}. Утром дождь, после обеда переменная облачность.{tag}");
        if i > 0 {
            plain.push('\n');
        }
        plain.push_str(&text);
        body.push(json!({
            "type":"paragraph", "id":format!("entry-{i}"), "created":1_700_000_000_000_u64 - i as u64,
            "runs":[{"text":text}]
        }));
    }
    let weight = plain.encode_utf16().count();
    json!({"version":3,"active":"main","spaces":{"main":{"name":"Benchmark","areas":[],"notes":[
        {"id":ID,"type":"quick","title":"#Дневник","bodyVersion":1,"body":body,
         "plain":plain,"weight":weight,"tags":["дневник","погода"],"links":[]},
        {"id":"peer","title":"#Встреча","body":[],"plain":"","tags":["встреча"],"links":[]}
    ]}}})
}

fn report(name: &str, mut values: [Duration; SAMPLES]) {
    values.sort_unstable();
    let ms = |i: usize| values[i].as_secs_f64() * 1_000.;
    println!(
        "{name:26} ms p50 {:.5} p95 {:.5} max {:.5}",
        ms(SAMPLES / 2),
        ms((95 * SAMPLES).div_ceil(100) - 1),
        ms(SAMPLES - 1)
    );
}

fn measure(count: usize) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("library.json");
    fs::write(&path, serde_json::to_vec(&fixture(count))?)?;
    let mut session = Store::open(&path, None)?;
    let base = session.store;
    let old = base.public_note(ID).unwrap();
    let original = old["body"].as_array().unwrap();
    let expected = format!("{ENTRY}\n{}", old["plain"].as_str().unwrap());
    let weight = expected.encode_utf16().count();
    let mut capture = [Duration::ZERO; SAMPLES];
    let mut total = [Duration::ZERO; SAMPLES];

    for i in 0..WARMUP + SAMPLES {
        // Reset the graph too. Each new tag must actually create an edge.
        let mut store = base.clone();
        let file = &mut session.file;
        base.refresh_connections(&mut file.board, &mut file.maps)?;
        assert!(file.maps[0].scene.links.is_empty());

        let start = Instant::now();
        let before = store.public_tags(ID);
        let add = Instant::now();
        store.add_quick_entry(ID, black_box(INPUT))?;
        let add_time = add.elapsed();
        let tags = store.public_tags(ID);
        if tags != before {
            store.refresh_connections(&mut file.board, &mut file.maps)?;
        }
        let elapsed = start.elapsed();

        assert_eq!(file.maps[0].scene.links.len(), 1);
        assert_eq!(tags, ["дневник", "встреча", "погода"]);
        let source = store.search_source();
        let note = source.public_note(ID).unwrap();
        let body = note["body"].as_array().unwrap();
        assert_eq!(body.len(), count + 1);
        assert_eq!(body[0]["runs"][0]["text"], ENTRY);
        assert_eq!(&body[1..], original.as_slice());
        assert_eq!(note["plain"], expected);
        assert_eq!(note["weight"], weight);
        let hits = full_text::find([(0, 0, note)], "итоги", &AtomicBool::new(false))?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, Kind::Quick);
        assert_eq!(hits[0].first.as_ref().unwrap().field, Target::Block(0));
        if i >= WARMUP {
            capture[i - WARMUP] = add_time;
            total[i - WARMUP] = elapsed;
        }
    }
    println!("{count} entries + 1, {SAMPLES} samples, 2 notes");
    report("add incl. text and tags", capture);
    report("add through tag links", total);
    Ok(())
}

fn measure_edits(count: usize) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("library.json");
    fs::write(&path, serde_json::to_vec(&fixture(count))?)?;
    let mut store = Store::open(&path, None)?.store;
    let mut body = videron_map::storage::quick_editor_body(store.editor_note(ID).unwrap());
    let row = count / 2;
    let old_text = body[row]["runs"][0]["text"].as_str().unwrap().to_owned();
    let mut steady = [Duration::ZERO; SAMPLES];
    let mut snapshot = [Duration::ZERO; SAMPLES];
    // Warm up the in-place path. A search/autosave can then retain the
    // old snapshot and force the next edit to create a fresh document.
    store.edit_note(ID, "#Дневник", &body)?;
    for sample in 0..SAMPLES + WARMUP {
        for shared in [false, true] {
            let previous = shared.then(|| store.search_source());
            let text = if shared {
                old_text.clone()
            } else {
                format!("{old_text}!")
            };
            body[row]["runs"][0]["text"] = text.clone().into();
            let start = Instant::now();
            store.edit_note(ID, "#Дневник", black_box(&body))?;
            let elapsed = start.elapsed();
            let updated = store.public_note(ID).unwrap();
            assert_eq!(updated["body"][row]["runs"][0]["text"], text);
            assert_eq!(updated["body"][row]["id"], format!("entry-{row}"));
            assert!(updated["plain"].as_str().unwrap().contains(&text));
            assert_eq!(store.public_tags(ID), ["дневник", "погода"]);
            if let Some(source) = previous {
                assert_eq!(
                    source.public_note(ID).unwrap()["body"][row]["runs"][0]["text"],
                    format!("{old_text}!")
                );
            }
            if sample >= WARMUP {
                let times = if shared { &mut snapshot } else { &mut steady };
                times[sample - WARMUP] = elapsed;
            }
        }
    }
    report("edit, sole owner", steady);
    report("edit, snapshot held", snapshot);

    // Independent full-path controls for the same document. Do not include
    // JSON parsing, the UI or destruction of copies in these measurements.
    let mut stages = [[Duration::ZERO; SAMPLES]; 5];
    let base = Store::open(&path, None)?.store;
    for sample in 0..SAMPLES + WARMUP {
        let input = base.public_note(ID).unwrap();
        let start = Instant::now();
        let copied = black_box(input).clone();
        let cloned = start.elapsed();
        assert_eq!(copied["body"].as_array().unwrap().len(), count);
        let start = Instant::now();
        let mut edited = videron_map::storage::quick_editor_body(black_box(input));
        let opened = start.elapsed();
        assert_eq!(edited.len(), count);
        edited[row]["runs"][0]["text"] = format!("{old_text}!").into();
        let start = Instant::now();
        let plain = videron_map::storage::editor_plain(black_box(&edited));
        let summary = start.elapsed();
        let mut fresh = base.clone();
        let start = Instant::now();
        fresh.edit_note(ID, "#Дневник", black_box(&edited))?;
        let first = start.elapsed();
        assert_eq!(fresh.public_note(ID).unwrap()["plain"], plain);
        edited[row]["runs"][0]["text"] = format!("{old_text}! #новое").into();
        let start = Instant::now();
        fresh.edit_note(ID, "#Дневник", black_box(&edited))?;
        let tag = start.elapsed();
        assert_eq!(fresh.public_tags(ID), ["дневник", "погода", "новое"]);
        if sample >= WARMUP {
            for (times, elapsed) in stages.iter_mut().zip([cloned, opened, summary, first, tag]) {
                times[sample - WARMUP] = elapsed;
            }
        }
    }
    for (name, times) in [
        "clone record",
        "open, verify and copy",
        "collect plain text",
        "edit, first after open",
        "edit, changed tags",
    ]
    .into_iter()
    .zip(stages)
    {
        report(name, times);
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for count in [30, 1_000, 10_000] {
        measure(count)?;
        measure_edits(count)?;
    }
    Ok(())
}
