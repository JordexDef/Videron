//! Same synthetic content written/read by the old Go stores and JS client.
//! See fixtures/legacy.md for the source formats and expected geometry.
use videron_map::{
    board::{self, Command, DropAt},
    legacy_workspace, p,
};

const SPACES: [&str; 4] = [
    include_str!("../fixtures/legacy.space"),
    include_str!("../fixtures/legacy-v1.json"),
    include_str!("../fixtures/legacy-v2.json"),
    include_str!("../fixtures/legacy-v3.json"),
];

#[test]
fn old_stores_produce_the_same_three_maps() {
    for s in SPACES {
        let w = legacy_workspace::read(s).unwrap();
        assert_eq!(w.maps.len(), 3);
        let root = &w.maps[0];
        let studio = &w.maps[1];
        assert_eq!(root.title, "Маяк");
        assert_eq!(root.scene.nodes.len(), 6);
        assert_eq!(root.markers[0].target, 1);
        assert_eq!(root.markers[0].pos, p(-138., 154.));
        assert_eq!(studio.markers[0].target, 2);
        assert_eq!(studio.markers[0].pos, p(-176., 93.));
        assert_eq!(studio.scene.nodes.len(), 3);
        assert_eq!(w.maps[2].scene.nodes.len(), 1);
        assert_eq!(
            root.scene.nodes[0].plain,
            "Открытка с маяком на рассвете. #проект"
        );
        assert_eq!(
            w.maps[2].scene.nodes[0].plain,
            "Точка,Глубина\nМаяк,12\nПирс,6"
        );
        assert!(root.scene.nodes[2].pinned);
        assert_eq!(root.grids[0].stages, ["Идеи", "В работе", "Готово"]);
        assert_eq!(root.grids[0].slots[4].as_deref(), Some("review"));
        assert_eq!(studio.grids[0].slots[3].as_deref(), Some("amber"));
        assert_eq!(root.scene.nodes[4].pos, p(214., 32.));
        assert_eq!(root.scene.links.len(), 5);
        assert_eq!(root.outgoing.len(), 2);
        assert_eq!(studio.scene.links.len(), 2);
        assert_eq!(studio.outgoing.len(), 1);
        assert_eq!(root.ink.len(), 2);
        assert_eq!(studio.ink.len(), 1);
        assert_eq!(root.frames[0].members, ["brief", "palette"]);
        assert_eq!(root.frames[0].ink, [root.ink[0].id, root.ink[1].id]);
        assert!(!w.board.can_undo());
    }
}

#[test]
fn imported_frame_moves_as_a_unit_and_retains_link_direction_after_undo() {
    let mut w = legacy_workspace::read(SPACES[0]).unwrap();
    let root = &mut w.maps[0];
    let art = root.ink.clone();
    let groups = root.frames.clone();
    let outgoing = root.outgoing.clone();
    root.selected_ink.insert(art[1].id);
    board::expand_selection(root);
    assert_eq!(root.scene.count(), 2);
    w.board
        .run(
            &mut w.maps,
            0,
            Command::Move {
                target: DropAt::Folder(1),
                leader: None,
            },
        )
        .unwrap();
    assert!(w.maps[0].frames.is_empty() && w.maps[0].ink.is_empty());
    assert_eq!(w.maps[1].frames, groups);
    assert_eq!(w.maps[1].ink.len(), 3);
    assert!(w.maps[0].outgoing.iter().all(|l| l.from != "brief"));
    assert_eq!(w.maps[1].scene.links.iter().filter(|l| l.manual).count(), 3);
    w.board.history(&mut w.maps, false).unwrap();
    assert!(!w.board.can_undo());
    let root = &w.maps[0];
    assert_eq!(root.ink, art);
    assert_eq!(root.frames, groups);
    assert_eq!(root.outgoing, outgoing);
    w.board.history(&mut w.maps, true).unwrap();
    assert_eq!(w.maps[1].frames, groups);
}
#[test]
fn ambiguous_protection_or_invalid_document_never_opens_as_plaintext() {
    for raw in [
        r#"{"areas":[],"notes":[],"vault":null}"#,
        r#"{"areas":[],"notes":[{"id":"a","body":false}]}"#,
        r#"{"areas":[],"notes":[{"id":"a","type":"data"}]}"#,
        r#"{"format":"videron.space","version":1,"encrypted":true,"space":{"areas":[],"notes":[]}}"#,
        r#"{"areas":[],"notes":[],"folder":null}"#,
        r#"{"version":3,"active":"","spaces":{"":{"areas":[],"notes":[]}}}"#,
        r#"{"areas":[],"notes":[],"encrypted":true}"#,
        r#"{"areas":[],"notes":[{"id":"a","links":{},"tags":[]}]}"#,
        r#"{"areas":[],"notes":[],"mapInk":[{"id":"a","type":"unknown"}]}"#,
        r#"{"areas":[{"id":"f"}],"notes":[{"id":"a","mapGroupId":"g"},{"id":"b","areaId":"f","mapGroupId":"g"}]}"#,
    ] {
        assert!(legacy_workspace::read(raw).is_err());
    }
}

#[test]
fn v1_v2_full_save_and_single_note_edit_preserve_other_spaces() {
    use serde_json::{Value, json};
    use videron_map::{save_layout::Layout, storage::Store};
    for sample in &SPACES[1..3] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("library.json");
        let mut library: Value = serde_json::from_str(sample).unwrap();
        let inactive = json!({"name":"Unopened","notes":[],"areas":[],"future":{"keep":[true,2]}});
        library["spaces"]["unopened"] = inactive.clone();
        let id = library["spaces"]["personal"]["notes"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        std::fs::write(&path, library.to_string()).unwrap();
        let mut file = Store::open(&path, None).unwrap();
        file.store.rename(&id, None, "Full save").unwrap();
        file.store.save(&Layout::capture(&file.file.maps)).unwrap();
        let mut reopened = Store::open(&path, None).unwrap();
        assert_eq!(reopened.store.public_title(&id), Some("Full save"));
        reopened
            .store
            .edit_note(
                &id,
                "Full save",
                &[json!({"type":"paragraph","runs":[{"text":"Single edit"}]})],
            )
            .unwrap();
        reopened
            .store
            .save(&Layout::capture(&reopened.file.maps))
            .unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["spaces"]["unopened"], inactive);
        assert_eq!(saved["version"], library["version"]);
        assert_eq!(saved["plugins"], library["plugins"]);
        let last = Store::open(&path, None).unwrap();
        assert_eq!(last.store.editor_note(&id).unwrap()["plain"], "Single edit");
    }
}
