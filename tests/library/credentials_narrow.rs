// One reduced-motion window per theme. The geometry probes run during
// paint. They retain only control bounds, never the text inside a field.
fn assert_editor_control(view: Bounds<Pixels>, rect: Bounds<Pixels>, name: &str) {
    let view = view.dilate(px(1.));
    assert!(
        rect.size.width > px(0.)
            && rect.size.height > px(0.)
            && view.contains(&rect.origin)
            && view.contains(&rect.bottom_right()),
        "{name} outside the visible editor: {rect:?} in {view:?}"
    );
}

async fn credentials_narrow(h: WindowRef, cx: &mut AsyncApp, stage: &str, row: usize) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let ed = h
        .update(cx, |v, w, cx| {
            w.resize(size(px(crate::display::MIN_WIDTH), px(540.)));
            let ed = v.editors.current.clone().unwrap();
            ed.update(cx, |e, cx| {
                e.scroll.set_offset(Point::default());
                e.check_login_activate();
                cx.notify();
            });
            ed
        })
        .unwrap();
    for _ in 0..100 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        draw(h, cx);
        if h.update(cx, |_, w, _| w.viewport_size().width <= px(861.))
            .unwrap()
        {
            break;
        }
    }
    draw(h, cx);
    let view = h
        .update(cx, |v, w, cx| {
            assert!(v.reduced_motion(cx) && crate::display::reduced_motion(cx));
            assert!(w.viewport_size().width <= px(861.));
            let e = ed.read(cx);
            let pal = e.pal;
            assert_eq!(
                pal.bg,
                if stage.ends_with("-dark") {
                    DARK.bg
                } else {
                    LIGHT.bg
                }
            );
            for surface in [pal.bg, pal.panel] {
                for label in [pal.muted, pal.text] {
                    assert!(Palette::contrast_ratio(label, surface) >= 4.5);
                }
                for line in [pal.outline[1], pal.outline[2]] {
                    assert!(Palette::contrast_ratio(line, surface) >= 3.);
                }
            }
            assert!(Palette::contrast_ratio(pal.outline[3], pal.panel) >= 4.5);
            e.scroll.bounds()
        })
        .unwrap();
    let before = editor_doc(h, cx);
    let control = |cx: &mut AsyncApp, key: &str| {
        draw(h, cx);
        let rect = ed.read_with(cx, |e, _| e.check_login_bounds(row, 0, key));
        assert_editor_control(view, rect, key);
        rect
    };
    let hit = |cx: &mut AsyncApp, key| {
        let at = control(cx, key).center();
        click(h, cx, at.x.into(), at.y.into());
    };
    let mut previous = view.left();
    for key in [
        "resource-field",
        "login-field",
        "login",
        "password-field",
        "reveal",
        "password",
        "pair",
        "remove",
    ] {
        let rect = control(cx, key);
        assert!(rect.left() >= previous, "overlap at {key}");
        previous = rect.right();
    }
    assert!(control(cx, "filter").right() <= control(cx, "add").left());
    let mask = |cx: &mut AsyncApp, keyboard| {
        let bounds = control(cx, "password-field");
        h.update(cx, |_, w, cx| {
            let e = ed.read(cx);
            assert!(e.check_login_revealing().is_none());
            assert_eq!(e.check_login_focus(row, w, cx), Some((0, "password")));
            assert_eq!(e.check_login_focus_ring(row, w, cx), keyboard);
            e.widget_input().unwrap().update(cx, |field, cx| {
                let shown = field
                    .text_for_range(0..usize::MAX, &mut None, w, cx)
                    .unwrap();
                assert!(field.secret() == Some("shadow-zero"));
                assert!(!shown.is_empty() && shown.chars().all(|c| c == '•'));
                let end = shown.encode_utf16().count();
                let caret = field.bounds_for_range(end..end, bounds, w, cx).unwrap();
                assert!(bounds.contains(&crate::display::ime_point(caret.center(), w, cx)));
            });
        })
        .unwrap();
    };
    hit(cx, "password-field");
    mask(cx, false);
    press(h, cx, "shift-tab");
    press(h, cx, "tab");
    press(h, cx, "end");
    mask(cx, true);
    filter_snapshot(h, cx, &format!("{stage}-narrow-mask"));
    hit(cx, "reveal");
    assert_eq!(
        ed.read_with(cx, |e, _| e.check_login_revealing()),
        Some((row, 0))
    );
    press(h, cx, "escape");
    assert!(ed.read_with(cx, |e, _| e.check_login_revealing().is_none()));
    hit(cx, "pair");
    assert_eq!(
        ed.read_with(cx, |e, _| e.check_login_feedback()),
        Some((row, 0, "pair", true))
    );
    filter_snapshot(h, cx, &format!("{stage}-narrow-pair"));

    // Drop after row 1 and use the same focused handle to move it back.
    let grip = |cx: &mut AsyncApp, entry| ed.read_with(cx, |e, _| e.check_login_grip(row, entry));
    let from = grip(cx, 0);
    let to = grip(cx, 1) + point(px(0.), px(14.));
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let button = MouseButton::Left;
    quick_move(h, cx, pos(from));
    send(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: from,
            click_count: 1,
            ..Default::default()
        }),
    );
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(button),
            ..Default::default()
        }),
    );
    assert_eq!(
        ed.read_with(cx, |e, _| e.check_login_drag()),
        Some((row, 0, 1))
    );
    let line = FILTER_TARGETS.with(|buttons| buttons.borrow()["login-insertion"]);
    assert_editor_control(view, line, "insertion marker");
    let boundary = (grip(cx, 1).y + grip(cx, 2).y) * 0.5;
    assert!((line.center().y - boundary).abs() <= px(2.) && line.size.height >= px(2.));
    assert!(editor_doc(h, cx) == before);
    filter_snapshot(h, cx, &format!("{stage}-narrow-insert"));
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: to,
            click_count: 1,
            ..Default::default()
        }),
    );
    assert!(editor_doc(h, cx)[row]["entries"][1] == before[row]["entries"][0]);
    press(h, cx, "up");
    assert!(editor_doc(h, cx) == before);
    press(h, cx, "escape");
    wait_for(h, cx, "narrow credential reorder", |v| v.io.auto.saved()).await;
    editor_edge_panels(h, cx, stage).await;
}

async fn editor_edge_panels(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    visit_undo_note(h, cx, "edges");
    let ed = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    for _ in 0..100 {
        draw(h, cx);
        if ed.read_with(cx, |e, _| e.canvas_page().is_some()) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    draw(h, cx);
    let view = ed.read_with(cx, |e, cx| {
        assert!(crate::display::reduced_motion(cx));
        assert!(e.canvas_page().is_some());
        e.check_surface()
    });
    let center = view.center();
    let place = |cx: &mut AsyncApp, world, point| {
        ed.update(cx, |e, cx| {
            e.check_sheet_camera(world - pos(point - center));
            cx.notify();
        });
        FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
        draw(h, cx);
    };
    // The same chart marker and A1 are brought to within 10 px of each
    // canvas edge. Exercise both ways of opening the formula catalog there.
    let original = editor_doc(h, cx);
    for (edge, at) in [
        ("left", point(view.left() + px(10.), center.y)),
        ("right", point(view.right() - px(10.), center.y)),
        ("top", point(center.x, view.top() + px(10.))),
        ("bottom", point(center.x, view.bottom() - px(10.))),
    ] {
        place(cx, p(105., -340. + 241.), at);
        quick_move(h, cx, pos(at));
        let info = ed
            .read_with(cx, |e, _| e.chart_info())
            .expect("chart hover");
        assert_eq!(info.2, "-2");
        let panel = FILTER_TARGETS.with(|buttons| buttons.borrow()["chart-hint"]);
        assert_editor_control(view, panel, "chart hint");
        assert!(!panel.contains(&at), "hint covers its own marker");
        assert!(
            panel.bottom() <= view.bottom() - px(56.),
            "hint overlaps canvas controls"
        );
        filter_snapshot(h, cx, &format!("{stage}-hint-{edge}"));
        place(cx, p(75., 71.), at);
        click(h, cx, at.x.into(), at.y.into());
        let check_bar = || {
            FILTER_TARGETS.with(|buttons| {
                let buttons = buttons.borrow();
                let bar = buttons["sheet-bar"];
                assert_editor_control(view, bar, "formula bar");
                assert_editor_control(bar, buttons["sheet-functions"], "formula button");
                bar
            })
        };
        let collapsed = check_bar();
        for keyboard in [false, true] {
            if keyboard {
                press(h, cx, "shift-f3");
            } else {
                click_filter(h, cx, "sheet-functions");
            }
            let bar = check_bar();
            assert!(bar.size.height > collapsed.size.height);
            for action in ["sheet-fn-SUM", "sheet-fn-COUNT", "sheet-fn-ROUND"] {
                let rect = FILTER_TARGETS.with(|buttons| buttons.borrow()[action]);
                assert_editor_control(bar, rect, action);
            }
            press(h, cx, "end");
            if keyboard && edge == "bottom" {
                filter_snapshot(h, cx, &format!("{stage}-narrow-formulas"));
            }
            press(h, cx, "escape");
            assert_eq!(check_bar(), collapsed);
        }
        press(h, cx, "escape");
        assert!(ed.read_with(cx, |e, _| e.widget_input().is_none()));
        assert_eq!(editor_doc(h, cx), original);
    }
}
