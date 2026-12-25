//! End-to-end tests for editable Go documents. All writes are in test
//! directories. The fixed passwords belong only to the synthetic fixtures.
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};
use videron_map::{
    save_layout::Layout,
    storage::{LOCKED, Store},
    vault::{Envelope, PASSWORD, PROJECT, SPACE, SYNC},
};

const FILE_PW: &str = "workspace-fixture-only";
const NOTE_PW: &str = "document-fixture-only";
const SECRET: &str = "Hidden title 9f6b";
const SECOND: &str = "Ещё одна закрытая запись 55dd";
const PUBLIC: &str = "Карта похода 21d8";

fn visit_files(directory: &Path, callback: &mut impl FnMut(&Path)) {
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            visit_files(&entry.path(), callback)
        } else {
            assert!(kind.is_file());
            callback(&entry.path());
        }
    }
}

fn workspace(kind: &str) -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let src = Path::new("fixtures/protected").join(kind);
    visit_files(&src, &mut |p| {
        let dest = dir.path().join(p.strip_prefix(&src).unwrap());
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(p, dest).unwrap();
    });
    let path = dir.path().join("Videron.space");
    (dir, path)
}

fn assert_no_leaks(directory: &Path, encrypted: bool) {
    visit_files(directory, &mut |p| {
        let raw = fs::read_to_string(p).unwrap();
        for secret in [SECRET, SECOND, NOTE_PW, FILE_PW, "Полевой журнал"] {
            assert!(
                !raw.contains(secret),
                "private value exposed by {}",
                p.display()
            );
        }
        if encrypted {
            assert!(!raw.contains(PUBLIC));
            let scope = if p.file_name().unwrap() == "Videron.space" {
                SPACE
            } else {
                SYNC
            };
            Envelope::parse(raw.as_bytes(), scope).unwrap();
        }
    });
}

#[test]
fn encrypted_workspace_repeated_saves_preserve_notes_media_positions_and_ancestry() {
    let (dir, path) = workspace("encrypted");
    let original = fs::read(&path).unwrap();
    assert!(matches!(Store::open(&path, None), Err(LOCKED)));
    assert!(matches!(
        Store::open(&path, Some("incorrect")),
        Err(PASSWORD)
    ));
    let mut edit = Store::open(&path, Some(FILE_PW)).unwrap();
    assert!(edit.store.encrypted());
    assert!(edit.store.protected("log"));
    assert!(!edit.store.protected("scheme"));
    assert!(!edit.file.documents.contains_key("log"));
    assert!(matches!(
        edit.store.unlock("log", "wrong password"),
        Err(PASSWORD)
    ));
    assert!(edit.store.rename("log", None, SECRET).is_err());
    let mut note = edit.store.unlock("log", NOTE_PW).unwrap();
    let media = note.source().unwrap().open().files;
    assert_eq!(media.len(), 2);
    assert_eq!(note.title(), "Полевой журнал");
    assert!(
        edit.store
            .rename("scheme", Some(&mut note), SECRET)
            .is_err()
    );
    assert!(edit.store.rename("log", Some(&mut note), "a\nb").is_err());
    assert!(original == fs::read(&path).unwrap());
    let mut stale_token = edit.store.unlock("log", NOTE_PW).unwrap();
    let prior = edit.history.take().unwrap().unwrap().list().unwrap();
    assert_eq!(prior.revisions.len(), 2);

    let mut parent = prior.revisions[0].id.clone();
    assert!(!edit.store.changed(&Layout::capture(&edit.file.maps)));
    for (i, title) in [SECRET, SECOND].into_iter().enumerate() {
        edit.store.rename("log", Some(&mut note), title).unwrap();
        assert_eq!(note.title(), title);
        assert!(
            edit.store
                .rename("log", Some(&mut stale_token), "older change")
                .is_err()
        );
        if i == 0 {
            edit.store.rename("scheme", None, PUBLIC).unwrap();
        }
        let node = edit.file.maps[0]
            .scene
            .nodes
            .iter_mut()
            .find(|n| n.id == "log")
            .unwrap();
        node.pos.x += 17.;
        let layout = Layout::capture(&edit.file.maps);
        assert!(edit.store.changed(&layout));
        let history = edit.store.save(&layout).unwrap().unwrap().unwrap();
        assert!(!edit.store.changed(&Layout::capture(&edit.file.maps)));
        let list = history.list().unwrap();
        assert_eq!(list.warning, None);
        assert_eq!(list.revisions.len(), 3 + i);
        assert_eq!(list.revisions[1].id, parent);
        parent = list.revisions[0].id.clone();
        let raw = history.read(&list.revisions[0]).unwrap();
        assert!(raw.contains(PUBLIC));
        assert!(!raw.contains(title));
        assert_no_leaks(dir.path(), true);
    }
    let reopened = Store::open(&path, Some(FILE_PW)).unwrap();
    let restored = reopened.store.unlock("log", NOTE_PW).unwrap();
    assert_eq!(restored.title(), SECOND);
    assert_eq!(note.plain(), restored.plain());
    let files = restored.source().unwrap().open().files;
    assert_eq!(files.len(), media.len());
    for (a, b) in files.iter().zip(media) {
        assert!(a.data == b.data);
    }
    let nodes = &reopened.file.maps[0].scene.nodes;
    assert_eq!(
        nodes.iter().find(|n| n.id == "scheme").unwrap().title,
        PUBLIC
    );
    let log = nodes.iter().find(|n| n.id == "log").unwrap();
    assert_eq!(log.pos.x, -84.);
    assert!(!log.title.contains(SECOND));
    assert!(!reopened.file.documents.contains_key("log"));
}

#[test]
fn plaintext_space_protects_note_and_history_and_refuses_a_stale_editor() {
    let (dir, path) = workspace("open");
    let mut first = Store::open(&path, None).unwrap();
    let mut other = first.store.clone();
    let layout = Layout::capture(&first.file.maps);
    let mut secret = first.store.unlock("log", NOTE_PW).unwrap();
    first
        .store
        .rename("log", Some(&mut secret), SECRET)
        .unwrap();
    first.store.save(&layout).unwrap();
    let committed = fs::read(&path).unwrap();
    let mut before = 0;
    visit_files(dir.path(), &mut |_| before += 1);
    other.rename("scheme", None, "stale change").unwrap();
    assert!(other.save(&layout).is_err());
    assert!(other.changed(&layout));
    let mut after = 0;
    visit_files(dir.path(), &mut |_| after += 1);
    assert_eq!(before, after);
    assert!(committed == fs::read(&path).unwrap());
    assert_no_leaks(dir.path(), false);
    let session = Store::open(&path, None).unwrap();
    assert!(!session.store.encrypted());
    assert_eq!(
        session.store.unlock("log", NOTE_PW).unwrap().title(),
        SECRET
    );
}

#[test]
fn encrypted_copy_is_standalone_never_downgrades_or_replaces_a_file() {
    let (_source, path) = workspace("open");
    let edit = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&edit.file.maps);
    let copies = tempdir().unwrap();
    let dest = copies.path().join("Portable.space");
    assert_eq!(edit.store.encrypted_copy(&layout, &dest, None), Err(LOCKED));
    assert!(
        edit.store
            .encrypted_copy(&layout, &dest, Some("short"))
            .is_err()
    );
    assert!(!dest.exists());
    edit.store
        .encrypted_copy(&layout, &dest, Some(FILE_PW))
        .unwrap();
    let original = fs::read(&dest).unwrap();
    assert!(matches!(Store::open(&dest, None), Err(LOCKED)));
    let protected = Store::open(&dest, Some(FILE_PW)).unwrap();
    assert!(protected.history.is_none());
    assert!(
        protected
            .store
            .encrypted_copy(&layout, &dest, None)
            .is_err()
    );
    assert!(original == fs::read(&dest).unwrap());
    let another = copies.path().join("Another.space");
    protected
        .store
        .encrypted_copy(&layout, &another, None)
        .unwrap();
    let raw = fs::read(&another).unwrap();
    assert!(raw != original);
    Envelope::parse(&raw, SPACE).unwrap();
    let mut restored = Store::open(&another, Some(FILE_PW)).unwrap();
    assert!(restored.history.is_none());
    assert_eq!(
        restored.store.unlock("log", NOTE_PW).unwrap().title(),
        "Полевой журнал"
    );
    assert!(restored.store.save(&layout).unwrap().is_none());
    assert!(!copies.path().join(".videron-sync").exists());
}

#[test]
fn encrypted_copy_starts_separate_history_without_mutating_the_source_graph() {
    let (source, path) = workspace("open");
    let snapshot = || {
        let mut files = std::collections::BTreeMap::new();
        visit_files(source.path(), &mut |p| {
            files.insert(p.to_owned(), fs::read(p).unwrap());
        });
        files
    };
    let original = Store::open(&path, None).unwrap();
    let before = snapshot();
    let destination = tempdir().unwrap();
    let copy = destination.path().join("Videron.space");
    original
        .store
        .encrypted_copy(&Layout::capture(&original.file.maps), &copy, Some(FILE_PW))
        .unwrap();
    let protected = Store::open(&copy, Some(FILE_PW)).unwrap();
    assert!(protected.history.is_none());
    let layout = Layout::capture(&protected.file.maps);
    let videron_map::storage::FolderPlan::Ready(start) =
        protected.store.start_history(&layout).unwrap()
    else {
        panic!("expected new history")
    };
    let started = start.commit().unwrap();
    assert!(started.store.encrypted());
    let reopened = Store::open(&copy, Some(FILE_PW)).unwrap();
    assert_eq!(
        reopened
            .history
            .unwrap()
            .unwrap()
            .list()
            .unwrap()
            .revisions
            .len(),
        1
    );
    assert_eq!(
        reopened.store.unlock("log", NOTE_PW).unwrap().title(),
        "Полевой журнал"
    );
    assert!(matches!(Store::open(&copy, None), Err(LOCKED)));
    assert_no_leaks(destination.path(), true);
    assert!(snapshot() == before);
}

#[test]
fn wrong_note_id_and_duplicate_fields_never_unlock_or_mutate_a_file() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let original = fs::read("fixtures/protected/open/Videron.space").unwrap();
    let mut doc: Value = serde_json::from_slice(&original).unwrap();
    doc["space"]["notes"][0]["id"] = "other-id".into();
    let changed = doc.to_string();
    fs::write(&path, &changed).unwrap();
    let mut edit = Store::open(&path, None).unwrap();
    assert!(edit.store.unlock("other-id", NOTE_PW).is_err());
    assert!(edit.store.unlock("log", NOTE_PW).is_err());
    assert!(edit.store.rename("other-id", None, "plain title").is_err());
    assert!(fs::read_to_string(&path).unwrap() == changed);
    let duplicate = r#"{"name":"x","areas":[],"notes":[{"id":"a","title":"one","title":"two"}]}"#;
    fs::write(&path, duplicate).unwrap();
    assert!(Store::open(&path, None).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), duplicate);
}

#[test]
fn original_go_047_library_and_space_remain_encrypted_after_rename() {
    let dir = tempdir().unwrap();
    for (file, scope) in [("library.json", PROJECT), ("Videron.space", SPACE)] {
        let path = dir.path().join(file);
        fs::copy(Path::new("fixtures/protected/v047").join(file), &path).unwrap();
        let mut edit = Store::open(&path, Some(FILE_PW)).unwrap();
        assert_eq!(edit.store.library(), scope == PROJECT);
        let mut old = edit.store.unlock("compat-note", NOTE_PW).unwrap();
        assert_eq!(old.title(), "Release 0.47");
        edit.store
            .rename("compat-note", Some(&mut old), SECRET)
            .unwrap();
        edit.store.save(&Layout::capture(&edit.file.maps)).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        Envelope::parse(raw.as_bytes(), scope).unwrap();
        assert!(!raw.contains(SECRET));
        let restored = Store::open(&path, Some(FILE_PW)).unwrap();
        assert_eq!(
            restored
                .store
                .unlock("compat-note", NOTE_PW)
                .unwrap()
                .title(),
            SECRET
        );
    }
}
#[test]
fn encrypted_library_copy_with_new_password_keeps_inactive_spaces_and_note_keys() {
    let original = Path::new("fixtures/protected/library.json");
    let session = Store::open(original, Some(FILE_PW)).unwrap();
    let dir = tempdir().unwrap();
    let dest = dir.path().join("library.json");
    let layout = Layout::capture(&session.file.maps);
    let new_pw = "different-fixture-only";
    session
        .store
        .encrypted_copy(&layout, &dest, Some(new_pw))
        .unwrap();
    assert!(matches!(Store::open(&dest, Some(FILE_PW)), Err(PASSWORD)));
    let copy = Store::open(&dest, Some(new_pw)).unwrap();
    assert!(copy.store.library());
    assert_eq!(
        copy.store.unlock("log", NOTE_PW).unwrap().title(),
        "Полевой журнал"
    );
    let document = fs::read(&dest).unwrap();
    let (_, bytes) = Envelope::parse(&document, PROJECT)
        .unwrap()
        .unlock(new_pw, "")
        .unwrap();
    let library: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(library["spaces"]["archive"]["name"], "Архив");
    assert_eq!(library["active"], "personal");
    assert_eq!(library["language"], "ru");
}
#[test]
fn edit_keeps_extension_numbers_and_rejects_ambiguous_documents() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("numbers.space");
    let payload = r#"{"format":"videron.space","version":1,"extra":98765432101234567890123,"space":{"areas":[],"notes":[{"id":"a","body":[],"tags":[],"links":[],"title":"a","weight":2.7500}],"ext":0.12345678901234567890123456789}}"#;
    fs::write(&path, payload).unwrap();
    assert!(Store::open(&path, Some("file used to have a password")).is_err());
    let mut session = Store::open(&path, None).unwrap();
    session.store.rename("a", None, "Renamed").unwrap();
    session
        .store
        .save(&Layout::capture(&session.file.maps))
        .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    for token in [
        "98765432101234567890123",
        "0.12345678901234567890123456789",
        "2.7500",
    ] {
        assert!(text.contains(token), "{token}");
    }
    fs::write(&path, payload.replace("\"id\":", "\"id\":\"b\",\"id\":")).unwrap();
    assert!(Store::open(&path, None).is_err());
}

#[test]
fn failed_protection_changes_nothing_and_a_successful_one_locks_the_projection() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let original = r#"{"format":"videron.space","version":1,"space":{"areas":[],"notes":[{"id":"a","title":"Sensitive name","body":[{"type":"paragraph","runs":[{"text":"Private message"}]}],"tags":["privateTag"],"links":[],"x":1,"y":1}]}}"#;
    fs::write(&path, original).unwrap();
    let mut open = Store::open(&path, None).unwrap();
    open.file.maps[0].scene.nodes[0].pos.x = 73.;
    let layout = Layout::capture(&open.file.maps);
    assert!(open.store.protect_note("a", "short", &layout).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    let sealed = open.store.protect_note("a", NOTE_PW, &layout).unwrap();
    let current = fs::read_to_string(&path).unwrap();
    for value in ["Sensitive name", "Private message", "privateTag", NOTE_PW] {
        assert!(!current.contains(value));
    }
    assert!(sealed.file.maps[0].scene.nodes[0].plain.is_empty());
    assert_eq!(sealed.file.maps[0].scene.nodes[0].pos.x, 73.);
    assert_eq!(
        sealed.store.unlock("a", NOTE_PW).unwrap().plain(),
        "Private message"
    );
    assert!(open.store.save(&layout).is_err());
}
