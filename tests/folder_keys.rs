//! Keyboard moves use the same validated, atomic layout history as pointer drops.
use serde_json::json;
use videron_map::{
    board::{Command, MapItem},
    folders::FolderMap,
    p,
    save_layout::Layout,
    storage::{OpenFile, Store},
};

fn project() -> (tempfile::TempDir, OpenFile) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let space = json!({
        "areas":[
            {"id":"desk","name":"Работы"},
            {"id":"child","name":"Планы","parentId":"desk","anchor":{"x":200,"y":80}},
            {"id":"grid","name":"Сетка","grid":{"cols":2,"rows":2,"spacing":100,"x":90,"y":60}}
        ],
        "notes":[
            {"id":"a","areaId":"desk","x":10,"y":20,"title":"A","mapGroupId":"pair","links":["b"]},
            {"id":"b","areaId":"desk","x":100,"y":20,"title":"B","links":["a"]},
            {"id":"c","areaId":"grid","x":0,"y":0,"slot":1,"title":"C"}
        ],
        "mapInk":[{"id":"stroke","areaId":"desk","mapGroupId":"pair","type":"rect","x":-20,"y":0,"w":60,"h":50}]
    });
    let library = json!({"version":3,"active":"main","spaces":{"main":space}});
    std::fs::write(&path, library.to_string()).unwrap();
    (dir, Store::open(&path, None).unwrap())
}

fn page(maps: &[FolderMap], id: &str) -> usize {
    maps.iter().position(|m| m.id == id).unwrap()
}

#[test]
fn folder_keys_group_and_marker_share_one_history_step() {
    let (_dir, mut file) = project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    let desk = page(maps, "desk");
    let child = page(maps, "child");
    let art = maps[desk].ink[0].id;
    let before = Layout::capture(maps);
    let at = maps[desk].ink[0].origin;
    let marker = maps[desk].markers[0].pos;
    let positions = maps[desk]
        .scene
        .nodes
        .iter()
        .map(|n| n.pos)
        .collect::<Vec<_>>();
    let delta = p(8., -30.);
    board
        .run(
            maps,
            desk,
            Command::Nudge(vec![MapItem::Ink(art), MapItem::Folder(child)], delta),
        )
        .unwrap();
    let moved = Layout::capture(maps);
    let map = &maps[desk];
    assert_eq!(map.ink[0].origin, at + delta);
    assert_eq!(map.markers[0].pos, marker + delta);
    for (node, start) in map.scene.nodes.iter().zip(positions) {
        assert_eq!(node.pos, if node.id == "a" { start + delta } else { start });
        assert!(!node.selected);
    }
    assert!(map.selected_ink.is_empty());
    assert_eq!(map.scene.links.len(), 1);
    assert!(map.scene.links[0].manual);
    board.history(maps, false).unwrap();
    assert!(Layout::capture(maps) == before);
    assert!(!board.can_undo());
    board.history(maps, true).unwrap();
    assert!(Layout::capture(maps) == moved);
}

#[test]
fn folder_keys_stale_selection_and_seated_notes_do_not_move() {
    let (_dir, mut file) = project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    let desk = page(maps, "desk");
    let grid = maps.iter().position(|map| !map.grids.is_empty()).unwrap();
    let before = Layout::capture(maps);
    for (src, targets) in [
        (desk, vec![MapItem::Note("a".into()), MapItem::Folder(grid)]),
        (desk, vec![MapItem::Note("c".into())]),
        (desk, vec![MapItem::Ink(u64::MAX)]),
        (grid, vec![MapItem::Note("c".into())]),
    ] {
        assert!(
            board
                .run(maps, src, Command::Nudge(targets, p(8., 0.)))
                .is_err()
        );
        assert!(Layout::capture(maps) == before);
        assert!(!board.can_undo());
    }
}
