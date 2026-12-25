fn text_title_ime(h: WindowRef, cx: &mut AsyncApp, original: &str) {
    h.update(cx, |v, w, cx| {
        let title = v.editors.current.as_ref().unwrap().read(cx).title.clone();
        title.read(cx).focus_handle(cx).focus(w, cx);
        title.update(cx, |f, cx| {
            f.replace_and_mark_text_in_range(Some(0..usize::MAX), "漢字", Some(2..2), w, cx);
            assert!(f.composing());
        });
    })
    .unwrap();
    // GPUI dispatch_keystroke fabricates a newline for Enter if propagation
    // is allowed. A composing IME gets the key before deciding what to commit.
    draw(h, cx);
    AnyWindowHandle::from(h).update(cx, |_, w, cx| {
        w.dispatch_event(PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke::parse("enter").unwrap(),
            is_held: false,
            prefer_character_input: false,
        }), cx);
    }).unwrap();
    draw(h, cx);
    h.update(cx, |v, w, cx| {
        let title = v.editors.current.as_ref().unwrap().read(cx).title.clone();
        assert!(title.read(cx).focus_handle(cx).is_focused(w));
        // Some input methods commit the marked range when Enter is dispatched.
        // Both states are valid as long as focus and composed text survive.
        assert_eq!(title.read(cx).value(), "漢字");
        title.update(cx, |f, cx| {
            if f.composing() {
                f.unmark_text(w, cx);
            }
            f.replace_text_in_range(Some(0..usize::MAX), original, w, cx);
        });
    })
    .unwrap();
}

async fn text_drag_edge(h: WindowRef, cx: &mut AsyncApp, id: &str) {
    use crate::editor_doc::Pos as Caret;
    visit_undo_note(h, cx, id);
    let original = editor_doc(h, cx);
    let ed = h.read_with(cx, |v, _| v.editors.current.clone().unwrap()).unwrap();
    h.update(cx, |_, w, cx| {
        ed.read(cx).focus.clone().focus(w, cx);
        ed.update(cx, |e, cx| {
            e.doc.select(Caret { row: 0, byte: 0 }, Caret { row: 0, byte: 9 });
            cx.notify();
        });
    }).unwrap();
    draw(h, cx);
    let (from, edge) = ed.read_with(cx, |e, _| {
        let rect = e.check_text_bounds();
        (e.prose_point(0, 2), point(rect.center().x, rect.bottom() - px(2.)))
    });
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h).update(cx, |_, w, cx| {
            w.dispatch_event(event, cx);
        }).unwrap();
        draw(h, cx);
    };
    let button = MouseButton::Left;
    send(cx, PlatformInput::MouseMove(MouseMoveEvent {
        position: from,
        ..Default::default()
    }));
    send(cx, PlatformInput::MouseDown(MouseDownEvent {
        position: from, button, click_count: 1, ..Default::default()
    }));
    send(cx, PlatformInput::MouseMove(MouseMoveEvent {
        position: edge, pressed_button: Some(button), ..Default::default()
    }));
    let state = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.check_drag_position());
    let start = state(cx);
    assert!(start.0 && start.1, "no edge pan in {id}: {start:?}");
    // Only the timer advances the viewport and drop marker from here.
    for _ in 0..24 {
        cx.background_executor().timer(Duration::from_millis(24)).await;
        draw(h, cx);
        if state(cx).2 > start.2 + 120. {
            break;
        }
    }
    let at = state(cx);
    assert!(at.2 > start.2 + 40. && at.3.unwrap().row > start.3.unwrap().row,
        "stationary pointer in {id}: {start:?} → {at:?}");
    press(h, cx, "escape");
    assert!(h.read_with(cx, |v, _| v.preview_id() == Some(id)).unwrap());
    assert!(!state(cx).0 && !state(cx).1);
    send(cx, PlatformInput::MouseUp(MouseUpEvent {
        position: edge, button, click_count: 1, ..Default::default()
    }));
    let stopped = state(cx).2;
    cx.background_executor().timer(Duration::from_millis(80)).await;
    draw(h, cx);
    assert!((state(cx).2 - stopped).abs() < 1.);
    assert_eq!(editor_doc(h, cx), original);
    assert_eq!(ed.read_with(cx, |e, _| e.doc.selected()), "Paragraph");
    // A second drag ends outside the content without first pressing Escape.
    press(h, cx, "ctrl-home");
    ed.update(cx, |e, cx| {
        e.doc.select(Caret { row: 0, byte: 0 }, Caret { row: 0, byte: 9 });
        cx.notify();
    });
    draw(h, cx);
    let from = ed.read_with(cx, |e, _| e.prose_point(0, 2));
    send(cx, PlatformInput::MouseMove(MouseMoveEvent {
        position: from, ..Default::default()
    }));
    send(cx, PlatformInput::MouseDown(MouseDownEvent {
        position: from, button, click_count: 1, ..Default::default()
    }));
    send(cx, PlatformInput::MouseMove(MouseMoveEvent {
        position: edge, pressed_button: Some(button), ..Default::default()
    }));
    assert!(state(cx).1);
    send(cx, PlatformInput::MouseUp(MouseUpEvent {
        position: point(px(4.), px(4.)), button, click_count: 1, ..Default::default()
    }));
    assert!(!state(cx).0 && !state(cx).1);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
}

async fn editor_text_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::editor_doc::Pos as Caret;
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    let theme = |cx: &mut AsyncApp, dark: bool| {
        h.update(cx, |v, _, cx| {
            v.dark = Some(dark);
            v.library.reveal = None;
            cx.notify();
        }).unwrap();
        draw(h, cx);
    };
    theme(cx, dark);
    let details = |cx: &mut AsyncApp| h.read_with(cx, |v, _| v.links_panel).unwrap();
    visit_undo_note(h, cx, "draft");
    if stage.contains("-reopen-") {
        assert!(details(cx));
        filter_snapshot(h, cx, stage);
        press(h, cx, "escape");
        assert!(!details(cx));
        assert!(h.read_with(cx, |v, _| v.preview_id() == Some("draft")).unwrap());
        visit_undo_note(h, cx, "rows");
        assert!(!details(cx));
        // The panel preference is written synchronously to the local profile.
        // Reopening without editing the document may never schedule autosave.
        assert!(h.read_with(cx, |v, _| {
            !v.library.profile.as_ref().unwrap().note_details_open()
        }).unwrap());
        wait_for(h, cx, "details closed", |v| {
            !v.io.auto.dirty() && v.io.auto.error.is_none()
        }).await;
        return;
    }
    assert!(!details(cx));
    let ed = h.read_with(cx, |v, _| v.editors.current.clone().unwrap()).unwrap();
    let original = editor_doc(h, cx);
    let pos = |row, byte| Caret { row, byte };
    let select = |cx: &mut AsyncApp, a, b| {
        ed.update(cx, |e, cx| {
            e.doc.select(a, b);
            cx.notify();
        });
        draw(h, cx);
    };
    let menu = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.check_text_menu());
    let caret = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.doc.caret);
    text_title_ime(h, cx, "Draft");
    press(h, cx, "tab");
    press(h, cx, "down");
    assert!(menu(cx).contains(&"code"));
    press(h, cx, "escape");
    press(h, cx, "shift-tab");
    h.update(cx, |_, w, cx| {
        assert!(ed.read(cx).title.read(cx).focus_handle(cx).is_focused(w));
    }).unwrap();
    press(h, cx, "enter");

    let choose = |cx: &mut AsyncApp, button, command| {
        click_filter(h, cx, button);
        let index = menu(cx).iter().position(|&id| id == command).unwrap();
        press(h, cx, "home");
        for _ in 0..index { press(h, cx, "down"); }
        press(h, cx, "enter");
    };
    select(cx, pos(0, 0), pos(0, 5));
    for style in ["bullet", "decimal", "parenthesis", "task", "task-choice"] {
        choose(cx, "styles", style);
        let changed = editor_doc(h, cx);
        assert_eq!(changed[0]["listStyle"], style);
        assert_eq!(changed[0]["runs"],original[0]["runs"]);
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), original);
    }
    choose(cx,"styles","task-choice");
    choose(cx,"styles","task");
    assert_eq!(editor_doc(h,cx)[0]["listStyle"], "task");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h,cx)[0]["listStyle"], "task-choice");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h,cx),original);

    select(cx,pos(1,1),pos(1,4));
    choose(cx,"insert","code");
    let extracted = editor_doc(h,cx);
    assert_eq!(extracted[1]["runs"][0]["text"],"b");
    assert_eq!(extracted[2]["text"],"rav");
    assert_eq!(extracted[2]["type"],"code");
    assert_eq!(extracted[3]["runs"][0]["text"],"o");
    assert_eq!(caret(cx),pos(2,3));
    press(h,cx,"tab");
    assert_eq!(editor_doc(h,cx)[2]["text"],"rav\t");
    press(h,cx,"ctrl-z");
    press(h,cx,"ctrl-z");
    assert_eq!(editor_doc(h,cx),original);

    select(cx,pos(0,5),pos(0,5));
    choose(cx,"insert","add-choice");
    assert_eq!(editor_doc(h,cx)[1]["listStyle"],"task-choice");
    click_filter(h, cx,"cancel-task-1");
    assert_eq!(editor_doc(h,cx)[1]["taskState"],"cancelled");
    press(h,cx,"ctrl-enter");
    assert_eq!(editor_doc(h,cx)[1]["taskState"],"done");
    for _ in 0..3 { press(h,cx,"ctrl-z"); }
    assert_eq!(editor_doc(h,cx),original);

    // A selection ending at the start of the next row excludes that row.
    select(cx, pos(0, 0), pos(2, 0));
    click_filter(h, cx, "task");
    let tasks = editor_doc(h, cx);
    assert_eq!(tasks[0]["listStyle"], "task");
    assert_eq!(tasks[1]["listStyle"], "task");
    assert_eq!(tasks[2], original[2]);
    assert_eq!(tasks[0]["runs"], original[0]["runs"]);
    click_filter(h, cx, "task");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), tasks);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);

    select(cx, pos(0, 0), pos(0, 5));
    press(h, cx, "ctrl-shift-c");
    let first = menu(cx);
    let hex = ed.read_with(cx, |e, _| e.check_hex_input());
    press(h, cx, "tab");
    h.update(cx, |_, w, cx| {
        assert!(hex.read(cx).focus_handle(cx).is_focused(w));
        hex.update(cx, |f, cx| f.replace_text_in_range(Some(0..usize::MAX), "#123abc", w, cx));
    }).unwrap();
    filter_snapshot(h, cx, &format!("{stage}-palette"));
    theme(cx, !dark);
    assert_ne!(menu(cx)[1], first[1]);
    assert_eq!(hex.read_with(cx, |f, _| f.value()), "#123abc");
    press(h, cx, "enter");
    assert_eq!(editor_doc(h, cx)[0]["runs"][0]["color"], "#123abc");
    press(h, cx, "ctrl-shift-c");
    let reopened = ed.read_with(cx, |e, _| e.check_hex_input());
    assert_eq!(reopened.read_with(cx, |f, _| f.value()), "#123abc");
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    theme(cx, dark);
    assert_eq!(editor_doc(h, cx), original);

    let rule = ed.read_with(cx, |e, _| e.block_grip_point(3));
    click(h, cx, f32::from(rule.x) + 180., rule.y.into());
    assert_eq!(caret(cx), pos(3, 0));
    press(h, cx, "left");
    assert_eq!(caret(cx), pos(2, 7));
    press(h, cx, "right");
    assert_eq!(caret(cx), pos(3, 0));
    press(h, cx, "right");
    assert_eq!(caret(cx), pos(4, 0));
    press(h, cx, "left");
    assert_eq!(caret(cx), pos(3, 0));
    press(h, cx, "enter");
    assert_eq!(caret(cx), pos(4, 0));
    assert_eq!(editor_doc(h, cx), original);
    editor_text(h, cx, "!");
    assert_eq!(editor_doc(h, cx)[4]["runs"][0]["text"], "!delta");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);

    let pt = |cx: &mut AsyncApp, row, byte| ed.read_with(cx, |e, _| {
        let p = e.prose_point(row, byte);
        (f32::from(p.x), f32::from(p.y))
    });
    select(cx, pos(0, 0), pos(0, 5));
    let from = pt(cx, 0, 1);
    let inside = pt(cx, 0, 3);
    drag(h, cx, from, inside);
    assert_eq!(editor_doc(h, cx), original);
    assert_eq!(ed.read_with(cx, |e, _| e.doc.selected()), "alpha");
    let to = pt(cx, 1, 2);
    drag(h, cx, from, to);
    let moved = editor_doc(h, cx);
    assert_eq!(moved[1]["runs"][0]["text"], "br");
    assert_eq!(moved[1]["runs"][1], original[0]["runs"][0]);
    assert_eq!(moved[1]["runs"][2]["text"], "avo");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);

    for id in ["rows", "long"] {
        text_drag_edge(h, cx, id).await;
    }
    visit_undo_note(h, cx, "board");
    text_title_ime(h, cx, "Canvas");
    press(h, cx, "enter");
    visit_undo_note(h, cx, "draft");
    h.update(cx, |_, w, _| w.resize(size(px(860.), px(510.)))).unwrap();
    for _ in 0..100 {
        cx.background_executor().timer(Duration::from_millis(20)).await;
        draw(h, cx);
        if h.update(cx, |_, w, _| w.viewport_size().width <= px(861.)).unwrap() {
            break;
        }
    }
    editor_title(h, cx, "Draft");
    h.update(cx, |v, w, cx| {
        v.editors.current.as_ref().unwrap().read(cx).title.read(cx).focus_handle(cx).focus(w, cx);
    }).unwrap();
    press(h, cx, "tab");
    press(h, cx, "end");
    press(h, cx, "down");
    assert!(h.read_with(cx, |v, cx| v.editors.current.as_ref().unwrap().read(cx)
        .check_text_menu().contains(&"undo")).unwrap());
    let viewport_width = h.update(cx, |_, w, _| w.viewport_size().width).unwrap();
    FILTER_TARGETS.with(|buttons| {
        let buttons = buttons.borrow();
        let title = buttons["ed-title"];
        let search = buttons["ed-search"];
        assert!(title.size.width >= px(84.), "title clipped: {title:?}");
        assert!(search.origin.x + search.size.width <= viewport_width,
            "search outside header: {search:?} in {viewport_width:?}");
    });
    filter_snapshot(h, cx, &format!("{stage}-compact"));
    press(h, cx, "escape");
    press(h, cx, "escape");
    click_filter(h, cx, "ed-links");
    assert!(details(cx));
    camera_action(h, cx, Action::Close);
    visit_undo_note(h, cx, "board");
    assert!(details(cx));
    wait_for(h, cx, "text controls saved", |v| v.io.auto.saved()).await;
}
