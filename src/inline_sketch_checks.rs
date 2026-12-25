// Real pointer events, keyboard routing and the application's close guard in a
// disposable profile. A conflicting publication must not discard the gesture.
async fn inline_sketch_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "route");
    let ed = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    for _ in 0..250 {
        draw(h, cx);
        if ed.read_with(cx, |e, _| e.expand_point(1).is_some()) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    let info = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.check_sketch());
    let bounds = |cx: &mut AsyncApp| info(cx).0;
    let size = |cx: &mut AsyncApp| {
        let b = bounds(cx);
        (
            f32::from(b.size.width).round() as i32 + 2,
            f32::from(b.size.height).round() as i32 + 34,
        )
    };
    if stage.contains("-reopen-") {
        assert_eq!(size(cx), (534, 286));
        assert!(!info(cx).4);
        return;
    }
    let before = editor_doc(h, cx);
    assert_eq!(size(cx), (550, 262));
    // The existing pen test drives a fresh insertion. Returning to the older
    // drawing should always start in Select, not overwrite the old shape.
    let center = bounds(cx).center();
    click(h, cx, center.x.into(), center.y.into());
    assert_eq!(info(cx).2, 1);
    assert!(!info(cx).1);
    assert_eq!(editor_doc(h, cx), before);
    filter_snapshot(
        h,
        cx,
        &format!(
            "inline-sketch-selection-{}",
            if dark { "dark" } else { "light" }
        ),
    );
    drag(
        h,
        cx,
        (center.x.into(), center.y.into()),
        ((center.x + px(25.)).into(), center.y.into()),
    );
    assert_ne!(editor_doc(h, cx)[1]["board"], before[1]["board"]);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    for key in ["enter", "space"] {
        h.update(cx, |_, w, cx| {
            ed.update(cx, |e, cx| {
                let at = crate::editor_doc::Pos { row: 1, byte: 0 };
                e.doc.select(at, at);
                e.focus.focus(w, cx);
                cx.notify();
            })
        })
        .unwrap();
        press(h, cx, key);
        assert!(ed.read_with(cx, |e, _| e.sketch_active()));
        press(h, cx, "escape");
        assert_eq!(ed.read_with(cx, |e, _| e.doc.caret.row), 2);
    }
    click_filter(h, cx, "sketch-handle-1");
    assert!(info(cx).3);
    press(h, cx, "right");
    assert_eq!(size(cx), (558, 262));
    press(h, cx, "shift-down");
    assert_eq!(size(cx), (558, 302));
    press(h, cx, "ctrl-z");
    assert_eq!(size(cx), (558, 262));
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    let at = |cx: &mut AsyncApp| bounds(cx).bottom_right() - point(px(10.), px(10.));
    let corner = at(cx);
    drag(
        h,
        cx,
        (corner.x.into(), corner.y.into()),
        ((corner.x - px(38.)).into(), (corner.y + px(27.)).into()),
    );
    assert_eq!(size(cx), (512, 289));
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    click_filter(h, cx, "sketch-remove-1");
    assert_eq!(editor_doc(h, cx).len(), before.len() - 1);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    let wheel = |cx: &mut AsyncApp, control, dy| {
        let position = bounds(cx).center();
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position,
                        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                        modifiers: Modifiers {
                            control,
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
        draw(h, cx);
    };
    let scroll = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.scroll.offset().y);
    let initial = scroll(cx);
    wheel(cx, true, 160.);
    assert!(info(cx).4);
    assert_eq!(scroll(cx), initial);
    wheel(cx, false, -52.);
    assert!(scroll(cx) < initial);
    wheel(cx, false, 300.);
    assert_eq!(editor_doc(h, cx), before);

    // Begin a resize, then request close before mouse-up. A second writer
    // changes only the disposable library file while it is idle.
    wait_for(h, cx, "before sketch close", |v| v.io.auto.saved()).await;
    let path = h
        .read_with(cx, |v, _| v.io.store.as_ref().unwrap().path().to_owned())
        .unwrap();
    let original = std::fs::read(&path).unwrap();
    let external = [original.as_slice(), b"\n"].concat();
    std::fs::write(&path, &external).unwrap();
    draw(h, cx);
    let corner = at(cx);
    let end = corner + point(px(-16.), px(24.));
    let button = MouseButton::Left;
    for event in [
        PlatformInput::MouseMove(MouseMoveEvent {
            position: corner,
            ..Default::default()
        }),
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: corner,
            click_count: 1,
            ..Default::default()
        }),
        PlatformInput::MouseMove(MouseMoveEvent {
            pressed_button: Some(button),
            position: end,
            ..Default::default()
        }),
    ] {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    }
    assert_eq!(editor_doc(h, cx), before);
    assert_eq!(size(cx), (534, 286));
    assert!(ed.read_with(cx, |e, _| e.sketch_pending()));
    h.update(cx, |v, w, cx| assert!(!v.request_close(w, cx)))
        .unwrap();
    for _ in 0..500 {
        if h.read_with(cx, |v, _| v.io.error.is_some() && v.io.busy.is_none())
            .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    h.read_with(cx, |v, _| {
        assert!(v.io.confirming_close() && v.io.error.is_some());
        assert_eq!(v.editors.current.as_ref(), Some(&ed));
    })
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), external);
    assert_eq!(editor_doc(h, cx)[1]["frame"]["width"], 534);
    press(h, cx, "escape");
    std::fs::write(&path, original).unwrap();
    h.update(cx, |v, w, cx| v.act(Action::SaveFile, w, cx))
        .unwrap();
    wait_for(h, cx, "resave sketch after conflict", |v| v.io.auto.saved()).await;
}
