// Exercise a windowed list and an embedded image + drawing + sheet. Select
// backwards independently from the first visible block and never edit.
async fn reading_navigation(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::editor_doc::Pos;
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        cx.notify();
    }).unwrap();
    let position = |cx: &mut AsyncApp| {
        draw(h, cx);
        draw(h, cx);
        h.update(cx, |v, _, cx| v.editors.current.as_ref().unwrap().read(cx).check_reading()).unwrap()
    };
    let set = |cx: &mut AsyncApp, top: usize, row: usize| {
        h.update(cx, |v, _, cx| {
            v.editors.current.as_ref().unwrap().update(cx, |e,cx| {
                e.check_set_reading(top, row);
                cx.notify();
            })
        }).unwrap();
        let wanted = (top, 8, Pos {row:row+1,byte:"Заметка".len()}, Pos{row,byte:"За".len()});
        assert_eq!(position(cx), wanted);
        wanted
    };
    visit_undo_note(h, cx, "long");
    let list = set(cx, 850, 44);
    open_mixed(h, cx).await;
    let mixed = set(cx, 26, 29);
    visit_undo_note(h, cx, "long");
    assert_eq!(position(cx), list);
    open_mixed(h, cx).await;
    assert_eq!(position(cx), mixed);
    for i in 0..13 {
        visit_undo_note(h, cx, &format!("extra-{i}"));
    }
    visit_undo_note(h, cx, "long");
    assert_eq!(position(cx), list, "evicted virtual list");
    open_mixed(h, cx).await;
    assert_eq!(position(cx), mixed, "evicted note with attachments");
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    visit_undo_note(h, cx, "long");
    assert_eq!(position(cx), (0,-20,Pos::default(),Pos::default()));
    set(cx, 100, 103);
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    visit_undo_note(h, cx, "long");
    assert_eq!(position(cx), list, "workspace changed list offset");
    h.update(cx, |v, w, cx| {
        v.editors.current.as_ref().unwrap().update(cx, |e, cx| {
            assert!(e.jump_to_block(42, w, cx));
        })
    }).unwrap();
    let (top, _, anchor, caret) = position(cx);
    assert!(top <= 42 && caret.row == 42 && anchor == caret);
    open_mixed(h, cx).await;
    assert_eq!(position(cx), mixed, "workspace changed first visible block");
    if stage.ends_with("-dark") {
        capture(h, cx, "editor-position").await;
        assert_eq!(position(cx), mixed);
    }
}

async fn open_mixed(h: WindowRef, cx: &mut AsyncApp) {
    visit_undo_note(h, cx, "mixed");
    for _ in 0..250 {
        if h.update(cx, |v, _, cx| {
            !v.editors.current.as_ref().unwrap().read(cx).loading_before(26)
        }).unwrap() {
            draw(h, cx);
            return;
        }
        cx.background_executor().timer(Duration::from_millis(10)).await;
        draw(h, cx);
    }
    panic!("media decoder timed out");
}

fn reading_selection(h: WindowRef, cx: &mut AsyncApp) -> (crate::editor_doc::Pos, crate::editor_doc::Pos) {
    h.update(cx, |v, _, cx| {
        let doc = &v.editors.current.as_ref().unwrap().read(cx).doc;
        (doc.anchor, doc.caret)
    }).unwrap()
}
