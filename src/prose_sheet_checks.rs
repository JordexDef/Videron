// A regular text note with two separate spreadsheet blocks. Drive the
// actual expand button, formula input and keyboard, including both histories.
async fn prose_sheets(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, w, cx| {
        v.dark = Some(stage == "prose-sheets-dark");
        v.act(Action::Browse(Browse::Note(0, 0)), w, cx);
    })
    .unwrap();
    wait_for(h, cx, "open spreadsheet note", |v| v.preview.is_some()).await;
    draw(h, cx);
    let before = editor_doc(h, cx);
    let (button, back) = h
        .update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            (
                ed.sheet_expand_point(1, 0).expect("expand first table"),
                (v.sidebar(w) + 42., v.tab_height() + 29.),
            )
        })
        .unwrap();
    click(h, cx, button.x.into(), button.y.into());
    let child = h
        .update(cx, |v, _, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .expanded_board()
                .expect("workbook opened")
        })
        .unwrap();
    assert_eq!(editor_doc(h, cx), before);
    if stage == "prose-sheets-reopen" {
        click(h, cx, back.0, back.1);
        assert_eq!(
            editor_doc(h, cx),
            before,
            "read-only visit preserves old blocks"
        );
        return;
    }
    press(h, cx, "ctrl-space");
    press(h, cx, "delete");
    let shifted = editor_doc(h, cx);
    assert_eq!(shifted[1]["board"]["elements"][0]["cols"], 2);
    assert_eq!(
        shifted[3]["board"]["elements"][0]["cells"]["A1"],
        "=Costs::A1*2"
    );
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx),
        before,
        "undo column deletion and peer reference"
    );
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), shifted);
    // Object commands on an unfocused sheet must not delete a block or
    // let canvas shapes enter a note's table-only view.
    press(h, cx, "delete");
    press(h, cx, "ctrl-d");
    assert_eq!(editor_doc(h, cx), shifted);
    let click_cell = |cx: &mut AsyncApp, index, col| {
        let point = h
            .update(cx, |_, _, cx| {
                child.read(cx).check_workbook_cell(index, 0, col)
            })
            .unwrap();
        click(h, cx, point.x.into(), point.y.into());
    };
    click_cell(cx, 0, 0);
    h.update(cx, |_, w, cx| {
        child.update(cx, |v, cx| {
            assert!(v.is_workbook());
            assert_eq!(
                v.doc.body[0]["board"]["elements"].as_array().unwrap().len(),
                2
            );
            let input = v.widget_input().unwrap();
            input.update(cx, |field, cx| {
                assert!(field.focus_handle(cx).is_focused(w));
                field.replace_text_in_range(Some(0..1), "25", w, cx);
            });
        })
    })
    .unwrap();
    draw(h, cx);
    press(h, cx, "enter");
    click_cell(cx, 1, 1);
    h.update(cx, |_, w, cx| {
        let input = child.read(cx).widget_input().unwrap();
        input.update(cx, |field, cx| {
            field.replace_text_in_range(None, "=s", w, cx)
        });
    })
    .unwrap();
    press(h, cx, "tab");
    click_cell(cx, 0, 0);
    let after = editor_doc(h, cx);
    assert_eq!(
        after[3]["board"]["elements"][0]["cells"]["B1"],
        "=SUM('Costs'::A1)"
    );
    assert_eq!(after[1]["board"]["elements"][0]["cells"]["A1"], "25");
    capture(h, cx, "canvas-prose-sheets").await;
    wait_for(h, cx, "workbook autosave while editing", |v| {
        v.io.auto.saved()
    })
    .await;
    click(h, cx, back.0, back.1);
    h.update(cx, |v, w, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert!(ed.expanded_board().is_none());
        assert!(ed.focus.is_focused(w));
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx),
        before,
        "one step for both blocks and the value"
    );
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), after);
    wait_for(h, cx, "save after workbook redo", |v| v.io.auto.saved()).await;
}
