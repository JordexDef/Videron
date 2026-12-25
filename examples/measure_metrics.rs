//! Run via tools/measure-cycle.ps1. This times the data behind the picker and
//! linked chart, excluding input dispatch, rendering, file I/O and GPU work.
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};
use videron_map::map_metrics::{
    Binding, Metric, address, cell, numeric_tables, read, source, tables,
};

fn fixture(rows: usize, cols: usize) -> (Value, Binding) {
    let mut cells = serde_json::Map::with_capacity(rows * cols);
    for row in 0..rows {
        for col in 0..cols {
            let value = if col == cols - 1 {
                format!("=A{}*2", row + 1)
            } else {
                ((row * cols) + col).to_string()
            };
            cells.insert(address(row, col), value.into());
        }
    }
    let note = json!({"id":"source","type":"canvas","board":{"elements":[{
        "type":"table","name":"Measurements","id":"t","rows":rows,"cols":cols,"cells":cells
    }]}});
    let binding = Binding {
        source_id: "source".into(),
        table_id: "t".into(),
        range: format!("{}:{}", address(0, cols - 1), address(rows - 1, cols - 1)),
        ..Default::default()
    };
    (note, binding)
}

fn measure(rows: usize, cols: usize) {
    let (mut note, binding) = fixture(rows, cols);
    println!("{rows} x {cols} dense numeric sheet, {rows} dependent formulas");
    let mut calc = [0.; 31];
    let mut numeric = [0.; 31];
    let mut cached = [0.; 31];
    let mut viewport = [0.; 31];
    for pass in 0..33 {
        let changed = pass + 1;
        note["board"]["elements"][0]["cells"]["A1"] = changed.to_string().into();
        let start = Instant::now();
        let entries = tables(black_box(&note));
        let entry = &entries[source(&entries, &binding).unwrap()];
        let result = read(&binding, false, entry).unwrap();
        let elapsed = start.elapsed();
        let start = Instant::now();
        let overlay = numeric_tables(black_box(&note));
        let series = read(
            &binding,
            false,
            &overlay[source(&overlay, &binding).unwrap()],
        )
        .unwrap();
        let update = start.elapsed();
        assert_eq!(series, result);
        let Metric::Series(values) = &result else {
            panic!("no series")
        };
        assert_eq!(values.len(), rows);
        assert_eq!(values[0], Some(2. * changed as f64));
        assert_eq!(values[rows - 1], Some(2. * ((rows - 1) * cols) as f64));
        let start = Instant::now();
        let again = read(&binding, false, black_box(entry)).unwrap();
        let reused = start.elapsed();
        assert_eq!(result, again);

        // Each read scrolls a 6 x 6 viewport. Start at the upper left and end
        // at the last formula, exercising both table boundaries.
        let top = (rows - 6) * pass / 32;
        let left = (cols - 6) * pass / 32;
        let start = Instant::now();
        let mut visible = Vec::with_capacity(36);
        for row in top..top + 6 {
            for col in left..left + 6 {
                visible.push(cell(black_box(entry), row, col));
            }
        }
        let scrolled = start.elapsed();
        assert_eq!(visible.len(), 36);
        assert!(visible.iter().all(|text| !text.is_empty()));
        if pass == 0 {
            assert_eq!(visible[0], changed.to_string());
        }
        if pass == 32 {
            assert_eq!(
                visible[35],
                videron_map::legacy_table::number_text(values[rows - 1].unwrap())
            );
        }
        if pass >= 2 {
            for (bucket, len) in [
                (&mut calc, elapsed),
                (&mut numeric, update),
                (&mut cached, reused),
                (&mut viewport, scrolled),
            ] {
                bucket[pass - 2] = len.as_secs_f64() * 1000.;
            }
        }
    }
    for (name, mut samples) in [
        ("picker + read", calc),
        ("overlay + read", numeric),
        ("cached series", cached),
        ("6 x 6 visible cells", viewport),
    ] {
        samples.sort_by(f64::total_cmp);
        println!(
            "{name:21} ms p50 {:.5} p95 {:.5} max {:.5}",
            samples[15], samples[29], samples[30]
        );
    }
}

fn main() {
    measure(12, 6);
    measure(500, 52);
}
