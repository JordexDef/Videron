// Cover pointer and keyboard entry into the same menu, including undo and persistence.
async fn editor_block_menu_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = if stage.ends_with("-dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "album");
    let original = editor_doc(h, cx);
    if stage.starts_with("editor-blocks-reopen-") {
        assert_eq!(original[1]["alt"], "Озеро в горах");
        assert_eq!(original[1]["displayWidth"], 124);
        assert_eq!(original[1]["fileName"], "lake.png");
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), original);
        return;
    }
    let endpoints = |cx: &mut AsyncApp| h.read_with(cx, |v, cx| {
        let doc = &v.editors.current.as_ref().unwrap().read(cx).doc;
        (doc.anchor, doc.caret)
    }).unwrap();
    press(h, cx, "ctrl-home");
    press(h, cx, "end");
    for extend in [false, true] {
        if extend {
            press(h, cx, "shift-left");
        }
        let before = endpoints(cx);
        assert_eq!(before.0 != before.1, extend);
        press(h, cx, "shift-f10");
        press(h, cx, "escape");
        assert_eq!(endpoints(cx), before);
    }
    press(h, cx, "ctrl-home");
    press(h, cx, "shift-f10");
    press(h, cx, "home");
    press(h, cx, "enter"); // first enabled command is down
    assert_eq!(editor_doc(h, cx)[1], original[0]);
    press(h, cx, "down");
    assert_eq!(editor_doc(h, cx)[2], original[0]);
    press(h, cx, "down"); // no movement at the edge and no extra undo
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx)[1], original[0]);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-home");
    press(h, cx, "alt-down");
    assert_eq!(editor_doc(h, cx)[1], original[0]);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);

    let image = |cx: &mut AsyncApp| {
        press(h, cx, "ctrl-home");
        press(h, cx, "end");
        press(h, cx, "right");
        press(h, cx, "shift-f10");
    };
    image(cx);
    press(h, cx, "end");
    press(h, cx, "up");
    press(h, cx, "up");
    press(h, cx, "enter");
    let inserted = editor_doc(h, cx);
    assert_eq!(inserted.len(), 4);
    assert_eq!(inserted[1]["type"], "paragraph");
    assert_eq!(inserted[2], original[1]);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    image(cx);
    press(h, cx, "delete");
    assert_eq!(
        editor_doc(h, cx),
        [original[0].clone(), original[2].clone()]
    );
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-home");
    draw(h, cx);

    let editor = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    for _ in 0..60 {
        if editor.read_with(cx, |ed, _| ed.displayed_picture_width(1).is_some()) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        draw(h, cx);
    }
    assert_eq!(
        editor.read_with(cx, |ed, _| ed.displayed_picture_width(1)),
        Some(272.)
    );
    let at = h
        .read_with(cx, |v, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .block_grip_point(1)
        })
        .unwrap();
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
    filter_snapshot(h, cx, &format!("editor-block-menu-{theme}"));
    click_filter(h, cx, "block-image");

    let edit = |cx: &mut AsyncApp, width: &str| {
        h.update(cx, |v, w, cx| {
            let inputs = v.editors.current.as_ref().unwrap().read(cx).check_find();
            for (input, value) in inputs.iter().zip(["Озеро в горах", width]) {
                input.update(cx, |field, cx| {
                    field.replace_text_in_range(Some(0..usize::MAX), value, w, cx)
                });
            }
        })
        .unwrap();
        draw(h, cx);
    };
    edit(cx, "0");
    press(h, cx, "tab");
    press(h, cx, "enter");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "escape");
    assert_eq!(editor_doc(h, cx), original);
    image(cx);
    press(h, cx, "end");
    press(h, cx, "up");
    press(h, cx, "enter");
    edit(cx, "124");
    filter_snapshot(h, cx, &format!("editor-picture-settings-{theme}"));
    press(h, cx, "tab");
    press(h, cx, "enter");
    let mut expected = original.clone();
    expected[1]["alt"] = "Озеро в горах".into();
    expected[1]["displayWidth"] = 124.into();
    expected[1]["fileName"] = "lake.png".into();
    assert_eq!(editor_doc(h, cx), expected);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), expected);
    wait_for(h, cx, "picture metadata autosave", |v| v.io.auto.saved()).await;
    assert_eq!(
        editor.read_with(cx, |ed, _| ed.displayed_picture_width(1)),
        Some(124.)
    );
    filter_snapshot(h, cx, &format!("editor-picture-result-{theme}"));
}
