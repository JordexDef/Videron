//! Insertion must target the exact saved seat, including legacy repairs.
use super::*;
use crate::{board::Command, folders::FolderMap, p};
use std::fs;

#[test]
fn all_kinds_in_a_nested_track_keep_their_slot_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let fixture = json!({
        "version":3, "active":"work", "spaces":{
            "other":{"notes":[],"areas":[],"unknown":{"value":true}},
            "work":{"areas":[
                {"id":"outer","name":"Folder"},
                {"id":"inner","name":"Nested","parentId":"outer"},
                {"id":"track","parentId":"inner","grid":{
                    "cols":3, "rows":3, "x":-4, "y":1.5, "spacing":97, "rowSpacing":43,
                    "stages":["One","Two","Three"]
                }}
            ], "notes":[{"id":"keep","title":"Pinned","areaId":"track","slot":0,
                "pinned":true,"body":[],"extra":"payload"}]}
        }
    });
    fs::write(&path, fixture.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let kinds = [
        CellKind::Text("one\ntwo"),
        CellKind::Canvas,
        CellKind::Data("text"),
        CellKind::Data("python"),
        CellKind::Quick,
        CellKind::Checklist,
    ];
    for (i, kind) in kinds.into_iter().enumerate() {
        let grid = &opened.file.maps[2].grids[0];
        let slot = i + 1;
        let pos = grid.position(slot);
        let saved = opened
            .store
            .create_in_cell("New", kind, Some("inner"), grid.id, slot)
            .unwrap();
        let id = saved.file.maps[2].grids[0].slots[slot].as_deref().unwrap();
        opened = Store::open(&path, None).unwrap();
        let map = &opened.file.maps[2];
        assert_eq!(map.grids[0].slots[slot].as_deref(), Some(id));
        assert_eq!(map.scene.nodes.last().unwrap().pos, pos);
        let record = opened.store.note(id).unwrap();
        assert_eq!(record["areaId"], "track");
        assert_eq!(record["slot"], slot);
        assert_eq!(record["x"].as_f64(), Some(f64::from(pos.x)));
        assert_eq!(record["y"].as_f64(), Some(f64::from(pos.y)));
        match kind {
            CellKind::Text(s) => assert_eq!(record["plain"], s),
            CellKind::Canvas => assert_eq!(record["board"]["elements"], json!([])),
            CellKind::Quick => assert_eq!(record["type"], "quick"),
            CellKind::Data(lang) => assert_eq!(record["dataLanguage"], lang),
            CellKind::Checklist => assert_eq!(record["body"][0]["listStyle"], "task"),
        }
    }
    let disk = parse(&fs::read(path).unwrap()).unwrap();
    assert_eq!(disk["spaces"]["other"], fixture["spaces"]["other"]);
    let work = &disk["spaces"]["work"];
    assert_eq!(work["areas"], fixture["spaces"]["work"]["areas"]);
    assert_eq!(work["notes"][0], fixture["spaces"]["work"]["notes"][0]);
}

#[test]
fn occupied_repaired_missing_and_concurrently_filled_cells_leave_the_file_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let fixture = json!({
        "version":3,"active":"p","spaces":{"p":{
            "areas":[{"id":"test","grid":{"cols":2,"rows":2}}],
            "notes":[{"id":"A","areaId":"test","slot":0},{"id":"B","areaId":"test","slot":0}]
        }}
    });
    fs::write(&path, fixture.to_string()).unwrap();
    let opened = Store::open(&path, None).unwrap();
    let grid = &opened.file.maps[0].grids[0];
    assert_eq!(grid.slots[1].as_deref(), Some("B"));
    let create = |id, slot| {
        opened
            .store
            .create_in_cell("", CellKind::Canvas, None, id, slot)
    };
    for slot in [0, 1, 4, usize::MAX] {
        assert!(create(grid.id, slot).is_err());
    }
    assert!(create(grid.id + 1, 2).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), fixture.to_string());
    // A valid first insertion must include the repair in its single commit.
    let saved = create(grid.id, 2).unwrap();
    let bytes = fs::read(&path).unwrap();
    let persisted: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let notes = &persisted["spaces"]["p"]["notes"];
    assert_eq!(notes[1]["slot"], 1);
    assert_eq!(notes[2]["slot"], 2);
    assert!(
        !saved
            .store
            .changed(&crate::save_layout::Layout::capture(&saved.file.maps))
    );
    assert!(create(grid.id, 2).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(saved.file.maps[0].grids[0].slots[..2], grid.slots[..2]);
}

#[test]
fn freshly_saved_folder_and_grid_resolve_to_disk_ids_in_one_encrypted_revision() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let pass = Some("fixture-passphrase");
    let mut opened = Store::create_workspace(&path, "Workspace", pass).unwrap();
    let folder = opened.store.new_folder_id(1).unwrap();
    let maps = &mut opened.file.maps;
    maps.push(FolderMap {
        id: folder.clone(),
        title: "Folder".into(),
        ..Default::default()
    });
    let board = &mut opened.file.board;
    board.run(maps, 0, Command::Folder(1, p(0., 0.))).unwrap();
    board
        .run(
            maps,
            1,
            Command::Grid {
                center: p(125., 71.),
                cols: 2,
                rows: 2,
            },
        )
        .unwrap();
    let grid = maps[1].grids[0].id;
    let area = opened.store.grid_metric_id(grid);
    let list = opened
        .store
        .flush(&Layout::capture(maps))
        .unwrap()
        .unwrap()
        .unwrap()
        .list()
        .unwrap();
    assert!(
        opened
            .store
            .create_in_cell("", CellKind::Canvas, None, grid, 3)
            .is_err()
    );
    let saved = opened
        .store
        .create_in_cell(
            "Private title",
            CellKind::Data("csv"),
            Some(&folder),
            grid,
            3,
        )
        .unwrap();
    let revisions = saved.history.unwrap().unwrap().list().unwrap();
    assert_eq!(revisions.revisions.len(), list.revisions.len() + 1);
    assert!(!fs::read_to_string(&path).unwrap().contains("Private title"));
    let reopened = Store::open(&path, pass).unwrap();
    let id = reopened.file.maps[1].grids[0].slots[3].as_deref().unwrap();
    let note = reopened.store.note(id).unwrap();
    assert_eq!(note["areaId"], area);
    assert_eq!(note["slot"], 3);
    assert_eq!(note["title"], "Private title");
}

#[test]
fn append_after_flush_keeps_saved_content_and_route_overlays() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut opened = Store::create_personal(&path)
        .unwrap()
        .store
        .create_quick_note("First", "initial", None, 4., 7.)
        .unwrap();
    let id = opened.file.maps[0].scene.nodes[0].id.clone();
    opened.store.add_quick_entry(&id, "latest").unwrap();
    let mut route = opened.store.new_route().unwrap();
    route.name = "Review".into();
    route.stops.push(crate::routes::Stop {
        note_id: id,
        fragment: None,
    });
    opened.store.save_route(&route).unwrap();
    assert!(opened.store.create_canvas("", "", None, 1., 2.).is_err());
    opened
        .store
        .flush(&Layout::capture(&opened.file.maps))
        .unwrap();
    let before = parse(&fs::read(&path).unwrap()).unwrap();
    let next = opened.store.create_canvas("", "", None, 1., 2.).unwrap();
    assert_eq!(next.store.current_space().notes, 2);
    let mut disk = parse(&fs::read(path).unwrap()).unwrap();
    disk["spaces"]["personal"]["notes"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert_eq!(disk, before);
}
