use super::super::backup_stream::tar_fixture;
use super::*;
use crate::history_write::Snapshot;
use crate::legacy_history::window::{self, Window};
use std::fs;
use tempfile::tempdir;

const MAIN: &str = "Videron.space";

fn archive(store: &Store, main: &[u8]) -> Vec<u8> {
    archive_with_window(store, main, None)
}

fn archive_with_window(store: &Store, main: &[u8], cut: Option<&Window>) -> Vec<u8> {
    let files = store.server_files().unwrap();
    let mut entries = Vec::new();
    for path in files.list().unwrap() {
        let mut parts = path.rsplit('/');
        let name = parts.next().unwrap();
        let kind = parts.next().unwrap();
        entries.push((format!("{kind}-{name}"), files.read(&path).unwrap()));
    }
    let mut refs: Vec<_> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let main_name = format!("main-{}", files.lineage());
    refs.push((&main_name, main));
    let raw;
    if let Some(window) = cut {
        raw = serde_json::to_vec(window).unwrap();
        refs.insert(0, (window::NAME, &raw));
    }
    tar_fixture(&refs)
}

#[test]
fn shallow_tar_restores_the_live_tip_without_recreating_the_retired_bootstrap() {
    for password in [None, Some("protected-test")] {
        let source = tempdir().unwrap();
        let dest = tempdir().unwrap();
        let initial =
            Store::create_workspace(&source.path().join(MAIN), "Original", password).unwrap();
        let bytes = initial.store.server_files().unwrap().main().unwrap();
        let first = initial
            .store
            .create_note("A", "first", None, 0., 0.)
            .unwrap();
        let saved = first
            .store
            .create_note("B", "second", None, 0., 0.)
            .unwrap();
        let list = saved.history.unwrap().unwrap().list().unwrap();
        let root = list.revisions.last().unwrap();
        assert!(root.parents.is_empty());
        let files = saved.store.server_files().unwrap();
        let mut cut = Window {
            lineage: files.lineage().into(),
            version: "c".repeat(64),
            retired: [(root.id.clone(), Vec::new())].into(),
        };
        files.erase_record("revisions", &root.id).unwrap();
        let backup = archive_with_window(&saved.store, &bytes, Some(&cut));
        let restore = |data: &[u8], path: &std::path::Path| {
            saved
                .store
                .restore_backup(path, "Restored", "tar", &mut &data[..], &|| false)
        };
        let copy = restore(&backup, dest.path()).unwrap();
        assert_eq!(copy.store.current_space().notes, 2);
        assert_eq!(copy.store.encrypted(), password.is_some());
        assert_ne!(copy.store.lineage(), Some(files.lineage()));
        let history = copy.history.unwrap().unwrap();
        let list = history.list().unwrap();
        assert_eq!(list.warning, None);
        assert_eq!(list.revisions.len(), 3); // two live revisions and the new name
        assert_eq!(list.revisions.last().unwrap().notes, 1);
        assert!(list.revisions.last().unwrap().parents.is_empty());
        assert!(
            Window::load(copy.store.path(), copy.store.lineage().unwrap())
                .unwrap()
                .is_none()
        );
        Store::open(copy.store.path(), password).unwrap();

        let reject = |cut: &Window| {
            let bad = archive_with_window(&saved.store, &bytes, Some(cut));
            let failed = tempdir().unwrap();
            assert!(restore(&bad, failed.path()).is_err());
            assert!(!failed.path().join(MAIN).exists());
        };
        cut.lineage = "f".repeat(64);
        reject(&cut);
        cut.lineage = files.lineage().into();
        // A live revision may not be marked as retired. An absent parent
        // must never be treated as another cut without a matching receipt.
        let parent = first.store.server_head().unwrap();
        cut.retired.insert(parent.into(), vec![root.id.clone()]);
        reject(&cut);
        cut.retired.remove(parent);
        files.erase_record("revisions", parent).unwrap();
        reject(&cut);
    }
}

#[test]
fn shallow_merge_preserves_both_parents_and_can_be_backed_up_again() {
    check_shallow_merge(false);
    check_shallow_merge(true);
}

fn check_shallow_merge(identical: bool) {
    let source = tempdir().unwrap();
    let path = source.path().join(MAIN);
    let initial = Store::create_workspace(&path, "Original", None).unwrap();
    let bytes = initial.store.server_files().unwrap().main().unwrap();
    let mut old = protection::unwrap_space(&bytes).unwrap();
    let root = Snapshot::from_payload(&protection::payload(&old).unwrap(), None, None).unwrap();
    let saved = initial.store.create_note("A", "A", None, 0., 0.).unwrap();
    let files = saved.store.server_files().unwrap();
    let mut cut = Window {
        lineage: files.lineage().into(),
        version: "c".repeat(64),
        retired: [(root.head.clone(), Vec::new())].into(),
    };
    old["name"] = json!("Second branch");
    let mut second = Snapshot::from_payload(
        &protection::payload(&old).unwrap(),
        None,
        Some(vec![root.head.clone()]),
    )
    .unwrap();
    if identical {
        // The two branches have different parents but the same final
        // payload. Removing those parents must not create duplicate edges.
        cut.retired
            .insert(second.head.clone(), vec![root.head.clone()]);
        let current = protection::unwrap_space(&files.main().unwrap()).unwrap();
        second = Snapshot::from_payload(
            &protection::payload(&current).unwrap(),
            None,
            Some(vec![second.head]),
        )
        .unwrap();
    }
    second.publish(&path, None).unwrap();
    files.erase_record("revisions", &root.head).unwrap();
    let mut parents = vec![saved.store.server_head().unwrap().to_owned(), second.head];
    parents.sort_unstable();
    old["name"] = json!("Merged");
    let merge =
        Snapshot::from_payload(&protection::payload(&old).unwrap(), None, Some(parents)).unwrap();
    merge.publish(&path, None).unwrap();
    let backup = archive_with_window(&saved.store, &bytes, Some(&cut));
    let dest = tempdir().unwrap();
    let copy = saved
        .store
        .restore_backup(
            dest.path(),
            "Restored",
            "tar",
            &mut backup.as_slice(),
            &|| false,
        )
        .unwrap();
    let list = copy.history.unwrap().unwrap().list().unwrap();
    assert_eq!(list.warning, None);
    let live = if identical { 3 } else { 4 };
    assert_eq!(list.revisions.len(), live);
    assert_eq!(list.revisions[1].parents.len(), live - 2);
    assert!(list.revisions[2..].iter().all(|r| r.parents.is_empty()));
    assert_eq!(copy.store.verify_history().unwrap(), live);
    let main = copy.store.server_files().unwrap().main().unwrap();
    let backup = archive(&copy.store, &main);
    let again = tempdir().unwrap();
    let next = copy
        .store
        .restore_backup(
            again.path(),
            "Again",
            "tar",
            &mut backup.as_slice(),
            &|| false,
        )
        .unwrap();
    assert_eq!(next.store.verify_history().unwrap(), live + 1);

    // Two unrelated roots with distinct tips must still be rejected.
    let mut isolated = protection::unwrap_space(&main).unwrap();
    isolated["name"] = json!("Unrelated");
    let other =
        Snapshot::from_payload(&protection::payload(&isolated).unwrap(), None, Some(vec![]))
            .unwrap();
    other.publish(copy.store.path(), None).unwrap();
    let bad = archive(&copy.store, &main);
    let failed = tempdir().unwrap();
    assert!(
        copy.store
            .restore_backup(failed.path(), "Bad", "tar", &mut bad.as_slice(), &|| false)
            .is_err()
    );
    assert!(!failed.path().join(MAIN).exists());
}

#[test]
fn restores_bootstrap_and_both_offline_tips_with_fresh_history() {
    let source = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let path = source.path().join(MAIN);
    let initial = Store::create_workspace(&path, "Original", None).unwrap();
    let bytes = initial.store.server_files().unwrap().main().unwrap();
    let mut old = protection::unwrap_space(&bytes).unwrap();
    let root = Snapshot::from_payload(&protection::payload(&old).unwrap(), None, None).unwrap();
    let saved = initial
        .store
        .create_note("A", "offline A", None, 0., 0.)
        .unwrap();
    old["name"] = json!("offline B");
    let other = Snapshot::from_payload(
        &protection::payload(&old).unwrap(),
        None,
        Some(vec![root.head]),
    )
    .unwrap();
    other.publish(&path, None).unwrap();
    let backup = archive(&saved.store, &bytes);
    let copy = saved
        .store
        .restore_backup(
            dest.path(),
            "  Restored  ",
            "tar",
            &mut backup.as_slice(),
            &|| false,
        )
        .unwrap();
    let files = copy.store.server_files().unwrap();
    assert_ne!(saved.store.lineage(), Some(files.lineage()));
    assert_eq!(copy.store.current_space().name, "Restored");
    let history = copy.history.unwrap().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.warning, None);
    assert_eq!(list.revisions.len(), 3);
    assert!(
        history
            .read(list.revisions.last().unwrap())
            .unwrap()
            .contains("Original")
    );
    let mut docs = Vec::new();
    for file in files.list().unwrap() {
        let Some((_, suffix)) = file.split_once("/revisions/") else {
            continue;
        };
        let revision = suffix.strip_suffix(".json").unwrap();
        docs.push(
            legacy_history::sync_payload_cached(
                files.path(),
                None,
                files.lineage(),
                revision,
                &Default::default(),
            )
            .unwrap(),
        );
    }
    assert_eq!(docs.len(), 4);
    assert!(docs.iter().any(|d| d.contains("offline A")));
    assert!(docs.iter().any(|d| d.contains("offline B")));
    saved.store.server_files().unwrap();
    Store::open(files.path(), None)
        .unwrap()
        .store
        .create_note("New", "New text", None, 1., 2.)
        .unwrap();
    saved.store.server_files().unwrap();
}

#[test]
fn encrypted_tar_restores_latest_tip_and_keeps_every_record_encrypted() {
    let source = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let password = Some("test-protected-restore");
    let initial = Store::create_workspace(&source.path().join(MAIN), "Original", password).unwrap();
    let bytes = initial.store.server_files().unwrap().main().unwrap();
    let saved = initial
        .store
        .create_note("Private", "not plaintext", None, 0., 0.)
        .unwrap();
    let backup = archive(&saved.store, &bytes);
    let copy = saved
        .store
        .restore_backup(
            dest.path(),
            "Restored",
            "tar",
            &mut backup.as_slice(),
            &|| false,
        )
        .unwrap();
    let files = copy.store.server_files().unwrap();
    assert_eq!(copy.store.current_space().notes, 1);
    assert!(copy.store.encrypted());
    assert!(Store::open(files.path(), None).is_err());
    let reopened = Store::open(files.path(), password).unwrap();
    assert_eq!(reopened.store.current_space().name, "Restored");
    let history = reopened.history.unwrap().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.revisions.len(), 3);
    assert!(
        history
            .read(&list.revisions[1])
            .unwrap()
            .contains("not plaintext")
    );
    files.authenticated_main().unwrap();
    for entry in files.list().unwrap() {
        Envelope::parse(&files.read(&entry).unwrap(), vault::SYNC).unwrap();
    }
}

#[test]
fn main_only_backup_can_be_rebuilt_but_mismatched_records_never_commit() {
    let source = tempdir().unwrap();
    let initial = Store::create_workspace(&source.path().join(MAIN), "Original", None).unwrap();
    let files = initial.store.server_files().unwrap();
    let bytes = files.main().unwrap();
    let backup = archive(&initial.store, &bytes);
    let restored = tempdir().unwrap();
    let copy = initial
        .store
        .restore_backup(
            restored.path(),
            "Restored",
            "tar",
            &mut backup.as_slice(),
            &|| false,
        )
        .unwrap();
    assert_eq!(
        copy.history
            .unwrap()
            .unwrap()
            .list()
            .unwrap()
            .revisions
            .len(),
        2
    );
    let snapshot = protection::snapshot(
        &protection::unwrap_space(&bytes).unwrap(),
        files.lineage(),
        None,
    )
    .unwrap();
    let damaged = tar_fixture(&[
        (&format!("main-{}", files.lineage()), &bytes),
        (&format!("revisions-{}.json", snapshot.head), b"{}"),
    ]);
    let rejected = tempdir().unwrap();
    assert!(
        initial
            .store
            .restore_backup(
                rejected.path(),
                "Damaged",
                "tar",
                &mut damaged.as_slice(),
                &|| false
            )
            .is_err()
    );
    assert!(!rejected.path().join(MAIN).exists());
    let mut remaining = backup.as_slice();
    assert!(
        initial
            .store
            .restore_backup(restored.path(), "Other", "tar", &mut remaining, &|| false)
            .is_err()
    );
    assert_eq!(remaining.len(), backup.len());
    copy.store.server_files().unwrap();
}

#[test]
fn cancellation_and_source_changes_during_rewrite_do_not_publish() {
    for cancel in [true, false] {
        let source = tempdir().unwrap();
        let dest = tempdir().unwrap();
        let initial = Store::create_workspace(&source.path().join(MAIN), "Original", None).unwrap();
        let backup = archive(
            &initial.store,
            &initial.store.server_files().unwrap().main().unwrap(),
        );
        let interrupted = std::cell::Cell::new(false);
        let check = || {
            if dest.path().join(".videron-sync").exists() && !interrupted.replace(true) && !cancel {
                fs::write(initial.store.path(), b"newer file").unwrap();
            }
            cancel && interrupted.get()
        };
        assert!(
            initial
                .store
                .restore_backup(
                    dest.path(),
                    "Restored",
                    "tar",
                    &mut backup.as_slice(),
                    &check
                )
                .is_err()
        );
        assert!(interrupted.get());
        assert!(!dest.path().join(MAIN).exists());
    }
}
