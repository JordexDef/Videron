async fn map_picker_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let theme = stage.rsplit('-').next().unwrap();
    let verify_new = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            let maps = &v.maps[FOLDERS..];
            let child = maps.iter().position(|m| m.title == "Репортаж").unwrap();
            let parent = board::parent(maps, child).unwrap();
            assert_eq!(maps[parent].id, "port");
            assert_eq!(maps[child].scene.nodes.len(), 2);
            assert!(
                maps[child]
                    .scene
                    .nodes
                    .iter()
                    .all(|n| matches!(n.id.as_str(), "scheme" | "route"))
            );
        })
        .unwrap();
    };
    if stage.starts_with("map-picker-reopen-") {
        verify_new(cx);
        return;
    }
    let reset = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            v.transition.clear();
            v.focus.focus(w, cx);
            v.scene_mut().finish_layout();
            v.scene_mut().camera = Default::default();
            v.seen[v.idx] = true;
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
    };
    let context = |cx: &mut AsyncApp, id: &str| {
        draw(h, cx);
        let at = h
            .update(cx, |v, w, _| {
                let n = v.scene().nodes.iter().find(|n| n.id == id).unwrap();
                v.center(w) + v.scene().camera.screen(n.pos)
            })
            .unwrap();
        FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
        creation_pointer(h, cx, at, MouseButton::Right, 1);
        h.read_with(cx, |v, _| {
            assert!(v.explorer.row_menu.is_some(), "open menu {id}")
        })
        .unwrap();
    };
    let query = |cx: &mut AsyncApp, text: &str| {
        h.update(cx, |v, w, cx| {
            let input = v.destinations().unwrap().input.as_ref().unwrap();
            assert!(input.focus_handle(cx).is_focused(w));
            input.update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..usize::MAX), text, w, cx)
            });
        })
        .unwrap();
        draw(h, cx);
    };
    let open = |cx: &mut AsyncApp| {
        click_filter(h, cx, "map-file-notes");
        draw(h, cx);
        h.read_with(cx, |v, _| assert!(v.destinations().is_some()))
            .unwrap();
    };
    // Exercise both the protected lease and the ordinary editor's password
    // action. Neither the menu nor cancellation changes note contents.
    open_locked_batch(h, cx, false).await;
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(h, cx);
    reset(cx);
    context(cx, "log");
    click_filter(h, cx, "Заблокировать");
    h.read_with(cx, |v, _| {
        assert!(!v.access.leases.contains_key("log"));
        assert!(!v.reader.sources.contains_key("log") && v.io.private.is_none());
    })
    .unwrap();
    context(cx, "scheme");
    FILTER_TARGETS.with(|buttons| {
        for command in [
            "Быстрый просмотр",
            "Связать",
            "Внешний вид",
            "В папку…",
            "Защитить заметку",
            "Удалить заметку…",
        ] {
            assert!(buttons.borrow().contains_key(command), "missing {command}");
        }
    });
    click_filter(h, cx, "Защитить заметку");
    draw(h, cx);
    h.read_with(cx, |v, _| {
        assert_eq!(v.preview_id(), Some("scheme"));
        assert!(v.io.dialog.is_some());
    })
    .unwrap();
    press(h, cx, "escape");
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(h, cx);
    reset(cx);
    let mid = h.update(cx, |v, w, _| v.center(w)).unwrap();
    drag(
        h,
        cx,
        (mid.x - 160., mid.y - 38.),
        (mid.x + 138., mid.y + 65.),
    );
    h.update(cx, |v, w, _| {
        assert_eq!(v.scene().count(), 2);
        assert!(!v.selection_anchor(w).1);
        let old = v.scene().camera;
        v.scene_mut().camera.center.y -= v.extent(w).y * 0.5 - 45.;
        assert!(v.selection_anchor(w).1);
        v.scene_mut().camera = old;
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("map-picker-bar-{theme}"));
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    h.update(cx, |v, _, cx| {
        let map = &mut v.maps[v.idx];
        map.selected_ink.insert(map.ink[0].id);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    FILTER_TARGETS.with(|buttons| assert!(!buttons.borrow().contains_key("map-file-notes")));
    context(cx, "scheme");
    FILTER_TARGETS.with(|buttons| {
        assert!(buttons.borrow().contains_key("Сгруппировать"));
        assert!(!buttons.borrow().contains_key("В папку…"));
    });
    press(h, cx, "escape");
    h.update(cx, |v, _, cx| {
        v.maps[v.idx].selected_ink.clear();
        cx.notify();
    })
    .unwrap();
    context(cx, "scheme");
    FILTER_TARGETS.with(|buttons| {
        assert!(buttons.borrow().contains_key("Удалить заметки…"));
        assert!(!buttons.borrow().contains_key("Защитить заметку"));
    });
    click_filter(h, cx, "В папку…");
    press(h, cx, "end");
    press(h, cx, "down");
    press(h, cx, "enter");
    h.read_with(cx, |v, _| assert!(v.destinations().is_some()))
        .unwrap();
    press(h, cx, "escape");
    h.update(cx, |v, w, _| {
        assert!(v.focus.is_focused(w) && v.destinations().is_none());
        assert_eq!(v.scene().count(), 2);
        assert!(!v.board.can_undo());
    })
    .unwrap();
    open(cx);
    query(cx, "Причал");
    filter_snapshot(h, cx, &format!("map-picker-capacity-{theme}"));
    click_filter(h, cx, "destination-0");
    press(h, cx, "enter");
    h.read_with(cx, |v, _| {
        assert!(v.destinations().is_some() && !v.board.can_undo())
    })
    .unwrap();
    query(cx, "Главная");
    press(h, cx, "enter");
    h.read_with(cx, |v, _| {
        assert!(v.destinations().is_some() && !v.board.can_undo())
    })
    .unwrap();
    query(cx, "Архив / Порт");
    press(h, cx, "up");
    press(h, cx, "down");
    query(cx, "порт");
    filter_snapshot(h, cx, &format!("map-picker-results-{theme}"));
    press(h, cx, "enter");
    h.read_with(cx, |v, _| {
        assert_eq!(v.maps[v.idx].id, "port");
        assert_eq!(v.scene().count(), 2);
    })
    .unwrap();
    context(cx, "scheme");
    click_filter(h, cx, "На основную карту");
    h.read_with(cx, |v, _| assert_eq!(v.idx, FOLDERS)).unwrap();
    press(h, cx, "ctrl-z");
    h.read_with(cx, |v, _| assert_eq!(v.maps[v.idx].id, "port"))
        .unwrap();
    open(cx);
    query(cx, "Репортаж");
    press(h, cx, "enter");
    verify_new(cx);
    press(h, cx, "ctrl-z");
    h.read_with(cx, |v, _| {
        assert_eq!(v.maps[v.idx].id, "port");
        assert_eq!(v.scene().count(), 2);
        assert!(v.maps[v.idx].markers.is_empty());
    })
    .unwrap();
    press(h, cx, "ctrl-y");
    verify_new(cx);
    wait_for(h, cx, "saved new folder with selected notes", |v| {
        v.io.auto.saved()
    })
    .await;
}
