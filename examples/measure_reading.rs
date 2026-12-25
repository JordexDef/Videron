//! Measure preparing a new card from an in-memory note. Does not include
//! deserialization, layout, image decoding or drawing a frame.
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};
use videron_map::reading_fragments::{fragments, preferred};

fn measure(label: &str, note: &Value, expected: usize) {
    let pref = fragments(note).last().unwrap().preference();
    let mut samples = [0.; 41];
    for sample in &mut samples {
        let start = Instant::now();
        let items = fragments(black_box(note));
        let index = preferred(&items, Some(black_box(&pref)));
        *sample = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(items.len(), expected);
        assert_eq!(index, expected - 1);
        assert!(items[index].text.encode_utf16().count() <= 960);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{label}  median {:.4} ms   p95 {:.4} ms   max {:.4} ms",
        samples[20], samples[38], samples[40]
    );
}

fn main() {
    for n in [50, 5000] {
        let blocks=(0..n).map(|i|json!({
            "type":"paragraph", "runs":[{"text":format!("Пункт {i}. Пройти мимо старого маяка и повернуть налево к лодочной станции.")}]
        })).collect();
        let mut note = json!({});
        note["body"] = Value::Array(blocks);
        measure(&format!("{n} paragraphs"), &note, n);
    }
    let mut data = json!({"type":"data"});
    data["dataText"] = Value::String("item,30.125,7\n".repeat(1_000_000));
    measure("1,000,000 data lines", &data, 1);
}
