use super::*;
use std::fs;
include!("deferred_fixture.rs");

fn comparison(file: &OpenFile, draft: Option<&SharedChoices>, tip: Option<&str>) -> SharedConflict {
    let layout = Layout::capture(&file.file.maps);
    let FolderPlan::Conflict(c) = file.store.resume_folder(&layout, draft, tip).unwrap() else {
        panic!("expected an unresolved pair")
    };
    c
}

fn second(file: &OpenFile) -> SharedConflict {
    let layout = Layout::capture(&file.file.maps);
    let first = comparison(file, None, None);
    assert_eq!(first.count, 3);
    let FolderPlan::Conflict(mut c) = file
        .store
        .plan_folder(&layout, Some(&first.choose(true)))
        .unwrap()
    else {
        panic!("expected second item")
    };
    c.select(false);
    assert_eq!((c.position(), c.count, c.selected()), (1, 2, Some(false)));
    c
}

#[test]
fn final_deletion_warning_recounts_changed_decisions_after_going_back() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("first/Videron.space");
    deferred_fixture(&path);
    let file = Store::open(&path, None).unwrap();
    let mut first = comparison(&file, None, None);
    first.comparison.deleted = [false, true];
    let mut second = comparison(&file, Some(&first.choose(true)), None);
    second.comparison.deleted = [true, false];
    second.select(false);
    assert_eq!(second.deletion_count(), 2);
    let mut reviewed = comparison(&file, second.previous().as_ref(), None);
    reviewed.comparison.deleted = [false, true];
    assert_eq!(reviewed.deletion_count(), 1);
    let mut changed = comparison(&file, Some(&reviewed.choose(false)), None);
    changed.comparison.deleted = [true, false];
    assert_eq!(changed.selected(), Some(false));
    assert_eq!(changed.deletion_count(), 1);
    changed.select(true);
    assert_eq!(changed.deletion_count(), 0);
}

#[test]
fn unchanged_folder_poll_only_returns_fixed_metadata_and_not_the_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("first/Videron.space");
    let remote = deferred_fixture(&path);
    let file = Store::open(&path, None).unwrap();
    let stamp = file.store.folder_stamp().unwrap().unwrap();
    let idle = file.store.folder_stamp().unwrap().unwrap();
    assert_eq!(idle, stamp);
    let bytes = std::mem::size_of_val(&idle);
    assert!(!std::mem::needs_drop::<FolderStamp>());
    assert!(bytes < fs::metadata(&path).unwrap().len() as usize);

    // Another client replaces the file. A size change is visible even on a
    // file system whose timestamp resolution is coarser than the poll rate.
    fs::write(&path, &remote).unwrap();
    let incoming = file.store.folder_stamp().unwrap().unwrap();
    assert_ne!(stamp, incoming);
    assert_eq!(incoming.size, remote.len() as u64);
    assert_eq!(bytes, std::mem::size_of_val(&incoming));
    assert_eq!(incoming, file.store.folder_stamp().unwrap().unwrap());
    println!(
        "Folder probes {bytes} B each, workspace {} -> {} B",
        idle.size, incoming.size
    );
}

#[test]
fn fresh_comparison_checks_both_heads_and_the_exact_working_copy() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("first/Videron.space");
    let remote = deferred_fixture(&path);
    let first = Store::open(&path, None).unwrap();
    let saved = second(&first);
    let incoming = Some(saved.incoming_revision());
    let draft = Some(&saved.choices);
    let local = fs::read(&path).unwrap();

    // Close the editor, re-open the file, and revisit the first selection.
    drop(first);
    let opened = Store::open(&path, None).unwrap();
    let restored = comparison(&opened, draft, incoming);
    assert!(restored.same_step(&saved));
    assert_eq!(restored.selected(), Some(false));
    let previous = comparison(&opened, restored.previous().as_ref(), incoming);
    assert_eq!(previous.selected(), Some(true));
    assert_eq!(local, fs::read(&path).unwrap());

    // An identical branch in a distinct working folder has no parked state.
    let copy = root.path().join("second/Videron.space");
    fs::create_dir(copy.parent().unwrap()).unwrap();
    fs::copy(&path, &copy).unwrap();
    let relative = Path::new(".videron-sync").join("a".repeat(64));
    for kind in ["objects", "revisions"] {
        let src = path.parent().unwrap().join(&relative).join(kind);
        let dst = copy.parent().unwrap().join(&relative).join(kind);
        fs::create_dir_all(&dst).unwrap();
        for item in fs::read_dir(src).unwrap() {
            let item = item.unwrap();
            fs::copy(item.path(), dst.join(item.file_name())).unwrap();
        }
    }
    let fresh = |file: &OpenFile| {
        let c = comparison(file, draft, incoming);
        assert_eq!((c.position(), c.count, c.selected()), (0, 3, None));
        assert!(!saved.same_step(&c));
        let layout = Layout::capture(&file.file.maps);
        assert!(matches!(file.store.plan_folder(&layout, draft), Err(RETRY)));
    };
    fresh(&Store::open(&copy, None).unwrap());

    let mut dirty = opened;
    dirty.store.rename("item-1", None, "Local updated").unwrap();
    fresh(&dirty);
    fs::write(&path, remote).unwrap();
    let mut peer = Store::open(&path, None).unwrap();
    peer.store
        .rename("item-0", None, "Incoming updated")
        .unwrap();
    peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
    fs::write(&path, &local).unwrap();
    let latest = Store::open(&path, None).unwrap();
    fresh(&latest);
    // The parked comparison belonged to item-1 on the old branch.
    // Reopening must restart on item-0 and show the newer remote title.
    let updated = comparison(&latest, draft, incoming);
    assert_eq!(updated.key, "note:item-0");
    assert_eq!(updated.remote.as_ref(), "Incoming updated");
    assert_ne!(updated.incoming_revision(), saved.incoming_revision());
    assert_eq!(updated.selected(), None);
    assert_eq!(local, fs::read(&path).unwrap());
}

#[test]
fn restart_and_temporarily_missing_history_retain_only_the_incoming_revision() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let path = root.path().join("shared/Videron.space");
    deferred_fixture(&path);
    let tip = {
        let pr = Profile::load_in(&dir).unwrap();
        let file = Store::open(&path, None).unwrap();
        let c = second(&file);
        let tip = c.incoming_revision();
        assert_eq!(file.store.deferred_revision(&pr), None);
        file.store.save_deferred_revision(&pr, Some(tip)).unwrap();
        assert!(
            file.store
                .save_deferred_revision(&pr, Some(&c.key))
                .is_err()
        );
        let (file_id, space) = file.store.deferred_key().unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(dir.join(DEFERRED)).unwrap()).unwrap();
        assert_eq!(saved, json!([{"file":file_id, "space":space, "data":tip}]));
        tip.to_owned()
    };

    let pr = Profile::load_in(&dir).unwrap();
    let file = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&file.file.maps);
    let marker = file.store.deferred_revision(&pr);
    assert_eq!(marker.as_deref(), Some(tip.as_str()));
    let manifest = path
        .parent()
        .unwrap()
        .join(".videron-sync")
        .join("a".repeat(64))
        .join("revisions")
        .join(format!("{tip}.json"));
    let offline = manifest.with_extension("offline");
    fs::rename(&manifest, &offline).unwrap();
    assert!(matches!(
        file.store.resume_folder(&layout, None, marker.as_deref()),
        Err(legacy_history::MISSING)
    ));
    assert_eq!(file.store.deferred_revision(&pr), marker);
    fs::rename(&offline, &manifest).unwrap();
    let c = comparison(&file, None, marker.as_deref());
    assert_eq!((c.position(), c.selected(), c.count), (0, None, 3));
    let c = second(&file);
    let last = comparison(&file, Some(&c.choose(false)), marker.as_deref());
    let all = last.choose(true);
    assert!(matches!(
        file.store
            .resume_folder(&layout, Some(&all), marker.as_deref()),
        Err(RETRY)
    ));
    let FolderPlan::Ready(plan) = file.store.plan_folder(&layout, Some(&all)).unwrap() else {
        panic!("expected a reviewed resolution")
    };
    let merged = plan.commit().unwrap();
    assert!(matches!(
        merged
            .store
            .resume_folder(&Layout::capture(&merged.file.maps), None, marker.as_deref()),
        Ok(FolderPlan::Current)
    ));
    merged.store.save_deferred_revision(&pr, None).unwrap();
    assert_eq!(merged.store.deferred_revision(&pr), None);
}
