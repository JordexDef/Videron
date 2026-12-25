//! cargo run --release --example measure_data_ops
//! Time only the work on an immutable snapshot, excluding fixture construction,
//! UI, result verification and persistence. The fixed stride visits every ID.
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::hint::black_box;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use videron_map::data_ops::{Operation, transform};

const COUNT: usize = 1_000_000;
fn shuffled(i: usize) -> usize {
    ((i as u64 * 524_287) % COUNT as u64) as usize
}

fn measure(label: &str, input: &str, op: Operation, expected: &str, runs: usize) {
    let cancel = AtomicBool::new(false);
    let mut elapsed = Vec::new();
    let digest = Sha256::digest(expected.as_bytes());
    // Untimed warm-up and complete byte equality on every run.
    for i in 0..=runs {
        let start = Instant::now();
        let change = transform(black_box(input), 0..0, op, &cancel)
            .unwrap()
            .unwrap();
        let time = start.elapsed();
        assert_eq!(change.range, 0..input.len());
        assert!(change.text == expected, "incorrect output for {label}");
        if i != 0 {
            elapsed.push(time);
        }
    }
    elapsed.sort_unstable();
    let ms = |t: Duration| t.as_secs_f64() * 1000.;
    let hash = digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    println!(
        "{label:<22} n={COUNT} bytes={} runs={runs} median_ms={:.2} max_ms={:.2} sha256={hash}",
        input.len(),
        ms(elapsed[runs / 2]),
        ms(elapsed[runs - 1])
    );
}
fn main() {
    let mut input = String::new();
    let mut reference = String::new();
    for i in 0..COUNT {
        let id = shuffled(i);
        writeln!(&mut input, "item{id}\r").unwrap();
        writeln!(&mut reference, "item{i}\r").unwrap();
    }
    measure(
        "sort-shuffled-ids",
        &input,
        Operation::Ascending,
        &reference,
        5,
    );
    input.clear();
    reference.clear();
    for i in 0..COUNT {
        let id = shuffled(i) % (COUNT / 2);
        writeln!(&mut input, "item{id}").unwrap();
        if i < COUNT / 2 {
            writeln!(&mut reference, "item{id}").unwrap();
        }
    }
    measure(
        "unique-50-percent",
        &input,
        Operation::Unique,
        &reference,
        5,
    );
    input.clear();
    reference.clear();
    for i in 0..COUNT {
        writeln!(&mut input, "  row {i} \t").unwrap();
        writeln!(&mut reference, "row {i}").unwrap();
    }
    measure("trim", &input, Operation::Trim, &reference, 5);
    input.clear();
    reference.clear();
    // A changing extension forces the ordinary comparison path.
    let ext = |id: usize| if id % 2 == 0 { "txt" } else { "csv" };
    for i in 0..COUNT {
        let id = shuffled(i);
        writeln!(&mut input, "item{id}.{}", ext(id)).unwrap();
        writeln!(&mut reference, "item{i}.{}", ext(i)).unwrap();
    }
    measure("sort-general", &input, Operation::Ascending, &reference, 3);
}
