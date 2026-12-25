// Check the public menu, symbols on both surfaces and keyboard-only paths.
async fn free_layout_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = if stage.ends_with("dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    h.update(cx, |v, w, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        v.focus.focus(w, cx);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let check = |cx: &mut AsyncApp, free: bool, links: bool| {
        h.read_with(cx, |v, _| {
            assert_eq!(v.free_layout, free);
            assert_eq!(v.links, links);
            for (idx, m) in v.maps.iter().enumerate().skip(FOLDERS) {
                assert_eq!(v.lines_visible(idx), links && !free);
                assert_eq!(m.scene.automatic(), !free);
                if free {
                    assert!(!m.scene.settling());
                }
            }
            assert_eq!(v.maps[FOLDERS].scene.links.len(), 1);
        })
        .unwrap();
    };
    if stage.starts_with("free-layout-reopen") {
        check(cx, true, false);
        press(h, cx, "shift-f10");
        press(h, cx, "enter");
        check(cx, false, false);
        press(h, cx, "down");
        press(h, cx, "enter");
        check(cx, false, true);
        return;
    }
    check(cx, false, true);
    h.update(cx, |v, _, cx| {
        v.scene_mut().camera.center = p(0., 0.);
        v.scene_mut().camera.zoom = 1.;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    press(h, cx, "shift-f10");
    press(h, cx, "enter");
    check(cx, true, true);
    filter_snapshot(h, cx, &format!("free-layout-{theme}"));
    press(h, cx, "escape");
    let at = |cx: &mut AsyncApp, mode: usize| {
        let q = h
            .update(cx, |v, w, _| {
                let map = &v.maps[FOLDERS];
                let pos = match mode {
                    0 => map.scene.nodes.iter().find(|n| n.id == "a").unwrap().pos,
                    1 => map.grids[0].position(1),
                    2 => map.markers[0].pos,
                    _ => p(-150., -140.),
                };
                v.center(w) + map.scene.camera.screen(pos)
            })
            .unwrap();
        (q.x, q.y)
    };
    for mode in [3, 1, 2] {
        let from = at(cx, 0);
        let to = at(cx, mode);
        drag(h, cx, from, to);
        h.read_with(cx, |v, _| {
            assert!(!v.scene().settling());
            let m = &v.maps[FOLDERS];
            match mode {
                1 => assert!(m.grids[0].slots[1].is_some(), "seat accepted in free mode"),
                2 => assert!(
                    v.maps[FOLDERS + 1].scene.nodes.iter().any(|n| n.id == "a"),
                    "folder accepted note"
                ),
                _ => assert_eq!(
                    m.scene.nodes.iter().find(|n| n.id == "a").unwrap().pos,
                    p(-150., -140.)
                ),
            }
        })
        .unwrap();
        press(h, cx, "ctrl-z");
        h.read_with(cx, |v, _| {
            let m = &v.maps[FOLDERS];
            let a = m.scene.nodes.iter().find(|n| n.id == "a").unwrap();
            assert_eq!(
                a.pos,
                p(-240., 20.),
                "world position restored for drag {mode}"
            );
            assert!(m.grids[0].slots[1].is_none());
        })
        .unwrap();
        if mode != 2 {
            assert_eq!(at(cx, 0), from, "camera unchanged for drag {mode}");
        }
        check(cx, true, true);
    }
    let original = h
        .update(cx, |v, w, cx| {
            v.clear_selection();
            v.scene_mut().select_all(false);
            v.focus.focus(w, cx);
            let grid = &v.maps[FOLDERS].grids[0];
            v.selected_grid = Some(grid.id);
            grid.title.clone()
        })
        .unwrap();
    draw(h, cx);
    press(h, cx, "f2");
    h.update(cx, |v, w, cx| {
        let field = v.stage_popup.as_ref().unwrap().input.clone().unwrap();
        field.update(cx, |f, cx| {
            f.replace_text_in_range(
                Some(0..original.encode_utf16().count()),
                "Планы на неделю",
                w,
                cx,
            )
        });
    })
    .unwrap();
    draw(h, cx);
    filter_snapshot(h, cx, &format!("grid-rename-{theme}"));
    press(h, cx, "enter");
    let title = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| v.maps[FOLDERS].grids[0].title.clone())
            .unwrap()
    };
    assert_eq!(title(cx), "Планы на неделю");
    press(h, cx, "ctrl-z");
    assert_eq!(title(cx), original);
    // A cross-branch selection can use the same keyboard menu to fill
    // unoccupied seats. Ctrl+Z must reverse the placements and the move.
    h.update(cx, |v, w, cx| {
        v.restore_batch_selection(&["a".into(), "c".into()], &[]);
        v.toggle_batch_picker(w, cx);
    })
    .unwrap();
    draw(h, cx);
    press(h, cx, "home");
    press(h, cx, "down");
    filter_snapshot(h, cx, &format!("destination-grid-{theme}"));
    press(h, cx, "enter");
    h.read_with(cx, |v, _| {
        let map = &v.maps[FOLDERS];
        let mut seated = map.grids[0]
            .slots
            .iter()
            .flatten()
            .map(String::as_str)
            .collect::<Vec<_>>();
        seated.sort_unstable();
        assert_eq!(seated, ["a", "c"]);
        assert!(v.maps[FOLDERS + 1].scene.nodes.is_empty());
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    h.read_with(cx, |v, _| {
        assert!(v.maps[FOLDERS].grids[0].slots.iter().all(Option::is_none));
        assert!(v.maps[FOLDERS + 1].scene.nodes.iter().any(|n| n.id == "c"));
    })
    .unwrap();
    h.update(cx, |v, w, cx| {
        v.clear_selection();
        v.scene_mut().select_all(false);
        v.focus.focus(w, cx);
        cx.notify()
    })
    .unwrap();
    draw(h, cx);
    press(h, cx, "shift-f10");
    press(h, cx, "enter");
    check(cx, false, true);
    press(h, cx, "down");
    press(h, cx, "enter");
    check(cx, false, false);
    press(h, cx, "home");
    press(h, cx, "enter");
    check(cx, true, false);
    press(h, cx, "escape");
    h.update(cx, |v, _, cx| {
        v.sample_views();
        v.flush_cameras(cx);
    })
    .unwrap();
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    h.read_with(cx, |v, _| {
        assert!(v.free_layout && !v.maps[FOLDERS].scene.automatic());
        assert!(v.links, "link visibility leaked from the other project");
    })
    .unwrap();
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    check(cx, true, false);
}
