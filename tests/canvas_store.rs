//! Exercise the real Go-format map and compact recovery path. No desktop required.
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use videron_map::{
    legacy_content::{Block, Kind, Source},
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

#[test]
fn legacy_drawing_styles_use_stable_go_seeds_and_typed_geometry() {
    let src = Source::from_note(json!({"type":"canvas","board":{"elements":[
        {"type":"diamond","id":"дуга🌤","rounded":true,"roughness":1.5,
          "fill":"#7f0012","fillStyle":"cross-hatch","strokeStyle":"dotted"},
        {"type":"line","id":"arrow","seed":44,"roughness":200,"strokeStyle":"dashed",
         "points":[[0,0],[0.5,0.4],[1,1]],"smoothPoints":[1]}
    ]}}))
    .unwrap();
    let doc = src.open();
    let Block::Drawing(drawing) = &doc.blocks[0] else {
        panic!("missing drawing")
    };
    let diamond = &drawing.items[0];
    assert!(matches!(diamond.kind, Kind::Diamond(true)));
    assert_eq!(diamond.seed, 808716563); // board-points.js::seedFromId
    assert_eq!(diamond.roughness, 1.5);
    assert_eq!(diamond.fill, Some(0x7f0012));
    assert_eq!(diamond.fill_style, "cross-hatch");
    assert_eq!(diamond.style, "dotted");
    let line = &drawing.items[1];
    assert_eq!(line.seed, 44);
    assert_eq!(line.roughness, 3.);
    assert_eq!(line.style, "dashed");
    assert!(matches!(&line.kind,Kind::Path{smooth,..} if smooth == &[1]));
}

fn drawing(board: Value) -> [Value; 1] {
    [json!({"type":"drawing","presentation":"drawing","board":board})]
}

#[test]
fn canvas_creation_preserves_parent_and_text_without_duplicate_body() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let demo = Store::create_personal(&path)
        .unwrap()
        .store
        .add_demo()
        .unwrap();
    let first = demo
        .store
        .create_canvas("Plan", "", Some("studio"), -5., 70.)
        .unwrap();
    let first_id = &first
        .file
        .maps
        .iter()
        .flat_map(|m| &m.scene.nodes)
        .find(|n| n.title == "Plan")
        .unwrap()
        .id;
    let note = first.store.editor_note(first_id).unwrap();
    assert_eq!(note["type"], "canvas");
    assert_eq!(note["areaId"], "studio");
    assert_eq!(note["board"], json!({"version":2,"elements":[]}));
    assert_eq!(note["weight"], 0);
    assert_eq!(note["body"], json!([]));
    let second = first
        .store
        .create_canvas("Start", "One\r\n#Start", None, 20., 15.)
        .unwrap();
    let second_id = &second.file.maps[0].scene.nodes.last().unwrap().id;
    let next = Store::open(&path, None).unwrap();
    let n = next.store.editor_note(second_id).unwrap();
    assert_eq!(n["type"], "canvas");
    assert_eq!(n["body"], json!([]));
    assert_eq!(n["tags"], json!(["start"]));
    assert_eq!(
        n["board"]["elements"][0]["body"][1]["runs"][0]["text"],
        "#Start"
    );
    assert_eq!(n["plain"], "One\n#Start");
    assert_eq!(n["weight"], 42);
    assert!(
        next.store
            .create_canvas("", "", Some("missing"), 0., 0.)
            .is_err()
    );
}

#[test]
fn edit_legacy_board_and_reject_non_canvas_edits_and_incompatible_versions() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let mut raw: Value =
        serde_json::from_slice(include_bytes!("../fixtures/legacy.space")).unwrap();
    let note = &mut raw["space"]["notes"][6];
    assert_eq!(note["id"], "poster");
    note["plugin"] = json!({"opaque":{"a":1}});
    note["board"]["toolData"] = json!({"custom":true});
    note["board"]["version"] = 1.into();
    fs::write(&path, raw.to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&file.file.maps);
    let original = file.store.editor_note("poster").unwrap().clone();
    assert!(file.store.edit_note("poster", "", &[]).is_err());
    assert!(
        file.store
            .edit_note("poster", "", &[json!({"type":"paragraph","runs":[]})])
            .is_err()
    );
    assert!(
        file.store
            .edit_note("poster", "", &drawing(json!({"version":3,"elements":[]})))
            .is_err()
    );
    assert!(
        file.store
            .edit_note(
                "poster",
                "",
                &drawing(json!({"version":2,"elements":[
        {"type":"text","body":[{"type":"credentials","entries":[]}]}]}))
            )
            .is_err()
    );
    assert_eq!(file.store.checkpoint(&layout).unwrap(), Checkpoint::Clean);
    let mut board = original["board"].clone();
    board["elements"].as_array_mut().unwrap().extend([
        json!({"type":"text","id":"caption","text":"old #cached","body":[
            {"type":"paragraph","listStyle":"task-choice","taskState":"done",
            "runs":[{"text":"🍋 #Сев","bold":true},{"text":"ер","italic":true},{"text":" #Private","href":"https://example.test"}]},
            {"type":"code","text":"#code"}]}),
        json!({"type":"table","id":"sheet","name":"#Цена","cells":{"A1":"12","B1":"=A1"}}),
        json!({"type":"pen","id":"trace","points":[[0,0],[1,1],[2,2]]}),
        json!({"type":"image","id":"img","alt":"photo","src":"data:image/png;base64,AA=="}),
        json!({"type":"future","id":"later","plugin":[false, "keep"]}),
    ]);
    file.store
        .edit_note("poster", "#Проект", &drawing(board.clone()))
        .unwrap();
    file.store.checkpoint(&layout).unwrap();
    drop(file);
    let mut reopened = Store::open(&path, None).unwrap();
    assert!(reopened.store.recovered());
    let saved = reopened.store.editor_note("poster").unwrap();
    board["version"] = 2.into();
    assert_eq!(saved["board"], board);
    for field in ["body", "links", "areaId", "type", "plugin", "x", "y"] {
        assert_eq!(saved[field], original[field], "{field}");
    }
    let plain = "🍋 #Север #Private\n#code\n#Цена\n12\n=A1\nphoto";
    assert_eq!(saved["plain"], plain);
    assert_eq!(
        saved["weight"],
        plain.encode_utf16().count() + 4 * 32 + 17 + 300
    );
    assert_eq!(saved["tags"], json!(["проект", "север", "цена"]));
    reopened.store.flush(&layout).unwrap();
    let latest = Store::open(&path, None).unwrap();
    assert_eq!(latest.store.editor_note("poster").unwrap()["board"], board);
    let mut newer = raw;
    newer["space"]["notes"][6]["board"]["version"] = 3.into();
    fs::write(&path, newer.to_string()).unwrap();
    let mut fresh = Store::open(&path, None).unwrap();
    assert!(fresh.store.editor_note("poster").is_none());
    assert!(
        fresh
            .store
            .edit_note("poster", "", &drawing(board))
            .is_err()
    );
}

#[test]
fn compact_checkpoint_replays_geometry_only_paper_only_and_element_removal() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut file = Store::create_personal(&path)
        .unwrap()
        .store
        .create_canvas("", "", None, 1., 1.)
        .unwrap();
    let id = file.file.maps[0].scene.nodes[0].id.clone();
    let mut board = json!({"version":2,"elements":[
        {"id":"image","type":"image","src":format!("data:image/png;base64,{}", "A".repeat(90000))},
        {"id":"shape","type":"rect","x":10,"y":0,"w":110,"h":60}]});
    let layout = Layout::capture(&file.file.maps);
    file.store
        .edit_note(&id, "", &drawing(board.clone()))
        .unwrap();
    file.store.flush(&layout).unwrap();
    for index in 0..3 {
        match index {
            0 => board["elements"][1]["x"] = 72.into(),
            1 => board["background"] = "#eef0ef".into(),
            _ => {
                board["elements"].as_array_mut().unwrap().pop();
            }
        }
        file.store
            .edit_note(&id, "", &drawing(board.clone()))
            .unwrap();
        file.store.checkpoint(&layout).unwrap();
        drop(file);
        let pending = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .find(|e| e.path().extension().is_some_and(|s| s == "pending"))
            .unwrap();
        assert!(pending.metadata().unwrap().len() < 1024);
        file = Store::open(&path, None).unwrap();
        assert!(file.store.recovered());
        assert_eq!(file.store.editor_note(&id).unwrap()["board"], board);
        file.store.flush(&layout).unwrap();
    }
}

#[test]
fn private_board_recovers_sealed_and_keeps_real_checkboxes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let file = Store::create_personal(&path)
        .unwrap()
        .store
        .create_canvas("", "", None, 1., 1.)
        .unwrap();
    let id = &file.file.maps[0].scene.nodes[0].id;
    let layout = Layout::capture(&file.file.maps);
    let password = "canvas-test-only";
    let mut session = file.store.protect_note(id, password, &layout).unwrap();
    assert!(session.store.editor_note(id).is_none());
    let mut access = session.store.unlock(id, password).unwrap();
    assert_eq!(access.editor_note().unwrap()["type"], "canvas");
    let board = json!({"version":2,"elements":[{"type":"text","id":"a",
        "text":"#HiddenMarker","body":[{"type":"paragraph","listStyle":"task","taskState":"done","runs":[{"text":"#HiddenMarker"}]}]}]});
    session
        .store
        .edit_private_note(&mut access, "Private board", &drawing(board.clone()))
        .unwrap();
    session.store.checkpoint(&layout).unwrap();
    drop(session);
    for item in fs::read_dir(dir.path()).unwrap().flatten() {
        let bytes = fs::read(item.path()).unwrap();
        let data = String::from_utf8_lossy(&bytes);
        assert!(!data.contains("HiddenMarker") && !data.contains("Private board"));
    }
    let mut restored = Store::open(&path, None).unwrap();
    assert!(restored.store.recovered());
    assert!(restored.store.editor_note(id).is_none());
    assert_eq!(
        restored
            .store
            .unlock(id, password)
            .unwrap()
            .editor_note()
            .unwrap()["board"],
        board
    );
    restored.store.flush(&layout).unwrap();
    let latest = Store::open(&path, None).unwrap();
    assert_eq!(
        latest
            .store
            .unlock(id, password)
            .unwrap()
            .editor_note()
            .unwrap()["board"],
        board
    );
}
