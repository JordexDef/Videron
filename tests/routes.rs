//! Real Go records and synthetic personal projects. A route is workspace
//! metadata, not part of a note, a camera or a physical map.
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use videron_map::{
    routes::{Route, Stop},
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

fn stop(note: &str, key: Option<&str>) -> Stop {
    Stop {
        note_id: note.into(),
        fragment: key.map(str::to_owned),
    }
}

fn document() -> Value {
    json!({"version":3,"active":"personal","spaces":{
        "personal":{"areas":[],"notes":[{"id":"a","title":"A","modified":7},{"id":"b","title":"B"}],
            "routes":[{"id":"r","name":"Read","extension":{"tag":1},"stops":[
                {"noteId":"a","fragment":"paragraph/foo","x":1},
                {"noteId":"deleted","fragment":null},
                {"noteId":"a","fragment":"paragraph/bar","x":2}
            ]}, {"future":true}]},
        "other":{"areas":[],"notes":[{"id":"a","title":"Unrelated"}],
            "routes":[{"id":"r","name":"Other","stops":[{"noteId":"a","fragment":null}]}]}
    }})
}

#[test]
fn routes_use_go_spelling_preserve_extensions_and_follow_the_active_space() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let doc = document();
    fs::write(&path, doc.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&opened.file.maps);
    let s = &mut opened.store;
    let original = s.routes_revision();
    let mut draft = s.new_route().unwrap();
    assert!(s.save_route(&draft).is_err());
    draft.stops.push(stop("missing", None));
    assert!(s.save_route(&draft).is_err());
    assert!(s.delete_route("absent").is_err());
    assert_eq!(original, s.routes_revision());
    assert!(!s.changed(&layout));
    let mut existing = s.routes().pop().unwrap();
    assert_eq!(existing.stops[1], stop("deleted", None));
    existing.stops.swap(0, 2);
    existing.name = "   ".into();
    s.save_route(&existing).unwrap();
    assert_ne!(original, s.routes_revision());
    draft.stops = vec![stop("b", None), stop("a", Some("paragraph/key"))];
    s.save_route(&draft).unwrap();
    assert_eq!(s.routes()[0].name, "Маршрут 1");
    assert_eq!(s.routes()[1].name, "Маршрут 2");
    s.save(&layout).unwrap();
    let revision = s.routes_revision();
    s.save_route(&s.routes()[1]).unwrap();
    assert_eq!(s.routes_revision(), revision);
    assert!(!s.changed(&layout));
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let personal = &saved["spaces"]["personal"];
    assert_eq!(personal["notes"], doc["spaces"]["personal"]["notes"]);
    assert_eq!(saved["spaces"]["other"], doc["spaces"]["other"]);
    let rows = &personal["routes"];
    assert_eq!(rows[0]["extension"]["tag"], 1);
    assert_eq!(rows[0]["stops"][0]["x"], 2);
    assert_eq!(rows[0]["stops"][2]["x"], 1);
    assert_eq!(rows[1], json!({"future":true}));
    assert_eq!(
        rows[2]["stops"],
        json!([{"noteId":"b","fragment":null},{"noteId":"a","fragment":"paragraph/key"}])
    );
    let other = s.switch("other").unwrap();
    assert_eq!(other.store.routes()[0].name, "Other");
    assert_ne!(other.store.routes_revision(), revision);
    let mut back = other.store.switch("personal").unwrap();
    back.store.delete_route(&draft.id).unwrap();
    back.store.save(&Layout::capture(&back.file.maps)).unwrap();
    let reopened = Store::open(&path, None).unwrap();
    assert_eq!(reopened.store.routes().len(), 1);
    assert_eq!(reopened.store.routes()[0].stops, existing.stops);
    assert_eq!(reopened.store.public_title("b"), Some("B"));
}

#[test]
fn background_acknowledgement_preserves_followup_route_and_note_edits() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut doc = document();
    doc["spaces"]["personal"]["notes"][1]["attachment"] = "X".repeat(512 * 1024).into();
    fs::write(&path, doc.to_string()).unwrap();
    let open = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&open.file.maps);
    let mut s = open.store;
    let mut old = s.clone();
    let mut item = s.routes().pop().unwrap();
    item.name = "Updated".into();
    s.save_route(&item).unwrap();
    old.save(&layout).unwrap();
    s.acknowledge(old).unwrap();
    assert!(s.changed(&layout));
    let mut earlier = s.clone();
    s.delete_route(&item.id).unwrap();
    earlier.save(&layout).unwrap();
    s.acknowledge(earlier).unwrap();
    assert!(s.changed(&layout));
    s.rename("a", None, "After").unwrap();
    assert_eq!(s.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    drop(s);
    let journal = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .find(|p| p.extension().is_some_and(|x| x == "pending"))
        .unwrap();
    assert!(journal.metadata().unwrap().len() < 4096);
    let mut back = Store::open(&path, None).unwrap();
    assert!(back.store.recovered());
    assert!(back.store.routes().is_empty());
    assert_eq!(back.store.public_title("a"), Some("After"));
    back.store.flush(&layout).unwrap();
    assert!(Store::open(&path, None).unwrap().store.routes().is_empty());
}

#[test]
fn mixed_map_recovery_and_undo_preserve_stop_indices_after_note_deletion() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    fs::write(&path, document().to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let mut route = file.store.routes().pop().unwrap();
    route.stops.push(stop("b", None));
    file.store.save_route(&route).unwrap();
    file.file
        .board
        .delete_notes(&mut file.file.maps, 0, &["b".into()], &mut file.store)
        .unwrap();
    assert!(file.store.public_note("b").is_none());
    assert_eq!(file.store.routes(), vec![route.clone()]);
    file.file
        .board
        .history_with_store(&mut file.file.maps, false, &mut file.store)
        .unwrap();
    assert!(file.store.public_note("b").is_some());
    assert_eq!(file.store.routes(), vec![route.clone()]);
    file.file
        .board
        .delete_notes(&mut file.file.maps, 0, &["b".into()], &mut file.store)
        .unwrap();
    let layout = Layout::capture(&file.file.maps);
    assert_eq!(file.store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    drop(file);
    let mut back = Store::open(&path, None).unwrap();
    assert!(back.store.recovered());
    assert!(back.store.public_note("b").is_none());
    assert_eq!(back.store.routes(), vec![route.clone()]);
    back.store.save(&Layout::capture(&back.file.maps)).unwrap();
    assert_eq!(
        Store::open(&path, None).unwrap().store.routes(),
        vec![route]
    );
}

#[test]
fn encrypted_route_and_checkpoint_round_trip_through_go_history() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let pw = Some("test-only-route-password");
    let base = Store::create_workspace(&path, "Test", pw).unwrap();
    let mut file = base.store.create_note("A", "Test", None, 0., 0.).unwrap();
    let note = file.file.maps[0].scene.nodes[0].id.clone();
    let route = Route {
        name: "Private itinerary".into(),
        stops: vec![stop(&note, None)],
        ..file.store.new_route().unwrap()
    };
    file.store.save_route(&route).unwrap();
    let layout = Layout::capture(&file.file.maps);
    file.store.checkpoint(&layout).unwrap();
    drop(file);
    let mut back = Store::open(&path, pw).unwrap();
    assert!(back.store.recovered());
    assert_eq!(back.store.routes(), vec![route.clone()]);
    let history = back.store.save(&layout).unwrap().unwrap().unwrap();
    let list = history.list().unwrap();
    let current = list.revisions.iter().find(|r| r.depth == 0).unwrap();
    let doc: Value = serde_json::from_str(&history.read(current).unwrap()).unwrap();
    assert_eq!(doc["routes"][0], serde_json::to_value(&route).unwrap());
    assert!(!fs::read_to_string(&path).unwrap().contains(&route.name));
    let mut reopened = Store::open(&path, pw).unwrap();
    assert_eq!(reopened.store.routes(), vec![route.clone()]);
    reopened.store.delete_route(&route.id).unwrap();
    reopened.store.save(&layout).unwrap();
    let again = Store::open(&path, pw).unwrap();
    assert!(again.store.routes().is_empty());
    assert_eq!(again.store.public_title(&note), Some("A"));
}

#[test]
fn protecting_a_visited_note_preserves_its_positions_but_blocks_new_visits() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut doc = document();
    doc["spaces"]["personal"]["notes"][0] = json!({
        "id":"a", "title":"Test", "body":[], "links":[], "tags":[]
    });
    fs::write(&path, doc.to_string()).unwrap();
    let opened = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&opened.file.maps);
    let mut locked = opened
        .store
        .protect_note("a", "test-only-note-key", &layout)
        .unwrap();
    let mut route = locked.store.routes().pop().unwrap();
    assert!(locked.store.public_note("a").is_none());
    route.stops.push(stop("a", None));
    assert!(locked.store.save_route(&route).is_err());
    assert!(!locked.store.changed(&Layout::capture(&locked.file.maps)));
    route.stops.pop();
    route.stops.swap(0, 2);
    route.name = "Reordered".to_owned();
    locked.store.save_route(&route).unwrap();
    locked
        .store
        .save(&Layout::capture(&locked.file.maps))
        .unwrap();
    let reopened = Store::open(&path, None).unwrap();
    assert_eq!(reopened.store.routes(), vec![route]);
    assert!(reopened.store.public_note("a").is_none());
}

#[test]
fn rejected_changes_leave_duplicate_visits_and_extension_fields_untouched() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut doc = document();
    let stored = &mut doc["spaces"]["personal"]["routes"][0]["stops"];
    let mut duplicate = stored[1].clone();
    duplicate["future"] = json!({"tag":"second"});
    stored.as_array_mut().unwrap().push(duplicate);
    let expected = json!([stored[1], stored[0], stored[3], stored[2]]);
    fs::write(&path, doc.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&opened.file.maps);
    let s = &mut opened.store;
    let original = s.routes().pop().unwrap();
    let revision = s.routes_revision();
    let mut draft = original.clone();
    draft.stops.swap(0, 1);
    draft.stops.push(stop("deleted", None));
    assert!(s.save_route(&draft).is_err());
    assert_eq!(s.routes(), vec![original]);
    assert_eq!(revision, s.routes_revision());
    assert!(!s.changed(&layout));
    draft.stops.pop();
    draft.stops.swap(2, 3);
    s.save_route(&draft).unwrap();
    s.save(&layout).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let actual = &saved["spaces"]["personal"]["routes"][0]["stops"];
    assert_eq!(actual, &expected);
}

#[test]
fn legacy_repairs_save_without_a_manual_drag_or_route_edit() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut doc = document();
    let space = &mut doc["spaces"]["personal"];
    space["areas"] = json!([{"id":"grid","grid":{"rows":1,"cols":1,"x":33,"y":44,"spacing":96}}]);
    for note in space["notes"].as_array_mut().unwrap() {
        note["areaId"] = "grid".into();
        note["slot"] = 0.into();
        note["extra"] = "keep".into();
    }
    space["routes"][0]["stops"][1] = json!({"noteId":"deleted","extra":1});
    fs::write(&path, doc.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&opened.file.maps);
    assert!(opened.store.changed(&layout));
    assert_eq!(fs::read_to_string(&path).unwrap(), doc.to_string());
    opened.store.save(&layout).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let active = &saved["spaces"]["personal"];
    assert_eq!(saved["spaces"]["other"], doc["spaces"]["other"]);
    assert_eq!(active["notes"][0], doc["spaces"]["personal"]["notes"][0]);
    assert!(active["notes"][1]["areaId"].is_null());
    assert!(active["notes"][1].get("slot").is_none());
    assert_eq!(active["notes"][1]["extra"], "keep");
    assert_eq!(
        active["routes"][0]["stops"][1],
        json!({"noteId":"deleted","extra":1,"fragment":null})
    );
    assert_eq!(active["routes"][1], json!({"future":true}));
    let second = Store::open(&path, None).unwrap();
    assert!(!second.store.changed(&Layout::capture(&second.file.maps)));
}
