// Click the actual painted grips. Menu entries, plain arrows on a focused
// grip and modified arrows from the editor have different keyboard routes.
async fn grip_navigation_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();

    let state = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            v.editors.current.as_ref().unwrap().read(cx).check_grip(w)
        })
        .unwrap()
    };
    let point_at = |cx: &mut AsyncApp, row| {
        h.read_with(cx, |v, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .block_grip_point(row)
        })
        .unwrap()
    };
    let paint_at = |cx: &mut AsyncApp, millis| {
        h.update(cx, |v, _, cx| {
            v.editors.current.as_ref().unwrap().update(cx, |ed, cx| {
                ed.sample_feedback(millis);
                cx.notify();
            });
        }).unwrap();
        draw(h, cx);
        h.read_with(cx, |v, cx| {
            v.editors.current.as_ref().unwrap().read(cx).painted_feedback()
        }).unwrap()
    };
    let open = |cx: &mut AsyncApp, row| {
        draw(h, cx);
        let at = point_at(cx, row);
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        ..Default::default()
                    }),
                    cx,
                )
            })
            .unwrap();
        draw(h, cx);
        click(h, cx, at.x.into(), at.y.into());
        assert_eq!(state(cx), (Some(row), None));
        for id in ["block-up", "block-down"] {
            let button = filter_target_center(h, cx, id);
            assert!(button.y > at.y + px(25.), "{id} covers row {row}");
        }
    };

    visit_undo_note(h, cx, "single");
    let single = editor_doc(h, cx);
    open(cx, 0);
    filter_snapshot(h, cx, &format!("{stage}-single"));
    for id in ["block-up", "block-down"] {
        click_filter(h, cx, id);
        assert_eq!(state(cx), (Some(0), None));
        assert_eq!(editor_doc(h, cx), single);
    }
    press(h, cx, "escape");
    for key in ["up", "down"] {
        press(h, cx, key);
        assert_eq!(state(cx), (None, Some(0)));
        assert_eq!(editor_doc(h, cx), single);
    }
    // Both unavailable entries are skipped, so Home lands on Insert.
    press(h, cx, "enter");
    press(h, cx, "home");
    press(h, cx, "enter");
    assert_eq!(editor_doc(h, cx)[1], single[0]);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), single);

    visit_undo_note(h, cx, "plan");
    let original = editor_doc(h, cx);
    for (row, disabled, enabled, edge, back, which) in [
        (0, "block-up", "block-down", "up", "down", "first"),
        (2, "block-down", "block-up", "down", "up", "last"),
    ] {
        let mut reordered = original.clone();
        reordered.swap(row, 1);
        let original_points = [point_at(cx, 0), point_at(cx, 1), point_at(cx, 2)];
        paint_at(cx, Some(0));
        open(cx, row);
        for (ms, expected) in [(0, 0.5), (55, 0.875), (110, 1.)] {
            let frame = paint_at(cx, Some(ms));
            assert_eq!(frame.0, expected);
            assert_eq!([point_at(cx, 0), point_at(cx, 1), point_at(cx, 2)], original_points);
        }
        paint_at(cx, None);
        filter_snapshot(h, cx, &format!("{stage}-{which}"));
        click_filter(h, cx, disabled);
        assert_eq!(state(cx), (Some(row), None));
        assert_eq!(editor_doc(h, cx), original);
        click_filter(h, cx, enabled);
        assert_eq!(state(cx), (None, Some(1)));
        assert_eq!(editor_doc(h, cx), reordered);
        press(h, cx, edge);
        assert_eq!(state(cx), (None, Some(row)));
        assert_eq!(editor_doc(h, cx), original);
        press(h, cx, edge);
        assert_eq!(state(cx), (None, Some(row)));
        press(h, cx, "ctrl-z");
        assert_eq!(
            editor_doc(h, cx),
            reordered,
            "edge must not add an undo step"
        );
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), original);

        // Cancel the menu without choosing any command, then use both arrows.
        open(cx, row);
        press(h, cx, "escape");
        assert_eq!(state(cx), (None, Some(row)));
        press(h, cx, back);
        assert_eq!(state(cx), (None, Some(1)));
        assert_eq!(editor_doc(h, cx), reordered);
        filter_snapshot(h, cx, &format!("{stage}-moved"));
        press(h, cx, edge);
        assert_eq!(state(cx), (None, Some(row)));
        press(h, cx, "escape");
        assert_eq!(state(cx), (None, None));
        assert_eq!(editor_doc(h, cx), original);
    }
    let from = point_at(cx, 0);
    let to = point_at(cx, 2);
    let dispatch = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h).update(cx, |_, w, cx| w.dispatch_event(event, cx)).unwrap();
        draw(h, cx);
    };
    paint_at(cx, Some(0));
    let button = MouseButton::Left;
    dispatch(cx, PlatformInput::MouseMove(MouseMoveEvent { position: from, ..Default::default() }));
    dispatch(cx, PlatformInput::MouseDown(MouseDownEvent {
        position: from, click_count: 1, button, ..Default::default()
    }));
    let bounds = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| v.editors.current.as_ref().unwrap().read(cx)
            .scroll.bounds_for_item(2).unwrap()).unwrap()
    };
    let original_height = bounds(cx).size.height;
    dispatch(cx, PlatformInput::MouseMove(MouseMoveEvent {
        position: to, pressed_button: Some(button), ..Default::default()
    }));
    let line = filter_target_center(h, cx, "editor-drop-line");
    assert_eq!(bounds(cx).size.height, original_height + px(12.));
    assert_eq!(line.y, to.y - px(13.) + original_height + px(6.));
    assert_eq!(editor_doc(h, cx), original);
    filter_snapshot(h, cx, &format!("{stage}-gap"));
    dispatch(cx, PlatformInput::MouseUp(MouseUpEvent {
        position: to, click_count: 1, button, ..Default::default()
    }));
    assert_eq!(paint_at(cx, Some(0)).1, Some((2, 1.)));
    filter_snapshot(h, cx, &format!("{stage}-landed"));
    assert_eq!(paint_at(cx, Some(315)).1, Some((2, 1.)));
    assert!(matches!(paint_at(cx, Some(800)).1, Some((2, a)) if a > 0. && a < 0.1));
    assert_eq!(paint_at(cx, Some(900)).1, None);
    paint_at(cx, None);
    assert_eq!(state(cx), (None, Some(2)));
    assert_eq!(editor_doc(h, cx)[2], original[0]);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    wait_for(h, cx, "block moves saved", |v| v.io.auto.saved()).await;
}
