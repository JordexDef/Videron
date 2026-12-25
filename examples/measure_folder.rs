//! CPU-only timings on synthetic maps and a fixture bridge for tools/check_folder_layout.mjs.
use std::{hint::black_box, time::Instant};
use videron_map::{
    board::FrameGroup,
    folder_layout::{Mode, plan},
    folders::FolderMap,
    legacy_note, p,
};

fn measure<T>(label: &str, run: impl Fn() -> T) {
    drop(black_box(run()));
    let mut samples = [0.; 7];
    for sample in &mut samples {
        let start = Instant::now();
        let value = black_box(run());
        *sample = start.elapsed().as_secs_f64() * 1000.;
        drop(value);
    }
    samples.sort_by(f64::total_cmp);
    println!("{label}: {:.3} ms (median of 7)", samples[3]);
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--plans") {
        // Read a disposable, unencrypted test map per line. Return only
        // the changed positions to compare with the original client.
        for line in std::io::stdin().lines() {
            let loaded = videron_map::legacy_workspace::read(&line.unwrap()).unwrap();
            let page = &loaded.maps[1];
            let change = plan(page, Mode::Arrange);
            let mut out = serde_json::Map::new();
            for (i, p) in change.notes {
                out.insert(
                    page.scene.nodes[i].id.clone(),
                    serde_json::json!([p.x, p.y]),
                );
            }
            for (i, p) in change.markers {
                out.insert(
                    loaded.maps[page.markers[i].target].id.clone(),
                    serde_json::json!([p.x, p.y]),
                );
            }
            println!("{}", serde_json::Value::Object(out));
        }
        return;
    }
    let mut map = FolderMap::default();
    let mut note = legacy_note::parse(&serde_json::json!({"id":"seed","x":0,"y":0}), 0).unwrap();
    let count = 10_000;
    for i in 0..count {
        note.id = i.to_string();
        note.title = format!("Заметка {}", i * 7919 % count);
        map.scene.nodes.push(note.clone());
    }
    assert_eq!(plan(&map, Mode::Separate).notes.len(), count - 1);
    measure("10,000 stacked notes / separate", || {
        plan(&map, Mode::Separate)
    });
    measure("10,000 shuffled titles / rows", || {
        plan(&map, Mode::Arrange)
    });
    for (i, node) in map.scene.nodes.iter_mut().enumerate() {
        node.pos = p((i % 100) as f32 * 120., (i / 100) as f32 * 120.);
    }
    for (i, chunk) in map.scene.nodes.chunks_exact(20).enumerate() {
        map.frames.push(FrameGroup {
            id: (i + 1) as u64,
            members: chunk.iter().map(|n| n.id.clone()).collect(),
            ink: Vec::new(),
        });
    }
    let previous = || {
        map.frames
            .iter()
            .filter_map(|f| f.bounds(&map.scene.nodes))
            .collect::<Vec<_>>()
    };
    let shared = || {
        map.frame_bounds()
            .map(|(_, a, b)| (a, b))
            .collect::<Vec<_>>()
    };
    assert_eq!(previous(), shared());
    measure("500 frames / independent bounds", previous);
    measure("500 frames / shared lookup", shared);
}
