use super::*;
use crate::{history_write::Snapshot, recovery_file::Journal};
use tempfile::tempdir;

const MAIN: &str = "Videron.space";

fn contents(store: &Store) -> Vec<(String, Vec<u8>)> {
    let source = store.server_files().unwrap();
    let mut records = vec![(MAIN.into(), source.main().unwrap().to_vec())];
    for path in source.list().unwrap() {
        let data = source.read(&path).unwrap().to_vec();
        records.push((path, data));
    }
    records.sort();
    records
}

#[test]
fn copies_recent_versions_and_their_chunks_without_exposing_a_now_locked_note() {
    for password in [None, Some("history-password")] {
        let original = tempdir().unwrap();
        let target = tempdir().unwrap();
        let path = target.path().join(MAIN);
        let empty =
            Store::create_workspace(&original.path().join(MAIN), "Initial", password).unwrap();
        let plain = empty
            .store
            .create_note("Private", "pre-lock text", None, 1., 1.)
            .unwrap();
        let id = plain.store.original.index.keys().next().unwrap();
        let locked = plain
            .store
            .protect_note(id, "note-password", &Layout::capture(&plain.file.maps))
            .unwrap();
        let large = "chunk data ".repeat(4400);
        let long = locked
            .store
            .create_note("Attachment", &large, None, 2., 2.)
            .unwrap();
        let newest = long
            .store
            .create_note("Public", "latest version", None, 3., 3.)
            .unwrap();
        let before = contents(&newest.store);
        let total = newest.store.verify_history().unwrap();
        assert!(total >= 5);
        let compact = newest.store.compact_history_copy(&path, 2).unwrap();
        assert_ne!(compact.store.lineage(), newest.store.lineage());
        assert_eq!(compact.store.verify_history().unwrap(), 2);
        let history = compact.history.unwrap().unwrap();
        let list = history.list().unwrap();
        assert!(list.warning.is_none());
        assert_eq!(list.revisions.len(), 2);
        assert!(list.revisions[1].parents.is_empty());
        for rev in &list.revisions {
            let payload = history.read(rev).unwrap();
            assert!(payload.contains(&large));
            assert_eq!(payload.contains("latest version"), rev.depth == 0);
        }
        let after = contents(&compact.store);
        assert!(after.len() < before.len());
        for (_, data) in &after {
            let bytes = std::str::from_utf8(data).unwrap();
            assert!(!bytes.contains("pre-lock text"));
            if password.is_some() {
                assert!(!bytes.contains("latest version"));
                assert!(!bytes.contains("chunk data"));
            }
        }
        if password.is_some() {
            assert!(Store::open(&path, None).is_err());
        }
        let reopened = Store::open(&path, password).unwrap();
        assert_eq!(
            reopened.store.unlock(id, "note-password").unwrap().plain(),
            "pre-lock text"
        );
        let next = reopened
            .store
            .create_note("More", "after compaction", None, 4., 4.)
            .unwrap();
        assert_eq!(next.store.verify_history().unwrap(), 3);
        assert_eq!(contents(&newest.store), before);
    }
}

#[test]
fn retain_one_or_everything_and_never_overwrite_an_existing_folder() {
    let original = tempdir().unwrap();
    let src = original.path().join(MAIN);
    let source = Store::create_workspace(&src, "Initial", None)
        .unwrap()
        .store
        .create_note("A", "B", None, 0., 0.)
        .unwrap();
    let n = source.store.verify_history().unwrap();
    let before = contents(&source.store);
    assert!(source.store.compact_history_copy(&src, 1).is_err());
    for keep in [1, usize::MAX] {
        let target = tempdir().unwrap();
        let path = target.path().join(MAIN);
        assert!(source.store.compact_history_copy(&path, 0).is_err());
        assert!(
            source
                .store
                .compact_history_copy(&target.path().join("wrong"), keep)
                .is_err()
        );
        let copy = source.store.compact_history_copy(&path, keep).unwrap();
        assert_eq!(copy.store.verify_history().unwrap(), n.min(keep));
        assert_eq!(copy.store.current_space().notes, 1);
        assert!(source.store.compact_history_copy(&path, keep).is_err());
        assert_eq!(copy.store.verify_history().unwrap(), n.min(keep));
    }
    assert_eq!(contents(&source.store), before);
}

#[test]
fn refuses_pending_recovery_stale_snapshots_and_unmerged_branches() {
    let original = tempdir().unwrap();
    let target = tempdir().unwrap();
    let path = original.path().join(MAIN);
    let dest = target.path().join(MAIN);
    let empty = Store::create_workspace(&path, "Initial", None).unwrap();
    let mut root = protection::unwrap_space(&fs::read(&path).unwrap()).unwrap();
    let base = Snapshot::from_payload(&protection::payload(&root).unwrap(), None, None).unwrap();
    let saved = empty
        .store
        .create_note("A", "version 1", None, 0., 0.)
        .unwrap();
    let journal = Journal::new(&path).unwrap();
    let receipt = journal.put([9; 32], b"pending", None).unwrap();
    assert!(saved.store.compact_history_copy(&dest, 1).is_err());
    journal.remove(receipt).unwrap();
    let newer = saved
        .store
        .create_note("B", "version 2", None, 1., 1.)
        .unwrap();
    assert!(saved.store.compact_history_copy(&dest, 1).is_err());
    assert!(newer.store.verify_history().is_ok());
    root["name"] = json!("Offline");
    let alternative = Snapshot::from_payload(
        &protection::payload(&root).unwrap(),
        None,
        Some(vec![base.head]),
    )
    .unwrap();
    alternative.publish(&path, None).unwrap();
    let before = contents(&newer.store);
    assert!(newer.store.verify_history().is_err());
    assert!(newer.store.compact_history_copy(&dest, 1).is_err());
    assert!(fs::read_dir(target.path()).unwrap().next().is_none());
    assert_eq!(contents(&newer.store), before);
}

#[test]
fn verifies_old_records_outside_the_retained_window_and_checks_the_main() {
    let original = tempdir().unwrap();
    let target = tempdir().unwrap();
    let path = original.path().join(MAIN);
    let dest = target.path().join(MAIN);
    let saved = Store::create_workspace(&path, "Initial", None)
        .unwrap()
        .store
        .create_note("A", "original", None, 0., 0.)
        .unwrap();
    let history = saved.history.unwrap().unwrap();
    let oldest = history.list().unwrap().revisions.last().unwrap().id.clone();
    let revision = original
        .path()
        .join(".videron-sync")
        .join(saved.store.lineage().unwrap())
        .join("revisions")
        .join(format!("{oldest}.json"));
    let bytes = fs::read(&revision).unwrap();
    fs::write(&revision, b"{}").unwrap();
    assert!(saved.store.compact_history_copy(&dest, 1).is_err());
    fs::write(&revision, bytes).unwrap();
    saved.store.verify_history().unwrap();
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    doc["space"]["name"] = json!("external edit");
    fs::write(&path, doc.to_string()).unwrap();
    let changed = Store::open(&path, None).unwrap();
    assert!(changed.store.verify_history().is_err());
    assert!(changed.store.compact_history_copy(&dest, 1).is_err());
    assert!(!dest.exists());
}
