// Exercise the real map menu, controls and focused text inputs in a disposable profile.
async fn grid_form_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let theme = if stage.ends_with("dark") {
        "dark"
    } else {
        "light"
    };
    h.update(cx, |v, w, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        v.act(Action::Scene(FOLDERS), w, cx);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    if stage.starts_with("grid-form-group-") {
        return grid_group_undo(h, cx, theme, stage.starts_with("grid-form-group-reopen-")).await;
    }
    if stage.starts_with("grid-form-stage-") {
        return stage_touch_motion(h, cx, theme).await;
    }
    let check_saved = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            let g = &v.maps[FOLDERS].grids[0];
            assert_eq!(g.title, "Ориентиры");
            assert_eq!((g.cols, g.rows, g.step), (8, 5, p(120., 72.)));
            assert_eq!(g.color, Some(0xcb9890));
            assert_eq!(g.position(0), p(220., 146.));
        })
        .unwrap();
    };
    if stage.starts_with("grid-form-reopen-") {
        check_saved(cx);
        h.read_with(cx, |v, _| {
            assert_eq!(v.maps[FOLDERS + 1].color, Some(0xc5aa86))
        })
        .unwrap();
        return;
    }
    let type_field = |index: usize, value: &str, cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            let panel = v.stage_popup.as_ref().unwrap();
            let input = if index == 4 {
                panel.input.clone().unwrap()
            } else {
                panel.grid_field(index)
            };
            input.update(cx, |input, cx| {
                input.focus_and_select(w, cx);
                input.replace_text_in_range(None, value, w, cx);
            });
        })
        .unwrap();
        draw(h, cx);
    };
    click_filter(h, cx, "quick-create-menu");
    click_filter(h, cx, "add-grid");
    h.update(cx, |v, w, cx| {
        let form = v.stage_popup.as_ref().unwrap();
        assert!(
            form.input
                .as_ref()
                .unwrap()
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
        );
        assert!(!form.expanded());
    })
    .unwrap();
    press(h, cx, "enter");
    h.read_with(cx, |v, _| {
        let grid = &v.maps[FOLDERS].grids[0];
        assert_eq!((grid.cols, grid.rows, grid.step), (6, 4, p(96., 96.)));
        assert!(grid.title.is_empty());
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    let at = h
        .update(cx, |v, w, cx| {
            assert!(v.maps[FOLDERS].grids.is_empty());
            let offset = v.extent(w) * 0.5 - p(108., 116.);
            v.scene_mut().camera.zoom = 1.;
            v.scene_mut().camera.center = p(220., 146.) - offset;
            cx.notify();
            v.center(w) + offset
        })
        .unwrap();
    draw(h, cx);
    creation_pointer(h, cx, at, MouseButton::Right, 1);
    click_filter(h, cx, "Создать сетку…");
    type_field(4, "Ориентиры", cx);
    press(h, cx, "tab");
    h.update(cx, |v, w, cx| {
        assert!(
            v.stage_popup
                .as_ref()
                .unwrap()
                .grid_field(0)
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
        );
    })
    .unwrap();
    type_field(0, "100", cx);
    type_field(1, "100", cx);
    click_filter(h, cx, "Сиреневый");
    click_filter(h, cx, "grid-spacing-toggle");
    click_filter(h, cx, "grid-slider-x");
    h.read_with(cx, |v, cx| {
        assert_eq!(
            v.stage_popup
                .as_ref()
                .unwrap()
                .grid_field(2)
                .read(cx)
                .as_str(),
            "172"
        );
    })
    .unwrap();
    type_field(3, "112", cx);
    filter_snapshot(h, cx, &format!("grid-form-dense-{theme}"));
    type_field(3, "321", cx);
    click_filter(h, cx, "grid-spacing-toggle");
    h.read_with(cx, |v, _| {
        assert!(!v.stage_popup.as_ref().unwrap().expanded())
    })
    .unwrap();
    press(h, cx, "enter");
    h.update(cx, |v, w, cx| {
        let form = v.stage_popup.as_ref().unwrap();
        assert!(form.expanded() && form.error.is_some());
        assert!(form.grid_field(3).read(cx).focus_handle(cx).is_focused(w));
        assert!(v.maps[FOLDERS].grids.is_empty());
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("grid-form-error-{theme}"));
    type_field(0, "6", cx);
    type_field(1, "4", cx);
    type_field(3, "112", cx);
    press(h, cx, "enter");
    let created = h
        .read_with(cx, |v, _| {
            let g = &v.maps[FOLDERS].grids[0];
            assert_eq!(g.position(0), p(220., 146.));
            assert_eq!(g.color, Some(0xb5a4c8));
            assert_eq!(g.step, p(172., 112.));
            g.clone()
        })
        .unwrap();
    click_filter(h, cx, "grid-size");
    h.update(cx, |v, w, cx| {
        let form = v.stage_popup.as_ref().unwrap();
        assert!(form.grid_field(2).read(cx).focus_handle(cx).is_focused(w));
    })
    .unwrap();
    type_field(2, "159", cx);
    press(h, cx, "escape");
    let seat = h
        .update(cx, |v, w, _| {
            assert_eq!(v.maps[FOLDERS].grids[0], created);
            v.center(w) + v.scene().camera.screen(created.position(14))
        })
        .unwrap();
    creation_pointer(h, cx, seat, MouseButton::Right, 1);
    click_filter(h, cx, "Изменить размер сетки…");
    h.update(cx, |v, w, cx| {
        let form = v.stage_popup.as_ref().unwrap();
        assert!(form.grid_field(2).read(cx).focus_handle(cx).is_focused(w));
    })
    .unwrap();
    type_field(2, "120", cx);
    type_field(3, "72", cx);
    type_field(0, "8", cx);
    type_field(1, "5", cx);
    click_filter(h, cx, "Коралловый");
    filter_snapshot(h, cx, &format!("grid-form-edit-{theme}"));
    h.update(cx, |_, w, _| w.resize(size(px(860.), px(480.))))
        .unwrap();
    for _ in 0..100 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        if h.update(cx, |_, w, _| w.viewport_size().height <= px(481.))
            .unwrap()
        {
            break;
        }
    }
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    h.update(cx, |_, _, cx| cx.notify()).unwrap();
    filter_snapshot(h, cx, &format!("grid-form-short-{theme}"));
    let bounds = FILTER_TARGETS.with(|buttons| buttons.borrow()["grid-form"]);
    h.update(cx, |v, w, _| {
        let viewport = w.viewport_size();
        assert!(viewport.height <= px(481.), "{viewport:?}");
        assert!(bounds.origin.x >= px(0.) && bounds.origin.y >= px(0.));
        assert!(
            bounds.bottom_right().x <= viewport.width && bounds.bottom_right().y <= viewport.height,
            "{bounds:?}"
        );
        assert!(v.stage_popup.as_ref().unwrap().expanded());
    })
    .unwrap();
    press(h, cx, "enter");
    check_saved(cx);
    press(h, cx, "ctrl-z");
    h.read_with(cx, |v, _| assert_eq!(v.maps[FOLDERS].grids[0], created))
        .unwrap();
    press(h, cx, "ctrl-y");
    check_saved(cx);
    h.update(cx, |v, w, cx| v.begin_name(Some(1), w, cx))
        .unwrap();
    draw(h, cx);
    click_filter(h, cx, "Охра");
    filter_snapshot(h, cx, &format!("grid-form-folder-{theme}"));
    click_filter(h, cx, "name-ok");
    h.read_with(cx, |v, _| {
        assert_eq!(v.maps[FOLDERS + 1].color, Some(0xc5aa86))
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    h.read_with(cx, |v, _| {
        assert_eq!(v.maps[FOLDERS + 1].color, Some(0xb9bdc2))
    })
    .unwrap();
    press(h, cx, "ctrl-y");
    wait_for(h, cx, "grid and folder colors saved", |v| v.io.auto.saved()).await;
}

async fn grid_group_undo(h: WindowRef, cx: &mut AsyncApp, theme: &str, reopened: bool) {
    use videron_map::save_layout::Layout;
    let seated = |v: &MapView| {
        let map = &v.maps[FOLDERS];
        let grid = &map.grids[0];
        let note = &map.scene.nodes[0];
        assert_eq!(note.id, "keep");
        assert_eq!(grid.slots[2].as_deref(), Some("keep"));
        assert_eq!(note.pos, grid.position(2));
        assert!(map.scene.seated(note));
        assert!(map.frames.is_empty());
        assert_eq!(map.ink.len(), 1);
        Layout::capture(&v.maps[FOLDERS..])
    };
    let before = h.read_with(cx, |v, _| seated(v)).unwrap();
    if !reopened {
        press(h, cx, "ctrl-a");
        press(h, cx, "ctrl-g");
        wait_for(h, cx, "group and release the seat", |v| v.io.auto.saved()).await;
        h.read_with(cx, |v, _| {
            let map = &v.maps[FOLDERS];
            assert!(map.grids[0].slots.iter().all(Option::is_none));
            assert!(!map.scene.seated(&map.scene.nodes[0]));
            assert_eq!(map.frames.len(), 1);
            assert_eq!(map.frames[0].members, ["keep"]);
            assert_eq!(map.frames[0].ink, [map.ink[0].id]);
            let file = std::fs::read(v.io.store.as_ref().unwrap().path()).unwrap();
            let data: serde_json::Value = serde_json::from_slice(&file).unwrap();
            let space = &data["spaces"]["personal"];
            let note = &space["notes"][0];
            assert!(note["slot"].is_null() && note["areaId"].is_null());
            assert!(note["mapGroupId"].is_string());
            assert_eq!(note["mapGroupId"], space["mapInk"][0]["mapGroupId"]);
        })
        .unwrap();
        filter_snapshot(h, cx, &format!("grid-group-{theme}"));
        press(h, cx, "ctrl-z");
        wait_for(h, cx, "undo grouping and restore the seat", |v| {
            v.io.auto.saved()
        })
        .await;
        h.read_with(cx, |v, _| {
            assert!(seated(v) == before);
            assert!(!v.board.can_undo());
        })
        .unwrap();
        filter_snapshot(h, cx, &format!("grid-group-undo-{theme}"));
    }
    let at = h
        .update(cx, |v, w, _| {
            v.center(w)
                + v.scene()
                    .camera
                    .screen(v.maps[FOLDERS].grids[0].position(2))
        })
        .unwrap();
    creation_pointer(h, cx, at, MouseButton::Left, 2);
    expect_tabs(h, cx, &["План"], Some("keep"));
    let body = editor_doc(h, cx);
    assert_eq!(body[0]["runs"][0]["text"], "Подготовить чертёж");
    if !reopened {
        press(h, cx, "ctrl-w");
        expect_tabs(h, cx, &[], None);
        press(h, cx, "ctrl-shift-t");
        expect_tabs(h, cx, &["План"], Some("keep"));
        assert_eq!(editor_doc(h, cx), body);
    }
    h.read_with(cx, |v, _| assert!(seated(v) == before))
        .unwrap();
}
