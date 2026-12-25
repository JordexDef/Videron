//! Drop every handle after the checkpoint, before the next document commit.
//! Each reopen must be replayable against the exact document still on disk.
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::tempdir;
use videron_map::{
    save_layout::Layout,
    storage::{Checkpoint, OpenFile, Store},
};

fn library() -> Value {
    json!({
        "version":3,"active":"personal","spaces":{
            "personal":{"areas":[],"notes":[
                {"id":"a","title":"one","links":["b"],"body":[],"tags":[],"x":1,"y":2},
                {"id":"b","title":"two","links":["a"],"body":[],"tags":[],"x":3,"y":4},
                {"id":"c","title":"three","links":["b","a"],"body":[],"tags":[],"x":5,"y":6}
            ]},
            "other":{"areas":[],"notes":[{"id":"a","title":"unrelated","links":["b"]}]}
        }
    })
}

fn delete(f: &mut OpenFile, ids: &[&str]) {
    let ids: Vec<_> = ids.iter().map(|s| s.to_string()).collect();
    f.file
        .board
        .delete_notes(&mut f.file.maps, 0, &ids, &mut f.store)
        .unwrap();
}

fn undo(f: &mut OpenFile) {
    f.file
        .board
        .history_with_store(&mut f.file.maps, false, &mut f.store)
        .unwrap();
}

fn interrupt(file: OpenFile) {
    let layout = Layout::capture(&file.file.maps);
    assert_eq!(file.store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
}

fn journal(dir: &Path) -> Vec<u8> {
    let pending = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|p| p.extension().is_some_and(|ext| ext == "pending"))
        .unwrap();
    fs::read(pending).unwrap()
}

#[test]
fn checkpoint_and_direct_write_preserve_relative_order_deletion_and_unknown_fields() {
    let dir = tempdir().unwrap();
    let mut source = library();
    source["vendor"] = json!({"view":"custom"});
    let active = &mut source["spaces"]["personal"];
    active["areas"] = json!([{"id":"side","title":"Side"}]);
    active["mapInk"] = json!([
        {"id":"back","type":"rect","x":1,"y":2,"w":30,"h":40,"extra":{"keep":true}},
        {"id":"side-art","areaId":"side","type":"ellipse","x":3,"y":4,"w":50,"h":60},
        {"id":"front","type":"rect","x":5,"y":6,"w":70,"h":80}
    ]);
    let mut reordered = active["mapInk"].clone();
    reordered.as_array_mut().unwrap().swap(0, 2);
    let notes = source["spaces"]["personal"]["notes"]
        .as_array_mut()
        .unwrap();
    notes.reverse();
    notes[0]["extra"] = json!({"list":[1,2,3]});
    let save = |name: &str, via_journal: bool| {
        let path = dir.path().join(name);
        fs::write(&path, source.to_string()).unwrap();
        let mut f = Store::open(&path, None).unwrap();
        // Change the actual paint order after opening. Art on another
        // page must retain its position in the interleaved Go list.
        f.file.maps[0].ink.swap(0, 1);
        delete(&mut f, &["b"]);
        f.store.rename("c", None, "Edited").unwrap();
        if via_journal {
            interrupt(f);
            assert_eq!(fs::read_to_string(&path).unwrap(), source.to_string());
            // A plain v3 catalog has no sync head. The full checkpoint
            // includes even the unrelated space, not just the changed IDs.
            assert!(String::from_utf8_lossy(&journal(dir.path())).contains("unrelated"));
            f = Store::open(&path, None).unwrap();
            assert!(f.store.recovered());
        }
        f.store.flush(&Layout::capture(&f.file.maps)).unwrap();
        let mut saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["vendor"], source["vendor"]);
        assert_eq!(saved["spaces"]["other"], source["spaces"]["other"]);
        assert_eq!(saved["spaces"]["personal"]["mapInk"], reordered);
        let items = saved["spaces"]["personal"]["notes"].as_array_mut().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["id"], "c");
        assert_eq!(items[0]["title"], "Edited");
        assert_eq!(items[0]["extra"], json!({"list":[1,2,3]}));
        assert_eq!(items[1]["id"], "a");
        // Each separate edit has its own wall clock.
        for item in items {
            item.as_object_mut().unwrap().remove("modified");
        }
        saved
    };
    assert_eq!(save("direct.json", false), save("recovered.json", true));
}

#[test]
fn repeated_crashes_preserve_a_batch_and_leave_the_other_space_alone() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let original = library();
    fs::write(&path, original.to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    file.store.rename("a", None, "discarded-draft").unwrap();
    delete(&mut file, &["a", "b"]);
    interrupt(file);
    assert!(!String::from_utf8_lossy(&journal(dir.path())).contains("discarded-draft"));

    let mut file = Store::open(&path, None).unwrap();
    assert!(file.store.recovered());
    assert_eq!(file.store.public_notes().count(), 1);
    assert_eq!(file.store.public_links("c").count(), 0);
    file.store.rename("c", None, "after resume").unwrap();
    interrupt(file);
    assert_eq!(fs::read_to_string(&path).unwrap(), original.to_string());

    let mut file = Store::open(&path, None).unwrap();
    assert!(file.store.recovered());
    assert_eq!(file.store.public_title("c"), Some("after resume"));
    let layout = Layout::capture(&file.file.maps);
    file.store.flush(&layout).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["spaces"]["other"], original["spaces"]["other"]);
    assert_eq!(
        saved["spaces"]["personal"]["notes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // The disk baseline has advanced. A subsequent compact checkpoint must
    // no longer advertise the earlier deletion.
    file.store.rename("c", None, "after commit").unwrap();
    interrupt(file);
    let file = Store::open(&path, None).unwrap();
    assert!(file.store.recovered());
    assert_eq!(file.store.public_title("c"), Some("after commit"));
    assert!(file.store.public_note("a").is_none());
}

#[test]
fn inflight_delete_acknowledged_after_undo_keeps_the_restored_sealed_note() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let encrypted = dir.path().join("locked.json");
    let note_pw = "note-fixture-only";
    let file_pw = "space-fixture-only";
    fs::write(&path, library().to_string()).unwrap();
    let plain = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&plain.file.maps);
    let protected = plain.store.protect_note("a", note_pw, &layout).unwrap();
    protected
        .store
        .encrypted_copy(
            &Layout::capture(&protected.file.maps),
            &encrypted,
            Some(file_pw),
        )
        .unwrap();
    let mut file = Store::open(&encrypted, Some(file_pw)).unwrap();
    let mut private = file.store.unlock("a", note_pw).unwrap();
    file.store
        .rename("a", Some(&mut private), "private-restored-title")
        .unwrap();
    drop(private);
    delete(&mut file, &["a", "b"]);
    let deleted = Layout::capture(&file.file.maps);
    let mut saving = file.store.clone();
    undo(&mut file);
    saving.save(&deleted).unwrap();
    file.store.acknowledge(saving).unwrap();
    assert!(
        Store::open(&encrypted, Some(file_pw))
            .unwrap()
            .store
            .public_note("b")
            .is_none()
    );
    interrupt(file);
    let pending = journal(dir.path());
    let text = String::from_utf8_lossy(&pending);
    assert!(!text.contains("private-restored-title") && !text.contains("unrelated"));
    assert!(Store::open(&encrypted, Some("wrong-password")).is_err());
    assert_eq!(journal(dir.path()), pending);
    let mut file = Store::open(&encrypted, Some(file_pw)).unwrap();
    assert!(file.store.recovered());
    assert_eq!(file.store.public_links("c").collect::<Vec<_>>(), ["b", "a"]);
    assert_eq!(
        file.store.unlock("a", note_pw).unwrap().title(),
        "private-restored-title"
    );
    // b was restored by the previous checkpoint. Deleting it again cancels
    // just that part of the change, leaving a to be restored and c deleted.
    delete(&mut file, &["b", "c"]);
    interrupt(file);
    let mut file = Store::open(&encrypted, Some(file_pw)).unwrap();
    assert!(file.store.recovered());
    assert!(file.store.protected("a"));
    assert_eq!(file.store.public_notes().count(), 0);
    assert_eq!(file.store.public_links("a").count(), 0);
    file.store.flush(&Layout::capture(&file.file.maps)).unwrap();
    let final_file = Store::open(&encrypted, Some(file_pw)).unwrap();
    assert!(!final_file.store.recovered());
    assert_eq!(
        final_file.store.unlock("a", note_pw).unwrap().title(),
        "private-restored-title"
    );
}

#[test]
fn undo_on_legacy_records_does_not_require_a_modified_timestamp() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bare.json");
    let space = library()["spaces"]["personal"].take();
    fs::write(&path, space.to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    delete(&mut file, &["a", "b"]);
    undo(&mut file);
    file.store.rename("a", None, "still here").unwrap();
    interrupt(file);
    let file = Store::open(&path, None).unwrap();
    assert!(file.store.recovered());
    assert_eq!(file.store.public_title("a"), Some("still here"));
    assert_eq!(file.store.public_note("c"), Some(&space["notes"][2]));
}
