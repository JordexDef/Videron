//! Each test owns a new directory. No profile, system store or user file is touched.
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use videron_map::{
    save_layout::Layout,
    storage::{LOCKED, Store},
};

const FILE_PW: &str = "workspace-fixture-only";
const NOTE_PW: &str = "document-fixture-only";

#[test]
fn first_run_add_rename_switch_and_remove_survive_restart() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let start = Store::create_personal(&path).unwrap();
    assert_eq!(start.store.active(), Some("personal"));
    assert_eq!(start.store.current_space().name, "Личное");
    assert_eq!(start.file.maps.len(), 1);
    assert!(start.file.maps[0].scene.nodes.is_empty());
    assert!(start.file.maps[0].markers.is_empty());
    assert!(start.store.demo_available());
    assert!(Store::create_personal(&path).is_err());
    let mut demo = start.store.add_demo().unwrap();
    assert_eq!(demo.store.active(), Some("demo"));
    assert_eq!(demo.store.current_space().name, "Пример карты");
    assert_eq!(demo.store.current_space().notes, 10);
    assert_eq!(demo.store.current_space().folders, 2);
    assert!(demo.history.is_none());
    assert!(!demo.store.demo_available());
    assert!(demo.store.add_demo().is_err());

    // Rename, move, flush. A subsequent catalog write must not bring back
    // the original note or map position from when the file was opened.
    demo.store.rename("brief", None, "Первая правка").unwrap();
    let node = demo.file.maps[0]
        .scene
        .nodes
        .iter_mut()
        .find(|n| n.id == "brief")
        .unwrap();
    node.pos.x += 21.;
    let x = node.pos.x;
    assert!(demo.store.create_space("Другое").is_err());
    demo.store.flush(&Layout::capture(&demo.file.maps)).unwrap();
    let next = demo.store.create_space("  Новый проект  ").unwrap();
    let id = next.store.active().unwrap().to_owned();
    assert_eq!(next.store.current_space().name, "Новый проект");
    assert_eq!(next.store.current_space().notes, 0);
    assert_eq!(next.store.catalog().len(), 3);
    let renamed = next.store.rename_space(&id, "Работа").unwrap();
    assert_eq!(renamed.store.active(), Some(id.as_str()));
    drop(renamed);

    let reopened = Store::open(&path, None).unwrap();
    assert_eq!(reopened.store.active(), Some(id.as_str()));
    assert_eq!(reopened.store.current_space().name, "Работа");
    let demo = reopened.store.switch("demo").unwrap();
    assert_eq!(demo.store.public_title("brief"), Some("Первая правка"));
    assert_eq!(
        demo.file.maps[0]
            .scene
            .nodes
            .iter()
            .find(|n| n.id == "brief")
            .unwrap()
            .pos
            .x,
        x
    );
    assert!(!demo.file.maps[0].ink.is_empty());
    assert!(!demo.file.maps[0].grids.is_empty());
    let after = demo.store.delete_space(&id).unwrap();
    assert_eq!(after.store.active(), Some("demo"));
    assert_eq!(after.store.catalog().len(), 2);
    let after = after.store.delete_space("demo").unwrap();
    assert_eq!(after.store.active(), Some("personal"));
    let reopened = Store::open(&path, None).unwrap();
    assert_eq!(reopened.store.catalog(), start.store.catalog());
    assert!(!reopened.store.demo_available());
    assert!(reopened.store.add_demo().is_err());
    assert!(!fs::read_to_string(path).unwrap().contains("Первая правка"));
}

#[test]
fn last_space_has_a_new_empty_fallback_and_names_are_checked() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let start = Store::create_personal(&path).unwrap();
    let before = fs::read(&path).unwrap();
    for invalid in ["", "  ", "Папка\nИмя", "a\0b", &"ж".repeat(81)] {
        assert!(start.store.create_space(invalid).is_err());
        assert!(start.store.rename_space("personal", invalid).is_err());
    }
    for id in ["", "missing", "prototype", "__proto__", "constructor"] {
        assert!(start.store.delete_space(id).is_err());
        assert!(start.store.switch(id).is_err());
    }
    assert!(fs::read(&path).unwrap() == before);
    let next = start.store.delete_space("personal").unwrap();
    let active = next.store.active().unwrap();
    assert_ne!(active, "personal");
    assert_eq!(next.store.current_space().name, "Личное");
    let again = Store::open(&path, None)
        .unwrap()
        .store
        .delete_space(active)
        .unwrap();
    assert_ne!(again.store.active(), Some(active));
    let name = "🔵".repeat(80);
    let created = again.store.create_space(&name).unwrap();
    assert_eq!(created.store.current_space().name, name);
}

#[test]
fn encrypted_library_keeps_private_notes_and_pending_edits_isolated() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    fs::write(&path, include_bytes!("../fixtures/protected/library.json")).unwrap();
    let mut file = Store::open(&path, Some(FILE_PW)).unwrap();
    let mut note = file.store.unlock("log", NOTE_PW).unwrap();
    let layout = Layout::capture(&file.file.maps);
    file.store
        .rename("log", Some(&mut note), "test-private-884")
        .unwrap();
    file.store.checkpoint(&layout).unwrap();
    assert!(file.store.delete_space("personal").is_err());
    file.store.flush(&layout).unwrap();
    let key = file.store.access().unwrap();
    let other = file.store.create_space("test-space-899").unwrap();
    assert!(other.store.encrypted());
    let id = other.store.active().unwrap();
    assert!(matches!(Store::open(&path, None), Err(LOCKED)));
    let reopened = Store::open(&path, Some(FILE_PW)).unwrap();
    assert_eq!(reopened.store.active(), Some(id));
    let renamed = reopened
        .store
        .rename_space("personal", "test-space-788")
        .unwrap();
    assert_eq!(renamed.store.active(), Some(id));
    let removed = renamed.store.delete_space(id).unwrap();
    // The Go fixture stores archive before personal in its catalog.
    assert_eq!(removed.store.active(), Some("archive"));
    removed.store.switch("personal").unwrap();
    let back = key.reopen(&path).unwrap();
    assert_eq!(back.store.current_space().name, "test-space-788");
    assert_eq!(
        back.store.unlock("log", NOTE_PW).unwrap().title(),
        "test-private-884"
    );
    let payload = fs::read_to_string(&path).unwrap();
    for secret in [
        "test-space-899",
        "test-space-788",
        "test-private-884",
        FILE_PW,
        NOTE_PW,
    ] {
        assert!(!payload.contains(secret));
    }
}

#[test]
fn active_catalog_preserves_links_extensions_and_wins_over_stale_window() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut source: Value =
        serde_json::from_slice(include_bytes!("../fixtures/legacy-v3.json")).unwrap();
    source["spaces"]["folder"] =
        json!({"folder":"X:/do-not-open","encrypted":true,"name":"External"});
    source["extra"] = json!({"value":["extension",42]});
    fs::write(&path, serde_json::to_vec(&source).unwrap()).unwrap();
    let original = Store::open(&path, None).unwrap();
    assert!(original.store.switch("folder").is_err());
    assert!(original.store.rename_space("folder", "Other").is_err());
    assert!(original.store.delete_space("folder").is_err());
    let active = original.store.create_space("New").unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(original.store.delete_space("beacon").is_err());
    assert!(original.store.switch("personal").is_err());
    assert!(fs::read(&path).unwrap() == bytes);
    let now: Value = serde_json::from_slice(&bytes).unwrap();
    for key in ["beacon", "personal", "folder"] {
        assert_eq!(now["spaces"][key], source["spaces"][key]);
    }
    assert_eq!(now["extra"], source["extra"]);
    assert_eq!(active.store.current_space().name, "New");
}

#[test]
fn plain_text_note_round_trips_in_library_and_folder() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let start = Store::create_personal(&path).unwrap();
    let first = start.store.create_note("", "", None, 4., -9.).unwrap();
    let root = first.file.maps[0].scene.nodes.last().unwrap();
    assert_eq!(root.title, "Без названия");
    assert_eq!(first.store.public_title(&root.id), Some(""));
    assert_eq!(root.pos.x, 4.);
    assert_eq!(root.pos.y, -9.);
    assert_eq!(root.plain, "");
    let demo = first.store.add_demo().unwrap();
    let text = "🍎 #проект\r\n\r\n#Подборка/идей http://example.test/a#skip\r";
    let title = "Черновик #Проект";
    let next = demo
        .store
        .create_note(title, text, Some("references"), 102.5, 3.)
        .unwrap();
    let page = next
        .file
        .maps
        .iter()
        .find(|m| m.id == "references")
        .unwrap();
    let created = page.scene.nodes.last().unwrap();
    assert_eq!(created.title, title);
    assert_ne!(root.id, created.id);
    assert_eq!(created.pos.x, 102.5);
    let plain = "🍎 #проект\n\n#Подборка/идей http://example.test/a#skip\n";
    assert_eq!(created.plain, plain);
    assert_eq!(next.store.current_space().notes, 11);
    let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let note = &raw["spaces"]["demo"]["notes"][10];
    assert_eq!(note["id"], created.id);
    assert_eq!(note["areaId"], "references");
    assert_eq!(note["bodyVersion"], 1);
    assert_eq!(note["body"][0]["runs"][0]["text"], "🍎 #проект");
    assert_eq!(note["body"][1], json!({"type":"paragraph","runs":[]}));
    assert_eq!(note["body"][3], json!({"type":"paragraph","runs":[]}));
    assert_eq!(note["plain"], plain);
    assert_eq!(note["tags"], json!(["проект", "подборка/идей"]));
    assert_eq!(note["weight"], plain.encode_utf16().count());
    assert!(note["created"].as_u64().unwrap() > 0);
    assert_eq!(note["modified"], note["created"]);
    assert_eq!(raw["spaces"]["personal"]["notes"][0]["body"], json!([]));
    let reopened = Store::open(&path, None).unwrap();
    assert_eq!(reopened.store.public_title(&created.id), Some(title));
    let home = reopened.store.switch("personal").unwrap();
    assert_eq!(home.file.maps[0].scene.nodes[0].id, root.id);
    assert!(home.store.public_title(&created.id).is_none());
}

#[test]
fn create_note_keeps_encryption_and_history() {
    for (personal, password) in [(true, Some(FILE_PW)), (false, Some(FILE_PW)), (false, None)] {
        let dir = tempdir().unwrap();
        let path = dir.path().join(if personal {
            "library.json"
        } else {
            "Videron.space"
        });
        let opened = if personal {
            fs::write(&path, include_bytes!("../fixtures/protected/library.json")).unwrap();
            Store::open(&path, password).unwrap()
        } else {
            Store::create_workspace(&path, "Место", password).unwrap()
        };
        let new = opened
            .store
            .create_note("note-title-717", "note-body-324", None, 6., 16.)
            .unwrap();
        let id = &new.file.maps[0].scene.nodes.last().unwrap().id;
        assert_eq!(new.store.encrypted(), password.is_some());
        assert!(!new.store.protected(id));
        if password.is_some() {
            let raw = fs::read_to_string(&path).unwrap();
            assert!(!raw.contains("note-title-717"));
            assert!(!raw.contains("note-body-324"));
            assert!(matches!(Store::open(&path, None), Err(LOCKED)));
        }
        let after = Store::open(&path, password).unwrap();
        assert_eq!(after.store.public_title(id), Some("note-title-717"));
        assert_eq!(
            after.file.maps[0].scene.nodes.last().unwrap().plain,
            "note-body-324"
        );
        if personal {
            assert!(after.store.unlock("log", NOTE_PW).is_ok());
        } else {
            let history = after.history.unwrap().unwrap();
            assert_eq!(history.list().unwrap().revisions.len(), 2);
        }
    }
}

#[test]
fn invalid_or_stale_note_creation_does_not_change_the_document() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let initial = Store::create_personal(&path).unwrap();
    let demo = initial.store.add_demo().unwrap();
    let raw = fs::read(&path).unwrap();
    assert!(
        initial
            .store
            .create_note("stale", "", None, 0., 0.)
            .is_err()
    );
    assert!(
        demo.store
            .create_note("bad\nname", "", None, 0., 0.)
            .is_err()
    );
    assert!(demo.store.create_note("", "", None, f32::NAN, 4.).is_err());
    for bad in ["missing", "launch", ""] {
        assert!(demo.store.create_note("", "", Some(bad), 0., 0.).is_err());
    }
    assert_eq!(raw, fs::read(&path).unwrap());
}

#[test]
fn standalone_copy_starts_a_go_lineage_and_rename_appends_history() {
    for password in [None, Some(FILE_PW)] {
        let dir = tempdir().unwrap();
        let path = dir.path().join("Videron.space");
        let initial = Store::create_workspace(&path, "  Место  ", password).unwrap();
        assert_eq!(initial.store.current_space().name, "Место");
        assert!(initial.store.current_space().id.is_empty());
        assert!(initial.history.is_none());
        assert!(!initial.store.library());
        assert_eq!(initial.store.encrypted(), password.is_some());
        assert!(initial.store.create_space("Embedded").is_err());
        assert!(initial.store.delete_space("").is_err());
        assert!(Store::create_workspace(&path, "Other", password).is_err());
        let first = fs::read_to_string(&path).unwrap();
        assert_eq!(first.contains("Место"), password.is_none());
        let opened = Store::open(&path, password).unwrap();
        let renamed = opened.store.rename_space("", "Остров").unwrap();
        assert_eq!(renamed.store.current_space().name, "Остров");
        let again = Store::open(&path, password).unwrap();
        assert_eq!(again.store.current_space().name, "Остров");
        let archive = again.history.unwrap().unwrap();
        let list = archive.list().unwrap();
        assert!(list.warning.is_none());
        assert_eq!(list.revisions.len(), 2);
        let previous = list.revisions.iter().find(|r| r.depth == 1).unwrap();
        let raw = archive.read(previous).unwrap();
        assert!(raw.contains("Место"));
        assert_eq!(
            fs::read_to_string(&path).unwrap().contains("Остров"),
            password.is_none()
        );
    }
}

#[test]
fn neither_unrelated_files_nor_an_existing_document_can_be_replaced() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    assert!(Store::create_workspace(&path, "test", Some("short")).is_err());
    assert!(!path.exists());
    fs::write(dir.path().join("other"), "unrelated").unwrap();
    assert!(Store::create_workspace(&path, "test", None).is_err());
    assert!(!path.exists());
    fs::write(&path, "corrupt").unwrap();
    assert!(Store::create_personal(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"corrupt");
}
