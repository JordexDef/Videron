//! Verify folder layout changes through the same save and recovery paths
//! as the application, including files created before folder maps existed.
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::tempdir;
use videron_map::{
    folder_layout::Mode,
    legacy_workspace, p,
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn reading_or_renaming_does_not_prepare_unvisited_maps() {
    let source = json!({
        "areas":[
            {"id":"old","pinned":true,"xtra":"keep"},
            {"id":"done","pinned":false,"folderLayoutVersion":1.0},
            {"id":"nil","pinned":null,"folderLayoutVersion":null},
            {"id":"str","folderLayoutVersion":"1"},
            {"id":"blank"}
        ],
        "notes":[{"id":"a","areaId":"old","x":1,"y":1},{"id":"b","areaId":"old","x":1,"y":1}]
    });
    let mut loaded = legacy_workspace::read(&source.to_string()).unwrap();
    assert!(loaded.maps[0].markers[0].pinned);
    assert!(!loaded.maps[0].markers[2].pinned);
    assert_eq!(
        loaded
            .maps
            .iter()
            .map(|m| m.layout_prepared)
            .collect::<Vec<_>>(),
        [true, false, true, false, false, false]
    );
    let before = Layout::capture(&loaded.maps);
    let mut changed = source.clone();
    loaded.maps[5].title = "Renamed".into();
    before
        .apply(&Layout::capture(&loaded.maps), &mut changed)
        .unwrap();
    let mut expected = source;
    expected["areas"][4]["name"] = json!("Renamed");
    assert_eq!(changed, expected);
}

#[test]
fn preparing_a_stack_and_undoing_it_retains_the_one_time_flag_after_restart() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let source = json!({
        "areas":[{"id":"f","anchor":{"x":34,"y":-23},"vendor":123},{"id":"other"}],
        "notes":[{"id":"a","areaId":"f","x":25,"y":12},{"id":"b","areaId":"f","x":25,"y":12}]
    });
    fs::write(&path, source.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let board = &mut opened.file.board;
    let maps = &mut opened.file.maps;
    assert!(board.prepare_folder(maps, 1).unwrap());
    assert_ne!(maps[1].scene.nodes[0].pos, maps[1].scene.nodes[1].pos);
    opened.store.save(&Layout::capture(maps)).unwrap();
    board.history(maps, false).unwrap();
    let layout = Layout::capture(maps);
    assert!(opened.store.changed(&layout));
    opened.store.save(&layout).unwrap();
    let mut expected = source;
    expected["areas"][0]["folderLayoutVersion"] = json!(1);
    assert_eq!(read(&path), expected);
    let mut again = Store::open(&path, None).unwrap().file;
    assert!(!again.board.prepare_folder(&mut again.maps, 1).unwrap());
    assert_eq!(again.maps[1].scene.nodes[1].pos, p(25., 12.));
}

#[test]
fn old_contours_keep_their_projected_centres_after_recovery_and_reordering_inside() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.json");
    let source = json!({
        "areas":[
            {"id":"outer","anchor":{"extension":42}},
            {"id":"inner","parentId":"outer","name":"Folder"},
            {"id":"child","parentId":"inner","name":"A","anchor":{"x":2,"y":3,"tag":"ok"}},
            {"id":"fixed","parentId":"inner","pinned":true,"anchor":{"x":240,"y":-50}},
            {"id":"untouched","vendor":[1,2]}
        ],
        "notes":[
            {"id":"one","areaId":"inner","x":2000,"y":400,"vendor":true},
            {"id":"two","areaId":"inner","x":2000,"y":400},
            {"id":"held","areaId":"child","x":-6.75,"y":1,"body":[]}
        ]
    });
    fs::write(&path, source.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let maps = &mut opened.file.maps;
    let outer = maps[0].markers[0].pos;
    let inner = maps[1].markers[0].pos;
    assert!(opened.file.board.prepare_folder(maps, 2).unwrap());
    assert!(
        opened
            .file
            .board
            .arrange_folder(maps, 2, Mode::Arrange)
            .unwrap()
    );
    let after = Layout::capture(maps);
    assert_ne!(maps[2].markers[0].pos, p(2., 3.));
    assert_eq!(maps[2].markers[1].pos, p(240., -50.));
    assert_eq!(opened.store.checkpoint(&after).unwrap(), Checkpoint::Staged);
    drop(opened);
    assert_eq!(read(&path), source);

    let mut recovered = Store::open(&path, None).unwrap();
    assert!(recovered.store.recovered());
    let maps = &recovered.file.maps;
    assert_eq!(maps[0].markers[0].pos, outer);
    assert_eq!(maps[1].markers[0].pos, inner);
    assert!(after == Layout::capture(maps));
    recovered.store.flush(&after).unwrap();
    let saved = read(&path);
    assert_eq!(saved["areas"][0]["anchor"]["extension"], 42);
    assert_eq!(saved["areas"][1]["folderLayoutVersion"], 1);
    assert_eq!(saved["areas"][2]["anchor"]["tag"], "ok");
    assert_eq!(saved["areas"][3], source["areas"][3]);
    assert_eq!(saved["areas"][4], source["areas"][4]);
    assert_eq!(saved["notes"][0]["vendor"], true);
    assert_eq!(saved["notes"][2], source["notes"][2]);
    let again = Store::open(&path, None).unwrap();
    assert!(after == Layout::capture(&again.file.maps));
}

#[test]
fn moving_a_pinned_child_and_undoing_preserves_both_folder_versions() {
    let source = json!({
        "areas":[
            {"id":"a","name":"A","anchor":{"x":20,"y":12}},
            {"id":"b","name":"B","anchor":{"x":200,"y":18}},
            {"id":"child","parentId":"a","pinned":true,"folderLayoutVersion":1,
                "anchor":{"x":42,"y":8,"custom":"keep"}}
        ],
        "notes":[]
    });
    let mut file = legacy_workspace::read(&source.to_string()).unwrap();
    let before = Layout::capture(&file.maps);
    file.board
        .move_batch(&mut file.maps, 0, &[], &[3], 2)
        .unwrap();
    let mut saved = source.clone();
    before
        .apply(&Layout::capture(&file.maps), &mut saved)
        .unwrap();
    assert_eq!(saved["areas"][2]["parentId"], "b");
    assert_eq!(saved["areas"][2]["anchor"]["custom"], "keep");
    assert!(saved["areas"][1].get("folderLayoutVersion").is_none());
    let reopened = legacy_workspace::read(&saved.to_string()).unwrap();
    assert!(reopened.maps[2].markers[0].pinned);
    assert!(reopened.maps[3].layout_prepared);
    file.board.history(&mut file.maps, false).unwrap();
    assert!(before == Layout::capture(&file.maps));
}
