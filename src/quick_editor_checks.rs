// Exercise GPUI through its actual input events and painted control bounds.
// The second launch is a separate process reading the library from disk.
async fn quick_editor_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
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
    draw(h, cx);
    let row = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| {
            v.editors.current.as_ref().unwrap().read(cx).doc.caret.row
        })
        .unwrap()
    };
    if stage.starts_with("quick-editor-reopen-") {
        quick_closed(h, cx, 0);
        assert!(
            h.read_with(cx, |v, _| v.quick.private_draft("empty"))
                .unwrap()
        );
        h.update(cx, |v, _, cx| {
            v.show_revision_note("empty");
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
        h.update(cx, |v, w, cx| {
            v.act(Action::UnlockNote, w, cx);
            let d = v.io.dialog.as_ref().unwrap();
            d.input.as_ref().unwrap().update(cx, |f, cx| {
                f.replace_text_in_range(None, TEMP_PASSWORD, w, cx)
            });
            v.act(Action::DialogOk, w, cx);
        })
        .unwrap();
        wait_for(h, cx, "private draft unlock", |v| v.io.private.is_some()).await;
        draw(h, cx);
        click_filter(h, cx, "entry-new");
        capture_text(h, cx, "Черновик после прерывания", "");
        press(h, cx, "escape");
        click_filter(h, cx, "entry-abandon");
        press(h, cx, "escape");
        press(h, cx, "ctrl-k");
        global_query(h, cx, "Закрытая запись", &[]).await;
        global_query(h, cx, "южного", &["q"]).await;
        filter_snapshot(h, cx, &format!("quick-editor-global-{theme}"));
        press(h, cx, "enter");
        wait_for(h, cx, "jump", |v| v.preview_id() == Some("q")).await;
        draw(h, cx);
        assert_eq!(row(cx), 3);
        return;
    }
    const DRAFT: &str = "Проверить связь у маяка.\nПосле обеда.";
    quick_hover(h, cx, "q", false);
    click_filter(h, cx, "quick-add");
    quick_type(h, cx, "", DRAFT);
    press(h, cx, "escape");
    quick_closed(h, cx, 1);
    visit_undo_note(h, cx, "q");
    click_filter(h, cx, "entry-new");
    capture_text(h, cx, DRAFT, "");
    press(h, cx, "ctrl-enter");
    draw(h, cx);
    quick_closed(h, cx, 0);
    assert_eq!(editor_doc(h, cx).len(), 4);
    filter_snapshot(h, cx, stage);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx).len(), 3);
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx).len(), 4);
    draw(h, cx);
    let a = quick_in_bounds(h, cx, "quick-grip-0");
    let b = quick_in_bounds(h, cx, "quick-grip-1");
    drag(h, cx, (a.x, a.y), (b.x, b.y + 30.));
    draw(h, cx);
    assert_eq!(editor_doc(h, cx)[0]["id"], "a", "mouse drag");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx)[1]["id"], "a");
    click_filter(h, cx, "quick-grip-0");
    press(h, cx, "down");
    assert_eq!(editor_doc(h, cx)[0]["id"], "a", "keyboard move");
    press(h, cx, "up");
    assert_eq!(editor_doc(h, cx)[1]["id"], "a");
    press(h, cx, "escape");
    click_filter(h, cx, "quick-remove-1");
    assert_eq!(editor_doc(h, cx).len(), 3);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx).len(), 4);
    draw(h, cx);
    let pt = h
        .read_with(cx, |v, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .prose_point(1, 0)
        })
        .unwrap();
    click(h, cx, pt.x.into(), pt.y.into());
    draw(h, cx);
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-i");
    assert_eq!(editor_doc(h, cx)[1]["runs"][0]["italic"], true);
    assert!(editor_doc(h, cx)[0]["runs"][0]["italic"].is_null());
    press(h, cx, "ctrl-z");
    press(h, cx, "ctrl-a");
    click_filter(h, cx, "color");
    press(h, cx, "down");
    press(h, cx, "enter");
    assert_eq!(
        editor_doc(h, cx)[1]["runs"][0]["color"],
        if theme == "dark" { "#e6aaa0" } else { "#a34340" }
    );
    press(h, cx, "ctrl-z");
    let before = editor_doc(h, cx);
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-k");
    let link = |cx: &mut AsyncApp, url: &str| {
        h.update(cx, |v, w, cx| {
            let fields = v.editors.current.as_ref().unwrap().read(cx).check_find();
            for (field, s) in fields.iter().zip([url, "Маяк"]) {
                field.update(cx, |f, cx| {
                    f.replace_text_in_range(Some(0..usize::MAX), s, w, cx)
                });
            }
        })
        .unwrap();
        press(h, cx, "enter");
    };
    link(cx, "invalid");
    assert_eq!(editor_doc(h, cx), before);
    press(h, cx, "escape");
    click_filter(h, cx, "link");
    link(cx, "https://example.org");
    assert_eq!(
        editor_doc(h, cx)[1]["runs"][0]["href"],
        "https://example.org"
    );
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    click_filter(h, cx, "entry-find");
    h.update(cx, |v, w, cx| {
        let [q, _] = v.editors.current.as_ref().unwrap().read(cx).check_find();
        q.update(cx, |f, cx| {
            f.replace_text_in_range(Some(0..usize::MAX), "маяка", w, cx)
        });
    })
    .unwrap();
    draw(h, cx);
    press(h, cx, "enter");
    let selected = row(cx);
    press(h, cx, "shift-enter");
    assert_ne!(row(cx), selected);
    press(h, cx, "enter");
    assert_eq!(row(cx), selected);
    click_filter(h, cx, "find-in-entry");
    press(h, cx, "enter");
    assert_eq!(row(cx), selected);
    filter_snapshot(h, cx, &format!("quick-editor-find-{theme}"));
    let journal = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    press(h, cx, "alt-r");
    cx.update(|cx| assert!(journal.read(cx).find_pending()));
    click_filter(h, cx, "find-in-entry");
    click_filter(h, cx, "find-in-entry");
    crate::editor::Editor::wait_find(h, cx).await;
    cx.update(|cx| assert_eq!(journal.read(cx).check_find_results(), (1, false)));
    press(h, cx, "alt-c");
    cx.update(|cx| assert!(journal.read(cx).find_pending()));
    visit_undo_note(h, cx, "empty");
    cx.update(|cx| assert!(journal.read(cx).check_find_closed()));
    visit_undo_note(h, cx, "q");
    h.read_with(cx, |v, cx| {
        assert!(v.editors.current.as_ref() == Some(&journal));
        assert!(journal.read(cx).check_find_closed());
    })
    .unwrap();
    click_filter(h, cx, "quick-remove-3");
    assert_eq!(editor_doc(h, cx).len(), 3);
    wait_for(h, cx, "quick saved", |v| v.io.auto.saved()).await;
    camera_action(h, cx, Action::Close);
    draw(h, cx);
    quick_hover(h, cx, "q", false);
    click_filter(h, cx, "quick-add");
    quick_type(h, cx, "", "Добавили с карты");
    press(h, cx, "ctrl-s");
    wait_for(h, cx, "map saved", |v| !v.quick.open() && v.io.auto.saved()).await;
    visit_undo_note(h, cx, "q");
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx).len(),
        5,
        "restore older record beside new capture"
    );
    assert_eq!(editor_doc(h, cx)[0]["runs"][0]["text"], "Добавили с карты");
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx).len(), 4);
    press(h, cx, "ctrl-z");
    wait_for(h, cx, "save before switch", |v| v.io.auto.saved()).await;
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    visit_undo_note(h, cx, "q");
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx).len(), 4);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx).len(), 5);
    wait_for(h, cx, "restored", |v| v.io.auto.saved()).await;
    visit_undo_note(h, cx, "empty");
    click_filter(h, cx, "entry-first");
    capture_text(h, cx, "", "Временная");
    press(h, cx, "ctrl-enter");
    click_filter(h, cx, "quick-remove-0");
    let empty = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .doc
                .quick_empty()
        })
        .unwrap()
    };
    assert!(empty(cx));
    press(h, cx, "ctrl-z");
    assert!(!empty(cx));
    press(h, cx, "ctrl-y");
    assert!(empty(cx));
    wait_for(h, cx, "empty saved", |v| v.io.auto.saved()).await;
    let pass = |action, cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            v.act(action, w, cx);
            let d = v.io.dialog.as_ref().unwrap();
            for f in d.input.iter().chain(d.again.iter()) {
                f.update(cx, |f, cx| {
                    f.replace_text_in_range(None, TEMP_PASSWORD, w, cx)
                });
            }
            v.act(Action::DialogOk, w, cx);
        })
        .unwrap();
    };
    pass(Action::ProtectNote, cx);
    wait_for(h, cx, "protected", |v| {
        !v.io.blocked() && v.preview.is_some()
    })
    .await;
    pass(Action::UnlockNote, cx);
    wait_for(h, cx, "private", |v| v.io.private.is_some()).await;
    draw(h, cx);
    click_filter(h, cx, "entry-first");
    capture_text(h, cx, "", "Убрать черновик");
    filter_snapshot(h, cx, &format!("quick-editor-private-{theme}"));
    press(h, cx, "escape");
    click_filter(h, cx, "entry-continue");
    capture_text(h, cx, "Убрать черновик", "");
    press(h, cx, "escape");
    click_filter(h, cx, "entry-abandon");
    quick_closed(h, cx, 0);
    click_filter(h, cx, "entry-first");
    capture_text(h, cx, "", "Закрытая запись");
    press(h, cx, "ctrl-enter");
    wait_for(h, cx, "private save", |v| {
        !v.quick.open() && v.io.auto.saved()
    })
    .await;
    assert_eq!(editor_doc(h, cx)[0]["runs"][0]["text"], "Закрытая запись");
    draw(h, cx);
    click_filter(h, cx, "entry-new");
    capture_text(h, cx, "", "Черновик после прерывания");
    wait_for(h, cx, "private capture checkpoint", |v| {
        v.quick.checkpoint_ready()
    })
    .await;
    // The test host quits directly. No close, submit, or lock callback runs.
}
