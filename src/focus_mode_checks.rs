// Shared harness in library_checks.rs, always an isolated temporary profile.
async fn focus_mode_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use focus_mode::Chrome;
    active(h, cx, "Личное").await;
    let check = |cx: &mut AsyncApp, id: &str, expected: Chrome| {
        // X11 may already consider a headless window visible on the first frame.
        // Compare settled state here. The transition itself is sampled below.
        if expected == Chrome::Hidden {
            h.update(cx, |v, _, cx| {
                v.focus_mode.sample = Some(Duration::from_millis(120));
                cx.notify();
            }).unwrap();
        }
        draw(h, cx);
        h.update(cx, |v, w, cx| {
            assert_eq!(v.dark(w), stage.ends_with("dark"));
            assert_eq!(v.preview_id(), Some(id));
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            assert_eq!(v.focus_mode.active, expected.active());
            assert_eq!(ed.chrome, expected, "{id}");
            if let Some(data) = &ed.data {
                assert_eq!(data.read(cx).chrome, expected);
            }
        })
        .unwrap();
        h.update(cx, |v, _, _| v.focus_mode.sample = None).unwrap();
    };
    let hover = |cx: &mut AsyncApp, y: f32| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: point(px(405.), px(y)),
                        ..Default::default()
                    }),
                    cx,
                )
            })
            .unwrap();
        draw(h, cx);
    };
    let position = |cx: &mut AsyncApp| {
        draw(h, cx);
        h.read_with(cx, |v, cx| {
            v.editors.current.as_ref().unwrap().read(cx).check_reading()
        })
        .unwrap()
    };
    let still_active = |cx: &mut AsyncApp| h.read_with(cx, |v, _| v.focus_mode.active).unwrap();
    press(h, cx, "f8");
    assert!(!still_active(cx));
    visit_undo_note(h, cx, "long");
    h.update(cx, |v, _, cx| {
        v.editors.current.as_ref().unwrap().update(cx, |ed, cx| {
            ed.check_set_reading(850, 853);
            cx.notify();
        });
    })
    .unwrap();
    let start = position(cx);
    assert_eq!(start.0, 850);
    press(h, cx, "shift-f8");
    check(cx, "long", Chrome::Normal);
    click_filter(h, cx, "focus-mode");
    check(cx, "long", Chrome::Hidden);
    assert_eq!(position(cx), start);
    for ms in [0, 60, 100, 120] {
        let elapsed = Duration::from_millis(ms);
        h.update(cx, |v, _, cx| {
            v.focus_mode.sample = Some(elapsed);
            cx.notify();
        }).unwrap();
        draw(h, cx);
        h.read_with(cx, |v, cx| {
            let frame = v.editors.current.as_ref().unwrap().read(cx).chrome;
            if ms < 100 {
                let Chrome::Hiding { top, offset, opacity } = frame else { panic!("no fade") };
                assert_eq!(top, 95.);
                assert_eq!(offset, if ms == 0 { 0. } else { -6. });
                assert!((opacity - if ms == 0 { 1. } else { 0.4 }).abs() < 1e-5);
            } else {
                assert_eq!(frame, Chrome::Hidden);
            }
        }).unwrap();
        assert_eq!(position(cx), start);
    }
    h.update(cx, |v, _, _| v.focus_mode.sample = Some(Duration::from_millis(32))).unwrap();
    // A pointer event during the fade must not request a frame outside paint.
    hover(cx, 4.);
    h.update(cx, |v, _, _| v.focus_mode.sample = None).unwrap();
    check(cx, "long", Chrome::Floating(95.));
    assert_eq!(position(cx), start);
    hover(cx, 108.);
    hover(cx, 366.);
    cx.background_executor()
        .timer(Duration::from_millis(365))
        .await;
    check(cx, "long", Chrome::Hidden);
    assert_eq!(position(cx), start);
    hover(cx, 3.);
    click_filter(h, cx, "insert");
    hover(cx, 210.);
    cx.background_executor()
        .timer(Duration::from_millis(365))
        .await;
    check(cx, "long", Chrome::Floating(95.));
    press(h, cx, "escape");
    check(cx, "long", Chrome::Hidden);
    assert_eq!(position(cx), start);
    press(h, cx, "escape");
    check(cx, "long", Chrome::Normal);
    assert_eq!(position(cx), start);
    visit_undo_note(h, cx, "coast");
    press(h, cx, "f8");
    for _ in 0..200 {
        draw(h, cx);
        if h.read_with(cx, |v, cx| {
            !v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .loading_before(20)
        })
        .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(12))
            .await;
    }
    filter_snapshot(h, cx, stage);
    press(h, cx, "f6");
    check(cx, "coast", Chrome::Floating(95.));
    filter_snapshot(h, cx, &format!("{stage}-tools"));
    press(h, cx, "f6");
    check(cx, "coast", Chrome::Hidden);
    press(h, cx, "ctrl-tab");
    check(cx, "long", Chrome::Hidden);
    press(h, cx, "ctrl-tab");
    check(cx, "coast", Chrome::Hidden);
    for command in ["ctrl-f", "ctrl-shift-i", "f1", "ctrl-shift-f"] {
        press(h, cx, command);
        press(h, cx, "escape");
        check(cx, "coast", Chrome::Hidden);
    }
    hover(cx, 3.);
    click_filter(h, cx, "focus-mode");
    check(cx, "coast", Chrome::Normal);
    visit_undo_note(h, cx, "code");
    press(h, cx, "f8");
    press(h, cx, "escape");
    check(cx, "code", Chrome::Normal);
    for id in ["board", "quick", "csv"] {
        visit_undo_note(h, cx, id);
        press(h, cx, "f8");
        check(cx, id, Chrome::Hidden);
        filter_snapshot(h, cx, &format!("{stage}-{id}"));
        press(h, cx, "ctrl-f");
        press(h, cx, "escape");
        check(cx, id, Chrome::Hidden);
        press(h, cx, "escape");
        check(cx, id, Chrome::Normal);
    }
    let previous = data_text(h, cx);
    click_filter(h, cx, "grid-table");
    data_idle(h, cx).await;
    draw(h, cx);
    press(h, cx, "down");
    press(h, cx, "f2");
    press(h, cx, "f8");
    check(cx, "csv", Chrome::Hidden);
    grid_type(h, cx, "09:30");
    press(h, cx, "escape"); // cancel the cell rather than leaving focus mode
    check(cx, "csv", Chrome::Hidden);
    assert_eq!(data_text(h, cx), previous);
    press(h, cx, "f8");
    visit_undo_note(h, cx, "plain");
    press(h, cx, "end");
    press(h, cx, "f8");
    // Send a real pointer move after the fade. During the fade returning
    // to the toolbar is deliberately supported and reopens it.
    cx.background_executor().timer(Duration::from_millis(150)).await;
    draw(h, cx);
    h.read_with(cx, |v, cx| {
        assert_eq!(v.editors.current.as_ref().unwrap().read(cx).chrome, Chrome::Hidden);
    }).unwrap();
    // Hit the first line through the old header, away from the top reveal strip.
    let first = h.read_with(cx, |v, cx| v.editors.current.as_ref().unwrap().read(cx).block_grip_point(0)).unwrap();
    assert!(first.y < px(95.));
    click(h, cx, (first.x + px(22.)).into(), first.y.into());
    assert_eq!(position(cx).2.byte, 0);
    press(h, cx, "end");
    editor_text(h, cx, ". Готово");
    press(h, cx, "f8");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "День первый");
    press(h, cx, "ctrl-y");
    history_text(h, cx, "День первый. Готово");
    wait_for(h, cx, "saved in focus mode", |v| !v.io.auto.dirty()).await;
    press(h, cx, "f8");
    press(h, cx, "ctrl-w");
    check(cx, "csv", Chrome::Hidden);
    // Reopening the grid rebuilds its index. Escape first belongs to
    // cancellable work, so wait for the table to be ready for navigation.
    data_idle(h, cx).await;
    press(h, cx, "escape");
    check(cx, "csv", Chrome::Normal);
    press(h, cx, "escape");
    h.read_with(cx, |v, _| {
        assert!(v.editors.current.is_none() && !v.focus_mode.active)
    })
    .unwrap();
    visit_undo_note(h, cx, "long");
    press(h, cx, "f8");
    press(h, cx, "ctrl-shift-e");
    h.read_with(cx, |v, _| {
        assert!(!v.focus_mode.active && v.explorer.tree_cursor.is_some())
    })
    .unwrap();
    press(h, cx, "escape");
    press(h, cx, "f8");
    check(cx, "long", Chrome::Hidden);
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "lock leaves focus mode", |v| {
        v.access.frozen.is_some() && v.io.store.is_none() && !v.focus_mode.active
    })
    .await;
}
