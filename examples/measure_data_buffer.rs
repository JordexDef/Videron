//! cargo run --release --no-default-features --example measure_data_buffer
//! In-memory data note workload. Excludes fixture generation, UI rendering,
//! JSON serialization and disk. Timed edits include retaining an undo snapshot.
use std::{
    fmt::Write,
    hint::black_box,
    time::{Duration, Instant},
};
use videron_map::data_buffer::Buffer;

const SAMPLES: usize = 1024;
const WARMUP: usize = 32;
const GLYPHS: usize = 17;
const VIEW: usize = 48;

fn sample(label: &str, mut work: impl FnMut(usize)) {
    let mut samples = Vec::with_capacity(SAMPLES);
    for i in 0..SAMPLES + WARMUP {
        let now = Instant::now();
        work(black_box(i));
        let elapsed = now.elapsed();
        if i >= WARMUP {
            samples.push(elapsed);
        }
    }
    samples.sort_unstable();
    let micros = |d: Duration| d.as_secs_f64() * 1e6;
    println!(
        "  {label:<34} p50 {:8.2} us   p95 {:8.2} us   max {:9.2} us",
        micros(samples[SAMPLES / 2]),
        micros(samples[SAMPLES * 95 / 100]),
        micros(samples[SAMPLES - 1])
    );
}

fn fixture(count: usize) -> String {
    let mut out = String::with_capacity(count * 36);
    for i in 0..count {
        if i != 0 {
            out.push_str(["\r\n", "\r", "\n"][i % 3]);
        }
        write!(&mut out, "item-{i:07},данные,🧭").unwrap();
    }
    out
}

fn measure(count: usize) {
    let input = fixture(count);
    let bytes = input.len();
    let now = Instant::now();
    let doc = Buffer::new(black_box(input));
    let index = now.elapsed();
    assert_eq!(doc.line_count(), count);
    assert_eq!(doc.len(), bytes);
    println!(
        "{count} lines, {bytes} bytes, index {:.2} ms",
        index.as_secs_f64() * 1e3
    );

    sample("jump / cursor / UTF-16 round trip", |i| {
        let row = (i * 787_391) % count;
        let byte = doc.offset(row, GLYPHS);
        assert_eq!(doc.position(byte), (row, GLYPHS));
        assert_eq!(doc.utf16_to_byte(doc.byte_to_utf16(byte)), byte);
        assert_eq!(doc.char_at(byte), Some('ы'));
    });
    sample("read visible rows (48)", |i| {
        let start = (i * 787_391) % (count - VIEW);
        for row in start..start + VIEW {
            let line = doc.line(row);
            assert!(black_box(&line).ends_with('🧭'));
        }
    });
    let mut retained = doc.clone();
    for row in [0, count / 2, count - 1] {
        let insertion = doc.line_start(row);
        sample(&format!("insert, undo, redo at row {}", row + 1), |_| {
            let old = retained.clone();
            assert!(retained.replace(insertion..insertion, "Ж"));
            let new = retained.clone();
            retained = old;
            assert_eq!(black_box(&retained).char_at(insertion), Some('i'));
            retained = new;
            assert_eq!(black_box(&retained).char_at(insertion), Some('Ж'));
            retained = doc.clone();
        });
    }
    let mut times = Vec::new();
    for _ in 0..5 {
        let now = Instant::now();
        let text = black_box(&doc).text();
        times.push(now.elapsed());
        assert_eq!(text.len(), bytes);
        assert!(doc.range_eq(0..bytes, &text));
    }
    times.sort_unstable();
    println!(
        "  contiguous snapshot for save (5 runs) p50 {:.2} ms",
        times[2].as_secs_f64() * 1e3
    );
}

fn main() {
    for count in [1_000, 100_000, 1_000_000] {
        measure(count);
    }
    let doc = Buffer::new("x🧭字".repeat(1_000_000));
    sample("8MB single line, UTF-16 / column", |i| {
        let n = (i * 787_391) % 1_000_000;
        let at = doc.utf16_to_byte(n * 4 + 1);
        assert_eq!(at, n * 8 + 1);
        assert_eq!(doc.position(at), (0, n * 3 + 1));
        assert_eq!(doc.offset(0, n * 3 + 1), at);
    });
}
