//! Run with cargo run --release --no-default-features --example measure_save.
//! Measures Store calls on disposable v3 libraries, excluding fixture setup and UI.
use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, Instant},
};
use videron_map::{
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

const SAMPLES: usize = 7;

fn fixture(count: usize, paragraphs: usize) -> Value {
    let filler = "sample".repeat(169);
    let notes: Vec<_> = (0..count)
        .map(|i| {
            let lines: Vec<_> = (0..paragraphs)
                .map(|j| format!("{i:04}/{j:04} {filler}"))
                .collect();
            assert_eq!(lines[0].len(), 1024);
            let plain = lines.join("\n");
            let body: Vec<_> = lines
                .into_iter()
                .map(|line| json!({"type":"paragraph","runs":[{"text":line}]}))
                .collect();
            json!({
                "id":format!("n{i}"), "type":"text", "title":format!("Note {i}"),
                "bodyVersion":1, "body":body, "plain":plain, "weight":plain.len(),
                "tags":[], "links":[]
            })
        })
        .collect();
    json!({"version":3,"active":"main","spaces":{"main":{"name":"Benchmark","areas":[],"notes":notes}}})
}

fn report(label: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    println!(
        "{label:<24} {:>10.3} ms  (n={})",
        samples[samples.len() / 2].as_secs_f64() * 1000.,
        samples.len()
    );
}

fn run(count: usize, paragraphs: usize) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("library.json");
    let library = fixture(count, paragraphs);
    fs::write(&path, serde_json::to_vec(&library)?)?;
    let session = Store::open(&path, None)?;
    let layout = Layout::capture(&session.file.maps);
    let mut store = session.store;
    let target = count / 2;
    let notes = library["spaces"]["main"]["notes"].as_array().unwrap();
    let id = notes[target]["id"].as_str().unwrap();
    let title = notes[target]["title"].as_str().unwrap();
    let mut body = notes[target]["body"].clone();
    let mut edits = Vec::new();
    let mut first = Vec::new();
    let mut next = Vec::new();
    let mut flushes = Vec::new();
    let mut edit_to_flush = Vec::new();

    // Warm up with one complete cycle. Each flush stages its own final edit.
    for cycle in 0..=SAMPLES {
        for step in 0..3 {
            let text = &mut body[paragraphs / 2]["runs"][0]["text"];
            *text = format!("{}x", text.as_str().unwrap()).into();
            let edit_start = Instant::now();
            store.edit_note(id, title, body.as_array().unwrap())?;
            let edit = edit_start.elapsed();
            let start = Instant::now();
            let samples = if step == 2 {
                store.flush(&layout)?;
                &mut flushes
            } else {
                assert_eq!(store.checkpoint(&layout)?, Checkpoint::Staged);
                if step == 0 { &mut first } else { &mut next }
            };
            let elapsed = start.elapsed();
            if cycle > 0 {
                if step == 2 {
                    // Measure the pair directly. Adding medians would combine
                    // unrelated samples and include edits without a flush.
                    edit_to_flush.push(edit_start.elapsed());
                }
                edits.push(edit);
                samples.push(elapsed);
            }
        }
        assert!(!store.changed(&layout));
        assert_eq!(store.recovery_warning(), None);
    }
    drop(store);
    let reopened = Store::open(&path, None)?;
    assert!(!reopened.store.recovered());
    assert_eq!(reopened.store.recovery_warning(), None);
    assert_eq!(reopened.file.maps[0].scene.nodes.len(), count);
    for (i, note) in notes.iter().enumerate() {
        let saved = reopened
            .store
            .editor_note(note["id"].as_str().unwrap())
            .unwrap();
        if i == target {
            let mut plain = note["plain"].as_str().unwrap().to_owned();
            plain.insert_str(
                (paragraphs / 2) * 1025 + 1024,
                &"x".repeat(3 * (SAMPLES + 1)),
            );
            assert_eq!(saved["plain"], plain);
            assert_eq!(saved["weight"], plain.len());
            assert_eq!(saved["body"], body);
        } else {
            assert_eq!(saved, note);
        }
    }
    println!("\n{count} notes, {paragraphs} x 1 KiB paragraphs each, median per call");
    report("edit_note", &mut edits);
    report("checkpoint (first)", &mut first);
    report("checkpoint (pending)", &mut next);
    report("flush (stage + save)", &mut flushes);
    report("edit through flush", &mut edit_to_flush);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    run(1, 3000)?;
    run(5000, 1)
}
