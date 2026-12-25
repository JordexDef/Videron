// Keep the actual editor alive even after it leaves the cache. Drive the
// production completion with bytes from memory, at a deterministic point in
// the UI event loop. No clipboard, native picker, file or scheduler race.
fn hold_media_read(h: WindowRef, cx: &mut AsyncApp) -> impl FnOnce(&mut AsyncApp, bool) + use<> {
    let (editor, finish) = h
        .update(cx, |v, _, cx| {
            let editor = v.editors.current.clone().expect("active editor");
            let finish = editor.read(cx).held_file_drop(cx);
            (editor, finish)
        })
        .unwrap();
    move |cx, expect_insert| {
        h.update(cx, |_, _, cx| {
            let before = editor.read(cx).doc.revision();
            editor.update(cx, finish);
            let doc = &editor.read(cx).doc;
            assert_eq!(doc.revision() != before, expect_insert);
            if expect_insert {
                assert_eq!(doc.body[0]["type"], "attachment");
                assert_eq!(doc.body[0]["name"], "held.bin");
            }
        })
        .unwrap();
    }
}

async fn late_media_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage == "late-media-dark");
        cx.notify();
    })
    .unwrap();

    // Positive control. An unchanged live destination accepts the insert
    // and treats it as one undoable edit.
    visit_undo_note(h, cx, "shared");
    let original = editor_doc(h, cx);
    let deliver = hold_media_read(h, cx);
    deliver(cx, true);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);

    // One callback belongs to the closed tab, the other to a cached editor
    // which has since regained focus with exactly the same document.
    let cached = hold_media_read(h, cx);
    visit_undo_note(h, cx, "second");
    let closed = hold_media_read(h, cx);
    press(h, cx, "ctrl-w");
    assert_eq!(editor_doc(h, cx), original);
    closed(cx, false);
    cached(cx, false);
    assert_eq!(editor_doc(h, cx), original);

    let changed = hold_media_read(h, cx);
    press(h, cx, "ctrl-a");
    editor_text(h, cx, "Новая версия");
    changed(cx, false);
    history_text(h, cx, "Новая версия");
    let edited = editor_doc(h, cx);

    let switching = hold_media_read(h, cx);
    let elsewhere = hold_media_read(h, cx);
    // No yield between the switch request and delivery. A future completing
    // after the snapshot but before the old editor is parked must be inert.
    switch(h, cx, "Работа");
    h.update(cx, |v, _, _| {
        assert!(v.io.busy.is_some());
        assert!(v.editors.current.is_some());
    })
    .unwrap();
    switching(cx, false);
    active(h, cx, "Работа").await;
    visit_undo_note(h, cx, "shared");
    elsewhere(cx, false);
    history_text(h, cx, "Офис");
    let valid = hold_media_read(h, cx);
    valid(cx, true);
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    visit_undo_note(h, cx, "shared");
    assert_eq!(editor_doc(h, cx), edited);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), edited);
    wait_for(h, cx, "save text after delayed reads", |v| {
        v.io.auto.saved()
    })
    .await;
}
