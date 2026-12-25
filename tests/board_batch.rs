//! Cross-branch row selections share one layout transaction, including a
//! mixed deletion that also removes links and restores live note records.
use serde_json::json;
use tempfile::{TempDir, tempdir};
use videron_map::{
    board::{Command, parent},
    folders::FolderMap,
    save_layout::Layout,
    storage::{OpenFile, Store},
};

fn project() -> (TempDir, OpenFile) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let space = json!({
        "areas":[
            {"id":"a", "name":"A"},
            {"id":"b", "name":"B", "parentId":"a"},
            {"id":"leaf", "name":"Leaf", "parentId":"b"},
            {"id":"c", "name":"C"},
            {"id":"dest", "name":"Destination"},
            {"id":"grid", "name":"Seats", "parentId":"b",
             "grid":{"cols":2,"rows":2,"spacing":64,"x":17,"y":31,"stages":["A","B"]}}
        ],
        "notes":[
            {"id":"root", "pinned":true, "title":"Root", "links":["desk"]},
            {"id":"anchor", "areaId":"a", "title":"Anchor"},
            {"id":"desk", "areaId":"grid", "slot":3, "title":"Desk"},
            {"id":"other", "areaId":"grid", "slot":1, "title":"Other"},
            {"id":"child", "areaId":"leaf", "title":"Child"},
            {"id":"left","areaId":"c","mapGroupId":"drawn","title":"Left","x":55,"y":-80},
            {"id":"right","areaId":"c","mapGroupId":"drawn","title":"Right","x":155,"y":-80},
            {"id":"dest-note", "areaId":"dest", "title":"Survivor","links":["root","desk","child"],"body":[]}
        ],
        "mapInk":[{"id":"frame","areaId":"c","mapGroupId":"drawn","type":"rect","x":10,"y":-140,"w":300,"h":150}]
    });
    let library = json!({"version":3,"active":"main","spaces":{"main":space}});
    std::fs::write(&path, library.to_string()).unwrap();
    let opened = Store::open(&path, None).unwrap();
    (dir, opened)
}

fn page(maps: &[FolderMap], id: &str) -> usize {
    maps.iter()
        .position(|m| m.scene.nodes.iter().any(|n| n.id == id))
        .unwrap()
}

#[test]
fn parent_and_descendant_travel_once_alongside_independent_groups_and_notes() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    let ids = ["root", "desk", "left", "dest-note"].map(String::from);
    let folders = [2, 1];
    let outcome = board.move_batch(maps, 2, &ids, &folders, 5).unwrap();
    assert_eq!(outcome.page, 5);
    assert_eq!(
        board.history_batch(false),
        Some((ids.as_slice(), folders.as_slice(), false))
    );
    assert_eq!(board.history_deleted_ids(false), None);
    assert_eq!(parent(maps, 1), Some(5));
    assert_eq!(parent(maps, 2), Some(1));
    assert_eq!(parent(maps, 3), Some(2));
    assert_eq!(page(maps, "desk"), 2);
    assert_eq!(maps[2].grids[0].slots[3].as_deref(), Some("desk"));
    for id in ["root", "left", "right", "dest-note"] {
        assert_eq!(page(maps, id), 5);
    }
    assert!(maps[4].ink.is_empty() && maps[4].frames.is_empty());
    assert_eq!(maps[5].frames[0].members, ["left", "right"]);
    assert_eq!(maps[5].ink.len(), 1);
    let moved = Layout::capture(maps);
    store.flush(&moved).unwrap();
    let reopened = Store::open(store.path(), None).unwrap();
    assert_eq!(parent(&reopened.file.maps, 1), Some(5));
    assert_eq!(reopened.file.maps[5].ink.len(), 1);
    let original = board.history(maps, false).unwrap();
    assert_eq!(original.page, 2);
    assert!(!board.can_undo());
    assert_eq!(maps[4].scene.count(), 2);
    assert_eq!(maps[4].selected_ink.len(), 1);
    assert!(Layout::capture(maps) == initial);
    board.history(maps, true).unwrap();
    assert!(Layout::capture(maps) == moved);
    assert_eq!(board.revision(), 3);
}

#[test]
fn move_frees_seats_and_rejects_cycles_missing_rows_and_stale_replay_atomically() {
    let (_dir, mut file) = project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    let ids = ["desk", "root"].map(String::from);
    for dest in [1, 2, 3, 200] {
        assert!(board.move_batch(maps, 0, &ids, &[1], dest).is_err());
    }
    assert!(board.move_batch(maps, 0, &ids, &[0], 5).is_err());
    assert!(
        board
            .move_batch(maps, 0, &["missing".into()], &[1], 5)
            .is_err()
    );
    assert!(
        board
            .move_batch(maps, 0, &["root".into()], &[1], 0)
            .is_err()
    );
    assert!(!board.can_undo());
    assert!(Layout::capture(maps) == initial);

    board.move_batch(maps, 0, &ids, &[], 5).unwrap();
    assert!(maps[2].grids[0].slots[3].is_none());
    assert_eq!(maps[2].grids[0].slots[1].as_deref(), Some("other"));
    assert_eq!(page(maps, "desk"), 5);
    maps[2].grids[0].slots.swap(1, 3);
    let raced = Layout::capture(maps);
    assert!(board.history(maps, false).is_err());
    let conflict = board.undo_conflict().unwrap();
    assert!(Layout::capture(maps) == raced && board.can_undo());
    maps[2].grids[0].slots.swap(1, 3);
    board.history(maps, false).unwrap();
    assert!(!board.skip_stale_undo(conflict));
    assert!(Layout::capture(maps) == initial);
}

#[test]
fn only_an_explicit_skip_exposes_the_action_before_a_stale_transfer() {
    let (_dir, mut file) = project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    board
        .run(maps, 0, Command::Rename(4, "Renamed".into()))
        .unwrap();
    let ids = ["desk", "root"].map(String::from);
    board.move_batch(maps, 0, &ids, &[], 5).unwrap();
    maps[2].grids[0].slots.swap(1, 3);
    let raced = Layout::capture(maps);
    let revision = board.revision();

    assert!(board.history(maps, false).is_err());
    let old_click = board.undo_conflict().unwrap();
    assert!(board.history(maps, false).is_err());
    assert!(!board.skip_stale_undo(old_click));
    let conflict = board.undo_conflict().unwrap();
    assert!(board.skip_stale_undo(conflict));
    assert!(!board.skip_stale_undo(conflict));
    assert_eq!(board.revision(), revision);
    assert!(Layout::capture(maps) == raced);
    assert!(board.can_undo() && !board.can_redo());
    board.history(maps, false).unwrap();
    assert_eq!(maps[4].title, "C");
    assert_eq!(page(maps, "desk"), 5);
    assert_eq!(maps[2].grids[0].slots[3].as_deref(), Some("other"));
    board.history(maps, true).unwrap();
    assert!(Layout::capture(maps) == raced && !board.can_redo());
}

#[test]
fn a_delayed_skip_cannot_drop_a_new_edit() {
    let (_dir, mut file) = project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    board.move_batch(maps, 0, &["desk".into()], &[], 5).unwrap();
    maps[2].grids[0].slots.swap(1, 3);
    assert!(board.history(maps, false).is_err());
    let conflict = board.undo_conflict().unwrap();
    board
        .run(maps, 0, Command::Rename(4, "New".into()))
        .unwrap();
    assert!(!board.skip_stale_undo(conflict));
    board.history(maps, false).unwrap();
    assert_eq!(maps[4].title, "C");
    assert!(board.history(maps, false).is_err());
    assert!(board.skip_stale_undo(board.undo_conflict().unwrap()));
    assert!(board.can_redo());
    board.history(maps, true).unwrap();
    assert_eq!(maps[4].title, "New");
}

#[test]
fn dissolving_two_nested_folders_promotes_contents_but_deletes_no_notes() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    let folders = [1, 2, 4];
    let outcome = board.delete_batch(maps, 2, &[], &folders, store).unwrap();
    assert_eq!(outcome.page, 0);
    assert_eq!(board.history_deleted_ids(false), None);
    assert_eq!(parent(maps, 3), Some(0));
    for id in ["anchor", "desk", "left", "right"] {
        assert_eq!(page(maps, id), 0);
    }
    assert_eq!(maps[0].grids[0].slots[3].as_deref(), Some("desk"));
    assert_eq!(maps[0].frames[0].members, ["left", "right"]);
    assert_eq!(maps[0].ink.len(), 1);
    assert_eq!(maps[0].scene.count(), 0);
    store.flush(&Layout::capture(maps)).unwrap();
    let reopened = Store::open(store.path(), None).unwrap();
    assert_eq!(reopened.store.public_notes().count(), 8);
    assert_eq!(reopened.file.maps.len(), 3);
    assert_eq!(
        reopened.file.maps[0].grids[0].slots[3].as_deref(),
        Some("desk")
    );
    assert_eq!(reopened.file.maps[0].ink.len(), 1);
    assert_eq!(board.history(maps, false).unwrap().page, 2);
    assert_eq!(
        board.history_batch(true),
        Some(([].as_slice(), folders.as_slice(), true))
    );
    assert!(Layout::capture(maps) == initial && !board.can_undo());
}

#[test]
fn mixed_delete_restores_explicit_notes_only_and_preserves_survivor_edits() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    let ids = ["root", "desk", "left"].map(String::from);
    let folders = [1, 2, 4];
    board.delete_batch(maps, 2, &ids, &folders, store).unwrap();
    assert_eq!(board.history_deleted_ids(false), Some(ids.as_slice()));
    assert_eq!(
        board.history_batch(false),
        Some((ids.as_slice(), folders.as_slice(), true))
    );
    assert_eq!(store.public_notes().count(), 5);
    assert_eq!(
        store.public_links("dest-note").collect::<Vec<_>>(),
        ["child"]
    );
    assert_eq!(maps[0].grids[0].slots[3], None);
    assert_eq!(maps[0].frames[0].members, ["right"]);
    assert_eq!(maps[0].ink.len(), 1);
    let deleted = Layout::capture(maps);
    store.flush(&deleted).unwrap();
    let reopened = Store::open(store.path(), None).unwrap();
    assert_eq!(reopened.store.public_notes().count(), 5);
    assert_eq!(reopened.file.maps[0].frames[0].members, ["right"]);
    assert!(board.history(maps, false).is_err());
    assert!(board.undo_conflict().is_none());
    maps[0].grids[0].slots.swap(1, 3);
    assert!(board.history_with_store(maps, false, store).is_err());
    assert_eq!(store.public_notes().count(), 5);
    assert_eq!(board.revision(), 1);
    maps[0].grids[0].slots.swap(1, 3);
    store.edit_note("dest-note", "New title", &[]).unwrap();
    assert_eq!(
        board.history_with_store(maps, false, store).unwrap().page,
        2
    );
    assert!(!board.can_undo());
    assert!(Layout::capture(maps) == initial);
    assert_eq!(
        store.public_links("dest-note").collect::<Vec<_>>(),
        ["root", "desk", "child"]
    );
    assert_eq!(maps[4].scene.count(), 1);
    assert_eq!(maps[2].scene.count(), 1);
    assert_eq!(maps[0].scene.count(), 1);
    assert_eq!(
        store.public_note("dest-note").unwrap()["title"],
        "New title"
    );
    store.flush(&initial).unwrap();
    let reopened = Store::open(store.path(), None).unwrap();
    assert_eq!(reopened.store.public_notes().count(), 8);
    assert!(Layout::capture(&reopened.file.maps) == initial);
    board.history_with_store(maps, true, store).unwrap();
    assert_eq!(store.public_notes().count(), 5);
    assert!(Layout::capture(maps) == deleted);
}

#[test]
fn sparse_note_delete_keeps_the_rows_for_tree_undo_only() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let ids = ["root", "desk"].map(String::from);
    board.delete_batch(maps, 0, &ids, &[], store).unwrap();
    assert_eq!(
        board.history_batch(false),
        Some((ids.as_slice(), [].as_slice(), true))
    );
    board.history_with_store(maps, false, store).unwrap();
    board.delete_notes(maps, 0, &ids, store).unwrap();
    assert_eq!(board.history_batch(false), None);
}

fn note<'a>(maps: &'a [FolderMap], id: &str) -> &'a videron_map::Node {
    maps[page(maps, id)]
        .scene
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap()
}

#[test]
fn pins_span_branches_and_survive_save_without_changing_grids_or_frames() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    let ids = ["root", "anchor", "left", "desk", "child"].map(String::from);
    assert!(board.set_pins(maps, 5, &ids, true).unwrap());
    assert!(!board.set_pins(maps, 5, &ids, true).unwrap());
    assert_eq!(board.revision(), 1);
    assert_eq!(
        board.history_batch(false),
        Some((ids.as_slice(), [].as_slice(), false))
    );
    let pinned = Layout::capture(maps);
    store.flush(&pinned).unwrap();
    let reopened = Store::open(store.path(), None).unwrap();
    let loaded = &reopened.file.maps;
    for id in ["root", "anchor", "left", "child"] {
        assert!(note(loaded, id).pinned);
    }
    assert!(!note(loaded, "right").pinned && !note(loaded, "desk").pinned);
    assert!(loaded[2].scene.seated(note(loaded, "desk")));
    assert_eq!(loaded[4].frames[0].members, ["left", "right"]);
    assert_eq!(board.history(maps, false).unwrap().page, 5);
    assert!(!board.can_undo() && Layout::capture(maps) == initial);
    assert!(!board.set_pins(maps, 5, &["root".into()], true).unwrap());
    assert_eq!(board.history(maps, true).unwrap().page, 5);
    assert!(Layout::capture(maps) == pinned);
    assert!(board.set_pins(maps, 5, &ids, false).unwrap());
    assert!(ids.iter().all(|id| !note(maps, id).pinned));
    board.history(maps, false).unwrap();
    assert!(Layout::capture(maps) == pinned);
}

#[test]
fn releasing_multiple_seats_keeps_manual_pins_and_restores_exact_cells() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let ids = ["desk", "other", "anchor"].map(String::from);
    maps[2].scene.nodes[0].pinned = true;
    maps[2].scene.select_all(true);
    let before = Layout::capture(maps);
    board.auto_or_pin(maps, 2, true);
    assert!(!board.can_undo() && Layout::capture(maps) == before);
    assert!(board.take_out_of_grid(maps, 1, &ids).unwrap());
    assert!(!board.take_out_of_grid(maps, 1, &ids).unwrap());
    assert_eq!(
        board.history_batch(false),
        Some((ids.as_slice(), [].as_slice(), false))
    );
    let after = Layout::capture(maps);
    store.flush(&after).unwrap();
    let reopened = Store::open(store.path(), None).unwrap();
    let loaded = &reopened.file.maps;
    assert!(note(loaded, "desk").pinned && !note(loaded, "other").pinned);
    assert_ne!(note(loaded, "desk").pos, note(loaded, "other").pos);
    for id in ["desk", "other"] {
        let n = note(loaded, id);
        assert_eq!(page(loaded, id), 2);
        assert!(!loaded[2].scene.seated(n));
        assert!(loaded[2].grids[0].nearest(n.pos).is_none());
    }
    maps[2].grids[0].slots[3] = Some("new occupant".into());
    assert!(board.history(maps, false).is_err());
    assert!(board.can_undo() && maps[2].grids[0].slots[1].is_none());
    maps[2].grids[0].slots[3] = None;
    assert_eq!(board.history(maps, false).unwrap().page, 1);
    assert!(Layout::capture(maps) == before && !board.can_undo());
    assert!(maps[2].scene.seated(note(maps, "desk")));
    board.history(maps, true).unwrap();
    assert!(Layout::capture(maps) == after);
}

#[test]
fn stale_pin_change_is_atomic_and_undo_preserves_newer_edits() {
    let (_dir, mut file) = project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    for pair in [["child", "child"], ["anchor", "missing"]] {
        assert!(
            board
                .set_pins(maps, 0, &pair.map(String::from), true)
                .is_err()
        );
    }
    assert!(Layout::capture(maps) == initial && !board.can_undo());
    let ids = ["child", "left"].map(String::from);
    board.set_pins(maps, 0, &ids, true).unwrap();
    maps[4].scene.nodes.swap(0, 1);
    maps[4].scene.nodes[1].title = "Later edit".into();
    maps[4].scene.nodes[1].pinned = false;
    assert!(board.history(maps, false).is_err());
    assert!(note(maps, "child").pinned && board.can_undo());
    maps[4].scene.nodes[1].pinned = true;
    board.history(maps, false).unwrap();
    assert!(!note(maps, "left").pinned && !note(maps, "child").pinned);
    assert_eq!(note(maps, "left").title, "Later edit");
}

#[test]
fn pin_on_locked_note_changes_only_the_public_flag() {
    use videron_map::legacy_workspace::read;
    let mut raw = json!({"areas":[],"notes":[{"id":"locked","sealed":"opaque","x":2,"y":3}]});
    let mut file = read(&raw.to_string()).unwrap();
    let before = Layout::capture(&file.maps);
    file.board
        .set_pins(&mut file.maps, 0, &["locked".into()], true)
        .unwrap();
    before
        .apply(&Layout::capture(&file.maps), &mut raw)
        .unwrap();
    assert_eq!(
        raw["notes"][0],
        json!({"id":"locked","sealed":"opaque","x":2,"y":3,"pinned":true})
    );
    let reopened = read(&raw.to_string()).unwrap();
    let locked = note(&reopened.maps, "locked");
    assert!(locked.locked && locked.pinned && locked.plain.is_empty());
}

#[test]
fn file_into_grid_across_branches_is_atomic_and_keeps_existing_seats() {
    let (_dir, mut file) = project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    let target = (2, Some(maps[2].grids[0].id));
    let ids = ["root", "desk", "anchor"].map(String::from);
    let result = board
        .move_batch_to(maps, 0, &ids, &[], target, false)
        .unwrap();
    assert_eq!((result.page, result.grid), target);
    let grid = &maps[2].grids[0];
    for (i, id) in ["root", "other", "anchor", "desk"].iter().enumerate() {
        assert_eq!(grid.slots[i].as_deref(), Some(*id));
        assert_eq!(
            maps[2]
                .scene
                .nodes
                .iter()
                .find(|n| n.id == *id)
                .unwrap()
                .pos,
            grid.position(i)
        );
    }
    let arranged = Layout::capture(maps);
    for overflow in ["child", "left", "missing"] {
        assert!(
            board
                .move_batch_to(maps, 2, &[overflow.into()], &[], target, false)
                .is_err()
        );
    }
    assert!(
        board
            .move_batch_to(maps, 2, &ids, &[], target, false)
            .is_err()
    );
    assert!(Layout::capture(maps) == arranged);
    board.history(maps, false).unwrap();
    assert!(Layout::capture(maps) == initial);
    assert!(!board.can_undo());
    assert!(
        board
            .move_batch_to(maps, 0, &["left".into()], &[], target, false)
            .is_err()
    );
    assert!(
        board
            .move_batch_to(maps, 0, &["root".into()], &[4], target, false)
            .is_err()
    );
    assert!(
        board
            .move_batch_to(maps, 0, &ids, &[], (2, Some(u64::MAX)), false)
            .is_err()
    );
    assert!(Layout::capture(maps) == initial);
    board.history(maps, true).unwrap();
    assert!(Layout::capture(maps) == arranged);
}

#[test]
fn undoing_a_transfer_moves_current_text_and_links_back_to_original_seats() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    let ids = ["desk", "root"].map(String::from);
    board.move_batch(maps, 0, &ids, &[], 5).unwrap();
    store.flush(&Layout::capture(maps)).unwrap();
    let paragraph = json!({"type":"paragraph","runs":[{"bold":true,"text":"Added after moving"}]});
    store
        .edit_note("desk", "Current title", std::slice::from_ref(&paragraph))
        .unwrap();
    board.history_with_store(maps, false, store).unwrap();
    assert!(Layout::capture(maps) == initial);
    store.flush(&Layout::capture(maps)).unwrap();
    let opened = Store::open(store.path(), None).unwrap();
    let desk = opened.store.public_note("desk").unwrap();
    assert_eq!(desk["title"], "Current title");
    assert_eq!(desk["body"][0], paragraph);
    assert_eq!(
        opened.file.maps[2].grids[0].slots[3].as_deref(),
        Some("desk")
    );
    assert_eq!(
        opened.store.public_links("root").collect::<Vec<_>>(),
        ["desk"]
    );
}

fn legacy_parent_project() -> (TempDir, OpenFile) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let space = json!({
        "areas":[
            {"id":"parent","name":"Folder"},
            {"id":"outer","parentId":"parent","grid":{"cols":2,"rows":1,"x":1,"y":1}},
            {"id":"inner","parentId":"outer","grid":{"cols":2,"rows":1,"x":1,"y":201}},
            {"id":"own","parentId":"old","grid":{"cols":1,"rows":1,"x":10,"y":24}},
            {"id":"old","parentId":"inner","name":"Old folder"}
        ],
        "notes":[
            {"id":"stay1","areaId":"outer","slot":0},
            {"id":"stay2","areaId":"inner","slot":1},
            {"id":"in-own","areaId":"own","slot":0},
            {"id":"framed1","areaId":"old","mapGroupId":"pair"},
            {"id":"framed2","areaId":"old","mapGroupId":"pair"},
            {"id":"first","areaId":"old","links":["second"]},
            {"id":"second","areaId":"old","links":["third"]},
            {"id":"third","areaId":"old","pinned":true}
        ]
    });
    let library = json!({"version":3,"active":"main","spaces":{"main":space}});
    std::fs::write(&path, library.to_string()).unwrap();
    (dir, Store::open(&path, None).unwrap())
}

#[test]
fn legacy_parent_grid_is_filled_before_its_ancestor_on_unpack_or_tree_delete() {
    for batch in [false, true] {
        let (_dir, mut file) = legacy_parent_project();
        let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
        let before = Layout::capture(maps);
        assert_eq!(parent(maps, 2), Some(1));
        if batch {
            board.delete_batch(maps, 2, &[], &[2], store).unwrap();
        } else {
            board.run(maps, 1, Command::Unpack(2)).unwrap();
        }
        let folder = &maps[1];
        assert_eq!(folder.grids[1].slots[0].as_deref(), Some("first"));
        assert_eq!(folder.grids[1].slots[1].as_deref(), Some("stay2"));
        assert_eq!(folder.grids[0].slots[0].as_deref(), Some("stay1"));
        assert_eq!(folder.grids[0].slots[1].as_deref(), Some("second"));
        assert_eq!(folder.grids[2].slots[0].as_deref(), Some("in-own"));
        assert_eq!(folder.frames[0].members, ["framed1", "framed2"]);
        assert_eq!(folder.scene.nodes.len(), 8);
        let node = |id: &str| folder.scene.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(node("first").pos, folder.grids[1].position(0));
        assert_eq!(node("second").pos, folder.grids[0].position(1));
        assert!(node("third").pinned);
        assert!(maps[2].scene.nodes.is_empty());
        let promoted = Layout::capture(maps);
        store.flush(&promoted).unwrap();
        let saved = Store::open(store.path(), None).unwrap();
        assert_eq!(saved.file.maps.len(), 2);
        assert_eq!(saved.store.public_note("first").unwrap()["areaId"], "inner");
        assert_eq!(
            saved.store.public_note("second").unwrap()["areaId"],
            "outer"
        );
        assert_eq!(
            saved.store.public_note("third").unwrap()["areaId"],
            "parent"
        );
        assert!(
            saved
                .store
                .public_note("third")
                .unwrap()
                .get("slot")
                .is_none()
        );
        assert_eq!(saved.store.public_notes().count(), 8);
        assert_eq!(
            saved.store.public_links("second").collect::<Vec<_>>(),
            ["third"]
        );
        board.history_with_store(maps, false, store).unwrap();
        assert!(Layout::capture(maps) == before);
        assert!(!board.can_undo());
        store.flush(&before).unwrap();
        let undone = Store::open(store.path(), None).unwrap();
        assert_eq!(undone.store.public_note("first").unwrap()["areaId"], "old");
        board.history_with_store(maps, true, store).unwrap();
        assert!(Layout::capture(maps) == promoted);
    }
}

#[test]
fn legacy_parent_grid_respects_explicit_deletions_in_the_same_batch() {
    let (_dir, mut file) = legacy_parent_project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    board
        .delete_batch(maps, 1, &["first".into(), "stay2".into()], &[2], store)
        .unwrap();
    assert!(store.public_note("first").is_none());
    assert_eq!(maps[1].grids[1].slots[0].as_deref(), Some("second"));
    assert_eq!(maps[1].grids[1].slots[1].as_deref(), Some("third"));
    assert_eq!(maps[1].grids[0].slots[1], None);
    board.history_with_store(maps, false, store).unwrap();
    assert!(Layout::capture(maps) == initial);
    assert_eq!(store.public_notes().count(), 8);
}

#[test]
fn legacy_parent_grid_does_not_claim_a_folder_moved_elsewhere() {
    let (_dir, mut file) = legacy_parent_project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    board.move_batch(maps, 1, &[], &[2], 0).unwrap();
    board.run(maps, 0, Command::Unpack(2)).unwrap();
    assert!(maps[1].grids[1].slots[0].is_none());
    assert_eq!(maps[0].grids.len(), 1);
    assert_eq!(maps[0].grids[0].slots[0].as_deref(), Some("in-own"));
    assert_eq!(page(maps, "first"), 0);
    assert_eq!(page(maps, "second"), 0);
}

#[test]
fn successive_nested_deletions_restore_parents_stage_seats_and_link_order() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let original = Layout::capture(maps);
    let links = |store: &Store| {
        store
            .public_links("dest-note")
            .map(|id| id.to_owned())
            .collect::<Vec<_>>()
    };
    board
        .delete_batch(maps, 2, &["desk".into()], &[2], store)
        .unwrap();
    assert_eq!(parent(maps, 3), Some(1));
    assert_eq!(links(store), ["root", "child"]);
    let intermediate = Layout::capture(maps);
    board
        .delete_batch(maps, 1, &["child".into()], &[1], store)
        .unwrap();
    assert_eq!(parent(maps, 3), Some(0));
    assert_eq!(links(store), ["root"]);
    let dissolved = Layout::capture(maps);
    for i in 0..2 {
        board.history_with_store(maps, false, store).unwrap();
        assert!(Layout::capture(maps) == intermediate);
        assert_eq!(parent(maps, 3), Some(1));
        assert_eq!(links(store), ["root", "child"]);
        board.history_with_store(maps, false, store).unwrap();
        assert_eq!(parent(maps, 2), Some(1));
        assert_eq!(parent(maps, 3), Some(2));
        assert_eq!(links(store), ["root", "desk", "child"]);
        assert_eq!(maps[2].grids[0].stages, ["A", "B"]);
        assert_eq!(maps[2].grids[0].slots[3].as_deref(), Some("desk"));
        assert_eq!(maps[2].grids[0].slots[1].as_deref(), Some("other"));
        assert!(Layout::capture(maps) == original);
        assert!(!board.can_undo());
        if i == 0 {
            board.history_with_store(maps, true, store).unwrap();
            board.history_with_store(maps, true, store).unwrap();
            assert!(Layout::capture(maps) == dissolved);
        }
    }
}

#[test]
fn moving_a_branch_with_a_split_descendant_frame_rejects_drop_and_replay() {
    use videron_map::board::{DropAt, FrameGroup};
    let (_dir, mut file) = project();
    let (board, maps) = (&mut file.file.board, &mut file.file.maps);
    let initial = Layout::capture(maps);
    let move_branch = Command::MoveFolder(1, DropAt::Folder(5));
    // Child page 3 is untouched by a move of its ancestor. A concurrent
    // change left one of its members on a different map.
    maps[3].frames.push(FrameGroup {
        id: 91,
        members: vec!["child".into(), "anchor".into()],
        ink: vec![],
    });
    assert!(board.run(maps, 0, move_branch.clone()).is_err());
    assert!(board.move_batch(maps, 0, &[], &[1], 5).is_err());
    assert_eq!(parent(maps, 1), Some(0));
    assert!(!board.can_undo());
    maps[3].frames.clear();
    board.run(maps, 0, move_branch).unwrap();
    let id = maps[4].frames[0].id;
    maps[3].frames.push(FrameGroup {
        id,
        members: vec!["child".into()],
        ink: vec![],
    });
    assert!(board.history(maps, false).is_err());
    assert_eq!(parent(maps, 1), Some(5));
    assert!(board.can_undo());
    maps[3].frames.clear();
    board.history(maps, false).unwrap();
    assert!(Layout::capture(maps) == initial);
}

#[test]
fn twenty_board_steps_stop_at_the_workspace_and_restart_boundaries() {
    let (_dir, mut file) = project();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    for step in 1..=21 {
        board
            .run(maps, 0, Command::Rename(1, format!("Branch {step}")))
            .unwrap();
    }
    for _ in 0..20 {
        board.history(maps, false).unwrap();
    }
    assert_eq!(maps[1].title, "Branch 1");
    assert!(!board.can_undo());
    board.history(maps, true).unwrap();
    assert_eq!(maps[1].title, "Branch 2");
    store.flush(&Layout::capture(maps)).unwrap();
    let other = store.create_space("Independent").unwrap();
    let same = other.store.switch("main").unwrap();
    let reopened = Store::open(store.path(), None).unwrap();
    assert_eq!(same.file.maps[1].title, "Branch 2");
    assert_eq!(reopened.file.maps[1].title, "Branch 2");
    for open in [other, same, reopened] {
        assert!(!open.file.board.can_undo());
        assert!(!open.file.board.can_redo());
    }
}
