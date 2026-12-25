// Keep exercising the input route, including focus after a project switch.
// Looking only at the lengths of the two stacks would miss a stale editor.
fn visit_undo_note(h: WindowRef, cx: &mut AsyncApp, id: &str) {
    h.update(cx, |v, w, cx| {
        let i = v.maps[FOLDERS]
            .scene
            .nodes
            .iter()
            .position(|n| n.id == id)
            .unwrap();
        v.act(Action::Browse(Browse::Note(0, i)), w, cx);
    })
    .unwrap();
    draw(h, cx);
    h.update(cx, |v, _, cx| {
        assert_eq!(v.preview_id(), Some(id));
        assert_eq!(v.editors.current.as_ref().unwrap().read(cx).id, id);
    })
    .unwrap();
}

fn history_text(h: WindowRef, cx: &mut AsyncApp, text: &str) {
    assert_eq!(videron_map::storage::editor_plain(&editor_doc(h, cx)), text);
}

fn write_history_text(h: WindowRef, cx: &mut AsyncApp, id: &str, text: &str) {
    visit_undo_note(h, cx, id);
    press(h, cx, "ctrl-a");
    editor_text(h, cx, text);
    history_text(h, cx, text);
}

async fn undo_session(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    if stage == "undo-reopen" {
        for id in ["shared", "second", "board"] {
            visit_undo_note(h, cx, id);
            let before = editor_doc(h, cx);
            press(h, cx, "ctrl-z");
            assert_eq!(editor_doc(h, cx), before, "undo survived restart in {id}");
            press(h, cx, "ctrl-y");
            assert_eq!(editor_doc(h, cx), before, "redo survived restart in {id}");
        }
        // The last action in this project was undo. Redo must expire too.
        switch(h, cx, "Работа");
        active(h, cx, "Работа").await;
        visit_undo_note(h, cx, "shared");
        press(h, cx, "ctrl-y");
        history_text(h, cx, "Офис");
        switch(h, cx, "Личное");
        active(h, cx, "Личное").await;
        return;
    }
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage == "undo-dark");
        cx.notify();
    })
    .unwrap();
    write_history_text(h, cx, "shared", "Итог");
    write_history_text(h, cx, "second", "Маршрут");
    editor_title(h, cx, "Поездка");
    visit_undo_note(h, cx, "board");
    let center = h
        .update(cx, |v, _, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_surface()
                .center()
        })
        .unwrap();
    let (x, y) = (f32::from(center.x), f32::from(center.y));
    press(h, cx, "r");
    drag(h, cx, (x - 90., y - 45.), (x + 90., y + 45.));
    let rect = editor_doc(h, cx)[0]["board"]["elements"].clone();
    assert_eq!(rect[0]["type"], "rect");
    // Displace all three edited documents from the 12-view cache.
    for i in 0..13 {
        visit_undo_note(h, cx, &format!("extra-{i}"));
    }
    visit_undo_note(h, cx, "shared");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Дом");
    press(h, cx, "ctrl-y");
    history_text(h, cx, "Итог");
    visit_undo_note(h, cx, "second");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Билеты");

    // Switch with a pending write and a redo-only history in the second tab.
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    write_history_text(h, cx, "shared", "Итог");
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    visit_undo_note(h, cx, "second");
    press(h, cx, "ctrl-y");
    history_text(h, cx, "Маршрут");
    h.update(cx, |v, w, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(ed.name, "Поездка");
        ed.title.read(cx).focus_handle(cx).focus(w, cx);
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    assert_eq!(
        h.update(cx, |v, _, cx| v
            .editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .name
            .clone())
            .unwrap(),
        "second"
    );
    history_text(h, cx, "Маршрут");
    press(h, cx, "ctrl-shift-z");
    assert_eq!(
        h.update(cx, |v, _, cx| v
            .editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .name
            .clone())
            .unwrap(),
        "Поездка"
    );
    visit_undo_note(h, cx, "shared");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Дом");
    press(h, cx, "ctrl-y");
    history_text(h, cx, "Итог");
    visit_undo_note(h, cx, "board");
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx)[0]["board"]["elements"],
        serde_json::json!([])
    );
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx)[0]["board"]["elements"], rect);
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    visit_undo_note(h, cx, "shared");
    history_text(h, cx, "Итог");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Офис");
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
}

async fn undo_peer_edits(h: WindowRef, cx: &mut AsyncApp, path: &std::path::Path) {
    use videron_map::{save_layout::Layout, storage::Store};
    active(h, cx, "Личное").await;
    let open = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| v.switch_file(path.to_owned(), None, cx))
            .unwrap();
    };
    open(cx);
    active(h, cx, "Студия").await;
    write_history_text(h, cx, "shared", "Мой текст");
    press(h, cx, "ctrl-a");
    assert_ne!(reading_selection(h, cx).0, reading_selection(h, cx).1);
    write_history_text(h, cx, "neighbor", "Вперёд");
    visit_undo_note(h, cx, "paragraphs");
    press(h, cx, "end");
    editor_text(h, cx, " в пятницу");
    history_text(h, cx, "Встреча в пятницу\nЧерновик");
    let ed = h.read_with(cx, |v, _| v.editors.current.clone().unwrap()).unwrap();
    let at = |byte| crate::editor_doc::Pos { row: 0, byte };
    ed.update(cx, |e, cx| {
        e.doc.select(at("Встреча ".len()), at("Встреча в ".len()));
        e.doc.toggle("bold");
        e.changed(cx);
    });
    let formatted = editor_doc(h, cx)[0].clone();
    assert_eq!(formatted["runs"][1]["bold"], true);
    ed.update(cx, |e, cx| {
        e.doc.move_text(at(0));
        e.changed(cx);
    });
    let moved = editor_doc(h, cx)[0].clone();
    assert_eq!(moved["runs"][0]["bold"], true);
    history_text(h, cx, "в Встреча пятницу\nЧерновик");
    wait_for(h, cx, "save moved rich text", |v| v.io.auto.saved()).await;
    drop(ed);
    h.update(cx, |v, _, cx| {
        let home = v.library.profile.as_ref().unwrap().personal().to_owned();
        v.switch_file(home, None, cx);
    })
    .unwrap();
    active(h, cx, "Личное").await;

    // Simulate another client writing the closed file. One change conflicts
    // directly, the other only changes a different paragraph of the same note.
    {
        let mut peer = Store::open(path, None).unwrap();
        for (id, row, text) in [
            ("shared", 0, "Чужая версия"),
            ("paragraphs", 1, "Утверждено"),
        ] {
            let mut body = peer.store.editor_note(id).unwrap()["body"]
                .as_array()
                .unwrap()
                .clone();
            body[row]["runs"][0]["text"] = text.into();
            peer.store.edit_note(id, id, &body).unwrap();
        }
        peer.store.flush(&Layout::capture(&peer.file.maps)).unwrap();
    }
    open(cx);
    active(h, cx, "Студия").await;
    visit_undo_note(h, cx, "shared");
    let (a, b) = reading_selection(h, cx);
    assert_eq!(a, b, "a stale selection should never cover peer text");
    history_text(h, cx, "Чужая версия");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Чужая версия");
    press(h, cx, "ctrl-y");
    history_text(h, cx, "Чужая версия");
    visit_undo_note(h, cx, "neighbor");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Назад");
    visit_undo_note(h, cx, "paragraphs");
    history_text(h, cx, "в Встреча пятницу\nУтверждено");
    assert_eq!(editor_doc(h, cx)[0], moved);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx)[0], formatted);
    history_text(h, cx, "Встреча в пятницу\nУтверждено");
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx)[0], moved);
    press(h, cx, "ctrl-z");
    press(h, cx, "ctrl-z"); // bold
    history_text(h, cx, "Встреча в пятницу\nУтверждено");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Встреча\nУтверждено");
    press(h, cx, "ctrl-y");
    history_text(h, cx, "Встреча в пятницу\nУтверждено");
    wait_for(h, cx, "save after undo on peer edits", |v| {
        v.io.auto.saved()
    })
    .await;
}

async fn undo_protected_folder(h: WindowRef, cx: &mut AsyncApp, path: &std::path::Path, dark:bool) {
    use crate::space_protection::Action as Shield;
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        cx.notify();
    }).unwrap();
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| v.switch_file(path.to_owned(), None, cx))
        .unwrap();
    active(h, cx, "Студия").await;
    authenticate_undo_note(h, cx).await;
    let before = editor_doc(h, cx);
    press(h, cx, "home");
    editor_text(h, cx, "Секрет сеанса. ");
    let changed = editor_doc(h, cx);
    assert!(changed != before);
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(h, cx);
    wait_for(h, cx, "private note sealed", |v| {
        v.io.private.is_none() && v.io.auto.saved()
    })
    .await;

    // Cover a cached editor, an active editor with redo only, and the
    // already sealed private editor through the actual protection dialog.
    write_history_text(h, cx, "shared", "Итог");
    write_history_text(h, cx, "second", "Маршрут");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Билеты");
    wait_for(h, cx, "saved before protection", |v| {
        v.io.auto.saved() && !v.io.shared.busy
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Security);
    catalog(h, cx, Catalog::Shield(Shield::Open));
    wait_for(h, cx, "folder preflight", |v| {
        v.library.protection.is_some()
    })
    .await;
    enter_protection_password(h, cx, false);
    wait_for(h, cx, "protected folder installed", |v| {
        !v.access.menu && v.io.store.as_ref().is_some_and(|s| s.encrypted())
    })
    .await;
    visit_undo_note(h, cx, "second");
    press(h, cx, "ctrl-y");
    history_text(h, cx, "Маршрут");
    visit_undo_note(h, cx, "shared");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Дом");
    press(h, cx, "ctrl-y");
    history_text(h, cx, "Итог");
    wait_for(h, cx, "save migrated stacks", |v| v.io.auto.saved()).await;
    filter_snapshot(h,cx,if dark { "undo-protected-dark" } else { "undo-protected-light" });
    // The second lock races the first successful password check. A late
    // worker must never unshield the new session or consume its redo stack.
    cx.update(|cx| session::lock_all(cx));
    for again in [true, false] {
        wait_for(h, cx, "shielded folder", |v| {
            v.access.frozen.is_some() && v.io.store.is_none() && v.io.busy.is_none()
        }).await;
        h.update(cx,|v,w,cx| {
            assert!(v.access.frozen.as_ref().unwrap().encrypted);
            assert!(v.io.private.is_none() && v.access.leases.is_empty());
            assert!(v.editors.current.is_none() && v.editors.recent.is_empty());
            v.resume_session(w,cx);
        }).unwrap();
        draw(h,cx);
        h.update(cx,|v,w,cx| {
            let input=v.io.dialog.as_ref().expect("folder password").input.as_ref().unwrap();
            input.update(cx,|f,cx|f.replace_text_in_range(None,"test-space-78",w,cx));
            v.dialog_action(Action::DialogOk,w,cx);
            assert!(v.io.busy.is_some());
            if again {
                session::lock_all(cx);
            }
        }).unwrap();
    }
    active(h,cx,"Студия").await;
    visit_undo_note(h,cx,"shared");
    press(h,cx,"ctrl-z");
    history_text(h,cx,"Дом");
    press(h,cx,"ctrl-y");
    history_text(h,cx,"Итог");
    authenticate_undo_note(h, cx).await;
    assert!(editor_doc(h, cx) == changed);
    press(h, cx, "ctrl-z");
    assert!(editor_doc(h, cx) == before);
    press(h, cx, "ctrl-y");
    assert!(editor_doc(h, cx) == changed);
    wait_for(h, cx, "saved after protected redo", |v| v.io.auto.saved()).await;
}

// Loading the tab alone must not resurrect the private editor or a cached key.
async fn authenticate_undo_note(h: WindowRef, cx: &mut AsyncApp) {
    h.update(cx, |v, _, cx| {
        v.show_revision_note("log");
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    h.update(cx, |v, w, cx| {
        assert_eq!(v.preview_id(), Some("log"));
        assert!(v.io.private.is_none() && v.editors.current.is_none());
        assert!(!v.access.leases.contains_key("log"));
        assert!(!v.reader.sources.contains_key("log"));
        assert!(
            v.explorer
                .tab_names
                .iter()
                .all(|s| !s.contains("Полевой журнал"))
        );
        v.act(Action::UnlockNote, w, cx);
        let dialog = v.io.dialog.as_mut().expect("explicit password prompt");
        assert!(!dialog.remember);
        dialog.term = videron_map::idle::NoteTerm::Close;
        dialog.input.as_ref().unwrap().update(cx, |f, cx| {
            f.replace_text_in_range(None, "document-fixture-only", w, cx);
        });
    })
    .unwrap();
    press(h, cx, "enter");
    wait_for(h, cx, "open authenticated undo session", |v| {
        v.io.private.is_some()
    })
    .await;
    h.update(cx, |v, _, cx| {
        assert!(v.editors.current.as_ref().unwrap().read(cx).private);
        assert!(!v.io.device.note.saved && !v.access.leases.contains_key("log"));
    })
    .unwrap();
}

async fn undo_private_session(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    assert!(cx.update(|cx| session::device(cx).is_none()));
    authenticate_undo_note(h, cx).await;
    let before = editor_doc(h, cx);
    if stage == "undo-private-reopen" {
        assert!(before[0].to_string().contains("Секрет сеанса"));
        press(h, cx, "ctrl-z");
        assert!(editor_doc(h, cx) == before);
        return;
    }
    press(h, cx, "shift-right");
    let selected = reading_selection(h, cx);
    assert_ne!(selected.0, selected.1);
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(h, cx);
    authenticate_undo_note(h, cx).await;
    assert_eq!(reading_selection(h, cx), selected, "read-only private note");
    press(h, cx, "home");
    editor_text(h, cx, "Секрет сеанса. ");
    let changed = editor_doc(h, cx);
    assert!(changed[0].to_string().contains("Секрет сеанса"));
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(h, cx);
    wait_for(h, cx, "saved locked document", |v| v.io.auto.saved()).await;
    authenticate_undo_note(h, cx).await;
    assert!(editor_doc(h, cx) == changed);
    press(h, cx, "ctrl-z");
    assert!(editor_doc(h, cx) == before);

    // Keep a pending redo across a full session lock. This signal is local
    // to the disposable test application and does not lock the computer.
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "lock with protected undo", |v| {
        v.access.frozen.is_some() && v.io.store.is_none()
    })
    .await;
    h.update(cx, |v, w, cx| {
        assert!(v.io.private.is_none() && v.editors.current.is_none());
        assert!(v.editors.recent.is_empty() && v.access.leases.is_empty());
        assert!(!v.reader.sources.contains_key("log"));
        v.resume_session(w, cx);
    })
    .unwrap();
    active(h, cx, "Личное").await;
    authenticate_undo_note(h, cx).await;
    assert!(editor_doc(h, cx) == before);
    press(h, cx, "ctrl-y");
    assert!(editor_doc(h, cx) == changed);
    press(h, cx, "ctrl-z");
    assert!(editor_doc(h, cx) == before);
    press(h, cx, "ctrl-y");
    assert!(editor_doc(h, cx) == changed);
    wait_for(h, cx, "save private redo", |v| v.io.auto.saved()).await;
}
