//! Directed note links, derived tag edges, and their different lifetime rules.
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use videron_map::{
    board::{Command, DropAt},
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

fn project() -> Value {
    json!({
        "version":3,"active":"main","spaces":{
            "main":{"areas":[{"id":"f","name":"Folder"}],"notes":[
                {"id":"a","title":"A","body":[],"links":[],"tags":["#План","ПЛАН"],"x":91,"y":12,"custom":[0,1]},
                {"id":"b","title":"B","body":[],"links":[],"tags":["план"]},
                {"id":"c","areaId":"f","type":"quick","title":"C","body":[],"tags":[],"links":[]},
                {"id":"d","type":"data","dataText":"1,2"}
            ]},
            "outside":{"areas":[],"notes":[{"id":"e","links":[],"tags":["план"]}]}
        }
    })
}

#[test]
fn direction_and_graph_survive_edits_transfers_and_undo_without_moving_notes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("test.json");
    fs::write(&path, project().to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    let layout = Layout::capture(maps);
    assert_eq!(store.public_tags("a"), ["план"]);
    assert_eq!(
        store
            .public_notes()
            .map(|n| n["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["a", "b", "c", "d"]
    );
    assert!(store.public_note("e").is_none());
    assert!(store.set_link("a", "e", true).is_err());
    assert!(store.set_link("a", "a", true).is_err());
    assert!(!store.set_link("a", "b", false).unwrap());
    assert!(!store.changed(&layout));
    assert!(!maps[0].scene.links[0].manual);
    assert!(store.set_link("a", "b", true).unwrap());
    assert!(!store.set_link("a", "b", true).unwrap());
    store.refresh_connections(board, maps).unwrap();
    board.record_link("a", "b", 0, true);
    assert!(layout == Layout::capture(maps));
    assert!(maps[0].scene.links[0].manual);
    assert_eq!(store.public_links("b").count(), 0);
    // Both directions are kept in storage even though the map draws one line.
    store.set_link("b", "a", true).unwrap();
    store.refresh_connections(board, maps).unwrap();
    assert_eq!(maps[0].scene.links.len(), 1);
    store.set_link("b", "a", false).unwrap();
    store
        .edit_note(
            "a",
            "Edited",
            &[json!({"type":"paragraph","runs":[{"text":"#План"}]})],
        )
        .unwrap();
    board.history_with_store(maps, false, store).unwrap();
    assert_eq!(store.public_links("a").count(), 0);
    assert_eq!(store.public_note("a").unwrap()["title"], "Edited");
    assert!(!maps[0].scene.links[0].manual);
    board.history_with_store(maps, true, store).unwrap();
    assert!(maps[0].scene.links[0].manual);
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
    assert_eq!(maps[0].outgoing.len(), 0);
    assert_eq!(maps[1].outgoing[0].to, "b");
    store.set_link("a", "c", true).unwrap();
    store.refresh_connections(board, maps).unwrap();
    assert_eq!(maps[1].scene.links.len(), 1);
    board.history_with_store(maps, false, store).unwrap();
    assert_eq!(maps[0].outgoing[0].to, "c");
    assert!(layout == Layout::capture(maps));
    board.history_with_store(maps, false, store).unwrap();
    assert!(!maps[0].scene.links[0].manual);
    assert_eq!(store.public_links("a").collect::<Vec<_>>(), ["c"]);
    store.edit_note("a", "Edited", &[]).unwrap();
    store.refresh_connections(board, maps).unwrap();
    assert!(maps[0].scene.links.is_empty());
    store.flush(&layout).unwrap();
    let saved = Store::open(&path, None).unwrap();
    assert_eq!(saved.file.maps[0].outgoing[0].to, "c");
    assert!(saved.file.maps[0].scene.links.is_empty());
    assert_eq!(
        saved.store.public_note("a").unwrap()["custom"],
        json!([0, 1])
    );
}

#[test]
fn checkpoint_preserves_link_only_edits_and_combined_body_changes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("test.json");
    fs::write(&path, project().to_string()).unwrap();
    let mut open = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&open.file.maps);
    open.store.set_link("a", "b", true).unwrap();
    open.store.set_link("d", "a", true).unwrap();
    open.store
        .edit_note(
            "a",
            "#Задачи",
            &[json!({"type":"paragraph","runs":[{"text":"#тест"}]})],
        )
        .unwrap();
    assert_eq!(open.store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    drop(open);
    let mut restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    assert_eq!(restored.store.public_links("a").collect::<Vec<_>>(), ["b"]);
    assert_eq!(restored.store.public_tags("a"), ["задачи", "тест"]);
    assert_eq!(restored.store.public_links("d").collect::<Vec<_>>(), ["a"]);
    assert!(
        restored
            .store
            .public_note("d")
            .unwrap()
            .get("title")
            .is_none()
    );
    restored.store.flush(&layout).unwrap();
    restored.store.set_link("a", "b", false).unwrap();
    restored.store.checkpoint(&layout).unwrap();
    drop(restored);
    let restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    assert_eq!(restored.store.public_links("a").count(), 0);
    assert_eq!(restored.store.public_links("d").count(), 1);
}

#[test]
fn protected_link_changes_only_the_wrapper_and_never_publish_the_tag() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("test.json");
    fs::write(&path, project().to_string()).unwrap();
    let open = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&open.file.maps);
    let pw = "test credentials 2026";
    let mut open = open.store.protect_note("a", pw, &layout).unwrap();
    let raw = || {
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap()["spaces"]["main"]["notes"][0].clone()
    };
    let original = raw();
    assert!(open.store.public_note("a").is_none());
    assert_eq!(open.store.public_notes().count(), 3);
    assert!(open.store.public_tags("a").is_empty());
    open.store.set_link("a", "c", true).unwrap();
    open.store.set_link("c", "a", true).unwrap();
    open.store.checkpoint(&layout).unwrap();
    drop(open);
    let mut restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    assert!(restored.file.maps[0].scene.links.is_empty());
    assert_eq!(restored.file.maps[0].outgoing[0].to, "c");
    assert_eq!(restored.file.maps[1].outgoing[0].to, "a");
    restored.store.flush(&layout).unwrap();
    assert_eq!(raw()["sealed"], original["sealed"]);
    let mut unlocked = restored.store.unlock("a", pw).unwrap();
    assert_eq!(unlocked.editor_note().unwrap()["links"], json!(["c"]));
    restored
        .store
        .edit_private_note(&mut unlocked, "#Private", &[])
        .unwrap();
    restored.store.set_link("a", "b", true).unwrap();
    restored.store.checkpoint(&layout).unwrap();
    drop(restored);
    let mut restored = Store::open(&path, None).unwrap();
    assert_eq!(
        restored.store.public_links("a").collect::<Vec<_>>(),
        ["c", "b"]
    );
    assert!(restored.store.public_tags("a").is_empty());
    assert_eq!(
        restored
            .store
            .unlock("a", pw)
            .unwrap()
            .editor_note()
            .unwrap()["title"],
        "#Private"
    );
    restored.store.flush(&layout).unwrap();
    assert!(!raw().to_string().contains("Private"));
}

#[test]
fn editor_invalidates_only_its_directed_pair_in_both_map_histories() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("test.json");
    fs::write(&path, project().to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    for (from, to, page) in [("a", "c", 0), ("c", "a", 1)] {
        store.set_link(from, to, true).unwrap();
        store.refresh_connections(board, maps).unwrap();
        board.record_link(from, to, page, true);
    }
    let outcome = board.history_with_store(maps, false, store).unwrap();
    assert_eq!(outcome.page, 1);
    assert!(board.can_undo() && board.can_redo());
    store.set_link("c", "a", true).unwrap();
    board.forget_link("c", "a");
    assert!(board.can_undo() && !board.can_redo());
    let outcome = board.history_with_store(maps, false, store).unwrap();
    assert_eq!(outcome.page, 0);
    assert_eq!(maps[1].outgoing[0].to, "a");
    assert!(maps[0].outgoing.is_empty());
    board.history_with_store(maps, true, store).unwrap();
    assert_eq!(maps[0].outgoing[0].to, "c");
    board.forget_link("a", "c");
    assert!(!board.can_undo());
}

#[test]
fn stale_map_undo_does_not_overwrite_an_editor_removal() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("test.json");
    fs::write(&path, project().to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
    store.set_link("a", "b", true).unwrap();
    board.record_link("a", "b", 0, true);
    store.set_link("a", "b", false).unwrap();
    store.set_link("a", "d", true).unwrap();
    assert!(board.history_with_store(maps, false, store).is_err());
    assert_eq!(store.public_links("a").collect::<Vec<_>>(), ["d"]);
    assert!(!board.can_redo());
}

#[test]
fn removing_a_link_in_a_read_only_preview_can_be_undone_and_redone() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("test.json");
    fs::write(&path, project().to_string()).unwrap();
    let mut f = Store::open(&path, None).unwrap();
    let (store, board, maps) = (&mut f.store, &mut f.file.board, &mut f.file.maps);
    store.set_link("c", "a", true).unwrap();
    store.set_link("c", "a", false).unwrap();
    store.refresh_connections(board, maps).unwrap();
    board.record_link("c", "a", 1, false);
    board.history_with_store(maps, false, store).unwrap();
    assert_eq!(store.public_links("c").collect::<Vec<_>>(), ["a"]);
    board.history_with_store(maps, true, store).unwrap();
    assert_eq!(store.public_links("c").count(), 0);
}
