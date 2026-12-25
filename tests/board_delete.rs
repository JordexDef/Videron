//! Cross-folder deletion is a single store-backed map transaction.
use serde_json::{Value, json};
use std::fs;
use tempfile::{TempDir, tempdir};
use videron_map::{
    board::{Command, DropAt},
    save_layout::Layout,
    storage::{OpenFile, Store},
};

fn open(space: Value) -> (TempDir, OpenFile) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let doc = json!({"version":3,"active":"main","spaces":{"main":space,
        "other":{"areas":[],"notes":[{"id":"a","title":"Other workspace"}]}
    }});
    fs::write(&path, doc.to_string()).unwrap();
    let opened = Store::open(&path, None).unwrap();
    (dir, opened)
}

fn fixture() -> Value {
    json!({
        "areas":[
            {"id":"top","name":"Folder"},
            {"id":"nested","name":"Nested","parentId":"top"},
            {"id":"g","name":"Flow","parentId":"nested","color":"#55bd54",
             "grid":{"cols":2,"rows":2,"spacing":64,"x":17,"y":31,"stages":["A","B"]}}
        ],
        "notes":[
            {"id":"a","title":"Image","x":28,"y":-80,"pinned":true,"mapGroupId":"trio","links":["d","x"],"tags":["tag"],
             "body":[{"type":"image","src":"data:image/png;base64,AJMR","opaque":[1,2]}]},
            {"id":"x","areaId":"g","slot":3,"title":"Canvas","type":"canvas","links":["a","k"],
             "board":{"version":2,"elements":[{"type":"text","text":"sketch"}]}},
            {"id":"b","mapGroupId":"trio","title":"B","tags":["tag"]},
            {"id":"c","mapGroupId":"trio","title":"C"},
            {"id":"d","mapGroupId":"pair","title":"D"},
            {"id":"e","mapGroupId":"pair","title":"E"},
            {"id":"y","areaId":"g","slot":1,"title":"Other seat"},
            {"id":"k","mapGroupId":"drawn","title":"K"},
            {"id":"z","title":"Survivor","links":["x","c","a","k","d"],"body":[]}
        ],
        "mapInk":[{"id":"frame","mapGroupId":"drawn","type":"rect","x":-8,"y":91,"w":300,"h":50}]
    })
}

#[test]
fn one_step_across_folders_restores_positions_links_groups_slots_and_attachments_after_save() {
    let (_dir, mut f) = open(fixture());
    let (store, board, maps) = (&mut f.store, &mut f.file.board, &mut f.file.maps);
    let initial = Layout::capture(maps);
    let old_out = maps[0].outgoing.clone();
    let old_links = maps[0].scene.links.clone();
    let order = maps[0]
        .scene
        .nodes
        .iter()
        .map(|n| n.id.clone())
        .collect::<Vec<_>>();
    let colors = maps[2].scene.nodes[0].color;
    let ids = ["k", "x", "a", "d"].map(String::from);
    assert_eq!(maps[0].frames.len(), 3);
    assert_eq!(maps[1].markers[0].count, 2);
    let deleted = board.delete_notes(maps, 2, &ids, store).unwrap();
    assert_eq!(deleted.page, 2);
    assert_eq!(board.revision(), 1);
    assert_eq!(board.history_deleted_ids(false), Some(ids.as_slice()));
    assert_eq!(maps[0].frames.len(), 1);
    assert_eq!(maps[0].frames[0].members, ["b", "c"]);
    assert_eq!(maps[0].ink.len(), 1);
    assert_eq!(maps[1].markers[0].count, 1);
    assert_eq!(maps[2].grids[0].slots[3], None);
    assert_eq!(maps[2].grids[0].slots[1].as_deref(), Some("y"));
    assert!(maps[0].outgoing.is_empty());
    assert_eq!(store.public_links("z").collect::<Vec<_>>(), ["c"]);
    assert!(store.public_note("a").is_none());
    assert!(store.edit_note("a", "stale", &[]).is_err());
    store.flush(&Layout::capture(maps)).unwrap();
    let reopened = Store::open(store.path(), None).unwrap();
    assert_eq!(reopened.file.maps[0].frames.len(), 1);
    assert_eq!(reopened.file.maps[1].markers[0].count, 1);
    assert_eq!(reopened.file.maps[2].grids[0].slots[3], None);
    assert!(reopened.store.public_note("a").is_none());

    // Undo must patch the live survivor instead of restoring its old body.
    store.edit_note("z", "Still edited", &[]).unwrap();
    store.set_link("z", "y", true).unwrap();
    let result = board.history_with_store(maps, false, store).unwrap();
    assert_eq!(result.page, 2);
    assert_eq!(board.history_deleted_ids(true), Some(ids.as_slice()));
    assert!(!board.can_undo());
    assert_eq!(board.revision(), 2);
    assert!(Layout::capture(maps) == initial);
    assert_eq!(
        maps[0]
            .scene
            .nodes
            .iter()
            .map(|n| n.id.clone())
            .collect::<Vec<_>>(),
        order
    );
    assert_eq!(maps[0].scene.count(), 3);
    assert_eq!(maps[2].scene.count(), 1);
    assert_eq!(maps[2].scene.nodes[0].color, colors);
    assert_eq!(maps[1].markers[0].count, 2);
    assert_eq!(maps[0].scene.links, old_links);
    assert_eq!(maps[0].outgoing[..old_out.len()], old_out);
    assert_eq!(maps[0].outgoing.last().unwrap().to, "y");
    assert_eq!(
        store.public_links("z").collect::<Vec<_>>(),
        ["x", "c", "a", "k", "d", "y"]
    );
    assert_eq!(store.public_note("z").unwrap()["title"], "Still edited");
    store.flush(&initial).unwrap();
    let restored = Store::open(store.path(), None).unwrap();
    assert!(Layout::capture(&restored.file.maps) == initial);
    assert_eq!(
        restored.store.public_note("a").unwrap(),
        &fixture()["notes"][0]
    );
    assert_eq!(
        restored.store.public_note("x").unwrap(),
        &fixture()["notes"][1]
    );
    let raw: Value = serde_json::from_slice(&fs::read(store.path()).unwrap()).unwrap();
    assert_eq!(
        raw["spaces"]["other"]["notes"][0]["title"],
        "Other workspace"
    );

    board.history_with_store(maps, true, store).unwrap();
    assert_eq!(board.revision(), 3);
    assert_eq!(store.public_links("z").collect::<Vec<_>>(), ["c", "y"]);
    assert_eq!(maps[2].grids[0].slots[3], None);
    assert_eq!(maps[0].frames.len(), 1);
}

#[test]
fn invalid_selection_or_a_busy_destination_never_changes_part_of_the_batch() {
    let (_dir, mut f) = open(fixture());
    let (store, board, maps) = (&mut f.store, &mut f.file.board, &mut f.file.maps);
    let start = Layout::capture(maps);
    for ids in [
        vec![],
        vec!["a".into(), "missing".into()],
        vec!["x".into(), "x".into()],
    ] {
        assert!(board.delete_notes(maps, 0, &ids, store).is_err());
    }
    assert!(Layout::capture(maps) == start);
    assert!(!board.can_undo());
    assert!(!store.changed(&start));
    let ids = ["a", "x"].map(String::from);
    board.delete_notes(maps, 0, &ids, store).unwrap();
    assert!(board.history(maps, false).is_err());
    assert!(board.can_undo());
    let grid = &mut maps[2].grids[0];
    grid.slots.swap(1, 3);
    let raced = Layout::capture(maps);
    assert!(board.history_with_store(maps, false, store).is_err());
    assert!(Layout::capture(maps) == raced);
    assert!(store.public_note("a").is_none());
    assert_eq!(store.public_links("z").collect::<Vec<_>>(), ["c", "k", "d"]);
    assert_eq!(board.revision(), 1);
    assert!(board.can_undo() && !board.can_redo());
    maps[2].grids[0].slots.swap(1, 3);
    maps[2].grids[0].center.x += 120.;
    assert!(board.history_with_store(maps, false, store).is_err());
    maps[2].grids[0].center.x -= 120.;
    // Both folders still have a direct parent, but form a cycle.
    let parent = maps[0].markers.pop().unwrap();
    maps[2].markers.push(parent);
    assert!(board.history_with_store(maps, false, store).is_err());
    let parent = maps[2].markers.pop().unwrap();
    maps[0].markers.push(parent);
    board.history_with_store(maps, false, store).unwrap();
    assert!(Layout::capture(maps) == start);
    maps[0].scene.nodes[0].pos.x += 22.;
    assert!(board.history_with_store(maps, true, store).is_err());
    assert!(store.public_note("x").is_some());
    assert_eq!(board.revision(), 2);
}

#[test]
fn deleting_the_last_notes_and_undoing_an_earlier_transfer_are_independent() {
    let (_dir, mut f) = open(json!({"areas":[{"id":"folder"}],
        "notes":[{"id":"a","title":"Old","body":[]},{"id":"b","title":"B","links":["a"]}]}));
    let (store, board, maps) = (&mut f.store, &mut f.file.board, &mut f.file.maps);
    let initial = Layout::capture(maps);
    store.edit_note("a", "Changed before Delete", &[]).unwrap();
    maps[0].scene.nodes[0].selected = true;
    board
        .run(
            maps,
            0,
            Command::Move {
                target: DropAt::Folder(1),
                leader: Some("a".into()),
            },
        )
        .unwrap();
    let moved = Layout::capture(maps);
    let ids = ["b", "a"].map(String::from);
    board.delete_notes(maps, 1, &ids, store).unwrap();
    store.flush(&Layout::capture(maps)).unwrap();
    assert_eq!(
        Store::open(store.path(), None)
            .unwrap()
            .store
            .public_notes()
            .count(),
        0
    );
    board.history_with_store(maps, false, store).unwrap();
    assert!(Layout::capture(maps) == moved);
    assert_eq!(maps[1].scene.nodes[0].title, "Changed before Delete");
    assert_eq!(maps[0].outgoing[0].to, "a");
    assert_eq!(board.history_deleted_ids(false), None);
    board.history_with_store(maps, false, store).unwrap();
    assert!(Layout::capture(maps) == initial);
    assert_eq!(maps[0].scene.links.len(), 1);
    board.history_with_store(maps, true, store).unwrap();
    board.history_with_store(maps, true, store).unwrap();
    assert_eq!(store.public_notes().count(), 0);
}

#[test]
fn scattered_deletion_keeps_paint_order_and_rebuilds_large_tag_rings() {
    let notes = (0..2000)
        .map(|i| json!({"id":i.to_string(),"tags":["shared"]}))
        .collect::<Vec<_>>();
    let (_dir, mut f) = open(json!({"areas":[],"notes":notes}));
    let (store, board, maps) = (&mut f.store, &mut f.file.board, &mut f.file.maps);
    let ids = (0..2000)
        .rev()
        .step_by(2)
        .map(|i| i.to_string())
        .collect::<Vec<_>>();
    board.delete_notes(maps, 0, &ids, store).unwrap();
    assert_eq!(maps[0].scene.links.len(), 1000);
    assert_eq!(maps[0].scene.nodes[12].id, "24");
    board.history_with_store(maps, false, store).unwrap();
    assert_eq!(maps[0].scene.links.len(), 2000);
    for (i, n) in maps[0].scene.nodes.iter().enumerate() {
        assert_eq!(n.id, i.to_string());
        assert_eq!(n.selected, i % 2 == 1);
    }
}

#[test]
fn nested_batches_preserve_link_order_latest_edits_and_ignore_other_spaces() {
    let (_dir, mut file) = open(json!({
        "areas":[], "notes":[
            {"id":"a", "title":"One", "body":[], "links":["b"]},
            {"id":"b", "title":"Two", "body":[], "links":["a"]},
            {"id":"c", "title":"Three", "body":[], "links":["b","d","a"]},
            {"id":"d", "title":"Four", "body":[], "links":["b","a"]}
        ]
    }));
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    store.edit_note("a", "One amended", &[]).unwrap();
    board.delete_notes(maps, 0, &["a".into()], store).unwrap();
    assert!(store.edit_note("a", "Invalid", &[]).is_err());
    assert!(store.set_link("c", "a", true).is_err());
    assert!(store.save(&initial).is_err());
    board
        .delete_notes(maps, 0, &["b".into(), "d".into()], store)
        .unwrap();
    assert_eq!(store.public_links("c").count(), 0);
    assert_eq!(store.current_space().notes, 1);
    assert_eq!(
        store
            .catalog()
            .iter()
            .find(|space| space.id == "other")
            .unwrap()
            .notes,
        1
    );
    store.rename("c", None, "Updated while missing").unwrap();
    store.flush(&Layout::capture(maps)).unwrap();
    board.history_with_store(maps, false, store).unwrap();
    assert_eq!(store.public_links("c").collect::<Vec<_>>(), ["b", "d"]);
    board.history_with_store(maps, false, store).unwrap();
    assert_eq!(store.public_links("c").collect::<Vec<_>>(), ["b", "d", "a"]);
    assert_eq!(store.public_links("d").collect::<Vec<_>>(), ["b", "a"]);
    assert_eq!(store.public_title("c"), Some("Updated while missing"));
    assert_eq!(store.public_title("a"), Some("One amended"));
    assert_eq!(store.current_space().notes, 4);
    store.flush(&initial).unwrap();
    let raw: Value = serde_json::from_slice(&fs::read(store.path()).unwrap()).unwrap();
    assert_eq!(
        raw["spaces"]["other"]["notes"][0]["title"],
        "Other workspace"
    );
}

#[test]
fn a_missing_node_in_an_unrelated_layout_cannot_authorize_deletion() {
    let (_dir, mut file) = open(fixture());
    let before = fs::read(file.store.path()).unwrap();
    file.file.maps[0].scene.nodes.pop().unwrap();
    let damaged = Layout::capture(&file.file.maps);
    assert!(file.store.save(&damaged).is_err());
    assert_eq!(fs::read(file.store.path()).unwrap(), before);
}

#[test]
fn independent_deletion_restores_to_surviving_parent_without_a_dangling_link() {
    use videron_map::board::{Board, parent};

    let (_dir, mut file) = open(json!({
        "areas":[{"id":"parent"},{"id":"child","parentId":"parent"}],
        "notes":[
            {"id":"source","areaId":"child","title":"Secret draft","body":[],
                "links":["target","live"],"pinned":true,"x":33,"y":44},
            {"id":"target","title":"Other","links":["source"]},
            {"id":"live","body":[],"links":["target","source"]}
        ]
    }));
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let mut other = Board::default();
    board
        .delete_notes(maps, 2, &["source".into()], store)
        .unwrap();
    // Independent edits are intentionally outside the history under test.
    other
        .delete_notes(maps, 0, &["target".into()], store)
        .unwrap();
    Board::default().run(maps, 1, Command::Unpack(2)).unwrap();
    store.edit_note("live", "Newer survivor", &[]).unwrap();
    store.flush(&Layout::capture(maps)).unwrap();

    let result = board.history_with_store(maps, false, store).unwrap();
    assert_eq!(result.page, 1);
    assert_eq!(parent(maps, 2), None);
    assert!(maps[2].scene.nodes.is_empty());
    assert_eq!(maps[1].scene.nodes[0].id, "source");
    assert!(maps[1].scene.nodes[0].pinned);
    assert_eq!(maps[1].scene.nodes[0].pos, videron_map::p(33., 44.));
    assert!(store.public_note("target").is_none());
    assert_eq!(store.public_title("live"), Some("Newer survivor"));
    assert_eq!(store.public_links("source").collect::<Vec<_>>(), ["live"]);
    assert_eq!(store.public_links("live").collect::<Vec<_>>(), ["source"]);
    let recovered = Layout::capture(maps);
    store.flush(&recovered).unwrap();
    let opened = Store::open(store.path(), None).unwrap();
    assert_eq!(opened.file.maps.len(), 2);
    assert_eq!(opened.file.maps[1].scene.nodes[0].id, "source");
    assert_eq!(
        opened.store.public_links("source").collect::<Vec<_>>(),
        ["live"]
    );
    assert!(opened.store.public_note("target").is_none());

    board.history_with_store(maps, true, store).unwrap();
    assert!(maps[1].scene.nodes.is_empty());
    board.history_with_store(maps, false, store).unwrap();
    assert!(Layout::capture(maps) == recovered);
    // If the other note is explicitly restored later, both directions
    // survive. The first restore alone cannot bring it back.
    other.history_with_store(maps, false, store).unwrap();
    assert_eq!(
        store.public_links("source").collect::<Vec<_>>(),
        ["target", "live"]
    );
    assert_eq!(store.public_links("target").collect::<Vec<_>>(), ["source"]);
    assert_eq!(
        store.public_links("live").collect::<Vec<_>>(),
        ["target", "source"]
    );
}

#[test]
fn independent_deletion_falls_back_to_root_atomically_with_a_promoted_grid_and_frame() {
    use videron_map::board::{Board, parent};

    let (_dir, mut file) = open(json!({
        "areas":[
            {"id":"outer"},{"id":"inner","parentId":"outer"},
            {"id":"g","parentId":"inner","grid":{"cols":2,"rows":1,"x":50,"y":60}}
        ],
        "notes":[
            {"id":"keep","title":"Root"},
            {"id":"a","areaId":"outer","mapGroupId":"pair"},
            {"id":"b","areaId":"outer","mapGroupId":"pair"},
            {"id":"x","areaId":"g","slot":0},
            {"id":"y","areaId":"g","slot":1}
        ]
    }));
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    board
        .delete_notes(maps, 2, &["x".into(), "a".into(), "b".into()], store)
        .unwrap();
    Board::default()
        .delete_batch(maps, 2, &[], &[2, 1], store)
        .unwrap();
    assert_eq!(parent(maps, 1), None);
    assert_eq!(parent(maps, 2), None);
    maps[0].grids[0].slots.swap(0, 1);
    let busy = Layout::capture(maps);
    assert!(board.history_with_store(maps, false, store).is_err());
    assert!(Layout::capture(maps) == busy);
    assert!(board.can_undo() && !board.can_redo());
    assert_eq!(store.public_notes().count(), 2);
    maps[0].grids[0].slots.swap(0, 1);

    assert_eq!(
        board.history_with_store(maps, false, store).unwrap().page,
        0
    );
    assert_eq!(maps[0].frames[0].members, ["a", "b"]);
    assert_eq!(maps[0].grids[0].slots[0].as_deref(), Some("x"));
    let x = maps[0].scene.nodes.iter().find(|n| n.id == "x").unwrap();
    assert_eq!(x.pos, maps[0].grids[0].position(0));
    let after = Layout::capture(maps);
    board.history_with_store(maps, true, store).unwrap();
    assert_eq!(store.public_notes().count(), 2);
    board.history_with_store(maps, false, store).unwrap();
    assert!(Layout::capture(maps) == after);
    store.flush(&after).unwrap();
    let opened = Store::open(store.path(), None).unwrap();
    assert_eq!(opened.file.maps.len(), 1);
    assert_eq!(opened.file.maps[0].frames[0].members, ["a", "b"]);
    assert_eq!(opened.file.maps[0].grids[0].slots[0].as_deref(), Some("x"));
}

#[test]
fn independent_deletion_on_same_page_omits_the_missing_target_until_its_own_undo() {
    use videron_map::board::Board;

    let (_dir, mut file) = open(json!({
        "areas":[], "notes":[
            {"id":"left","links":["right"]},
            {"id":"right","links":["left"]}
        ]
    }));
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let mut other = Board::default();
    board
        .delete_notes(maps, 0, &["right".into()], store)
        .unwrap();
    other
        .delete_notes(maps, 0, &["left".into()], store)
        .unwrap();
    board.history_with_store(maps, false, store).unwrap();
    assert_eq!(maps[0].scene.nodes.len(), 1);
    assert_eq!(maps[0].scene.nodes[0].id, "right");
    assert_eq!(store.public_links("right").count(), 0);
    other.history_with_store(maps, false, store).unwrap();
    assert_eq!(store.public_links("right").collect::<Vec<_>>(), ["left"]);
    assert_eq!(store.public_links("left").collect::<Vec<_>>(), ["right"]);
    assert_eq!(maps[0].scene.links.len(), 1);
}

#[test]
fn independent_deletion_cannot_reuse_a_folder_slot_or_cover_a_missing_live_node() {
    use videron_map::board::Board;

    let (_dir, mut file) = open(json!({
        "areas":[{"id":"leaf"}],
        "notes":[{"id":"undo","areaId":"leaf"},{"id":"survivor"}]
    }));
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    board
        .delete_notes(maps, 1, &["undo".into()], store)
        .unwrap();
    Board::default().run(maps, 0, Command::Unpack(1)).unwrap();
    maps[1].id = "replacement".into();
    assert!(board.history_with_store(maps, false, store).is_err());
    maps[1].id = "leaf".into();
    let live = maps[0].scene.nodes.pop().unwrap();
    assert!(board.history_with_store(maps, false, store).is_err());
    assert!(store.public_note("undo").is_none());
    assert_eq!(board.revision(), 1);
    maps[0].scene.nodes.push(live);
    board.history_with_store(maps, false, store).unwrap();
    assert_eq!(maps[0].scene.nodes.len(), 2);
}
