//! Public projections must agree even if an old file has both a stale
//! cleartext title and a protection marker. Invalid envelopes fail closed.
use serde_json::{Value, json};
use videron_map::{
    legacy_content::Source, legacy_grid, legacy_note, legacy_workspace, storage::Store,
};

const HIDDEN: &str = "Зашифрованная заметка";

#[test]
fn protected_titles_stay_out_of_grids_tabs_previews_and_public_store() {
    let markers = [
        json!({"sealed": null}),
        json!({"sealed": "invalid"}),
        json!({"vault": null}),
        json!({"password": ""}),
        json!({"type": "credentials"}),
        json!({"locked": true}),
        json!({"sealed":null, "password":"opaque", "vault":{}}),
    ];
    let mut space: Value = serde_json::from_str(include_str!("../fixtures/grids.json")).unwrap();
    let notes = space["notes"].as_array_mut().unwrap();
    assert_eq!(notes.len(), markers.len() + 1);
    for (n, marker) in notes.iter_mut().zip(markers) {
        n["title"] = json!("sensitive-title");
        n["plain"] = json!("sensitive-plain");
        n["tags"] = json!(["private-tag"]);
        n["body"] = json!([{"type":"paragraph","runs":[{"text":"sensitive-run"}]}]);
        n.as_object_mut()
            .unwrap()
            .extend(marker.as_object().unwrap().clone());
        assert!(Source::from_record(n).is_none());
    }
    // A public title may legitimately be the same as the legacy substitute.
    let public = notes.last_mut().unwrap();
    public["title"] = json!(HIDDEN);
    public["locked"] = json!(false);
    let public_id = public["id"].as_str().unwrap().to_owned();
    let file = json!({"version":3,"active":"personal","spaces":{"personal":space}});
    let data = file.to_string();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    std::fs::write(&path, &data).unwrap();
    let store = Store::open(&path, None).unwrap().store;
    assert_eq!(store.public_title(&public_id), Some(HIDDEN));
    assert_eq!(store.public_notes().count(), 1);
    let loaded = legacy_workspace::read(&data).unwrap();
    let grid = legacy_grid::load_map(&data).unwrap();
    assert_eq!(grid.scene.nodes.len(), 8);
    for node in grid
        .scene
        .nodes
        .iter()
        .chain(loaded.maps.iter().flat_map(|m| &m.scene.nodes))
    {
        assert_eq!(node.title, HIDDEN);
        assert_eq!(node.locked, node.id != public_id);
        if node.locked {
            assert!(node.plain.is_empty());
            assert!(!loaded.documents.contains_key(&node.id));
            assert_eq!(store.public_title(&node.id), None);
            assert!(store.public_note(&node.id).is_none());
            assert!(store.editor_note(&node.id).is_none());
            assert!(store.public_tags(&node.id).is_empty());
        }
    }
}

#[test]
fn protected_titles_do_not_treat_locked_drawings_as_private_notes() {
    let note = json!({"id":"unsealed","title":"Readable",
        "body":[{"type":"drawing","locked":true}]});
    let node = legacy_note::parse(&note, 0).unwrap();
    assert!(!node.locked);
    assert_eq!(node.title, "Readable");
}
