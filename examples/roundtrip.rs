//! Generate disposable results for tools/interop.ps1. Never edit a source fixture.
use serde_json::{Value, json};
use std::{fs, path::Path};
use videron_map::{
    canvas_model as cm, p,
    save_layout::Layout,
    storage::{LOCKED, Store},
};

const PASSWORD: &str = "workspace-fixture-only";
const PRIVATE: &str = "document-fixture-only";

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir(&target)?;
            copy_tree(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            fs::copy(entry.path(), target)?;
        } else {
            panic!("unexpected fixture link")
        }
    }
    Ok(())
}
// Convert the original three rings and two strokes with the same model as
// the inline editor. A fresh edit adds two objects after all five originals.
fn annotate_inline(note: &Value, label: &str) -> Vec<Value> {
    let mut body = note["body"].as_array().unwrap().clone();
    let mut board = cm::inline_board(&body[4]).expect("legacy board");
    let shape = cm::new_element("rect", &[p(80., 100.), p(320., 196.)]);
    assert_eq!(cm::append(&mut board, shape), Some(5));
    let mut text = cm::new_element("text", &[p(92., 112.), p(308., 184.)]);
    text["text"] = label.into();
    text["body"] = json!([{"type":"paragraph","runs":[{"text":label,"bold":true}]}]);
    assert_eq!(cm::append(&mut board, text), Some(6));
    body[4] = cm::with_inline_board(&body[4], board);
    assert_eq!(cm::inline_board(&body[4]).unwrap(), body[4]["board"]);
    body
}

// Exercise the compact, body-only autosave journal in a tracked workspace.
// The original Go fixture contains a PNG, a table, a drawing and a CSV.
fn editor_case(source: &Path, dest: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir(dest)?;
    copy_tree(source, dest)?;
    let path = dest.join("Videron.space");
    let original = Store::open(&path, None)?;
    let mut body = original.store.editor_note("log").unwrap()["body"]
        .as_array()
        .unwrap()
        .clone();
    let blank = original.store.create_note("", "", None, 2., 3.)?;
    let private_id = &blank.file.maps[0].scene.nodes.last().unwrap().id;
    let mut session =
        blank
            .store
            .protect_note(private_id, PRIVATE, &Layout::capture(&blank.file.maps))?;
    let mut locked = session.store.unlock(private_id, PRIVATE)?;
    body[0] = json!({"type":"heading","runs":[
        {"text":"Карта ","bold":true,"color":"#629db1"},
        {"text":"#Маяк","italic":true,"underline":true}
    ]});
    body[1] = json!({"type":"paragraph","listStyle":"task-choice","taskState":"done",
                      "runs":[{"text":"Проверить маршрут"}]});
    body[3]["board"]["elements"][0]["cells"]["B3"] = "22".into();
    session.store.edit_note("log", "Editor", &body)?;
    body[1]["runs"][0]["text"] = "Private body".into();
    session
        .store
        .edit_private_note(&mut locked, "Private title", &body)?;
    drop(locked);
    // Links stay on the public wrapper, including after recovery.
    assert!(session.store.set_link(private_id, "log", true)?);
    session
        .store
        .checkpoint(&Layout::capture(&session.file.maps))?;
    drop(session);
    let mut restored = Store::open(&path, None)?;
    assert!(restored.store.recovered());
    restored
        .store
        .flush(&Layout::capture(&restored.file.maps))?;
    drop(restored);

    // Reopen before editing only the drawing. No neighbouring block should
    // enter this public body delta. The private copy has a different caption.
    let mut session = Store::open(&path, None)?;
    let mut private = session.store.unlock(private_id, PRIVATE)?;
    let public_body = annotate_inline(session.store.editor_note("log").unwrap(), "Стоянка");
    let private_body = annotate_inline(private.editor_note().unwrap(), "Private sketch");
    session.store.edit_note("log", "Editor", &public_body)?;
    session
        .store
        .edit_private_note(&mut private, "Private title", &private_body)?;
    session
        .store
        .checkpoint(&Layout::capture(&session.file.maps))?;
    drop(private);
    drop(session);
    let mut restored = Store::open(&path, None)?;
    assert!(restored.store.recovered());
    restored
        .store
        .flush(&Layout::capture(&restored.file.maps))?;
    let reopened = Store::open(&path, None)?;
    assert_eq!(
        reopened.store.editor_note("log").unwrap()["body"],
        Value::Array(public_body)
    );
    let private = reopened.store.unlock(private_id, PRIVATE)?;
    assert_eq!(
        private.editor_note().unwrap()["body"],
        Value::Array(private_body)
    );
    let raw = fs::read_to_string(path)?;
    for secret in ["Private title", "Private body", "Private sketch"] {
        assert!(!raw.contains(secret));
    }
    println!("Rust OK editor/Videron.space");
    Ok(())
}
// A geometry-only change has no body or text delta. Check that the actual
// objects reach the journal, including a second, protected canvas.
fn canvas_case(source: &Path, dest: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir(dest)?;
    copy_tree(source, dest)?;
    let path = dest.join("Videron.space");
    let file = Store::open(&path, None)?;
    let canvas = file.store.create_canvas("", "", None, 6., 9.)?;
    let id = &canvas.file.maps[0].scene.nodes.last().unwrap().id;
    let other = canvas.store.create_canvas("", "", None, 80., 29.)?;
    let protected = &other.file.maps[0].scene.nodes.last().unwrap().id;
    let mut session =
        other
            .store
            .protect_note(protected, PRIVATE, &Layout::capture(&other.file.maps))?;
    let layout = Layout::capture(&session.file.maps);
    let mut content = [json!({"type":"drawing","presentation":"drawing","board":{
        "version":2,"background":"#fafafa","elements":[
            {"id":"shape","type":"rect","x":100,"y":50,"w":300,"h":55,"roughness":2,"fillStyle":"hachure"},
            {"id":"frame","type":"text","x":110,"y":60,"w":200,"h":35,"text":"Путь #Маяк",
             "body":[{"type":"paragraph","listStyle":"task-choice","taskState":"done",
                      "runs":[{"text":"Путь #Маяк","bold":true}]}]},
            {"id":"grid","type":"table","x":60,"y":160,"w":240,"h":140,
             "rows":2,"cols":2,"name":"Расчёт","cells":{"A1":"12","B1":"=A1*2"}},
            {"id":"cover","type":"image","x":400,"y":110,"w":48,"h":96,
             "src":"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="}
        ]
    }})];
    session.store.edit_note(id, "Canvas", &content)?;
    session.store.flush(&layout)?;
    content[0]["board"]["elements"][0]["x"] = 123.into();
    let board = &mut content[0]["board"];
    let hits = videron_map::canvas_find::find(board, "Путь");
    assert_eq!(
        videron_map::canvas_find::replace(board, &hits, "Путь", "Курс"),
        1
    );
    let imported = videron_map::canvas_exchange::import(include_bytes!(
        "../fixtures/obsidian/Flow.excalidraw.md"
    ))?;
    assert_eq!(
        cm::paste(board, imported["elements"].as_array().unwrap(), p(520., 0.)).len(),
        5
    );
    for (i, degrees) in [(1, 12.5), (2, -16.), (3, 90.)] {
        assert!(videron_map::canvas_model::rotate(
            &mut content[0]["board"],
            &[i],
            degrees
        ));
    }
    session.store.edit_note(id, "Canvas", &content)?;
    let mut unlocked = session.store.unlock(protected, PRIVATE)?;
    session
        .store
        .edit_private_note(&mut unlocked, "Private canvas", &content)?;
    session.store.checkpoint(&layout)?;
    drop(session);
    let mut restored = Store::open(&path, None)?;
    assert!(restored.store.recovered());
    restored.store.flush(&layout)?;
    assert!(!fs::read_to_string(path)?.contains("Private canvas"));
    println!("Rust OK canvas/Videron.space");
    Ok(())
}

// Persist a full batch and its inverse as separate encrypted revisions.
// The Go verifier reads the empty intermediate revision as well as the head.
fn delete_case(source: &Path, dest: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir(dest)?;
    copy_tree(source, dest)?;
    let path = dest.join("Videron.space");
    let mut session = Store::open(&path, Some(PASSWORD))?;
    let file = &mut session.file;
    let store = &mut session.store;
    file.board
        .delete_notes(&mut file.maps, 0, &["log".into(), "scheme".into()], store)?;
    store.flush(&Layout::capture(&file.maps))?;
    assert_eq!(
        Store::open(&path, Some(PASSWORD))?
            .store
            .public_notes()
            .count(),
        0
    );
    file.board
        .history_with_store(&mut file.maps, false, store)?;
    store.flush(&Layout::capture(&file.maps))?;
    assert_eq!(
        Store::open(&path, Some(PASSWORD))?
            .store
            .unlock("log", PRIVATE)?
            .title(),
        "Полевой журнал"
    );
    println!("Rust OK deletion/Videron.space");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let local = base.join(".local");
    fs::create_dir_all(&local)?;
    let dir = tempfile::Builder::new()
        .prefix("go-roundtrip-")
        .tempdir_in(local)?
        .keep();
    println!("{}", dir.display());
    let in_place = dir.join("edited");
    let standalone = dir.join("copies");
    fs::create_dir(&in_place)?;
    copy_tree(&base.join("fixtures/protected"), &in_place)?;
    for name in [
        "v047/Videron.space",
        "v047/library.json",
        "encrypted/Videron.space",
        "open/Videron.space",
        "library.json",
    ] {
        let path = in_place.join(name);
        let id = if name.starts_with("v047") {
            "compat-note"
        } else {
            "log"
        };
        let plain = name.starts_with("open/");
        if !plain {
            assert!(matches!(Store::open(&path, None), Err(LOCKED)))
        }
        let mut session = Store::open(&path, (!plain).then_some(PASSWORD))?;
        let mut note = session.store.unlock(id, PRIVATE)?;
        assert_eq!(
            note.title(),
            if id == "log" {
                "Полевой журнал"
            } else {
                "Release 0.47"
            }
        );
        session
            .store
            .rename(id, Some(&mut note), "Rust roundtrip")?;
        let node = session
            .file
            .maps
            .iter_mut()
            .flat_map(|m| &mut m.scene.nodes)
            .find(|n| n.id == id)
            .unwrap();
        node.pos.x += 20.;
        let x = node.pos.x;
        let layout = Layout::capture(&session.file.maps);
        // Leave only a durable checkpoint. The Go verifier must see the
        // changes published by a new Rust session after recovery.
        session.store.checkpoint(&layout)?;
        drop(note);
        drop(session);
        let mut session = Store::open(&path, (!plain).then_some(PASSWORD))?;
        assert!(session.store.recovered());
        assert_eq!(session.store.unlock(id, PRIVATE)?.title(), "Rust roundtrip");
        let layout = Layout::capture(&session.file.maps);
        session.store.flush(&layout)?;
        if session.store.library() {
            // Use new envelopes in both layers, then restore the test
            // passwords expected by the unmodified Go verification code.
            const NEXT_FILE: &str = "temporary-library-only";
            const NEXT_NOTE: &str = "temporary-note-only";
            session =
                session
                    .store
                    .change_library_password(Some(PASSWORD), Some(NEXT_FILE), &layout)?;
            assert!(Store::open(&path, Some(PASSWORD)).is_err());
            session = session
                .store
                .change_note_password(id, PRIVATE, Some(NEXT_NOTE), &layout)?;
            assert!(session.store.unlock(id, PRIVATE).is_err());
            session = session
                .store
                .change_library_password(Some(NEXT_FILE), None, &layout)?;
            assert!(!session.store.encrypted());
            assert!(!fs::read_to_string(&path)?.contains("Rust roundtrip"));
            session = session
                .store
                .change_library_password(None, Some(PASSWORD), &layout)?;
            session = session
                .store
                .change_note_password(id, NEXT_NOTE, Some(PRIVATE), &layout)?;
        }
        // Return through the same key handle as the workspace switcher.
        // Leave the active id as the Go verifier expects it.
        if let Some(key) = session.store.access() {
            if name == "library.json" {
                let inactive = session.store.switch("archive")?;
                inactive.store.switch("personal")?;
            }
            session = key.reopen(&path)?;
            assert_eq!(session.store.unlock(id, PRIVATE)?.title(), "Rust roundtrip");
        }
        let dest = standalone.join(name);
        fs::create_dir_all(dest.parent().unwrap())?;
        session
            .store
            .encrypted_copy(&layout, &dest, plain.then_some(PASSWORD))?;
        for file in [&path, &dest] {
            let reloaded = Store::open(file, (file == &dest || !plain).then_some(PASSWORD))?;
            assert_eq!(reloaded.store.encrypted(), file == &dest || !plain);
            if file == &dest {
                assert!(reloaded.history.is_none())
            }
            assert_eq!(
                reloaded.store.unlock(id, PRIVATE)?.title(),
                "Rust roundtrip"
            );
            assert_eq!(
                reloaded
                    .file
                    .maps
                    .iter()
                    .flat_map(|m| &m.scene.nodes)
                    .find(|n| n.id == id)
                    .unwrap()
                    .pos
                    .x,
                x
            );
            assert!(!fs::read_to_string(file)?.contains("Rust roundtrip"));
        }
        println!("Rust OK {name}");
    }
    let fresh = in_place.join("fresh");
    fs::create_dir(&fresh)?;
    copy_tree(&base.join("fixtures/journal"), &fresh)?;
    let path = fresh.join("Videron.space");
    let session = Store::open(&path, None)?;
    let reopened =
        session
            .store
            .protect_note("log", PRIVATE, &Layout::capture(&session.file.maps))?;
    assert!(!reopened.file.documents.contains_key("log"));
    assert_eq!(
        Store::open(&path, None)?
            .store
            .unlock("log", PRIVATE)?
            .title(),
        "Полевой журнал"
    );
    println!("Rust OK fresh/Videron.space");
    editor_case(&base.join("fixtures/journal"), &in_place.join("editor"))?;
    canvas_case(&base.join("fixtures/journal"), &in_place.join("canvas"))?;
    delete_case(
        &base.join("fixtures/protected/encrypted"),
        &in_place.join("deletion"),
    )?;
    Ok(())
}
