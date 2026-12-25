// The two launches deliberately start at the personal library. Both
// projects and their shared history live under the disposable test profile.
async fn deferred_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str, path: &std::path::Path) {
    use std::{fs, path::Path};
    use videron_map::{save_layout::Layout, storage::Store};

    mod fixture {
        use videron_map::{save_layout::Layout, storage::Store};
        include!("storage/shared/deferred_fixture.rs");
        pub(super) fn seed(path: &std::path::Path) {
            deferred_fixture(path);
        }
    }

    async fn switch(h: WindowRef, cx: &mut AsyncApp, path: &Path) {
        h.update(cx, |v, _, cx| {
            v.switch_to(session::Target::File(path.to_owned(), None), cx)
        })
        .unwrap();
        wait_for(h, cx, "open comparison workspace", |v| {
            v.io.store
                .as_ref()
                .is_some_and(|s| s.path().canonicalize().unwrap() == path.canonicalize().unwrap())
        })
        .await;
    }

    async fn step(h: WindowRef, cx: &mut AsyncApp, index: usize, side: Option<bool>) {
        wait_for(h, cx, "review deferred comparison", |v| {
            assert_eq!(v.io.shared.error, None);
            let Some(c) = &v.io.shared.conflict else {
                return false;
            };
            if v.io.shared.busy || c.position() != index {
                return false;
            }
            assert_eq!(c.count + c.position(), 3);
            assert_eq!(c.selected(), side);
            assert_eq!(v.io.shared.deferred.as_deref(), Some(c.incoming_revision()));
            true
        })
        .await;
    }

    async fn defer(h: WindowRef, cx: &mut AsyncApp) {
        menu(h, cx);
        catalog(h, cx, Catalog::Sync);
        catalog(h, cx, Catalog::SyncChoose(true));
        catalog(h, cx, Catalog::SyncConfirm);
        step(h, cx, 1, None).await;
        catalog(h, cx, Catalog::SyncChoose(false));
        step(h, cx, 1, Some(false)).await;
        catalog(h, cx, Catalog::SyncLater);
    }

    let home = h
        .read_with(cx, |v, _| {
            v.library.profile.as_ref().unwrap().personal().to_owned()
        })
        .unwrap();
    let pending = home.with_file_name("deferred-sync.json");
    let forgetting = stage == "shared-deferred-forget";
    let seed = forgetting || stage == "shared-deferred-seed";
    if seed {
        fixture::seed(path);
    } else {
        assert_eq!(stage, "shared-deferred-resume");
        assert!(pending.is_file());
    }
    let before = fs::read(path).unwrap();
    switch(h, cx, path).await;
    h.update(cx, |v, _, cx| {
        assert_eq!(v.io.shared.deferred.is_some(), !seed);
        assert!(v.io.shared.draft.is_none());
        v.check_folder(true, None, cx);
    })
    .unwrap();
    step(h, cx, 0, None).await;
    let marker = fs::read(&pending).unwrap();
    defer(h, cx).await;
    switch(h, cx, &home).await;
    h.read_with(cx, |v, _| {
        assert!(v.io.shared.conflict.is_none() && v.io.shared.deferred.is_none());
        assert_eq!(v.access.comparisons.len(), 1);
    })
    .unwrap();
    if forgetting {
        // A stale catalog must leave every choice and the displayed title
        // intact. Simulate a second writer in the same disposable profile.
        let mut fresh = h
            .read_with(cx, |v, _| v.library.profile.clone().unwrap())
            .unwrap();
        let file = fresh.external()[0].clone();
        let other = home.with_file_name("Second").join("Videron.space");
        fixture::seed(&other);
        fresh.activate(&other, false).unwrap();
        fresh.activate(&home, false).unwrap();
        let other = fresh.resolve(&other).unwrap();
        h.update(cx, |v, _, _| {
            for p in [&file, &other] {
                v.access
                    .restored_names
                    .insert(p.clone(), zeroize::Zeroizing::new("Backup".into()));
            }
        })
        .unwrap();
        let forget = |cx: &mut AsyncApp, p: &Path| {
            menu(h, cx);
            catalog(h, cx, Catalog::Manage);
            catalog(h, cx, Catalog::Forget(p.to_owned()));
            catalog(h, cx, Catalog::Submit);
        };
        forget(cx, &file);
        for _ in 0..500 {
            if h.read_with(cx, |v, _| v.io.busy.is_none()).unwrap() {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        h.update(cx, |v, w, cx| {
            assert!(
                v.io.error.take().is_some(),
                "stale catalog must reject a write"
            );
            assert!(v.access.comparisons.keys().any(|k| k.for_file(&file)));
            assert!(v.access.restored_names.contains_key(&file));
            v.library.profile = Some(fresh);
            v.dismiss_session_menu(w, cx);
        })
        .unwrap();

        // Both folders share the same lineage and note IDs. Removing one
        // must not erase the other project's parked radio choices.
        switch(h, cx, &other).await;
        h.update(cx, |v, _, cx| v.check_folder(true, None, cx))
            .unwrap();
        step(h, cx, 0, None).await;
        defer(h, cx).await;
        switch(h, cx, &home).await;
        h.read_with(cx, |v, _| assert_eq!(v.access.comparisons.len(), 2))
            .unwrap();
        forget(cx, &file);
        wait_for(h, cx, "forget inactive file", |v| {
            !v.library
                .profile
                .as_ref()
                .unwrap()
                .external()
                .contains(&file)
        })
        .await;
        let cleared = |cx: &mut AsyncApp, file: &Path| {
            h.read_with(cx, |v, _| {
                assert!(v.access.comparisons.keys().all(|k| !k.for_file(file)));
                assert!(!v.access.restored_names.contains_key(file));
                assert!(v.access.recent.iter().all(|(p, _)| p != file));
                assert!(!v.quick.drafts_for_file(file));
            })
            .unwrap();
        };
        cleared(cx, &file);
        h.read_with(cx, |v, _| {
            assert!(v.access.restored_names.contains_key(&other));
            assert_eq!(v.access.comparisons.len(), 1);
        })
        .unwrap();
        switch(h, cx, &other).await;
        step(h, cx, 1, Some(false)).await;
        menu(h, cx);
        catalog(h, cx, Catalog::Sync);
        catalog(h, cx, Catalog::SyncLater);
        forget(cx, &other);
        wait_for(h, cx, "forget active file", |v| {
            v.library.profile.as_ref().unwrap().external().is_empty()
                && v.io.store.as_ref().is_some_and(|s| s.path() == home)
        })
        .await;
        cleared(cx, &other);

        // A dormant project can have a crash checkpoint even without a cached editor.
        let mut profile = h.read_with(cx, |v, _| v.library.profile.clone().unwrap()).unwrap();
        let dir = home.with_file_name("Quick");
        fs::create_dir(&dir).unwrap();
        let dormant = dir.join("Videron.space");
        let project = serde_json::json!({"name":"Quick", "areas":[], "notes":[{
            "id":"q", "type":"quick", "title":"Log", "body":[], "bodyVersion":1,
            "links":[], "tags":[], "created":42
        }]}).to_string();
        fs::write(&dormant, &project).unwrap();
        let opened = Store::open(&dormant, None).unwrap();
        let dormant = opened.store.path().to_owned();
        profile.activate(&dormant, false).unwrap();
        profile.activate(&home, false).unwrap();
        let log = videron_map::storage::DraftLog::new(&profile, &opened.store).unwrap();
        h.update(cx, |v, _, _| v.library.profile = Some(profile)).unwrap();
        menu(h, cx);
        catalog(h, cx, Catalog::Manage);
        catalog(h, cx, Catalog::Forget(dormant.clone()));
        log.checkpoint(&opened.store, "q", None, "draft", false).unwrap().finish().unwrap();
        catalog(h, cx, Catalog::Submit);
        themes(h, cx, "quick-forget");
        catalog(h, cx, Catalog::Submit);
        catalog(h, cx, Catalog::DiscardAndForget(other.clone()));
        assert!(log.has_file(&dormant).unwrap());
        h.read_with(cx, |v, _| {
            assert!(matches!(&v.library.page, library_ui::Page::Forget(p, true) if p == &dormant));
            assert!(v.io.busy.is_none());
            assert!(v.library.profile.as_ref().unwrap().external().contains(&dormant));
        }).unwrap();
        catalog(h, cx, Catalog::Cancel);
        assert!(log.has_file(&dormant).unwrap());
        catalog(h, cx, Catalog::Forget(dormant.clone()));
        catalog(h, cx, Catalog::DiscardAndForget(dormant.clone()));
        wait_for(h, cx, "confirmed removal of dormant draft", |v| {
            v.library.profile.as_ref().unwrap().external().is_empty()
        }).await;
        assert!(!log.has_file(&dormant).unwrap());
        assert_eq!(fs::read_to_string(&dormant).unwrap(), project);
        for p in [&file, &other] {
            switch(h, cx, p).await;
            step(h, cx, 0, None).await;
            switch(h, cx, &home).await;
        }
        assert_eq!(fs::read(path).unwrap(), before);
        return;
    }
    if seed {
        switch(h, cx, path).await;
        step(h, cx, 1, Some(false)).await;
        menu(h, cx);
        catalog(h, cx, Catalog::Sync);
        catalog(h, cx, Catalog::SyncPrevious);
        step(h, cx, 0, Some(true)).await;
        catalog(h, cx, Catalog::SyncConfirm);
        step(h, cx, 1, Some(false)).await;
        catalog(h, cx, Catalog::SyncLater);
        switch(h, cx, &home).await;
        assert_eq!(fs::read(path).unwrap(), before);
        assert_eq!(fs::read(&pending).unwrap(), marker);
        return;
    }

    // Both the parked and the active trail must disappear on a session lock.
    for parked in [true, false] {
        cx.update(|cx| session::lock_all(cx));
        wait_for(h, cx, "discard comparison choices on lock", |v| {
            v.access.frozen.is_some()
                && v.access.comparisons.is_empty()
                && v.io.shared.draft.is_none()
                && v.io.shared.conflict.is_none()
        })
        .await;
        h.update(cx, |v, w, cx| v.resume_session(w, cx)).unwrap();
        wait_for(h, cx, "resume comparison workspace", |v| {
            v.io.store.is_some()
        })
        .await;
        if parked {
            switch(h, cx, path).await;
        }
        step(h, cx, 0, None).await;
        assert_eq!(fs::read(&pending).unwrap(), marker);
        if parked {
            defer(h, cx).await;
        }
    }
    assert_eq!(fs::read(path).unwrap(), before);
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    for i in 0..3 {
        step(h, cx, i, None).await;
        catalog(h, cx, Catalog::SyncChoose(i != 1));
        catalog(h, cx, Catalog::SyncConfirm);
    }
    wait_for(h, cx, "clear deferred marker after commit", |v| {
        v.io.shared.ready && v.io.shared.conflict.is_none() && v.io.shared.deferred.is_none()
    })
    .await;
    assert_eq!(fs::read(&pending).unwrap(), b"[]");
    let opened = Store::open(path, None).unwrap();
    assert!(matches!(
        opened
            .store
            .plan_folder(&Layout::capture(&opened.file.maps), None),
        Ok(videron_map::storage::FolderPlan::Current)
    ));
    for (id, title) in [
        ("item-0", "Incoming 0"),
        ("item-1", "Local 1"),
        ("item-2", "Incoming 2"),
    ] {
        assert_eq!(opened.store.public_title(id), Some(title));
    }
}
