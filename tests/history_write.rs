use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, sync::Arc};
use videron_map::{
    history_write::prepare,
    legacy_history::History,
    save_layout::Layout,
    storage::{Checkpoint, Store},
    vault::{Envelope, SPACE, SYNC},
};

fn copy_fixture(source: &Path, out: &Path) {
    fs::create_dir_all(out).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let dst = out.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_fixture(&entry.path(), &dst);
        } else {
            fs::copy(entry.path(), dst).unwrap();
        }
    }
}

fn digest(raw: impl AsRef<[u8]>) -> [u8; 32] {
    Sha256::digest(raw).into()
}

#[test]
fn encrypted_go_history_roundtrips_with_its_original_lineage_and_key() {
    let tmp = tempfile::tempdir().unwrap();
    copy_fixture(Path::new("fixtures/protected/encrypted"), tmp.path());
    let path = tmp.path().join("Videron.space");
    let raw = fs::read(&path).unwrap();
    let (key, clear) = Envelope::parse(&raw, SPACE)
        .unwrap()
        .unlock("workspace-fixture-only", "")
        .unwrap();
    let key = Arc::new(key);
    let payload = std::str::from_utf8(&clear).unwrap();
    let history = History::from_unlocked(&path, &raw, payload, key.clone())
        .unwrap()
        .unwrap();
    let versions = history.list().unwrap();
    assert_eq!(versions.warning, None);
    assert_eq!(versions.revisions.len(), 2);
    for rev in &versions.revisions {
        let read: Value = serde_json::from_str(&history.read(rev).unwrap()).unwrap();
        let log = read["notes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "log")
            .unwrap();
        assert_eq!(log["sealed"], true);
        assert!(log.get("title").is_none());
    }
    let mut changed: Value = serde_json::from_str(payload).unwrap();
    changed["name"] = "private <archive> & test".into();
    let input = changed.to_string();
    assert!(prepare(&path, digest(&raw), &input, None).is_err());
    let result = prepare(&path, digest(&raw), &input, Some(&key)).unwrap();
    assert_eq!(raw, fs::read(&path).unwrap());
    let sealed = key.seal(SPACE, "", result.as_bytes()).unwrap();
    fs::write(&path, &sealed).unwrap();
    assert!(history.list().is_err());
    assert!(prepare(&path, digest(&raw), &input, Some(&key)).is_err());
    let reopened = History::from_unlocked(&path, sealed.as_bytes(), &result, key.clone())
        .unwrap()
        .unwrap();
    let updated = reopened.list().unwrap();
    assert_eq!(updated.warning, None);
    assert_eq!(updated.revisions.len(), 3);
    assert_eq!(updated.revisions[1].id, versions.revisions[0].id);
    let head: Value = serde_json::from_str(&reopened.read(&updated.revisions[0]).unwrap()).unwrap();
    assert_eq!(head["name"], changed["name"]);
    assert_eq!(
        prepare(&path, digest(&sealed), &result, Some(&key)).unwrap(),
        result
    );
    let archive = tmp
        .path()
        .join(".videron-sync")
        .join(changed["_videronSync"]["lineage"].as_str().unwrap());
    for kind in ["objects", "revisions"] {
        for entry in fs::read_dir(archive.join(kind)).unwrap() {
            let bytes = fs::read_to_string(entry.unwrap().path()).unwrap();
            assert!(!bytes.contains("private"));
            Envelope::parse(bytes.as_bytes(), SYNC).unwrap();
        }
    }
    let record = archive
        .join("revisions")
        .join(format!("{}.json", updated.revisions[0].id));
    fs::write(&record, b"{}").unwrap();
    assert!(reopened.list().is_err());
    assert!(prepare(&path, digest(&sealed), &result, Some(&key)).is_err());
    assert_eq!(fs::read(&record).unwrap(), b"{}");
}

#[test]
fn plain_go_archive_reuses_large_images_and_never_replaces_a_stale_head() {
    let tmp = tempfile::tempdir().unwrap();
    copy_fixture(Path::new("fixtures/journal"), tmp.path());
    let path = tmp.path().join("Videron.space");
    let raw = fs::read_to_string(&path).unwrap();
    let mut doc: Value = serde_json::from_str(&raw).unwrap();
    let space = &mut doc["space"];
    let archive = tmp
        .path()
        .join(".videron-sync")
        .join(space["_videronSync"]["lineage"].as_str().unwrap());
    let count = || fs::read_dir(archive.join("objects")).unwrap().count();
    let before = count();
    let mut bad = space.clone();
    bad["_videronSync"]["head"] = "0".repeat(64).into();
    assert!(prepare(&path, digest(&raw), &bad.to_string(), None).is_err());
    space["notes"][0]["title"] = "Edited <Rust> \u{2028} & 🌱".into();
    let input = space.to_string();
    assert!(prepare(&path, [0; 32], &input, None).is_err());
    assert_eq!(count(), before);
    let result = prepare(&path, digest(&raw), &input, None).unwrap();
    assert_eq!(count(), before + 1);
    let content = format!(r#"{{"format":"videron.space","version":1,"space":{result}}}"#);
    fs::write(&path, &content).unwrap();
    let history = History::from_document(&path, &content).unwrap().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.revisions.len(), 4);
    assert_eq!(list.revisions[1].id, space["_videronSync"]["head"]);
    let latest: Value = serde_json::from_str(&history.read(&list.revisions[0]).unwrap()).unwrap();
    assert_eq!(latest["notes"], space["notes"]);
}

#[test]
fn new_go_folder_gets_a_root_before_the_first_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let mut space =
        json!({"name":"Before","areas":[],"notes":[],"_videronSync":{"lineage":"a".repeat(64)}});
    let raw = space.to_string();
    fs::write(&path, &raw).unwrap();
    space["name"] = "After".into();
    let result = prepare(&path, digest(raw), &space.to_string(), None).unwrap();
    fs::write(&path, &result).unwrap();
    let history = History::from_document(&path, &result).unwrap().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.revisions.len(), 2);
    for (revision, name) in list.revisions.iter().zip(["After", "Before"]) {
        let snapshot: Value = serde_json::from_str(&history.read(revision).unwrap()).unwrap();
        assert_eq!(snapshot["name"], name);
    }
}

#[test]
fn first_desktop_save_without_head_recovers_the_base_and_tracks_note_order() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let lineage = "e".repeat(64);
    let archive = tmp.path().join(".videron-sync").join(&lineage);
    let original = json!({
        "format":"videron.space","version":1,"vendor":"wrapper",
        "space":{"name":"Folder","areas":[],"_videronSync":{"lineage":lineage},
            "plugin":{"order":[3,1,2]},
            "notes":[
                {"id":"a","title":"A","body":[],"custom":{"value":true}},
                {"id":"b","title":"B","body":[],"custom":"retained in history"},
                {"id":"c","title":"C","body":[],"custom":"x".repeat(80_000)},
                {"id":"d","title":"D","body":[]}
            ]}
    });
    let source = original.to_string();
    fs::write(&path, &source).unwrap();
    assert!(History::from_document(&path, &source).unwrap().is_none());
    {
        let mut f = Store::open(&path, None).unwrap();
        f.store.edit_note("a", "Я", &[]).unwrap();
        let layout = Layout::capture(&f.file.maps);
        assert_eq!(f.store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    assert!(!archive.exists());
    {
        let mut f = Store::open(&path, None).unwrap();
        assert!(f.store.recovered());
        f.store.flush(&Layout::capture(&f.file.maps)).unwrap();
    }
    let first = fs::read_to_string(&path).unwrap();
    let mut doc: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(doc["vendor"], original["vendor"]);
    let edited = doc["space"]["notes"].clone();
    assert_eq!(edited[0]["title"], "Я");
    assert_eq!(edited[0]["custom"], original["space"]["notes"][0]["custom"]);
    assert_eq!(
        &edited.as_array().unwrap()[1..],
        &original["space"]["notes"].as_array().unwrap()[1..]
    );

    // A client changes order and membership against a known head. The
    // manifest changes, while every surviving note keeps its object.
    let count = || fs::read_dir(archive.join("objects")).unwrap().count();
    let objects = count();
    let reordered = json!([edited[3], edited[0], edited[2]]);
    doc["space"]["notes"] = reordered.clone();
    let prepared = prepare(&path, digest(&first), &doc["space"].to_string(), None).unwrap();
    assert_eq!(count(), objects);
    assert_eq!(fs::read_to_string(&path).unwrap(), first);
    doc["space"] = serde_json::from_str(&prepared).unwrap();
    let latest = doc.to_string();
    fs::write(&path, &latest).unwrap();
    let history = History::from_document(&path, &latest).unwrap().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.warning, None);
    assert_eq!(list.revisions.len(), 3);
    for (revision, notes) in
        list.revisions
            .iter()
            .zip([&reordered, &edited, &original["space"]["notes"]])
    {
        let state: Value = serde_json::from_str(&history.read(revision).unwrap()).unwrap();
        assert_eq!(&state["notes"], notes);
        assert_eq!(state["plugin"], original["space"]["plugin"]);
    }
}

#[test]
fn single_append_verifies_all_old_records_before_publishing_a_revision() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let lineage = "c".repeat(64);
    let notes = (0..160)
        .map(|i| json!({"id":format!("n-{i}"), "title":format!("Note {i}")}))
        .collect::<Vec<_>>();
    let raw =
        json!({"name":"Existing", "areas":[], "notes": notes, "_videronSync":{"lineage":lineage}})
            .to_string();
    fs::write(&path, &raw).unwrap();
    let base = prepare(&path, digest(&raw), &raw, None).unwrap();
    fs::write(&path, &base).unwrap();

    let archive = tmp.path().join(".videron-sync").join(lineage);
    let revisions = || fs::read_dir(archive.join("revisions")).unwrap().count();
    let record = fs::read_dir(archive.join("objects"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .max()
        .unwrap();
    let old = fs::read(&record).unwrap();
    fs::write(&record, b"{}").unwrap();
    let mut next: Value = serde_json::from_str(&base).unwrap();
    next["notes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"new"}));
    let payload = next.to_string();
    assert!(prepare(&path, digest(&base), &payload, None).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), base);
    assert_eq!(revisions(), 1);
    assert_eq!(fs::read(&record).unwrap(), b"{}");

    fs::write(record, old).unwrap();
    let result = prepare(&path, digest(&base), &payload, None).unwrap();
    fs::write(&path, &result).unwrap();
    let history = History::from_document(&path, &result).unwrap().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.revisions.len(), 2);
    for (revision, count) in list.revisions.iter().zip([161, 160]) {
        let saved: Value = serde_json::from_str(&history.read(revision).unwrap()).unwrap();
        assert_eq!(saved["notes"].as_array().unwrap().len(), count);
    }
}

#[test]
fn unsafe_archive_path_and_wrong_lineage_cannot_publish_records() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let mut space =
        json!({"name":"Before","areas":[],"notes":[],"_videronSync":{"lineage":"../other"}});
    let raw = space.to_string();
    fs::write(&path, &raw).unwrap();
    assert!(prepare(&path, digest(&raw), &raw, None).is_err());
    let archive = tmp.path().join(".videron-sync");
    assert!(!archive.exists());
    let elsewhere = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(elsewhere.path(), &archive).unwrap();
    #[cfg(windows)]
    if let Err(e) = std::os::windows::fs::symlink_dir(elsewhere.path(), &archive) {
        if e.raw_os_error() == Some(1314) {
            return;
        }
        panic!("{e}");
    }
    space["_videronSync"]["lineage"] = "d".repeat(64).into();
    let raw = space.to_string();
    fs::write(&path, &raw).unwrap();
    space["name"] = "After".into();
    assert!(prepare(&path, digest(&raw), &space.to_string(), None).is_err());
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    assert_eq!(fs::read_to_string(path).unwrap(), raw);
}
