//! cargo run --release --locked --no-default-features --example measure_sheet
//! Compare the same projected formula using a dependency walk and full
//! evaluation. Excludes parsing JSON, expanding the series and painting.
use serde_json::json;
use std::{hint::black_box, time::Instant};
use videron_map::legacy_table::{column, parse_all, preview_cell};

fn median(count: u32, mut eval: impl FnMut() -> String) -> f64 {
    assert_eq!(eval(), "17");
    let mut samples = [0.; 15];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..count {
            black_box(eval());
        }
        *sample = start.elapsed().as_secs_f64() * 1e6 / f64::from(count);
    }
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}
fn main() {
    for rows in [10, 100, 500] {
        let mut sheet = json!({"name":"Plan","type":"table","rows":rows,"cols":52,"cells":{}});
        for col in 0..52 {
            let letter = column(col);
            for row in 1..=rows {
                sheet["cells"][format!("{letter}{row}")] = "8".into();
            }
        }
        let mut elements = [sheet];
        let raw = format!("=A{rows}*2+1");
        let preview = median(100, || {
            preview_cell(black_box(&elements), 0, rows - 1, 51, |row, col| {
                (row == rows - 1 && col == 51).then(|| raw.clone())
            })
            .unwrap()
        });
        elements[0]["cells"][format!("AZ{rows}")] = raw.into();
        let full = median(1, || {
            parse_all(black_box(&elements))[0]
                .as_ref()
                .unwrap()
                .cell(rows - 1, 51)
                .text
                .clone()
        });
        println!(
            "{} cells   preview {preview:.2} us   full {full:.2} us",
            rows * 52
        );
    }
}
