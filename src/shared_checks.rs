include!("deferred_checks.rs");
include!("comparison_checks.rs");
include!("../tests/library/shared_projection_checks.rs");

async fn shared_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str, path: &std::path::Path) {
    use videron_map::{save_layout::Layout, storage::Store};
    if stage.starts_with("shared-deferred-") {
        deferred_checks(h, cx, stage, path).await;
        return;
    }
    let dark = stage.ends_with("dark");
    let theme = if dark { "dark" } else { "light" };
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        v.switch_to(session::Target::File(path.to_owned(), None), cx)
    })
    .unwrap();
    wait_for(h, cx, "shared startup", |v| {
        v.io.store.as_ref().is_some_and(Store::shared_folder)
    })
    .await;
    wait_for(h, cx, "folder monitor", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.shared.ready
    })
    .await;
    if stage.starts_with("shared-details-") {
        compare_details(h, cx, theme, path).await;
        return;
    }
    if stage.starts_with("shared-compare-") {
        compare_choices(h, cx, theme, path).await;
        return;
    }
    if stage.starts_with("shared-search-") {
        shared_search_checks(h, cx, stage, path).await;
        return;
    }
    if stage.starts_with("shared-routes-") {
        shared_routes_checks(h, cx, stage, path).await;
        return;
    }
    // Browse a live projection while a second copy deletes the current
    // item and renames a neighbour. The order is by stable ID, not index.
    let at = h
        .update(cx, |v, w, cx| {
            v.focus.focus(w, cx);
            let temp = v.scene().nodes.iter().find(|n| n.id == "temp").unwrap();
            let loc = v.center(w) + v.scene().camera.screen(temp.pos);
            point(px(loc.x), px(loc.y))
        })
        .unwrap();
    draw(h, cx);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: at,
                    ..Default::default()
                }),
                cx,
            );
            let keystroke = Keystroke::parse("space").unwrap();
            w.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        })
        .unwrap();
    draw(h, cx);
    h.update(cx, |v, _, _| {
        assert_eq!(v.explorer.look.selected(), Some(("temp", 0, 3)))
    })
    .unwrap();
    let mut peer = Store::open(path, None).unwrap();
    peer.file
        .board
        .delete_notes(
            &mut peer.file.maps,
            0,
            &["temp".to_owned()],
            &mut peer.store,
        )
        .unwrap();
    peer.store.rename("q", None, "Встреча в среду").unwrap();
    peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
    h.update(cx, |v, _, cx| v.check_folder(false, None, cx))
        .unwrap();
    wait_for(h, cx, "rebuild Quick Look after remote deletion", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.shared.ready
            && v.io
                .store
                .as_ref()
                .and_then(|s| s.public_note("q"))
                .is_some_and(|q| q["title"] == "Встреча в среду")
    })
    .await;
    draw(h, cx);
    h.update(cx, |v, _, _| {
        assert_eq!(v.explorer.look.selected(), Some(("p", 0, 2)))
    })
    .unwrap();
    press(h, cx, "right");
    h.update(cx, |v, _, _| {
        assert_eq!(v.explorer.look.selected(), Some(("q", 1, 2)));
        assert_eq!(v.scene().nodes[1].title, "Встреча в среду");
        assert!(v.editors.current.is_none());
    })
    .unwrap();
    press(h, cx, "escape");
    h.update(cx, |v, w, cx| v.open_target("p", w, cx)).unwrap();
    draw(h, cx);
    let initial = editor_doc(h, cx);
    // Both clicks precede the first write callback. Only one forced check
    // should run, and it must read the published revision.
    editor_text(h, cx, "Срочно. ");
    let edited = editor_doc(h, cx);
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    h.update(cx, |v, w, cx| {
        assert!(v.io.auto.dirty());
        v.catalog_action(Catalog::SyncCheck, w, cx);
        v.catalog_action(Catalog::SyncCheck, w, cx);
        assert!(v.io.shared.requested);
        assert_eq!(v.io.shared.manual_checks, 0);
    })
    .unwrap();
    wait_for(h, cx, "manual check after saving", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.auto.saved() && !v.io.shared.busy && v.io.shared.manual_checks == 1
    })
    .await;
    let saved = Store::open(path, None).unwrap();
    assert_eq!(
        saved.store.editor_note("p").unwrap()["plain"],
        videron_map::storage::editor_plain(&edited)
    );
    drop(saved);
    h.update(cx, |v, w, cx| {
        v.catalog_action(Catalog::SyncCheck, w, cx);
        assert!(v.io.shared.busy);
        v.catalog_action(Catalog::SyncCheck, w, cx);
        v.catalog_action(Catalog::SyncCheck, w, cx);
        assert_eq!(v.io.shared.manual_checks, 2);
    })
    .unwrap();
    wait_for(h, cx, "repeat during folder probe", |v| {
        let watch = &v.io.shared;
        assert_eq!(watch.error, None);
        !watch.busy && !watch.requested && watch.manual_checks == 3
    })
    .await;
    catalog(h, cx, Catalog::SyncLater);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), initial);
    wait_for(h, cx, "save undo after manual check", |v| v.io.auto.saved()).await;
    // Another writer invalidates the local base. No manual check may run
    // on the old digest or replace the draft when the checkpoint fails.
    let original = std::fs::read(path).unwrap();
    let external = [original.as_slice(), b"\n"].concat();
    std::fs::write(path, &external).unwrap();
    editor_text(h, cx, "Черновик. ");
    let draft = editor_doc(h, cx);
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    catalog(h, cx, Catalog::SyncCheck);
    for _ in 0..300 {
        if h.read_with(cx, |v, _| v.io.error.is_some()).unwrap() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    h.read_with(cx, |v, _| {
        assert!(v.io.auto.error.is_some() && v.io.auto.dirty());
        assert_eq!(v.io.error, v.io.auto.error);
        assert!(!v.io.shared.requested && !v.io.shared.busy);
        assert_eq!(v.io.shared.manual_checks, 3);
    })
    .unwrap();
    assert_eq!(editor_doc(h, cx), draft);
    assert_eq!(std::fs::read(path).unwrap(), external);
    std::fs::write(path, original).unwrap();
    catalog(h, cx, Catalog::SyncLater);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), initial);
    wait_for(h, cx, "undo failed publication", |v| v.io.auto.saved()).await;
    let mut peer = Store::open(path, None).unwrap();
    peer.store.rename("q", None, "Встреча в пятницу").unwrap();
    peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
    // Start the reader and type before the UI can consume its result.
    h.update(cx, |v, _, cx| v.check_folder(false, None, cx))
        .unwrap();
    editor_text(h, cx, "Идея ");
    let typed = editor_doc(h, cx);
    assert_ne!(typed, initial);
    wait_for(h, cx, "editor after remote update", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.store
            .as_ref()
            .and_then(|s| s.editor_note("q"))
            .is_some_and(|n| n["title"] == "Встреча в пятницу")
    })
    .await;
    assert_eq!(editor_doc(h, cx), typed, "new input disappeared");
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx),
        initial,
        "undo must affect only local input"
    );
    wait_for(h, cx, "save undo", |v| !v.io.auto.dirty()).await;
    let mut peer = Store::open(path, None).unwrap();
    assert_eq!(
        peer.store.editor_note("q").unwrap()["title"],
        "Встреча в пятницу"
    );
    peer.store.rename("p", None, "План команды").unwrap();
    peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
    wait_for(h, cx, "delay replacement of open text", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.shared.waiting.as_deref() == Some("p")
    })
    .await;
    h.update(cx, |v, _, _| {
        assert_eq!(
            v.io.store.as_ref().unwrap().editor_note("p").unwrap()["title"],
            "План"
        )
    })
    .unwrap();
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    catalog(h, cx, Catalog::SyncCheck);
    wait_for(h, cx, "explicit refresh", |v| {
        v.io.store.as_ref().unwrap().editor_note("p").unwrap()["title"] == "План команды"
            && !v.access.menu
    })
    .await;
    peer.store.rename("p", None, "План на апрель").unwrap();
    peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
    editor_title(h, cx, "План на март");
    wait_for(h, cx, "folder conflict", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.shared.conflict.is_some()
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, &format!("shared-conflict-{theme}"));
    catalog(h, cx, Catalog::SyncLater);
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;
    click_filter(h, cx, if dark { "sync-local" } else { "sync-remote" });
    wait_for(h, cx, "apply decision", |v| {
        v.io.shared.conflict.is_none() && v.io.shared.ready && !v.access.menu
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, &format!("shared-ok-{theme}"));
}

async fn compare_choices(h: WindowRef, cx: &mut AsyncApp, theme: &str, path: &std::path::Path) {
    use serde_json::json;
    use videron_map::{save_layout::Layout, storage::Store};
    let modify = |s: &mut Store, remote: bool| {
        let amount = if remote { "840" } else { "720" };
        let formula = if remote { "=A1*3" } else { "=A1*2" };
        let text = if remote {
            "Печать в пятницу"
        } else {
            "Печать в среду"
        };
        let delivery = if remote {
            "Доставка 12 мая"
        } else {
            "Доставка 14 мая"
        };
        s.edit_note("p","Смета", &[
            json!({"type":"paragraph","runs":[{"text":text}]}),
            json!({"type":"drawing","board":{"version":2,"elements":[
                {"type":"table","id":"prices","name":"Печать","cols":2,"rows":2,"cells":{"A1":amount,"B1":formula}}
            ]}})
        ]).unwrap();
        s.edit_note(
            "q",
            "Доставка",
            &[json!({"type":"paragraph","runs":[{"text":delivery}]})],
        )
        .unwrap();
    };
    let mut peer = Store::open(path, None).unwrap();
    modify(&mut peer.store, true);
    peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
    let disk = std::fs::read(path).unwrap();
    h.update(cx, |v, _, cx| {
        modify(v.io.store.as_mut().unwrap(), false);
        v.check_folder(true, None, cx)
    })
    .unwrap();
    wait_for(h, cx, "two note conflicts", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.shared
            .conflict
            .as_ref()
            .is_some_and(|c| c.key == "note:p" && c.count == 2)
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    let selection = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| v.io.shared.conflict.as_ref().unwrap().selected())
            .unwrap()
    };
    h.read_with(cx, |v, _| {
        let conflict = v.io.shared.conflict.as_ref().unwrap();
        assert!(conflict.comparison.modified_ms.iter().all(Option::is_some));
        assert_eq!(conflict.comparison.deleted, [false, false]);
    })
    .unwrap();
    click_filter(h, cx, "sync-local");
    assert_eq!(selection(cx), Some(false));
    filter_snapshot(h, cx, &format!("shared-compare-{theme}"));
    click_filter(h, cx, "sync-confirm");
    wait_for(h, cx, "second choice", |v| {
        v.io.shared
            .conflict
            .as_ref()
            .is_some_and(|c| c.key == "note:q" && c.count == 1)
    })
    .await;
    click_filter(h, cx, "sync-local");
    click_filter(h, cx, "sync-previous");
    wait_for(h, cx, "review first choice", |v| {
        v.io.shared
            .conflict
            .as_ref()
            .is_some_and(|c| c.position() == 0)
    })
    .await;
    assert_eq!(selection(cx), Some(false));
    click_filter(h, cx, "sync-remote");
    click_filter(h, cx, "sync-confirm");
    wait_for(h, cx, "restore second choice", |v| {
        v.io.shared
            .conflict
            .as_ref()
            .is_some_and(|c| c.position() == 1)
    })
    .await;
    assert_eq!(selection(cx), Some(false));
    filter_snapshot(h, cx, &format!("shared-review-{theme}"));
    click_filter(h, cx, "sync-later");
    assert_eq!(
        std::fs::read(path).unwrap(),
        disk,
        "partial choices were published"
    );
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;
    assert_eq!(selection(cx), Some(false));
    click_filter(h, cx, "sync-confirm");
    wait_for(h, cx, "commit reviewed pair", |v| {
        v.io.shared.conflict.is_none() && v.io.shared.ready && !v.access.menu
    })
    .await;
}
