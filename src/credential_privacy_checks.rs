// Temporary library only. Never log the body or publish the simulated copy.
fn privacy_insert(h: WindowRef, cx: &mut AsyncApp) {
    h.update(cx, |v, w, cx| {
        v.editors.current.as_ref().unwrap().update(cx, |e, cx| {
            let at = crate::editor_doc::Pos {
                row: 0,
                byte: e.doc.text(0).len(),
            };
            e.doc.select(at, at);
            e.insert_widget("credentials", w, cx);
        });
    })
    .unwrap();
    draw(h, cx);
}

async fn privacy_interrupted_insert(h: WindowRef, cx: &mut AsyncApp) {
    visit_undo_note(h, cx, "race");
    let before = editor_doc(h, cx);
    let passwords = [TEMP_PASSWORD, TEMP_PASSWORD];
    privacy_insert(h, cx);
    fill_protection(h, cx, &passwords);
    press(h, cx, "escape");
    h.update(cx, |v, _, cx| {
        assert!(v.io.dialog.is_none() && v.io.private.is_none());
        assert!(!v.io.store.as_ref().unwrap().protected("race"));
        assert!(
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .widget_input()
                .is_none()
        );
    })
    .unwrap();
    assert!(editor_doc(h, cx) == before);

    // Advance the local session epoch in the same event as submission. The
    // worker must commit protection but may no longer focus or insert a row.
    wait_for(h, cx, "ready to protect", |v| !v.io.auto.dirty()).await;
    privacy_insert(h, cx);
    fill_protection(h, cx, &passwords);
    h.update(cx, |v, w, cx| {
        v.dialog_action(Action::DialogOk, w, cx);
        assert!(v.io.busy.is_some() && v.access.writing);
        session::lock_all(cx);
    })
    .unwrap();
    wait_for(h, cx, "session locked during protection", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|f| f.pending.is_none())
            && v.io.store.is_none()
    })
    .await;
    h.update(cx, |v, w, cx| {
        assert!(v.io.private.is_none() && v.io.dialog.is_none());
        assert!(v.editors.current.is_none() && v.editors.recent.is_empty());
        assert!(v.access.leases.is_empty());
        v.resume_session(w, cx);
    })
    .unwrap();
    active(h, cx, "Личное").await;
    h.read_with(cx, |v, _| {
        let store = v.io.store.as_ref().unwrap();
        assert!(store.protected("race") && v.io.private.is_none());
        let sealed = store.unlock("race", TEMP_PASSWORD).unwrap();
        assert!(sealed.editor_note().unwrap()["body"].as_array() == Some(&before));
    })
    .unwrap();
}

fn privacy_fields(h: WindowRef, cx: &mut AsyncApp) {
    let ed = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    let row = 1;
    let at = |cx: &mut AsyncApp, key: &str| {
        draw(h, cx);
        ed.read_with(cx, |e, _| e.check_login_point(row, 0, key))
    };
    let hit = |cx: &mut AsyncApp, key: &str| {
        let p = at(cx, key);
        click(h, cx, p.x.into(), p.y.into());
    };
    let field = |cx: &mut AsyncApp, key: &str, ring, value: &str| {
        h.update(cx, |_, w, cx| {
            let e = ed.read(cx);
            assert!(e.private);
            assert_eq!(e.check_login_focus(row, w, cx), Some((0, key)));
            assert_eq!(e.check_login_focus_ring(row, w, cx), ring);
            let input = e.widget_input().unwrap();
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
            input.update(cx, |f, cx| {
                let config = f.text_input_configuration(w, cx);
                assert!(!config.suggestions && !config.autocorrect);
                assert_eq!(config.autocapitalize, gpui::Autocapitalize::None);
                assert_eq!(f.secret().is_some(), key == "password");
                f.replace_text_in_range(Some(0..usize::MAX), value, w, cx);
                if key == "password" {
                    let display = f.text_for_range(0..usize::MAX, &mut None, w, cx).unwrap();
                    assert!(display.chars().all(|c| c == '•') && !display.is_empty());
                }
            });
        })
        .unwrap();
        draw(h, cx);
        assert!(editor_doc(h, cx)[row]["entries"][0][key] == value);
    };
    let copied = Rc::new(std::cell::Cell::new(false));
    ed.update(cx, |e, _| {
        let copied = copied.clone();
        e.check_login_writer(move |s| {
            copied.set(s == "privacyfixturevalue");
            true
        });
    });
    let revealing = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.check_login_revealing());
    let reveal = |cx: &mut AsyncApp| {
        ed.update(cx, |e, _| e.check_login_activate());
        hit(cx, "reveal");
        assert_eq!(revealing(cx), Some((row, 0)));
    };

    field(cx, "resource", true, "privacyfixturesite");
    hit(cx, "login-field");
    field(cx, "login", false, "privacyfixtureuser");
    press(h, cx, "shift-tab");
    field(cx, "resource", true, "privacyfixturesite");
    press(h, cx, "enter");
    press(h, cx, "enter");
    field(cx, "password", true, "privacyfixturevalue");

    // The local filter becomes available with the second row.
    hit(cx, "add");
    press(h, cx, "ctrl-f");
    h.update(cx, |_, w, cx| {
        let filter = ed.read(cx).check_login_filter(row).unwrap();
        filter.update(cx, |f, cx| f.replace_text_in_range(None, "site", w, cx));
    })
    .unwrap();
    draw(h, cx);
    reveal(cx);
    press(h, cx, "escape");
    assert!(revealing(cx).is_none());
    assert!(ed.read_with(
        cx,
        |e, cx| e.check_login_filter(row).unwrap().read(cx).as_str() == "site"
    ));
    reveal(cx);
    hit(cx, "password");
    assert!(copied.get() && revealing(cx).is_none());
    reveal(cx);
    hit(cx, "login-field");
    assert!(revealing(cx).is_none());
    reveal(cx);
    hit(cx, "password-field");
    press(h, cx, "ctrl-a");
    press(h, cx, "backspace");
    assert!(revealing(cx).is_none());
    assert!(editor_doc(h, cx)[row]["entries"][0]["password"] == "");
    hit(cx, "password-field");
    field(cx, "password", false, "privacyfixturevalue");

    let before = editor_doc(h, cx);
    reveal(cx);
    let start = at(cx, "password-field");
    let outside = point(start.x, px(10.));
    let button = MouseButton::Left;
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                w.dispatch_event(event, cx);
                assert!(!cx.has_active_drag());
            })
            .unwrap();
        draw(h, cx);
    };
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
            position: start,
            button,
            click_count: 1,
            ..Default::default()
        }),
    );
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: outside,
            pressed_button: Some(button),
            ..Default::default()
        }),
    );
    assert!(ed.read_with(cx, |e, _| e.check_login_drag().is_none()
        && e.dragging_block().is_none()));
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            position: outside,
            button,
            click_count: 1,
            ..Default::default()
        }),
    );
    assert!(revealing(cx).is_none());
    assert!(editor_doc(h, cx) == before);
}

async fn privacy_projections(h: WindowRef, cx: &mut AsyncApp) {
    // Use the exact source and encoder from the AI command, stopping before
    // native clipboard publication. Check both rich and plain callers.
    h.read_with(cx, |v, _| {
        let store = v.io.store.as_ref().unwrap();
        let private = v.io.private.as_ref().unwrap();
        assert!(!private.plain().contains("privacyfixture"));
        assert!(store.copy_source("account", None).is_err());
        let source = store.copy_source("account", Some(private)).unwrap();
        for rich in [true, false] {
            let copy = source.prepare(rich, &|| false).unwrap();
            assert_eq!(copy.redacted, 1);
            assert!(copy.text.contains("[Credentials omitted]"));
            assert!(copy.text.contains("Before") && copy.text.contains("After"));
            assert!(!copy.text.contains("privacyfixture"));
            assert!(
                copy.html
                    .as_ref()
                    .is_none_or(|s| !s.contains("privacyfixture"))
            );
        }
    })
    .unwrap();

    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "Горизонт", &["control"]).await;
    set_global_query(h, cx, "privacyfixture");
    assert!(global_hits(h, cx).await.is_empty());
    press(h, cx, "escape");
}

fn privacy_clean_history(h: WindowRef, cx: &mut AsyncApp, neighbors: &[serde_json::Value]) {
    h.update(cx, |v, w, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert!(v.io.private.is_none() && !ed.private);
        assert!(!v.io.store.as_ref().unwrap().protected("account"));
        assert!(ed.focus.is_focused(w));
        assert!(!ed.doc.can_undo(false) && !ed.doc.can_undo(true));
    })
    .unwrap();
    for key in ["ctrl-z", "ctrl-y"] {
        press(h, cx, key);
        assert!(editor_doc(h, cx) == neighbors);
    }
}

async fn credential_privacy_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    cx.update(|cx| cx.set_reduce_motion(true));
    h.update(cx, |v, w, cx| {
        assert!(session::device(cx).is_none());
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        w.resize(size(px(960.), px(700.)));
        cx.notify();
    })
    .unwrap();
    if stage.starts_with("password-privacy-reopen-") {
        visit_undo_note(h, cx, "account");
        let body = editor_doc(h, cx);
        assert_eq!(body.len(), 2);
        privacy_clean_history(h, cx, &body);
        return;
    }
    privacy_interrupted_insert(h, cx).await;
    visit_undo_note(h, cx, "account");
    let neighbors = editor_doc(h, cx);
    privacy_insert(h, cx);
    apply_protection(h, cx, &[TEMP_PASSWORD, TEMP_PASSWORD]).await;
    let body = editor_doc(h, cx);
    assert_eq!(body.len(), 3);
    assert!(body[0] == neighbors[0] && body[2] == neighbors[1]);
    assert!(body[1]["type"] == "credentials");
    assert!(body[1]["entries"] == serde_json::json!([{"resource":"","login":"","password":""}]));
    h.read_with(cx, |v, _| {
        assert!(!v.io.private.as_ref().unwrap().can_remove_password());
    })
    .unwrap();

    privacy_fields(h, cx);
    let populated = editor_doc(h, cx);
    wait_for(h, cx, "save private entries", |v| v.io.auto.saved()).await;
    privacy_projections(h, cx).await;
    click_filter(h, cx, "ed-password");
    h.read_with(cx, |v, _| {
        assert!(v.io.dialog.is_some());
        assert!(!v.io.private.as_ref().unwrap().can_remove_password());
        assert!(v.io.store.as_ref().unwrap().protected("account"));
    })
    .unwrap();
    FILTER_TARGETS.with(|buttons| {
        let buttons = buttons.borrow();
        assert!(!buttons.contains_key("remove-note-password"));
        assert!(buttons.contains_key("remove-note-password-hint"));
    });
    press(h, cx, "escape");

    // Reopen the private note from its saved version, including private undo.
    click_filter(h, cx, "ed-lock");
    h.update(cx, |v, w, cx| {
        assert!(v.io.private.is_none() && v.editors.current.is_none());
        v.act(Action::UnlockNote, w, cx);
    })
    .unwrap();
    apply_protection(h, cx, &[TEMP_PASSWORD]).await;
    assert!(editor_doc(h, cx) == populated);
    h.update(cx, |v, w, cx| {
        v.editors.current.as_ref().unwrap().update(cx, |e, cx| {
            e.resume(w, cx);
            let block = crate::editor_doc::Pos { row: 1, byte: 0 };
            e.doc.select(block, block);
        })
    })
    .unwrap();
    press(h, cx, "shift-f10");
    press(h, cx, "delete");
    assert!(editor_doc(h, cx) == neighbors);
    press(h, cx, "ctrl-z");
    assert!(editor_doc(h, cx) == populated);
    press(h, cx, "ctrl-y");
    assert!(editor_doc(h, cx) == neighbors);

    // Keep an inverse deletion in undo and a populated insertion in redo.
    // Either one would restore entries if the old private history survived.
    h.update(cx, |v, _, cx| {
        assert!(v.io.store.as_ref().unwrap().protected("account"));
        assert!(v.io.private.as_ref().unwrap().can_remove_password());
        v.editors.current.as_ref().unwrap().update(cx, |e, cx| {
            let at = crate::editor_doc::Pos {
                row: 0,
                byte: e.doc.text(0).len(),
            };
            e.doc.select(at, at);
            e.doc.insert(populated[1].clone());
            e.changed(cx);
        });
    })
    .unwrap();
    assert!(editor_doc(h, cx) == populated);
    press(h, cx, "ctrl-z");
    assert!(editor_doc(h, cx) == neighbors);
    h.read_with(cx, |v, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert!(ed.private && ed.doc.can_undo(false) && ed.doc.can_undo(true));
    })
    .unwrap();
    wait_for(h, cx, "save deletion", |v| v.io.auto.saved()).await;
    click_filter(h, cx, "ed-password");
    click_filter(h, cx, "remove-note-password");
    apply_protection(h, cx, &[TEMP_PASSWORD]).await;
    privacy_clean_history(h, cx, &neighbors);
}
