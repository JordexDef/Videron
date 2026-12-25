//! Round trips through the same Store used by autosave, without the desktop
//! runtime, real profiles or remembered passwords.
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use videron_map::{
    save_layout::Layout,
    storage::{Checkpoint, Store, new_quick_entry, quick_editor_body},
};

fn paragraph(s: &str) -> Value {
    json!({"type":"paragraph","runs":[{"text":s}]})
}

#[test]
fn editor_metadata_matches_go_and_preserves_every_other_field() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut raw: Value = serde_json::from_str(include_str!("../fixtures/legacy-v3.json")).unwrap();
    let active = raw["active"].as_str().unwrap().to_owned();
    raw["spaces"][&active]["notes"][0]["custom"] = json!({"plugin":[1,2],"keep":true});
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let title = "Проект #План";
    let body = vec![
        json!({"type":"heading","runs":[{"text":"🍋 #Сев","bold":true},{"text":"ер","italic":true}]}),
        json!({"type":"paragraph","listStyle":"task-choice","taskState":"done","indent":2,
        "runs":[{"text":"#Link","href":"https://example.test"},{"text":" #Folder","folderPath":"C:/test"}]}),
        json!({"type":"quote","runs":[{"text":"#план #город"}]}),
        json!({"type":"divider"}),
        json!({"type":"code","language":"python","text":"#skip"}),
        json!({"type":"image","src":"data:image/png;base64,AA==","alt":"image"}),
        json!({"type":"attachment","data":"AA==","name":"C:/dir/Тест.txt"}),
        json!({"type":"drawing","board":{"elements":[
            {"type":"rect","label":"A"},
            {"type":"text","text":"#stale","body":[paragraph("Hello #мир")]},
            {"type":"table","name":"Бюджет","cells":{"A1":"12","B1":"=A1"}}
        ]}}),
        json!({"type":"future","xyz":42}),
    ];
    let layout = Layout::capture(&file.file.maps);
    file.store.edit_note("brief", title, &body).unwrap();
    let note = file.store.editor_note("brief").unwrap();
    let plain = "🍋 #Север\n#Link #Folder\n#план #город\n\n#skip\nimage\nТест.txt\nA\nHello #мир\nБюджет\n12\n=A1\n";
    assert_eq!(note["plain"], plain);
    assert_eq!(note["tags"], json!(["план", "север", "город", "мир"]));
    assert_eq!(
        note["weight"],
        plain.encode_utf16().count() + 300 + 150 + 3 * 32
    );
    assert_eq!(note["body"], Value::Array(body.clone()));
    let mut expected = raw.clone();
    for field in ["title", "modified", "body", "plain", "weight", "tags"] {
        expected["spaces"][&active]["notes"][0][field] = note[field].clone();
    }
    file.store.flush(&layout).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        expected
    );
    let next = Store::open(&path, None).unwrap();
    assert_eq!(
        next.store.editor_note("brief").unwrap()["body"],
        Value::Array(body)
    );
    assert!(!next.store.changed(&Layout::capture(&next.file.maps)));
}

#[test]
fn quick_editor_preserves_go_entry_identity_formatting_and_links() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    fs::write(&path, include_bytes!("../fixtures/legacy-v3.json")).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&file.file.maps);
    let original = file.store.editor_note("compass").unwrap().clone();
    let mut body = quick_editor_body(&original);
    assert_eq!(json!(body), original["body"]);
    body[1]["runs"][0]["italic"] = true.into();
    body.swap(0, 1);
    body.insert(0, new_quick_entry("Подготовить #Маршрут").unwrap());
    file.store.edit_note("compass", "Дневник", &body).unwrap();
    file.store.flush(&layout).unwrap();
    let reopened = Store::open(&path, None).unwrap();
    let saved = reopened.store.editor_note("compass").unwrap();
    assert_eq!(saved["body"], json!(body));
    assert_eq!(saved["body"][1]["id"], "dawn");
    assert_eq!(saved["body"][1]["created"], original["body"][1]["created"]);
    assert_eq!(saved["tags"], json!(["маршрут"]));
    for field in ["links", "appearance", "created", "areaId", "pinned"] {
        assert_eq!(saved[field], original[field]);
    }
}

#[test]
fn repeated_quick_edits_match_complete_writes_through_snapshot_save_and_recovery() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.json");
    let doc = json!({"areas":[],"notes":[
        {"id":"q","type":"quick","title":"#Дневник","created":42,
         "tags":["stale"],"weight":1,"plain":"stale","links":["peer"],"extra":{"x":1}},
        {"id":"peer"}
    ]});
    fs::write(&path, doc.to_string()).unwrap();
    let original = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&original.file.maps);
    let mut store = original.store.clone();
    let mut blocks: Vec<_> = (0..256)
        .map(|i| {
            json!({
                "type":"paragraph","id":format!("entry-{i}"),"created":i,
                "runs":[{"text":format!("🌤 {i}\nпогода")}],"custom":{"keep":true}
            })
        })
        .collect();
    blocks[0]["runs"] = json!([]);
    blocks[1]["runs"] = json!([{"text":"#День #Сад"}]);
    blocks[128]["runs"] = json!([{"text":"#Но"},{"text":"чь","bold":true}]);
    blocks[255]["runs"] = json!([{"text":"#День #Ночь"}]);
    let check = |live: &mut Store, title: &str, body: &[Value]| {
        let mut full = original.store.clone();
        full.edit_note("q", title, body).unwrap();
        live.edit_note("q", title, body).unwrap();
        let updated = live.editor_note("q").unwrap();
        let mut expected = full.editor_note("q").unwrap().clone();
        expected["modified"] = updated["modified"].clone();
        assert_eq!(updated, &expected);
    };
    let title = "#Дневник";
    check(&mut store, title, &blocks);
    blocks[128]["runs"][1]["text"] = "чь!\n🚴".into();
    check(&mut store, title, &blocks);
    let search = store.search_source();
    let snapshot = search.public_note("q").unwrap().clone();
    let mut saving = store.clone();
    blocks[128]["runs"][1]["text"] = "ЧЬ 👋".into();
    check(&mut store, title, &blocks);
    assert_eq!(search.public_note("q"), Some(&snapshot));
    saving.flush(&layout).unwrap();
    store.acknowledge(saving).unwrap();
    blocks[0]["runs"] = json!([{"text":"🌒\n\ne\u{301}"}]);
    check(&mut store, title, &blocks);
    blocks[255]["runs"][0]["text"] = "#День #НОЧЬ #День".into();
    check(&mut store, title, &blocks);
    blocks[128]["runs"][0]["href"] = "https://example.test/".into();
    check(&mut store, title, &blocks);
    blocks[1]["runs"] = json!([{"text":"#Первый #Второй"},{"text":"#Мимо","folderPath":"C:/t"}]);
    check(&mut store, title, &blocks);
    assert_eq!(
        store.public_tags("q"),
        ["дневник", "первый", "второй", "день", "ночь"]
    );
    blocks[1]["runs"][0]["italic"] = true.into();
    check(&mut store, title, &blocks);
    let valid = store.editor_note("q").unwrap().clone();
    blocks[1]["runs"][0]["password"] = "not public".into();
    assert!(store.edit_note("q", title, &blocks).is_err());
    assert_eq!(store.editor_note("q"), Some(&valid));
    blocks[1]["runs"][0]
        .as_object_mut()
        .unwrap()
        .remove("password");
    blocks[2]["id"] = blocks[1]["id"].clone();
    blocks[2].as_object_mut().unwrap().remove("created");
    check(&mut store, title, &blocks);
    assert_ne!(
        store.editor_note("q").unwrap()["body"][2]["id"],
        blocks[1]["id"]
    );
    blocks = quick_editor_body(store.editor_note("q").unwrap());
    blocks.swap(0, 100);
    check(&mut store, "#Поле", &blocks);
    blocks[100]["runs"] = json!([]);
    check(&mut store, "#Поле", &blocks);
    let expected = store.editor_note("q").unwrap().clone();
    assert_eq!(store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    drop(store);
    drop(original);
    let restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    assert_eq!(restored.store.editor_note("q"), Some(&expected));
}

#[test]
fn public_editor_rejects_unsupported_note_kinds_and_credentials_before_checkpoint() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let initial = Store::create_personal(&path).unwrap();
    let mut file = initial.store.add_demo().unwrap();
    let layout = Layout::capture(&file.file.maps);
    let original = fs::read(&path).unwrap();
    for id in ["coast", "missing"] {
        assert!(file.store.editor_note(id).is_none());
        assert!(file.store.edit_note(id, "", &[paragraph("loss")]).is_err());
    }
    assert!(file.store.editor_note("compass").is_some());
    assert!(
        file.store
            .edit_note("compass", "", &[json!({"type":"image"})])
            .is_err()
    );
    assert!(
        file.store
            .edit_note("brief", "", &[json!({"type":"credentials","rows":[]})])
            .is_err()
    );
    assert!(file.store.edit_note("brief", "a\nb", &[]).is_err());
    assert_eq!(file.store.checkpoint(&layout).unwrap(), Checkpoint::Clean);
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn fast_checkpoint_recovers_body_during_inflight_save_and_keeps_deltas_small() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let initial = Store::create_personal(&path).unwrap();
    let mut file = initial.store.add_demo().unwrap();
    let first = vec![paragraph("First")];
    let last = vec![json!({"type":"subheading","runs":[{"text":"Second","bold":true}]})];
    let layout = Layout::capture(&file.file.maps);
    file.store.edit_note("brief", "title", &first).unwrap();
    file.store
        .edit_note("palette", "large", &[paragraph(&"A".repeat(80000))])
        .unwrap();
    let mut saving = file.store.clone();
    file.store.edit_note("brief", "title", &last).unwrap();
    saving.flush(&layout).unwrap();
    file.store.acknowledge(saving).unwrap();
    assert!(file.store.changed(&layout));
    assert_eq!(file.store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    drop(file);
    let pending = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .find(|e| e.path().extension().is_some_and(|ext| ext == "pending"))
        .unwrap();
    assert!(pending.metadata().unwrap().len() < 1024);
    let mut restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    let note = restored.store.editor_note("brief").unwrap();
    assert_eq!(note["body"], Value::Array(last));
    assert_eq!(note["plain"], "Second");
    assert_eq!(
        restored.store.editor_note("palette").unwrap()["plain"]
            .as_str()
            .unwrap()
            .len(),
        80000
    );
    restored
        .store
        .flush(&Layout::capture(&restored.file.maps))
        .unwrap();
    assert!(!pending.path().exists());
    // Undo to the original stored body, then lose the process before publication.
    restored.store.edit_note("brief", "title", &first).unwrap();
    restored.store.checkpoint(&layout).unwrap();
    drop(restored);
    let recovered = Store::open(&path, None).unwrap();
    assert!(recovered.store.recovered());
    assert_eq!(
        recovered.store.editor_note("brief").unwrap()["body"],
        Value::Array(first)
    );
}

#[test]
fn text_before_and_after_a_large_image_never_rejournals_its_bytes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    fs::write(&path, include_bytes!("../fixtures/journal/Videron.space")).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let mut body = file.store.editor_note("log").unwrap()["body"]
        .as_array()
        .unwrap()
        .clone();
    assert!(body[2]["src"].as_str().unwrap().len() > 1024);
    for (at, remove, insert) in [
        (0, 0, vec![paragraph("intro")]),
        (4, 0, vec![paragraph("after image"), paragraph("second")]),
        (4, 2, vec![]),
        (0, 1, vec![]),
    ] {
        body.splice(at..at + remove, insert);
        file.store.edit_note("log", "#План", &body).unwrap();
        let layout = Layout::capture(&file.file.maps);
        file.store.checkpoint(&layout).unwrap();
        drop(file);
        let pending = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .find(|e| e.path().extension().is_some_and(|ext| ext == "pending"))
            .unwrap();
        assert!(pending.metadata().unwrap().len() < 1024);
        file = Store::open(&path, None).unwrap();
        assert!(file.store.recovered());
        assert_eq!(
            file.store.editor_note("log").unwrap()["body"]
                .as_array()
                .unwrap(),
            &body
        );
        file.store.flush(&layout).unwrap();
    }
}

#[test]
fn one_letter_title_edit_replaces_one_record_in_a_large_catalog() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let body = [paragraph("Shared text")];
    let notes = (0..512)
        .map(|i| {
            json!({
                "id":format!("n-{i}"), "title":"Plan", "body":body,
                "plugin": if i == 250 { String::from("small") } else { "x".repeat(4096) }
            })
        })
        .collect::<Vec<_>>();
    // Include a second project with the same ID. It is not in the live
    // editor projection and still has to survive publication untouched.
    let mut expected = json!({"version":3,"active":"personal","spaces":{
        "personal":{"areas":[],"notes":notes},
        "other":{"areas":[],"notes":[{"id":"n-250","title":"Other"}]}
    }});
    let bytes = serde_json::to_vec(&expected).unwrap();
    assert!(bytes.len() > 2_000_000);
    fs::write(&path, &bytes).unwrap();
    {
        let mut f = Store::open(&path, None).unwrap();
        let old = f.store.search_source();
        f.store.edit_note("n-250", "Plans", &body).unwrap();
        let snapshot = f.store.clone();
        // The worker receives a Store sharing the unchanged records.
        // Count record replacements independently of the checkpoint size.
        let mut changed = Vec::new();
        for current in snapshot.public_notes() {
            let id = current["id"].as_str().unwrap();
            let previous = old.public_note(id).unwrap();
            assert!(std::ptr::eq(current, f.store.public_note(id).unwrap()));
            if !std::ptr::eq(current, previous) {
                changed.push(id);
            }
        }
        assert_eq!(snapshot.public_notes().count(), 512);
        assert_eq!(changed, ["n-250"]);
        assert_eq!(old.public_note("n-250").unwrap()["title"], "Plan");
        let edited = snapshot.public_note("n-250").unwrap();
        assert_eq!(edited["title"], "Plans");
        assert_eq!(edited["body"], json!(body));
        assert!(serde_json::to_vec(edited).unwrap().len() < 512);
        expected["spaces"]["personal"]["notes"][250] = edited.clone();
        let layout = Layout::capture(&f.file.maps);
        assert_eq!(snapshot.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    }
    let journal = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "pending"))
        .unwrap();
    assert!(fs::metadata(&journal).unwrap().len() < 1024);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let mut recovered = Store::open(&path, None).unwrap();
    assert!(recovered.store.recovered());
    recovered
        .store
        .flush(&Layout::capture(&recovered.file.maps))
        .unwrap();
    assert!(!journal.exists());
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        expected
    );
}

#[test]
fn protected_records_reseal_before_checkpoint_and_reject_stale_access() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let initial = Store::create_personal(&path).unwrap();
    let opened = initial
        .store
        .create_note("Private", "hidden", None, 0., 0.)
        .unwrap();
    let id = &opened.file.maps[0].scene.nodes[0].id;
    let layout = Layout::capture(&opened.file.maps);
    let password = "editor-fixture-only";
    let mut file = opened.store.protect_note(id, password, &layout).unwrap();
    assert!(file.store.editor_note(id).is_none());
    assert!(file.store.edit_note(id, "new", &[]).is_err());
    let mut note = file.store.unlock(id, password).unwrap();
    let mut old = note.clone();
    let body = vec![
        paragraph("classified-123"),
        json!({"type":"credentials","entries":[{"password":"#secret-456"}]}),
    ];
    file.store
        .edit_private_note(&mut note, "private-789", &body)
        .unwrap();
    assert!(
        file.store
            .edit_private_note(&mut old, "stale", &[])
            .is_err()
    );
    assert_eq!(note.editor_note().unwrap()["plain"], "classified-123\n");
    assert_eq!(note.editor_note().unwrap()["tags"], json!([]));
    file.store.checkpoint(&layout).unwrap();
    drop(file);
    let check = || {
        for entry in fs::read_dir(dir.path()).unwrap().flatten() {
            let bytes = fs::read(entry.path()).unwrap();
            let raw = String::from_utf8_lossy(&bytes);
            for s in ["classified-123", "#secret-456", "private-789", password] {
                assert!(!raw.contains(s));
            }
        }
    };
    check();
    let mut restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    assert!(restored.file.maps[0].scene.nodes[0].plain.is_empty());
    assert_eq!(
        restored
            .store
            .unlock(id, password)
            .unwrap()
            .editor_note()
            .unwrap()["body"],
        Value::Array(body.clone())
    );
    restored.store.flush(&layout).unwrap();
    check();
    let after = Store::open(&path, None).unwrap();
    assert_eq!(
        after
            .store
            .unlock(id, password)
            .unwrap()
            .editor_note()
            .unwrap()["body"],
        Value::Array(body)
    );
}

#[test]
fn encrypted_workspace_recovery_commits_a_single_revision_including_layout() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let password = "workspace-fixture-only";
    let start = Store::create_workspace(&path, "Test", Some(password)).unwrap();
    let mut file = start.store.create_note("first", "", None, 6., -1.).unwrap();
    let node = &mut file.file.maps[0].scene.nodes[0];
    node.pos.x = 71.;
    let id = node.id.clone();
    let body = vec![paragraph("encrypted-test-3907")];
    file.store.edit_note(&id, "first", &body).unwrap();
    let layout = Layout::capture(&file.file.maps);
    file.store.checkpoint(&layout).unwrap();
    drop(file);
    for entry in fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file())
    {
        let bytes = fs::read(entry.path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("encrypted-test-3907"));
    }
    let mut restored = Store::open(&path, Some(password)).unwrap();
    assert!(restored.store.recovered());
    assert_eq!(restored.file.maps[0].scene.nodes[0].pos.x, 71.);
    let history = restored.store.flush(&layout).unwrap().unwrap().unwrap();
    assert_eq!(history.list().unwrap().revisions.len(), 3);
    let latest = Store::open(&path, Some(password)).unwrap();
    assert_eq!(
        latest.store.editor_note(&id).unwrap()["body"],
        Value::Array(body)
    );
    assert!(!latest.store.recovered());
}
