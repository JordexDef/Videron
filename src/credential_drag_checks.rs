// Only the isolated Xvfb runner opts in. Keep the GPUI event loop available
// while a separate process requests the X11 selection.
#[cfg(target_os = "linux")]
async fn credential_read_x11(cx: &mut AsyncApp, key: &str, expected: &str) {
    assert_eq!(std::env::var("VD_TEST_XCLIP").as_deref(), Ok("isolated"));
    let received = cx
        .background_executor()
        .spawn(async {
            std::process::Command::new("timeout")
                .args(["5s", "xclip", "-selection", "clipboard", "-out"])
                .output()
                .unwrap()
        })
        .await;
    assert!(
        received.status.success() && received.stdout == expected.as_bytes(),
        "unexpected clipboard content for {key}"
    );
}

// Exercise grips only on the synthetic protected note created for editor-return.
// The caller later locks it and compares the entire decrypted body after reopening.
async fn credential_drag(h: WindowRef, cx: &mut AsyncApp) {
    let ed = h
        .update(cx, |v, _, _| v.editors.current.clone().unwrap())
        .unwrap();
    let row = h.update(cx, |_, _, cx| {
        ed.update(cx, |e, cx| {
            assert!(e.private);
            let row = e.doc.body.iter().position(|b| b["type"] == "credentials").unwrap();
            let mut block = e.doc.body[row].clone();
            let entries = block["entries"].as_array_mut().unwrap();
            assert_eq!(entries.len(), 1);
            entries.push(serde_json::json!({"resource":"Проекты","login":"demo@example.test","password":"secret-fixture-B"}));
            entries.push(serde_json::json!({"resource":"Календарь","login":"demo@example.test","password":"secret-fixture-C"}));
            e.doc.update(row, block);
            e.changed(cx);
            row
        })
    }).unwrap();
    draw(h, cx);
    let bounds = h
        .update(cx, |_, _, cx| {
            let scroll = &ed.read(cx).scroll;
            let item = scroll.bounds_for_item(row).unwrap();
            scroll.set_offset(point(px(0.), scroll.bounds().top() - item.top()));
            scroll.bounds()
        })
        .unwrap();
    draw(h, cx);
    // Only the isolated Xvfb test runner opts in. Let the X11 event loop
    // service the other process's selection request while it reads.
    #[cfg(target_os = "linux")]
    if std::env::var("VD_TEST_XCLIP").as_deref() == Ok("isolated") {
        for (key, expected) in [
            ("login", "demo@example.test"),
            ("password", "secret-fixture-B"),
            ("pair", "demo@example.test:secret-fixture-B"),
        ] {
            let button = ed.read_with(cx, |e, _| e.check_login_point(row, 1, key));
            assert!(bounds.contains(&button));
            click(h, cx, button.x.into(), button.y.into());
            assert_eq!(
                ed.read_with(cx, |e, _| e.check_login_feedback()),
                Some((row, 1, key, true))
            );
            credential_read_x11(cx, key, expected).await;
        }
        eprintln!("Verified login, password and pair in an external X11 client");
    }
    let grip = |cx: &mut AsyncApp, entry| {
        let point = h
            .update(cx, |_, _, cx| ed.read(cx).check_login_grip(row, entry))
            .unwrap();
        assert!(bounds.contains(&point), "credential grip outside viewport");
        point
    };
    let active = |cx: &mut AsyncApp| {
        h.update(cx, |_, _, cx| ed.read(cx).check_login_drag())
            .unwrap()
    };
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let start = grip(cx, 0);
    let end = grip(cx, 2) + point(px(0.), px(15.));
    // Show an active text input before grabbing its row.
    click(h, cx, f32::from(start.x) + 52., f32::from(start.y) + 10.);
    h.update(cx, |_, _, cx| assert!(ed.read(cx).widget_input().is_some()))
        .unwrap();
    let original = editor_doc(h, cx);
    let check = |cx: &mut AsyncApp, order: [usize; 3]| {
        let doc = editor_doc(h, cx);
        assert_eq!(doc.len(), original.len());
        assert_eq!(doc[row]["entries"].as_array().unwrap().len(), order.len());
        for (now, before) in order.into_iter().enumerate() {
            assert!(
                doc[row]["entries"][now] == original[row]["entries"][before],
                "credential entry {before} did not arrive intact at {now}"
            );
        }
    };
    let button = MouseButton::Left;
    for cancel in [true, false] {
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: start,
                ..Default::default()
            }),
        );
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: start,
                click_count: 1,
                ..Default::default()
            }),
        );
        assert_eq!(active(cx), Some((row, 0, 0)));
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: end,
                pressed_button: Some(button),
                ..Default::default()
            }),
        );
        assert_eq!(active(cx), Some((row, 0, 2)));
        check(cx, [0, 1, 2]);
        if cancel {
            press(h, cx, "escape");
            assert!(active(cx).is_none());
        } else {
            capture(h, cx, "editor-credentials-order").await;
            assert_eq!(active(cx), Some((row, 0, 2)));
        }
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: end,
                click_count: 1,
                ..Default::default()
            }),
        );
        assert!(active(cx).is_none());
        check(cx, if cancel { [0, 1, 2] } else { [1, 2, 0] });
    }
    press(h, cx, "ctrl-z");
    assert!(editor_doc(h, cx) == original);
    press(h, cx, "ctrl-y");
    check(cx, [1, 2, 0]);
    let at = grip(cx, 2);
    click(h, cx, f32::from(at.x), f32::from(at.y));
    press(h, cx, "up");
    check(cx, [1, 0, 2]);
    press(h, cx, "down");
    check(cx, [1, 2, 0]);
    press(h, cx, "ctrl-z");
    check(cx, [1, 0, 2]);
    press(h, cx, "ctrl-y");
    check(cx, [1, 2, 0]);
}
