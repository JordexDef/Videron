//! Store-only timings for a route with repeated visits and one missing note.
//! The UI's folder projection, route drawing and disk I/O are excluded.
use serde_json::{Value, json};
use std::{fs, hint::black_box, time::Instant};
use videron_map::{
    routes::{Route, Stop},
    save_layout::Layout,
    storage::Store,
};

fn run(n: usize) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("library.json");
    let notes: Vec<Value> = (0..n)
        .map(|i| json!({"id":format!("n{i}"),"title":format!("Note {i}")}))
        .collect();
    let mut route = Route {
        id: "route".into(),
        name: "Walk".into(),
        stops: (0..n)
            .map(|i| Stop {
                note_id: format!("n{i}"),
                fragment: None,
            })
            .collect(),
    };
    route.stops[1].note_id = "deleted".into();
    route.stops[0].fragment = Some("paragraph/start".into());
    route.stops[n - 1] = Stop {
        note_id: "n0".into(),
        fragment: Some("paragraph/end".into()),
    };
    let fixture = json!({"version":3,"active":"main","spaces":{"main":{
        "name":"Test","notes":notes,"areas":[],"routes":[route]
    }}});
    fs::write(&path, serde_json::to_vec(&fixture)?)?;
    let opened = Store::open(&path, None)?;
    let layout = Layout::capture(&opened.file.maps);
    let mut store = opened.store;
    let mut samples = [[0.; 31]; 3];
    // Two warm-ups leave an odd number of swaps after the measured passes,
    // so the file check must observe a different order than in the fixture.
    for pass in 0..33 {
        let start = Instant::now();
        let catalog = black_box(store.routes());
        let read = start.elapsed();
        assert_eq!(catalog.as_slice(), std::slice::from_ref(&route));

        let start = Instant::now();
        let count = catalog[0]
            .stops
            .iter()
            .filter(|s| store.public_note(&s.note_id).is_some())
            .count();
        let lookup = start.elapsed();
        assert_eq!(count, n - 1);

        // The two visits have the same note id but different fragment keys.
        route.stops.swap(0, n - 1);
        let before = store.routes_revision();
        let start = Instant::now();
        store.save_route(&route)?;
        let edit = start.elapsed();
        assert_ne!(before, store.routes_revision());
        if pass >= 2 {
            for (row, t) in samples.iter_mut().zip([read, lookup, edit]) {
                row[pass - 2] = t.as_secs_f64() * 1000.;
            }
        }
    }
    store.save(&layout)?;
    drop(store);
    let reopened = Store::open(&path, None)?;
    assert_eq!(reopened.store.routes(), vec![route]);
    let saved: Value = serde_json::from_slice(&fs::read(path)?)?;
    assert_eq!(
        saved["spaces"]["main"]["notes"],
        fixture["spaces"]["main"]["notes"]
    );
    println!("{n} notes, {n} stops, {} available", n - 1);
    for (name, mut values) in ["routes", "public_note scan", "save_route"]
        .into_iter()
        .zip(samples)
    {
        values.sort_by(f64::total_cmp);
        println!(
            "{name:16} ms p50 {:.4} p95 {:.4} max {:.4}",
            values[15], values[29], values[30]
        );
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    run(27)?;
    run(10_000)
}
