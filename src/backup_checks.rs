// End-to-end desktop flow. The source project and its backup directory exist
// only on the local, managed Go fixture launched by the integration test.
async fn verify_backup_windows(h: WindowRef, cx: &mut AsyncApp) {
    use crate::backup_ui::{Action as Op, Review};
    use crate::space_protection::Action as Shield;
    let send = |cx: &mut AsyncApp, op| catalog(h, cx, Catalog::Backup(op));
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    send(cx, Op::Open);
    wait_for(h, cx, "empty backup list", |v| {
        let p = v.library.server.backups.as_ref().unwrap();
        assert_eq!(p.error, None);
        p.list
            .as_ref()
            .is_some_and(|s| s.items.is_empty() && s.limit == 3)
    })
    .await;
    switch_fixture(cx, "backup").await;
    switch_fixture(cx, "maintenance").await;
    // The catalog changed on another client. Do not retry the old request.
    send(cx, Op::Step(1));
    send(cx, Op::Save);
    wait_for(h, cx, "outdated settings require a refresh", |v| {
        let p = v.library.server.backups.as_ref().unwrap();
        p.error == Some(videron_map::sync_server::Error::BackupChanged.message())
            && p.list.is_none()
    })
    .await;
    send(cx, Op::Refresh);
    backup_catalog_ready(h, cx, 3, 1).await;
    send(cx, Op::Create);
    backup_catalog_ready(h, cx, 3, 2).await;
    for _ in 0..2 {
        send(cx, Op::Step(-1));
    }
    send(cx, Op::Save);
    h.read_with(cx, |v, _| {
        assert!(matches!(
            v.library.server.backups.as_ref().unwrap().review,
            Some(Review::Reduce(1))
        ))
    })
    .unwrap();
    press(h, cx, "escape");
    send(cx, Op::Refresh);
    backup_catalog_ready(h, cx, 3, 2).await;
    for _ in 0..2 {
        send(cx, Op::Step(-1));
    }
    send(cx, Op::Save);
    send(cx, Op::Confirm);
    backup_catalog_ready(h, cx, 1, 1).await;
    send(cx, Op::Create);
    h.read_with(cx, |v, _| {
        assert!(matches!(
            v.library.server.backups.as_ref().unwrap().review,
            Some(Review::Create(1))
        ))
    })
    .unwrap();
    send(cx, Op::Back);
    for _ in 0..2 {
        send(cx, Op::Step(1));
    }
    send(cx, Op::Save);
    backup_catalog_ready(h, cx, 3, 1).await;
    send(cx, Op::Back);
    h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
        .unwrap();
    menu(h, cx);
    catalog(h, cx, Catalog::Security);
    wait_for(h, cx, "idle before protection", |v| {
        !v.library.server.transfer.busy && !v.io.shared.busy
    })
    .await;
    catalog(h, cx, Catalog::Shield(Shield::Open));
    wait_for(h, cx, "preflight", |v| v.library.protection.is_some()).await;
    enter_protection_password(h, cx, false);
    wait_for(h, cx, "protected and acknowledged", |v| {
        !v.access.menu
            && v.io.store.as_ref().unwrap().encrypted()
            && v.server_delivered()
            && !v.library.cleanup_pending
    })
    .await;
    let (source, id) = h
        .read_with(cx, |v, _| {
            (
                v.io.store.as_ref().unwrap().path().to_owned(),
                v.maps[FOLDERS].scene.nodes[0].id.clone(),
            )
        })
        .unwrap();
    let newer = "Собрать команду после обеда";
    write_history_text(h, cx, &id, newer);
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    menu(h, cx);
    catalog(h, cx, Catalog::Security);
    send(cx, Op::Open);
    backup_catalog_ready(h, cx, 3, 1).await;
    send(cx, Op::Create);
    backup_catalog_ready(h, cx, 3, 2).await;
    send(cx, Op::Refresh);
    backup_catalog_ready(h, cx, 3, 2).await;
    let old = h
        .read_with(cx, |v, _| {
            let p = v.library.server.backups.as_ref().unwrap();
            let items = &p.list.as_ref().unwrap().items;
            assert!(items.iter().all(|i| i.encrypted));
            assert!(has_device_text(v, newer));
            items
                .iter()
                .find(|i| i.kind == "maintenance")
                .unwrap()
                .id
                .clone()
        })
        .unwrap();
    let original = std::fs::read(&source).unwrap();
    for (theme, dark) in [("dark", true), ("light", false)] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(dark);
            cx.notify()
        })
        .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(180))
            .await;
        filter_snapshot(h, cx, &format!("backups-{theme}"));
        send(cx, Op::Restore(old.clone()));
        h.update(cx, |v, w, cx| {
            let p = v.library.server.backups.as_ref().unwrap();
            let Some(Review::Restore(_, input)) = &p.review else {
                panic!("missing restore prompt")
            };
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
            input.update(cx, |f, cx| {
                f.replace_text_in_range(Some(0..usize::MAX), "Архив студии", w, cx)
            });
        })
        .unwrap();
        filter_snapshot(h, cx, &format!("restore-{theme}"));
        if dark {
            h.update(cx, |v, w, cx| {
                let p = v.library.server.backups.as_ref().unwrap();
                let Some(Review::Restore(_, input)) = &p.review else {
                    unreachable!()
                };
                input.update(cx, |f, cx| {
                    f.replace_text_in_range(Some(0..usize::MAX), &p.title, w, cx)
                });
            })
            .unwrap();
            press(h, cx, "enter");
            h.read_with(cx, |v, _| {
                assert!(v.library.server.backups.as_ref().unwrap().error.is_some())
            })
            .unwrap();
            press(h, cx, "escape");
            assert_eq!(std::fs::read(&source).unwrap(), original);
        }
    }
    press(h, cx, "enter");
    wait_for(h, cx, "independent encrypted copy", |v| {
        if let Some(p) = &v.library.server.backups {
            assert_eq!(p.error, None);
        }
        let store = v.io.store.as_ref().unwrap();
        !v.access.menu
            && store.path() != source
            && store.encrypted()
            && store.current_space().name == "Архив студии"
            && v.library.profile.as_ref().unwrap().active() == store.path()
            && has_device_text(v, "Собрать команду")
            && v.library.server.project_for(store.path()).is_none()
            && v.library.server.transfer.link.is_none()
    })
    .await;
    assert_eq!(std::fs::read(&source).unwrap(), original);
    h.read_with(cx, |v, _| {
        let path = v.io.store.as_ref().unwrap().path();
        assert!(!path.to_string_lossy().contains("Архив студии"));
        assert_eq!(
            v.access.restored_names.get(path).unwrap().as_str(),
            "Архив студии"
        );
    })
    .unwrap();
    h.update(cx, |v, _, cx| v.switch_file(source.clone(), None, cx))
        .unwrap();
    wait_for(h, cx, "original project still current", |v| {
        v.io.store.as_ref().unwrap().path() == source
            && v.server_delivered()
            && has_device_text(v, newer)
    })
    .await;
}

async fn backup_catalog_ready(h: WindowRef, cx: &mut AsyncApp, limit: u8, rolling: usize) {
    wait_for(h, cx, "backup catalog", |v| {
        let p = v.library.server.backups.as_ref().expect("backup panel");
        assert_eq!(p.error, None);
        p.progress.is_none()
            && p.review.is_none()
            && p.list.as_ref().is_some_and(|list| {
                assert_eq!(list.limit, limit);
                assert_eq!(list.rolling_count(), rolling);
                assert_eq!(list.items.len(), rolling + 1);
                true
            })
    })
    .await;
}
