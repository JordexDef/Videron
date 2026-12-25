use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use videron_map::{
    board::Command,
    folders::FolderMap,
    map_metrics::{self, Binding, Metric},
    p,
    routes::Stop,
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

fn drawing(number: &str) -> Value {
    json!({"type":"drawing","future":{"v":1},"board":{"version":2,"elements":[
        {"type":"table","id":"t","name":"Numbers","rows":4,"cols":3,
        "cells":{"A1":number,"A2":"0","A4":"=A1*2"}}
    ]}})
}
fn doc() -> Value {
    json!({"version":3,"active":"p","spaces":{
        "p":{"areas":[{"id":"f","name":"Shelf","mapStyle":"folder","future":1}],
            "notes":[{"id":"s","title":"Source","body":[drawing("17"),drawing("5")],
                "bodyVersion":1,"modified":12,"links":[],"tags":[]},
                {"id":"n","title":"Target","body":[],"modified":11,"links":[],"tags":[]},
                {"id":"c","title":"Canvas","type":"canvas","board":drawing("8")["board"],"modified":18}]},
        "other":{"notes":[{"id":"n","title":"Other"}],"areas":[]}
    }})
}

fn binding(goal: Option<f64>) -> Binding {
    Binding {
        source_id: "s".into(),
        table_id: "t".into(),
        range: if goal.is_some() { "A4" } else { "$a$4:A1" }.into(),
        goal,
        block_id: None,
    }
}

fn read(s: &Store, area: bool, id: &str) -> Option<Metric> {
    let b = s.metric(area, id)?;
    let entries = map_metrics::tables(s.public_note(&b.source_id)?);
    let at = map_metrics::source(&entries, &b)?;
    map_metrics::read(&b, area, &entries[at])
}

#[test]
fn stamps_are_stable_across_block_moves_and_do_not_retarget_after_deletion() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let prior = doc();
    fs::write(&path, prior.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&opened.file.maps);
    let s = &mut opened.store;
    let original = s.metrics_revision();
    s.set_metric(false, "n", Some(binding(None)), Some(1))
        .unwrap();
    assert_ne!(s.metrics_revision(), original);
    let selected = s.metric(false, "n").unwrap();
    assert_eq!(selected.range, "A1:A4");
    let mut body = s.public_note("s").unwrap()["body"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        selected.block_id.as_deref().unwrap(),
        body[1]["mapMetricSource"].as_str().unwrap()
    );
    assert!(body[0].get("mapMetricSource").is_none());
    assert_eq!(s.public_note("n").unwrap()["modified"], 11);
    assert_eq!(s.public_note("s").unwrap()["modified"], 12);
    s.set_metric(true, "f", Some(binding(Some(20.))), Some(1))
        .unwrap();
    assert_eq!(s.metrics().count(), 2);
    assert_eq!(s.metric(true, "f").unwrap().block_id, selected.block_id);
    s.flush(&layout).unwrap();
    let after: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let target = &after["spaces"]["p"]["notes"][1]["mapMetric"];
    assert_eq!(
        target,
        &json!({"sourceId":"s","blockId":selected.block_id,"tableId":"t","range":"A1:A4"})
    );
    assert_eq!(after["spaces"]["p"]["areas"][0]["future"], 1);
    assert_eq!(after["spaces"]["other"], prior["spaces"]["other"]);
    let rev = s.metrics_revision();
    s.set_metric(false, "n", Some(selected.clone()), Some(1))
        .unwrap();
    assert_eq!(s.metrics_revision(), rev);
    assert!(!s.changed(&layout));
    body.reverse();
    body[0]["board"]["elements"][0]["cells"]["A1"] = "6".into();
    s.edit_note("s", "Renamed", &body).unwrap();
    assert_ne!(s.metrics_revision(), rev);
    assert_eq!(
        read(s, true, "f"),
        Some(Metric::Progress {
            value: 12.,
            goal: 20.,
            ratio: 0.6
        })
    );
    s.save(&layout).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let s = &mut file.store;
    assert_eq!(
        read(s, false, "n"),
        Some(Metric::Series(vec![Some(6.), Some(0.), None, Some(12.)]))
    );
    s.edit_note("s", "Renamed", &body[1..]).unwrap();
    assert!(read(s, true, "f").is_none());
    assert!(read(s, false, "n").is_none());
    assert!(s.set_metric(false, "n", Some(selected), Some(0)).is_err());
    s.set_metric(false, "n", None, None).unwrap();
    s.set_metric(true, "f", None, None).unwrap();
    assert_eq!(s.metrics().count(), 0);
    s.flush(&layout).unwrap();
    let after: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert!(after["spaces"]["p"]["areas"][0].get("mapMetric").is_none());
    assert!(after["spaces"]["p"]["notes"][1].get("mapMetric").is_none());
    assert_eq!(after["spaces"]["p"]["notes"][0]["body"], json!([body[1]]));
}

#[test]
fn new_grid_and_folder_keep_progress_across_checkpoint_and_undo() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    fs::write(&path, doc().to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let maps = &mut file.file.maps;
    let page = maps.len();
    let folder = file.store.new_folder_id(page).unwrap();
    maps.push(FolderMap {
        id: folder.clone(),
        title: "Progress".into(),
        ..Default::default()
    });
    let board = &mut file.file.board;
    board
        .run(maps, 0, Command::Folder(page, p(130., 50.)))
        .unwrap();
    let slot = board
        .run(
            maps,
            page,
            Command::Grid {
                center: p(0., 0.),
                cols: 3,
                rows: 4,
            },
        )
        .unwrap()
        .grid
        .unwrap();
    let grid = file.store.grid_metric_id(slot);
    assert!(!grid.is_empty());
    assert_ne!(grid, folder);
    let mut b = binding(Some(32.));
    b.source_id = "c".into();
    for target in [&grid, &folder] {
        file.store
            .set_metric(true, target, Some(b.clone()), None)
            .unwrap();
    }
    board.run(maps, page, Command::RemoveGrid(slot)).unwrap();
    file.store.save(&Layout::capture(maps)).unwrap();
    assert!(
        Store::open(&path, None)
            .unwrap()
            .store
            .metric(true, &grid)
            .is_none()
    );
    board
        .history_with_store(maps, false, &mut file.store)
        .unwrap();
    file.store.checkpoint(&Layout::capture(maps)).unwrap();
    drop(file);
    let mut restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    let layout = Layout::capture(&restored.file.maps);
    restored.store.flush(&layout).unwrap();
    let reopened = Store::open(&path, None).unwrap();
    let map = reopened.file.maps.iter().find(|m| m.id == folder).unwrap();
    assert_eq!(reopened.store.grid_metric_id(map.grids[0].id), grid);
    for id in [&grid, &folder] {
        assert_eq!(
            read(&reopened.store, true, id),
            Some(Metric::Progress {
                value: 16.,
                goal: 32.,
                ratio: 0.5
            })
        );
    }
}

#[test]
fn compact_checkpoint_handles_regions_routes_and_an_old_save_finishing() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    fs::write(&path, doc().to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&opened.file.maps);
    let s = &mut opened.store;
    let mut old = s.clone();
    s.set_metric(true, "f", Some(binding(Some(40.))), Some(0))
        .unwrap();
    old.save(&layout).unwrap();
    s.acknowledge(old).unwrap();
    assert!(s.changed(&layout));
    s.set_metric(false, "s", Some(binding(None)), Some(1))
        .unwrap();
    let mut route = s.new_route().unwrap();
    route.name = "Walk".into();
    route.stops.push(Stop {
        note_id: "n".into(),
        fragment: None,
    });
    s.save_route(&route).unwrap();
    let expected = s.public_note("s").unwrap().clone();
    assert_eq!(s.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    drop(opened);
    let mut restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    assert_eq!(restored.store.public_note("s").unwrap(), &expected);
    assert_eq!(restored.store.routes(), vec![route]);
    assert_eq!(
        read(&restored.store, true, "f"),
        Some(Metric::Progress {
            value: 34.,
            goal: 40.,
            ratio: 0.85
        })
    );
    restored.store.flush(&layout).unwrap();
    restored.store.set_metric(true, "f", None, None).unwrap();
    restored.store.set_metric(false, "s", None, None).unwrap();
    restored.store.checkpoint(&layout).unwrap();
    drop(restored);
    let removed = Store::open(&path, None).unwrap();
    assert!(removed.store.recovered());
    assert_eq!(removed.store.metrics().count(), 0);
    assert_eq!(removed.store.routes().len(), 1);
}

#[test]
fn rejects_stale_invalid_and_locked_sources_before_mutating_the_document() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    fs::write(&path, doc().to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&opened.file.maps);
    let s = &mut opened.store;
    let rev = s.metrics_revision();
    assert!(
        s.set_metric(true, "f", Some(binding(Some(-1.))), Some(1))
            .is_err()
    );
    assert!(
        s.set_metric(true, "f", Some(binding(Some(f64::NAN))), Some(1))
            .is_err()
    );
    assert!(
        s.set_metric(false, "n", Some(binding(None)), Some(2))
            .is_err()
    );
    assert!(
        s.set_metric(false, "absent", Some(binding(None)), Some(1))
            .is_err()
    );
    let mut wrong = binding(None);
    wrong.range = "A1:B2".into();
    assert!(s.set_metric(false, "n", Some(wrong), Some(1)).is_err());
    assert_eq!(s.metrics_revision(), rev);
    assert!(!s.changed(&layout));
    assert!(
        s.public_note("s").unwrap()["body"][1]
            .get("mapMetricSource")
            .is_none()
    );
    s.set_metric(false, "n", Some(binding(None)), Some(1))
        .unwrap();
    let mut locked = s.protect_note("s", "test-only-note-key", &layout).unwrap();
    assert!(read(&locked.store, false, "n").is_none());
    assert!(
        locked
            .store
            .set_metric(false, "n", Some(binding(None)), Some(1))
            .is_err()
    );
    assert!(locked.store.set_metric(false, "s", None, None).is_err());
    let locked = locked
        .store
        .protect_note("n", "test-only-note-key", &layout)
        .unwrap();
    assert_eq!(locked.store.metrics().count(), 0);
    assert!(!fs::read_to_string(path).unwrap().contains("mapMetric"));
}

#[test]
fn encrypted_workspace_keeps_metric_addresses_in_history_and_ciphertext_only() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let pw = Some("test-only-key");
    let base = Store::create_workspace(&path, "Test", pw).unwrap();
    let mut file = base.store.create_note("A", "Test", None, 0., 0.).unwrap();
    let note = file.file.maps[0].scene.nodes[0].id.clone();
    let layout = Layout::capture(&file.file.maps);
    file.store.edit_note(&note, "A", &[drawing("20")]).unwrap();
    file.store.flush(&layout).unwrap();
    let mut b = binding(None);
    b.source_id = note.clone();
    file.store
        .set_metric(false, &note, Some(b), Some(0))
        .unwrap();
    file.store.checkpoint(&layout).unwrap();
    drop(file);
    let mut recovered = Store::open(&path, pw).unwrap();
    assert!(recovered.store.recovered());
    let history = recovered.store.save(&layout).unwrap().unwrap().unwrap();
    let list = history.list().unwrap();
    let current = list.revisions.iter().find(|r| r.depth == 0).unwrap();
    let doc: Value = serde_json::from_str(&history.read(current).unwrap()).unwrap();
    assert_eq!(doc["notes"][0]["mapMetric"]["range"], "A1:A4");
    assert!(!fs::read_to_string(&path).unwrap().contains("mapMetric"));
    let reopened = Store::open(&path, pw).unwrap();
    assert_eq!(
        read(&reopened.store, false, &note),
        Some(Metric::Series(vec![Some(20.), Some(0.), None, Some(40.)]))
    );
}

#[test]
fn moving_folder_preserves_visits_and_metric_from_a_nested_drawing() {
    use videron_map::board::DropAt;
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut input = doc();
    let space = &mut input["spaces"]["p"];
    space["notes"][0]["areaId"] = json!("f");
    space["areas"].as_array_mut().unwrap().push(json!({
        "id":"other-folder","name":"Parent","mapStyle":"folder"
    }));
    fs::write(&path, input.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let s = &mut opened.store;
    s.set_metric(true, "f", Some(binding(Some(20.))), Some(1))
        .unwrap();
    let mut route = s.new_route().unwrap();
    route.name = "Review".into();
    for fragment in ["first", "second"] {
        route.stops.push(Stop {
            note_id: "s".into(),
            fragment: Some(fragment.into()),
        });
    }
    s.save_route(&route).unwrap();
    let file = &mut opened.file;
    assert_eq!(file.maps[1].id, "f");
    file.board
        .run(&mut file.maps, 0, Command::MoveFolder(1, DropAt::Folder(2)))
        .unwrap();
    s.flush(&Layout::capture(&file.maps)).unwrap();
    drop(opened);
    let restored = Store::open(&path, None).unwrap();
    let after: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let moved = after["spaces"]["p"]["areas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "f")
        .unwrap();
    assert_eq!(moved["parentId"], "other-folder");
    assert_eq!(restored.store.routes(), vec![route]);
    assert_eq!(restored.store.metric(true, "f").unwrap().range, "A4");
    assert_eq!(
        read(&restored.store, true, "f"),
        Some(Metric::Progress {
            value: 10.,
            goal: 20.,
            ratio: 0.5
        })
    );
}
