async fn editor_tab_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::editor_doc::Pos as Caret;
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "draft");
    draw(h, cx);
    let ed = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    let original = editor_doc(h, cx);
    // Simulate the trailing click of a list double-click landing on the
    // newly painted Task button, as it does in a compact desktop window.
    let position = filter_target_center(h, cx, "task");
    for event in [
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 2,
            ..Default::default()
        }),
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 2,
            ..Default::default()
        }),
    ] {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    }
    assert_eq!(
        editor_doc(h, cx),
        original,
        "opening a note must not restyle it"
    );
    let from = Caret {
        row: 0,
        byte: "Стоимость".len(),
    };
    let to = Caret { row: 0, byte: 0 };
    h.update(cx, |_, w, cx| {
        ed.update(cx, |e, cx| {
            e.doc.select(from, to);
            e.title.read(cx).focus_handle(cx).focus(w, cx);
        });
    })
    .unwrap();
    let focus = |cx: &mut AsyncApp| {
        h.update(cx, |_, w, cx| {
            let e = ed.read(cx);
            (
                e.title.read(cx).focus_handle(cx).is_focused(w),
                e.check_toolbar(w),
                e.body_focus(w),
            )
        })
        .unwrap()
    };
    let cell = |cx: &mut AsyncApp| {
        h.update(cx, |_, w, cx| {
            let input = ed.read(cx).widget_input().expect("cell editor");
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
            input.read(cx).value()
        })
        .unwrap()
    };

    // A round trip in either direction is a pure focus operation.
    let title = (true, None, None);
    assert_eq!(focus(cx), title);
    press(h, cx, "tab");
    let count = focus(cx).1.expect("first tool").1;
    assert!(matches!(count, 8 | 12));
    for i in 0..count {
        assert_eq!(focus(cx), (false, Some((i, count)), None));
        press(h, cx, "tab");
    }
    for i in 0..original.len() {
        assert_eq!(focus(cx), (false, None, Some(i)));
        press(h, cx, "tab");
    }
    assert_eq!(focus(cx), title);
    for i in (0..original.len()).rev() {
        press(h, cx, "shift-tab");
        assert_eq!(focus(cx), (false, None, Some(i)));
    }
    for i in (0..count).rev() {
        press(h, cx, "shift-tab");
        assert_eq!(focus(cx), (false, Some((i, count)), None));
    }
    press(h, cx, "shift-tab");
    assert_eq!(focus(cx), title);
    assert_eq!(
        ed.read_with(cx, |e, _| (e.doc.anchor, e.doc.caret)),
        (from, to)
    );
    assert_eq!(editor_doc(h, cx), original);

    press(h, cx, "tab");
    press(h, cx, "end");
    press(h, cx, "tab");
    press(h, cx, "tab");
    assert_eq!(focus(cx).2, Some(1));
    filter_snapshot(h, cx, &format!("{stage}-table"));
    press(h, cx, "enter");
    assert_eq!(cell(cx), "3");
    press(h, cx, "tab");
    assert_eq!(cell(cx), "7");
    press(h, cx, "shift-tab");
    assert_eq!(cell(cx), "3");
    press(h, cx, "escape");
    assert_eq!(focus(cx).2, Some(1));
    press(h, cx, "enter");
    press(h, cx, "shift-tab");
    assert_eq!(focus(cx).2, Some(0));
    press(h, cx, "tab");
    press(h, cx, "enter");
    for _ in 0..4 {
        press(h, cx, "tab");
    }
    assert_eq!(focus(cx).2, Some(2));
    filter_snapshot(h, cx, &format!("{stage}-code"));
    press(h, cx, "enter");
    assert_eq!(focus(cx).2, None);
    press(h, cx, "tab");
    assert_ne!(editor_doc(h, cx)[2], original[2]);
    press(h, cx, "shift-tab");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "escape");
    assert_eq!(focus(cx).2, Some(2));
    press(h, cx, "tab");
    assert_eq!(focus(cx).2, Some(3));
    press(h, cx, "enter");
    press(h, cx, "tab");
    assert_ne!(editor_doc(h, cx)[3], original[3]);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    wait_for(h, cx, "saved unchanged document", |v| {
        !v.io.auto.dirty() && v.io.auto.error.is_none()
    })
    .await;
}
