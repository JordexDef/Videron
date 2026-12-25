//! Run with cargo run --release --example measure_data_store.
//! Isolate staging in the live Store from flattening the editor's snapshot,
//! then measure the changed-span checkpoint and reopening separately.
//! Set VD_CHECKPOINT_SERIES=1 to compare successive edits and retries while
//! holding the original recovery lease on a separate, disposable document.
use std::{
    fs,
    hint::black_box,
    time::{Duration, Instant},
};
use videron_map::{
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

fn report(label: &str, mut times: [Duration; 20]) {
    times.sort_unstable();
    let ms = |i: usize| times[i].as_secs_f64() * 1000.;
    println!(
        "{label} p50 {:.3} ms p95 {:.3} ms max {:.3} ms",
        (ms(9) + ms(10)) / 2.,
        ms(18),
        ms(19)
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.json");
    let source = "123,456,789\n".repeat(1_000_000);
    let initial = Store::create_personal(&path)?;
    let mut file = initial
        .store
        .create_data_note("bench", &source, "csv", None, 0., 0.)?;
    let id = file.file.maps[0].scene.nodes[0].id.clone();
    let layout = Layout::capture(&file.file.maps);
    let old = file.store.search_source();
    println!(
        "{} source bytes • {} JSON bytes",
        source.len(),
        fs::metadata(&path)?.len()
    );
    for (name, offset) in [
        ("first", 0),
        ("middle", source.len() / 2),
        ("last", source.len() - 2),
    ] {
        let mut times = [Duration::ZERO; 20];
        let mut copies = times;
        for i in 0..22 {
            let before = Instant::now();
            let mut text = black_box(&source).clone();
            text.replace_range(offset..offset + 1, if i % 2 == 0 { "a" } else { "b" });
            let start = Instant::now();
            file.store.edit_data_note(&id, None, "bench", "csv", text)?;
            let took = start.elapsed();
            if i >= 2 {
                times[i - 2] = took;
                copies[i - 2] = start - before;
            }
            let n = file.store.data_note(&id).unwrap();
            assert_eq!(n["weight"], source.len());
            assert_eq!(
                n["dataText"].as_str().unwrap().as_bytes()[offset],
                if i % 2 == 0 { b'a' } else { b'b' }
            );
        }
        report(&format!("buffer copy {name}"), copies);
        report(&format!("Store::edit_data_note {name}"), times);
    }
    assert_eq!(old.public_note(&id).unwrap()["dataText"], source);
    let start = Instant::now();
    file.store.checkpoint(&layout)?;
    let ms = start.elapsed().as_secs_f64() * 1000.;
    let journal = fs::read_dir(dir.path())?
        .flatten()
        .find(|f| f.file_name().to_string_lossy().ends_with(".pending"))
        .unwrap();
    println!(
        "checkpoint {:.3} ms • {} bytes",
        ms,
        journal.metadata()?.len()
    );
    drop(file);
    let restored = Store::open(&path, None)?;
    let n = restored.store.data_note(&id).unwrap();
    assert!(restored.store.recovered());
    assert_eq!(
        n["dataText"].as_str().unwrap().as_bytes()[source.len() - 2],
        b'b'
    );
    println!("checkpoint replay verified");
    if std::env::var("VD_CHECKPOINT_SERIES").as_deref() == Ok("1") {
        drop(restored);
        drop(old);
        repeated_checkpoints(source)?;
    }
    Ok(())
}

fn repeated_checkpoints(mut expected: String) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("series.json");
    let mut file = Store::create_personal(&path)?
        .store
        .create_data_note("bench", &expected, "csv", None, 0., 0.)?;
    let id = file.file.maps[0].scene.nodes[0].id.clone();
    let layout = Layout::capture(&file.file.maps);
    let stride = expected.find('\n').unwrap() + 1;
    let mut changed = [Duration::ZERO; 20];
    let mut retry = changed;
    // Two warmups include acquisition of the journal lease. Each new edit
    // keeps every preceding change. A retry stages no new text or timestamp.
    for i in 0..22 {
        let at = expected.len() / 2 + i * stride;
        assert_eq!(expected.as_bytes()[at], b'1');
        expected.replace_range(at..at + 1, "8");
        file.store
            .edit_data_note(&id, None, "bench", "csv", expected.clone())?;
        for series in [&mut changed, &mut retry] {
            let start = Instant::now();
            let result = file.store.checkpoint(&layout)?;
            let elapsed = start.elapsed();
            assert_eq!(result, Checkpoint::Staged);
            if i >= 2 {
                series[i - 2] = elapsed;
            }
        }
    }
    drop(file);
    let restored = Store::open(&path, None)?;
    assert!(restored.store.recovered());
    let actual = &restored.store.data_note(&id).unwrap()["dataText"];
    assert!(actual.as_str() == Some(expected.as_str()));
    report("series checkpoint after edit", changed);
    report("series checkpoint retry", retry);
    println!("series replay verified: 22 cumulative edits and 22 retries");
    Ok(())
}
