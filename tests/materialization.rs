use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use videron_map::{save_layout::Layout, storage::Store};

#[test]
fn repeated_note_saves_preserve_library_bytes_outside_the_edited_records() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut expected: Value = serde_json::from_str(
        r#"{"version":3,"active":"notes","spaces":{
            "archive":{"notes":[{"id":"a","body":[],"custom":1.230000}],"areas":[]},
            "notes":{"_videronSync":{"opaque":1},"notes":[
                {"id":"a","body":[],"title":"Before","tags":[],"links":[]},
                {"id":"b","body":[],"title":"Keep"},
                {"id":"c","body":[],"title":"Other"}
            ],"areas":[],"more":123456789012345678901234567890},
            "external":{"folder":"untouched"}
        },"custom":{"notes":["a"],"spaces":true}}"#,
    )
    .unwrap();
    expected["spaces"]["archive"]["notes"][0]["attachment"] = "A".repeat(512 * 1024).into();
    expected["spaces"]["notes"]["notes"][1]["extension"] = "B".repeat(512 * 1024).into();
    fs::write(&path, expected.to_string()).unwrap();

    let mut session = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&session.file.maps);
    for (index, id, title) in [(0, "a", "One"), (2, "c", "Два"), (0, "a", "Three")] {
        session.store.rename(id, None, title).unwrap();
        let note = &mut expected["spaces"]["notes"]["notes"][index];
        note["title"] = title.into();
        note["modified"] = session.store.editor_note(id).unwrap()["modified"].clone();
        session.store.flush(&layout).unwrap();
        assert!(fs::read(&path).unwrap() == serde_json::to_vec(&expected).unwrap());
    }
}

#[test]
fn inactive_notes_still_require_their_own_key() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let original = json!({"version":3,"active":"personal","spaces":{
        "personal":{"areas":[],"notes":[{"id":"a","title":"Before","body":[]}]},
        "archive":{"areas":[],"notes":[{"id":"a","body":[{"type":"credentials"}]}]}
    }})
    .to_string();
    fs::write(&path, &original).unwrap();
    let mut session = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&session.file.maps);
    session.store.rename("a", None, "After").unwrap();
    assert!(session.store.save(&layout).is_err());
    assert!(session.store.changed(&layout));
    assert_eq!(fs::read_to_string(path).unwrap(), original);
}

#[test]
fn a_prior_map_edit_survives_note_only_saves_until_undone() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let mut expected = json!({"format":"videron.space","version":1,"a\"b":false,
        "space":{"areas":[],"notes":[{"id":"a","x":1.0,"y":2.0,"body":[]}]},
        "extra":{"space":null}});
    fs::write(&path, expected.to_string()).unwrap();
    let mut session = Store::open(&path, None).unwrap();
    let original = Layout::capture(&session.file.maps);
    session.file.maps[0].scene.nodes[0].pos.x = 37.;
    let moved = Layout::capture(&session.file.maps);
    session.store.save(&moved).unwrap();
    session.store.rename("a", None, "After").unwrap();
    expected["space"]["notes"][0] = session.store.editor_note("a").unwrap().clone();
    for (layout, x) in [(&moved, 37.), (&original, 1.)] {
        session.store.save(layout).unwrap();
        expected["space"]["notes"][0]["x"] = json!(x);
        assert_eq!(fs::read_to_string(&path).unwrap(), expected.to_string());
    }
}
