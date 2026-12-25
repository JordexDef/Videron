//! Exercise the same projection as MapView without opening a native window.
use super::Metrics;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use videron_map::storage::{OpenFile, Store};

fn sheet(formula: &str) -> Value {
    json!({"type":"drawing","mapMetricSource":"budget","board":{"elements":[
        {"type":"table","name":"Budget","id":"table","rows":2,"cols":4,
         "cells":{"A1":"2","B1":formula,"D1":"0"}}
    ]}})
}

fn task(id: &str, root: &str, status: &str, weight: usize) -> Value {
    json!({"id":id,"title":id,"agentTask":{
        "rootId":root,"key":id,"status":status,"weight":weight,"result":""
    }})
}

fn project() -> (TempDir, OpenFile) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let progress = |goal: usize| {
        json!({
            "sourceId":"source","tableId":"table","blockId":"budget","range":"B1","goal":goal
        })
    };
    let space = json!({
        "areas":[
            {"id":"parent","name":"Parent"},
            {"id":"child","name":"Child","parentId":"parent","mapMetric":progress(10)},
            {"id":"grid","name":"Seats","parentId":"child","mapMetric":progress(20),
             "grid":{"cols":2,"rows":1,"spacing":64,"x":12,"y":50}}
        ],
        "notes":[
            {"id":"source","title":"Budget","body":[sheet("=A1*2")]},
            {"id":"chart","title":"Trend","mapMetric":{
                "sourceId":"source","tableId":"table","blockId":"budget","range":"A1:D1"
            }},
            {"id":"idea","title":"Idea","areaId":"grid","slot":0},
            {"id":"other","title":"Other idea","areaId":"parent"},
            task("finished","idea","done",3),
            task("next","idea","pending",1),
            task("cancelled","idea","cancelled",100),
            task("working","other","working",4),
            task("completed","other","done",2),
            task("orphan","gone","done",6)
        ]
    });
    let library = json!({"version":3,"active":"main","spaces":{"main":space}});
    std::fs::write(&path, library.to_string()).unwrap();
    let file = Store::open(&path, None).unwrap();
    (dir, file)
}

#[test]
fn legacy_bindings_follow_live_formula_edits_and_recover_after_missing_source() {
    let (_dir, mut file) = project();
    let (store, maps) = (&mut file.store, &file.file.maps);
    let grid = maps[2].grids[0].id;
    let mut m = Metrics::default();
    // Board revision does not change while editing the document.
    m.sync(store, 0, maps);
    assert_eq!(
        m.note_metric("chart").unwrap(),
        &[Some(2.), Some(4.), None, Some(0.)]
    );
    assert_eq!(m.folders["child"], 0.4);
    assert_eq!(m.grids[&grid], 0.2);
    store
        .edit_note("source", "Budget", &[sheet("=A1+14")])
        .unwrap();
    m.sync(store, 0, maps);
    assert_eq!(m.note_metric("chart").unwrap()[1], Some(16.));
    assert_eq!(m.folders["child"], 1.);
    assert_eq!(m.grids[&grid], 0.8);

    // Invalid manual data cannot silently switch the user's source to tasks.
    store
        .edit_note("source", "Budget", &[sheet("=1/0")])
        .unwrap();
    m.sync(store, 0, maps);
    assert_eq!(
        m.note_metric("chart").unwrap(),
        &[Some(2.), None, None, Some(0.)]
    );
    assert!(!m.grids.contains_key(&grid));
    assert!(!m.folders.contains_key("child"));
    store.edit_note("source", "Budget", &[]).unwrap();
    m.sync(store, 0, maps);
    assert!(!m.has_charts());
    assert_eq!(m.folders["parent"], 0.5);
    store
        .edit_note("source", "Budget", &[sheet("=-A1")])
        .unwrap();
    m.sync(store, 0, maps);
    assert_eq!(m.note_metric("chart").unwrap()[1], Some(-2.));
    assert_eq!(m.folders["child"], 0.);
    assert_eq!(m.grids[&grid], 0.);
}

#[test]
fn detached_indicators_follow_weighted_ideas_in_live_grid_moves_and_undo() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let grid = maps[2].grids[0].id;
    let mut m = Metrics::default();
    m.sync(store, board.revision(), maps);
    assert_eq!(
        m.task_status("working").map(crate::idea_panel::label),
        Some("В работе")
    );
    assert_eq!(
        m.task_status("cancelled").map(crate::idea_panel::label),
        Some("Отменено")
    );
    assert_eq!(m.task_status("orphan"), None);
    assert_eq!(m.folders["parent"], 0.5); // (3+2) / (3+1+4+2)
    store.set_metric(true, "grid", None, None).unwrap();
    m.sync(store, board.revision(), maps);
    assert_eq!(m.grids[&grid], 0.75); // 3 / (3+1), cancellation contributes zero
    assert_eq!(m.folders["child"], 0.4);
    store.set_metric(true, "child", None, None).unwrap();
    m.sync(store, board.revision(), maps);
    assert_eq!(m.folders["child"], 0.75);
    let revision = store.metrics_revision();

    // Move just the idea, not its task notes. No save or store invalidation.
    board.move_batch(maps, 2, &["idea".into()], &[], 0).unwrap();
    m.sync(store, board.revision(), maps);
    assert_eq!(store.metrics_revision(), revision);
    assert_eq!(m.folders["parent"], 2. / 6.);
    assert!(!m.folders.contains_key("child"));
    assert!(!m.grids.contains_key(&grid));
    board.history(maps, false).unwrap();
    m.sync(store, board.revision(), maps);
    assert_eq!(m.folders["parent"], 0.5);
    assert_eq!(m.folders["child"], 0.75);
    assert_eq!(m.grids[&grid], 0.75);
}

#[test]
fn pulse_index_follows_only_the_active_idea_and_survives_moves_then_completion() {
    use super::Status;
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let mut m = Metrics::default();
    m.sync(store, board.revision(), maps);
    let visible = |m: &Metrics, maps: &[super::FolderMap], root: &str, page: usize| {
        m.tasks
            .working_nodes(root, page, &maps[page].scene)
            .map(|n| n.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(m.task_mark("working").status, Some(Status::Working));
    assert_eq!(m.task_mark("cancelled").status, Some(Status::Cancelled));
    assert_eq!(m.task_mark("finished").status, Some(Status::Done));
    assert!(m.task_mark("orphan").status.is_none());
    assert_eq!(m.task_mark("idea").progress, Some(0.75));
    assert_eq!(m.tasks.ratio("other"), Some(2. / 6.));
    assert_eq!(visible(&m, maps, "other", 0), ["working"]);
    assert!(visible(&m, maps, "idea", 0).is_empty());
    assert!(visible(&m, maps, "other", 1).is_empty());

    board
        .move_batch(maps, 0, &["working".into()], &[], 1)
        .unwrap();
    m.sync(store, board.revision(), maps);
    assert_eq!(visible(&m, maps, "other", 1), ["working"]);
    assert!(visible(&m, maps, "other", 0).is_empty());
    board.history(maps, false).unwrap();
    m.sync(store, board.revision(), maps);
    assert_eq!(visible(&m, maps, "other", 0), ["working"]);

    assert!(
        store
            .set_agent_status("working", "other", "working", "working", "done")
            .unwrap()
    );
    m.sync(store, board.revision(), maps);
    assert!(visible(&m, maps, "other", 0).is_empty());
    assert_eq!(m.task_mark("working").status, Some(Status::Done));
    assert_eq!(m.tasks.ratio("other"), Some(1.));
    assert_eq!(m.folders["parent"], 0.9);
    for id in ["working", "completed"] {
        assert!(
            store
                .set_agent_status(id, "other", id, "done", "cancelled")
                .unwrap()
        );
    }
    m.sync(store, board.revision(), maps);
    assert!(m.tasks.ratio("other").is_none());
    assert_eq!(m.folders["parent"], 0.75);
}

/// CPU cost only. Excludes parsing the fixture, GPUI layout, GPU rendering
/// and the compositor's independent timed transforms.
#[test]
#[ignore = "manual release timings for the 10k-note projection"]
fn measure_map_task_projection() {
    use std::{hint::black_box, time::Instant};

    const NOTES: usize = 10_000;
    const CHILDREN: usize = 256;
    const SAMPLES: usize = 31;
    fn time(roots: usize, what: &str, batch: usize, mut run: impl FnMut()) {
        for _ in 0..3 {
            run();
        }
        let mut sample = [0.; SAMPLES];
        for item in &mut sample {
            let start = Instant::now();
            for _ in 0..batch {
                run();
            }
            *item = start.elapsed().as_secs_f64() * 1000. / batch as f64;
        }
        sample.sort_by(f64::total_cmp);
        eprintln!(
            "{NOTES},{roots},{},{what},{batch},{SAMPLES},{:.8},{:.8},{:.8}",
            roots * CHILDREN,
            sample[SAMPLES / 2],
            sample[(95 * SAMPLES).div_ceil(100) - 1],
            sample[SAMPLES - 1]
        );
    }

    eprintln!("notes,ideas,children,operation,batch,samples,median_ms,p95_ms,max_ms");
    for roots in [0, 1, 32] {
        let folder = tempdir().unwrap();
        let path = folder.path().join("projection.json");
        let mut notes = Vec::with_capacity(NOTES);
        for i in 0..NOTES {
            let mut n = json!({"id":format!("n{i}"),"title":format!("Note {i}"),"x":(i%100)*100,"y":(i/100)*100});
            if (roots..roots * (CHILDREN + 1)).contains(&i) {
                let key = (i - roots) % CHILDREN;
                let root = (i - roots) / CHILDREN;
                let status = match key {
                    0..=7 => "working",
                    8..=231 => "done",
                    232..=247 => "pending",
                    _ => "cancelled",
                };
                n["agentTask"] = json!({"rootId":format!("n{root}"),"key":format!("k{key}"),
                    "status":status,"weight":if key<8 {2} else {1},"result":""});
            }
            notes.push(n);
        }
        std::fs::write(
            &path,
            serde_json::to_vec(&json!({"areas":[],"notes":notes})).unwrap(),
        )
        .unwrap();
        let file = Store::open(&path, None).unwrap();
        let store = &file.store;
        let maps = &file.file.maps;
        let scene = &maps[0].scene;
        assert_eq!(scene.nodes.len(), NOTES);
        let mut m = Metrics::default();
        let mut rev = 0;
        time(roots, "rebuild", 1, || {
            m.revision = None;
            m.sync(store, rev, maps);
            black_box(&m);
        });
        time(roots, "layout_changed", 1, || {
            rev += 1;
            m.sync(store, rev, maps);
            black_box(&m);
        });
        time(roots, "cached", 8192, || {
            m.sync(black_box(store), black_box(rev), maps);
            black_box(&m);
        });
        assert_eq!(m.tasks.ratio("n0"), (roots > 0).then_some(0.875));
        for stride in [1, 100] {
            time(
                roots,
                if stride == 1 {
                    "marks_10000"
                } else {
                    "marks_100"
                },
                stride,
                || {
                    for n in scene.nodes.iter().step_by(stride) {
                        black_box(m.task_mark(black_box(&n.id)));
                    }
                },
            );
        }
        let project = || {
            m.tasks
                .working_nodes(black_box("n0"), 0, scene)
                .map(|n| {
                    (
                        scene.camera.screen(n.pos),
                        scene.radius(n) * scene.camera.zoom,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(project().len(), if roots == 0 { 0 } else { 8 });
        time(roots, "working_positions", 512, || {
            black_box(project());
        });
    }
}
