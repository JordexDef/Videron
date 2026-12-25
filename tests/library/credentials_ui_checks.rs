include!("credentials_narrow.rs");

// Real field, keyboard and pointer dispatch in a temporary private note.
// The isolated X11 case reads back through xclip. The normal smoke test
// always keeps the synthetic clipboard inside the editor.
async fn credentials_ui_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "account");
    h.update(cx, |v, w, cx| {
        v.editors
            .current
            .as_ref()
            .unwrap()
            .update(cx, |e, cx| e.insert_widget("credentials", w, cx));
    })
    .unwrap();
    apply_protection(h, cx, &[TEMP_PASSWORD, TEMP_PASSWORD]).await;
    let ed = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    let row = ed.read_with(cx, |e, _| {
        assert!(e.private);
        e.doc
            .body
            .iter()
            .position(|b| b["type"] == "credentials")
            .unwrap()
    });
    let clip = Rc::new(RefCell::new(String::new()));
    let fail = Rc::new(std::cell::Cell::new(false));
    let focus = |cx: &mut AsyncApp, entry, key| {
        let target = h
            .update(cx, |_, w, cx| ed.read(cx).check_login_focus(row, w, cx))
            .unwrap();
        assert_eq!(target, Some((entry, key)));
    };
    let counts = |cx: &mut AsyncApp, shown, total| {
        assert_eq!(
            ed.read_with(cx, |e, cx| e.check_login_counts(row, cx)),
            (shown, total)
        );
    };
    let at = |cx: &mut AsyncApp, entry, key: &str| {
        draw(h, cx);
        ed.read_with(cx, |e, _| e.check_login_point(row, entry, key))
    };
    let hit = |cx: &mut AsyncApp, entry, key| {
        let p = at(cx, entry, key);
        click(h, cx, p.x.into(), p.y.into());
    };
    let put = |cx: &mut AsyncApp, key: &str, value: &str| {
        h.update(cx, |_, w, cx| {
            let e = ed.read(cx);
            let input = if key == "filter" {
                e.check_login_filter(row)
            } else {
                e.widget_input()
            }
            .unwrap();
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
            input.update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..usize::MAX), value, w, cx);
                if key == "password" {
                    assert!(field.secret() == Some(value));
                    let display = field
                        .text_for_range(0..usize::MAX, &mut None, w, cx)
                        .unwrap();
                    assert!(!display.is_empty() && display.chars().all(|ch| ch == '•'));
                }
            });
        })
        .unwrap();
        draw(h, cx);
    };
    let search = |cx: &mut AsyncApp, query: &str| {
        press(h, cx, "ctrl-f");
        focus(cx, 0, "filter");
        put(cx, "filter", query);
    };
    let feedback = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.check_login_feedback());

    focus(cx, 0, "resource");
    counts(cx, 1, 1);
    assert!(ed.read_with(cx, |e, _| e.check_login_filter(row).is_none()));
    hit(cx, 0, "remove");
    counts(cx, 0, 0);
    focus(cx, 0, "add");
    press(h, cx, "enter");
    focus(cx, 0, "resource");
    hit(cx, 0, "add");
    counts(cx, 1, 1);
    for (entry, fields) in [
        ["Почта СЕВЕР", "test-A", "shadow-zero"],
        ["Календарь", "test-B", "Север shadow-one"],
        ["Облако север", "Test-C", "shadow-two"],
    ]
    .into_iter()
    .enumerate()
    {
        for (key, value) in ["resource", "login", "password"].into_iter().zip(fields) {
            focus(cx, entry, key);
            put(cx, key, value);
            press(h, cx, "enter");
        }
        focus(cx, 0, "add");
        if entry == 1 {
            assert!(ed.read_with(cx, |e, _| e.check_login_filter(row).is_some()));
            hit(cx, 1, "resource-field");
            search(cx, "календарь");
            counts(cx, 1, 2);
        }
        if entry < 2 {
            hit(cx, 0, "add");
            counts(cx, entry + 2, entry + 2);
        }
    }

    // The compact heading must not move the target under a stationary pointer.
    h.update(cx, |_, w, cx| ed.read(cx).focus.clone().focus(w, cx))
        .unwrap();
    quick_move(h, cx, p(2., 2.));
    cx.background_executor()
        .timer(Duration::from_millis(160))
        .await;
    let resting = at(cx, 0, "resource-field");
    quick_move(h, cx, pos(resting));
    assert_eq!(at(cx, 0, "resource-field"), resting);
    cx.background_executor()
        .timer(Duration::from_millis(160))
        .await;
    assert_eq!(at(cx, 0, "resource-field"), resting);

    // In the middle row the first word occurs only in the password.
    let original = editor_doc(h, cx);
    #[cfg(target_os = "linux")]
    if std::env::var("VD_TEST_XCLIP").as_deref() == Ok("isolated") {
        assert!(
            ed.read_with(cx, |e, cx| crate::native_clipboard::supported(cx)
                && e.private)
        );
        ed.update(cx, |e, _| e.check_login_activate());
        for (key, expected, message) in [
            ("login", "test-B", "Логин скопирован"),
            ("password", "Север shadow-one", "Пароль скопирован"),
            (
                "pair",
                "test-B:Север shadow-one",
                "Логин и пароль скопированы",
            ),
        ] {
            hit(cx, 1, "reveal");
            assert_eq!(
                ed.read_with(cx, |e, _| e.check_login_revealing()),
                Some((row, 1))
            );
            hit(cx, 1, key);
            assert_eq!(feedback(cx), Some((row, 1, key, true)));
            ed.read_with(cx, |e, _| {
                assert!(e.check_login_revealing().is_none());
                assert!(e.check_login_notice() == Some(message));
            });
            credential_read_x11(cx, key, expected).await;
        }
        filter_snapshot(h, cx, &format!("{stage}-x11-pair"));
        cx.background_executor()
            .timer(Duration::from_millis(1550))
            .await;
        assert!(feedback(cx).is_none());
        assert!(ed.read_with(cx, |e, _| e.check_login_notice().is_none()));
        eprintln!("Verified native X11 credential copy and transient notices ({stage})");
    }

    ed.update(cx, |e, _| {
        let (clip, fail) = (clip.clone(), fail.clone());
        e.check_login_writer(move |text| {
            if fail.get() {
                return false;
            }
            *clip.borrow_mut() = text.to_owned();
            true
        });
    });
    hit(cx, 0, "resource-field");
    let query = "  СеВеР  TEST- ";
    search(cx, query);
    counts(cx, 2, 3);
    capture(h, cx, "credentials-filter").await;
    put(cx, "filter", "SHADOW");
    counts(cx, 0, 3);
    press(h, cx, "ctrl-z");
    counts(cx, 2, 3);
    press(h, cx, "ctrl-y");
    counts(cx, 0, 3);
    assert!(
        editor_doc(h, cx) == original,
        "filter undo reached the note"
    );
    press(h, cx, "escape");
    counts(cx, 3, 3);
    focus(cx, 0, "filter");
    put(cx, "filter", "test-C");
    press(h, cx, "enter");
    focus(cx, 2, "resource");
    search(cx, query);
    for (i, key) in [
        (0, "resource"),
        (0, "login"),
        (0, "password"),
        (2, "resource"),
        (2, "login"),
        (2, "password"),
        (0, "add"),
    ] {
        press(h, cx, "enter");
        focus(cx, i, key);
    }
    // A filtered-out middle entry must not be a keyboard stop. From
    // Add we can backtrack to a visible entry or leave the block.
    for (i, key) in [
        (2, "password"),
        (2, "login"),
        (2, "resource"),
        (0, "password"),
    ] {
        press(h, cx, "shift-tab");
        focus(cx, i, key);
    }
    for (i, key) in [(2, "resource"), (2, "login"), (2, "password"), (0, "add")] {
        press(h, cx, "tab");
        focus(cx, i, key);
    }
    press(h, cx, "tab");
    h.update(cx, |_, w, cx| {
        let e = ed.read(cx);
        if row + 1 == e.doc.body.len() {
            assert!(e.title.read(cx).focus_handle(cx).is_focused(w));
        } else {
            assert_eq!(e.body_focus(w), Some(row + 1));
        }
    })
    .unwrap();
    press(h, cx, "shift-tab");
    assert_eq!(
        h.update(cx, |_, w, cx| ed.read(cx).body_focus(w)).unwrap(),
        Some(row)
    );
    press(h, cx, "enter");
    focus(cx, 0, "resource");
    assert_eq!(editor_doc(h, cx), original);
    hit(cx, 0, "remove");
    counts(cx, 1, 2);
    focus(cx, 1, "resource");
    assert!(editor_doc(h, cx)[row]["entries"][1] == original[row]["entries"][2]);
    press(h, cx, "ctrl-z");
    assert!(editor_doc(h, cx) == original);

    // Keep the row and its next action in place until the click has landed.
    hit(cx, 0, "resource-field");
    search(cx, query);
    press(h, cx, "enter");
    let pair = at(cx, 0, "pair");
    let next = at(cx, 2, "login");
    put(cx, "resource", "Почта");
    press(h, cx, "enter");
    focus(cx, 0, "login");
    counts(cx, 2, 3);
    assert_eq!(at(cx, 0, "pair"), pair);
    assert_eq!(at(cx, 2, "login"), next);
    hit(cx, 0, "pair");
    assert!(clip.borrow().as_str() == "test-A:shadow-zero");
    assert_eq!(feedback(cx), Some((row, 0, "pair", true)));
    assert!(ed.read_with(cx, |e, _| e.check_login_notice()
        == Some("Логин и пароль скопированы")));
    counts(cx, 2, 3);
    hit(cx, 2, "login");
    assert!(clip.borrow().as_str() == "Test-C");
    counts(cx, 1, 3);

    let edited = editor_doc(h, cx);
    hit(cx, 2, "remove");
    counts(cx, 0, 2);
    focus(cx, 0, "reset");
    press(h, cx, "ctrl-z");
    assert!(
        editor_doc(h, cx) == edited,
        "undo failed after deleting the last match"
    );
    counts(cx, 1, 3);
    hit(cx, 0, "reset");
    counts(cx, 3, 3);

    // Repeating the same button must also restart its 1.4 s lifetime.
    hit(cx, 0, "login");
    assert_eq!(feedback(cx), Some((row, 0, "login", true)));
    assert!(ed.read_with(cx, |e, _| e.check_login_notice()
        == Some("Логин скопирован")));
    hit(cx, 2, "password");
    assert!(clip.borrow().as_str() == "shadow-two");
    assert!(ed.read_with(cx, |e, _| e.check_login_notice()
        == Some("Пароль скопирован")));
    let latest = Some((row, 2, "password", true));
    assert_eq!(feedback(cx), latest);
    cx.background_executor()
        .timer(Duration::from_millis(450))
        .await;
    hit(cx, 2, "password");
    cx.background_executor()
        .timer(Duration::from_millis(1150))
        .await;
    assert_eq!(feedback(cx), latest);
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    assert_eq!(feedback(cx), None);
    hit(cx, 2, "pair");
    assert!(clip.borrow().as_str() == "Test-C:shadow-two");
    fail.set(true);
    hit(cx, 1, "login");
    let failed = Some((row, 1, "login", false));
    assert_eq!(feedback(cx), failed);
    assert!(ed.read_with(cx, |e, _| e.check_login_notice()
        == Some("Не удалось скопировать")));
    assert!(clip.borrow().as_str() == "Test-C:shadow-two");
    cx.background_executor()
        .timer(Duration::from_millis(1550))
        .await;
    assert_eq!(
        feedback(cx),
        failed,
        "a previous success timer cleared the error"
    );

    capture(h, cx, "credentials-copy-failure").await;

    // Grow the test block in one edit, scroll its middle and undo it.
    h.update(cx, |_, w, cx| {
        ed.update(cx, |e, cx| {
            e.focus.focus(w, cx);
            let mut block = e.doc.body[row].clone();
            let entries = block["entries"].as_array_mut().unwrap();
            entries.extend((0..32).map(
                |i| serde_json::json!({"resource":format!("Сервис {i}"),"login":"","password":""}),
            ));
            e.doc.update(row, block);
            e.changed(cx);
        });
    })
    .unwrap();
    draw(h, cx);
    let footer = at(cx, 0, "add");
    let filter = at(cx, 0, "filter");
    let position = ed.read_with(cx, |e, _| {
        assert!(e.scroll.bounds().contains(&footer));
        e.scroll.bounds().center()
    });
    let offset = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.scroll.offset().y);
    let before = offset(cx);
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
                    delta: ScrollDelta::Pixels(point(px(0.), px(-240.))),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    draw(h, cx);
    assert!(offset(cx) < before);
    assert_eq!(at(cx, 0, "add"), footer);
    click(h, cx, filter.x.into(), filter.y.into());
    focus(cx, 0, "filter");
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert!(editor_doc(h, cx) == edited);
    wait_for(h, cx, "private account autosave", |v| v.io.auto.saved()).await;
    fail.set(false);
    credentials_narrow(h, cx, stage, row).await;
}
