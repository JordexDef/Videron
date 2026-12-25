//! All operations use disposable copies of synthetic Go files.
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use tempfile::{TempDir, tempdir};
use videron_map::{
    save_layout::Layout,
    storage::{LOCKED, Store},
    vault::{Envelope, SPACE},
};

const FILE_PW: &str = "workspace-fixture-only";
const NOTE_PW: &str = "document-fixture-only";

fn fixture(name: &str) -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let source = PathBuf::from("fixtures/protected").join(name);
    let path = dir.path().join(source.file_name().unwrap());
    fs::copy(source, &path).unwrap();
    (dir, path)
}

#[test]
fn encrypted_library_switch_preserves_edits_and_reopens_the_latest_space() {
    let (_dir, path) = fixture("library.json");
    let mut current = Store::open(&path, Some(FILE_PW)).unwrap();
    let access = current.store.access().unwrap();
    assert_eq!(current.store.active(), Some("personal"));
    let spaces = current.store.spaces();
    assert_eq!(spaces.len(), 2);
    assert!(spaces.contains(&("archive".into(), "Архив".into())));
    let before = fs::read(&path).unwrap();
    current.store.switch("personal").unwrap();
    assert!(fs::read(&path).unwrap() == before);

    let mut log = current.store.unlock("log", NOTE_PW).unwrap();
    current
        .store
        .rename("log", Some(&mut log), "Новая запись")
        .unwrap();
    current
        .store
        .rename("scheme", None, "Новое название")
        .unwrap();
    assert!(current.store.switch("archive").is_err());
    let nodes = &mut current.file.maps[0].scene.nodes;
    let node = nodes.iter_mut().find(|n| n.id == "log").unwrap();
    node.pos.x += 33.;
    let x = node.pos.x;
    current
        .store
        .save(&Layout::capture(&current.file.maps))
        .unwrap();
    let archive = current.store.switch("archive").unwrap();
    assert_eq!(archive.store.active(), Some("archive"));
    assert!(archive.store.public_title("scheme").is_none());
    assert!(current.store.switch("archive").is_err());
    assert!(current.store.switch("personal").is_err());
    drop(current);
    drop(archive);
    assert!(matches!(Store::open(&path, None), Err(LOCKED)));
    let from_disk = access.reopen(&path).unwrap();
    assert_eq!(from_disk.store.active(), Some("archive"));
    let current = from_disk.store.switch("personal").unwrap();
    assert!(current.store.reopen_note("log", &log.access()).is_err());
    assert_eq!(
        current.store.unlock("log", NOTE_PW).unwrap().title(),
        "Новая запись"
    );
    let from_disk = Store::open(&path, Some(FILE_PW)).unwrap();
    assert_eq!(from_disk.store.active(), Some("personal"));
    assert_eq!(
        from_disk.store.public_title("scheme"),
        Some("Новое название")
    );
    let nodes = &from_disk.file.maps[0].scene.nodes;
    assert_eq!(nodes.iter().find(|n| n.id == "log").unwrap().pos.x, x);
    let disk = fs::read_to_string(path).unwrap();
    for secret in ["Новая запись", "Новое название", FILE_PW, NOTE_PW] {
        assert!(!disk.contains(secret));
    }
}

#[test]
fn two_encrypted_files_resume_independently_without_reusing_private_notes() {
    let (_first_dir, first) = fixture("v047/Videron.space");
    let (_second_dir, second) = fixture("encrypted/Videron.space");
    let active = Store::open(&first, Some(FILE_PW)).unwrap();
    let first_access = active.store.access().unwrap();
    drop(active);
    let active = Store::open(&second, Some(FILE_PW)).unwrap();
    let second_access = active.store.access().unwrap();
    assert!(active.store.protected("log"));
    drop(active);

    let mut active = first_access.reopen(&first).unwrap();
    let mut note = active.store.unlock("compat-note", NOTE_PW).unwrap();
    active
        .store
        .rename("compat-note", Some(&mut note), "Записано")
        .unwrap();
    let stale = note.access();
    drop(note);
    active
        .store
        .save(&Layout::capture(&active.file.maps))
        .unwrap();
    drop(active);
    assert!(
        second_access
            .reopen(&second)
            .unwrap()
            .store
            .protected("log")
    );
    let active = first_access.reopen(&first).unwrap();
    assert!(active.store.reopen_note("compat-note", &stale).is_err());
    assert_eq!(
        active.store.unlock("compat-note", NOTE_PW).unwrap().title(),
        "Записано"
    );
    drop((stale, active, first_access, second_access));
    for path in [first, second] {
        assert!(matches!(Store::open(&path, None), Err(LOCKED)));
    }
}

#[test]
fn file_handle_requires_same_path_scope_key_authentication_and_lineage() {
    let (dir, path) = fixture("encrypted/Videron.space");
    let session = Store::open(&path, Some(FILE_PW)).unwrap();
    let access = session.store.access().unwrap();
    assert!(session.store.spaces().is_empty());
    assert_eq!(session.store.active(), None);
    assert!(session.store.switch("personal").is_err());
    drop(session);
    let other = dir.path().join("other.space");
    fs::copy(&path, &other).unwrap();
    assert!(matches!(access.reopen(&other), Err(LOCKED)));
    let original = fs::read(&path).unwrap();
    let (key, raw) = Envelope::parse(&original, SPACE)
        .unwrap()
        .unlock(FILE_PW, "")
        .unwrap();
    let mut data: Value = serde_json::from_slice(&raw).unwrap();
    let mut forged: Value = serde_json::from_slice(&original).unwrap();
    let mut ciphertext = forged["data"].as_str().unwrap().to_owned();
    let next = if ciphertext.starts_with('A') {
        "B"
    } else {
        "A"
    };
    ciphertext.replace_range(0..1, next);
    forged["data"] = ciphertext.into();
    data["_videronSync"]["lineage"] = "other-lineage".into();
    for replacement in [
        raw.to_vec(),
        fs::read("fixtures/protected/library.json").unwrap(),
        fs::read("fixtures/protected/v047/Videron.space").unwrap(),
        serde_json::to_vec(&forged).unwrap(),
        key.seal(SPACE, "", &serde_json::to_vec(&data).unwrap())
            .unwrap()
            .into_bytes(),
    ] {
        fs::write(&path, &replacement).unwrap();
        assert!(matches!(access.reopen(&path), Err(LOCKED)));
        assert!(fs::read(&path).unwrap() == replacement);
    }
    fs::write(&path, original).unwrap();
    assert!(
        access
            .reopen(&path.canonicalize().unwrap())
            .unwrap()
            .store
            .encrypted()
    );
}

#[test]
fn private_note_requires_the_original_session_id_and_exact_ciphertext() {
    let (dir, path) = fixture("library.json");
    let mut current = Store::open(&path, Some(FILE_PW)).unwrap();
    let note = current.store.unlock("log", NOTE_PW).unwrap();
    let old = note.access();
    drop(note);
    let mut reopened = current.store.clone().reopen_note("log", &old).unwrap();
    assert_eq!(reopened.title(), "Полевой журнал");
    assert!(current.store.reopen_note("scheme", &old).is_err());
    let other = dir.path().join("other.json");
    fs::copy(&path, &other).unwrap();
    let mut copy = Store::open(&other, Some(FILE_PW)).unwrap();
    assert!(copy.store.reopen_note("log", &old).is_err());
    assert!(
        copy.store
            .rename("log", Some(&mut reopened), "Stale edit")
            .is_err()
    );
    let second = current.store.access().unwrap().reopen(&path).unwrap();
    assert!(second.store.reopen_note("log", &old).is_err());
    current
        .store
        .rename("log", Some(&mut reopened), "Сохранено")
        .unwrap();
    let new = reopened.access();
    drop(reopened);
    current
        .store
        .save(&Layout::capture(&current.file.maps))
        .unwrap();
    assert!(current.store.reopen_note("log", &old).is_err());
    assert_eq!(
        current.store.reopen_note("log", &new).unwrap().title(),
        "Сохранено"
    );
    fs::copy(&other, &path).unwrap();
    assert!(current.store.reopen_note("log", &new).is_err());
}

#[test]
fn switch_never_follows_external_paths_or_publishes_invalid_spaces() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("catalog.json");
    let mut doc = json!({
        "version":3, "active":"personal", "extension":{"value":true},
        "spaces":{
            "personal":{"notes":[], "areas":[]},
            "demo":{"notes":[], "areas":[]},
            "external":{"name":"External","folder":"unknown","encrypted":true},
            "invalid":{"name":"Broken", "areas":[], "notes":[{}]}
        }
    });
    let bytes = serde_json::to_vec(&doc).unwrap();
    fs::write(&path, &bytes).unwrap();
    let first = Store::open(&path, None).unwrap();
    assert!(first.store.access().is_none());
    let spaces = first.store.spaces();
    assert!(spaces.contains(&("personal".into(), "Личное".into())));
    assert!(spaces.contains(&("demo".into(), "Пример карты".into())));
    assert!(!spaces.iter().any(|(id, _)| id == "external"));
    for id in ["missing", "external", "invalid"] {
        assert!(first.store.switch(id).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    let second = first.store.switch("demo").unwrap();
    assert_eq!(second.store.active(), Some("demo"));
    doc["active"] = "demo".into();
    let disk: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(disk, doc);
}
