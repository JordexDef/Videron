// Run in a disposable profile. Use the same input methods as Windows text events.
async fn sheet_formula_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::canvas_model::world_point;
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "album");
    let ed = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    let data = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"]["elements"][0].clone();
    let hit = |cx: &mut AsyncApp, col: usize| {
        draw(h, cx);
        let at = ed.read_with(cx, |v, _| {
            let table = &v.doc.body[0]["board"]["elements"][0];
            v.check_canvas_screen(world_point(table, p(75. + col as f32 * 90., 71.)))
        });
        click(h, cx, at.x.into(), at.y.into());
    };
    let type_text = |cx: &mut AsyncApp, text: &str| {
        h.update(cx, |_, w, cx| {
            let input = ed.read(cx).widget_input().unwrap();
            input.update(cx, |field, cx| {
                assert!(field.focus_handle(cx).is_focused(w));
                field.replace_text_in_range(None, text, w, cx);
            });
        })
        .unwrap();
        draw(h, cx);
    };
    let check = |cx: &mut AsyncApp, marked: &str| {
        let at = marked.find('|').unwrap();
        ed.read_with(cx, |v, cx| {
            let input = v.widget_input().unwrap();
            let field = input.read(cx);
            assert_eq!(field.as_str(), marked.replace('|', ""));
            assert_eq!(field.selection_bytes(), at..at, "{marked}");
        });
    };
    let validate = |cx: &mut AsyncApp| {
        let table = data(cx);
        assert_eq!(table["cells"]["C1"], "=SUM(ROUND(ABS(A1+B1);2);3)");
        assert_eq!(
            videron_map::legacy_table::parse(&table)
                .unwrap()
                .cell(0, 2)
                .number,
            Some(7.25)
        );
    };
    if stage.starts_with("sheet-formula-reopen-") {
        validate(cx);
        return;
    }
    let initial = data(cx);
    hit(cx, 0);
    press(h, cx, "shift-f3");
    press(h, cx, "end");
    filter_snapshot(h, cx, stage);
    press(h, cx, "tab");
    check(cx, "=ROUND(1.25|)");
    type_text(cx, ")");
    check(cx, "=ROUND(1.25)|");
    press(h, cx, "ctrl-z");
    assert_eq!(data(cx), initial, "skipping ')' adds no undo step");
    press(h, cx, "shift-f3");
    press(h, cx, "end");
    press(h, cx, "home");
    press(h, cx, "enter");
    check(cx, "=SUM(1.25|)");
    press(h, cx, "ctrl-z");
    press(h, cx, "escape");
    assert_eq!(data(cx), initial);

    hit(cx, 3);
    click_filter(h, cx, "sheet-functions");
    click_filter(h, cx, "sheet-fn-COUNT");
    check(cx, "=COUNT(\"Чек \"\"№\"\"\r\nстрока\"|)");
    press(h, cx, "ctrl-z");
    press(h, cx, "escape");
    assert_eq!(data(cx), initial);

    hit(cx, 1);
    type_text(cx, "=с");
    press(h, cx, "down");
    press(h, cx, "enter");
    check(cx, "=СРЗНАЧ(|)");
    press(h, cx, "ctrl-z");
    check(cx, "=с|");
    press(h, cx, "escape");
    check(cx, "=с|");
    press(h, cx, "escape");
    assert_eq!(data(cx), initial);

    // Literal text cannot intercept Tab, even with an unfinished quote.
    hit(cx, 2);
    type_text(cx, "=\"100\"\"+с");
    press(h, cx, "tab");
    assert_eq!(data(cx)["cells"]["C1"], "=\"100\"\"+с");
    press(h, cx, "ctrl-z");
    assert_eq!(data(cx), initial);
    hit(cx, 2);
    press(h, cx, "enter");
    check(cx, "=A1+B1|");
    press(h, cx, "ctrl-a");
    type_text(cx, "=SUM(ROUND(A1+B1;2);3)");
    h.update(cx, |_, w, cx| {
        let input = ed.read(cx).widget_input().unwrap();
        input.update(cx, |field, cx| field.set_selected_text_range(11..16, w, cx));
    })
    .unwrap();
    draw(h, cx);
    click_filter(h, cx, "sheet-functions");
    click_filter(h, cx, "sheet-fn-ABS");
    check(cx, "=SUM(ROUND(ABS(A1+B1|);2);3)");
    press(h, cx, "ctrl-z");
    assert_eq!(data(cx)["cells"]["C1"], "=SUM(ROUND(A1+B1;2);3)");
    press(h, cx, "ctrl-y");
    type_text(cx, ")");
    check(cx, "=SUM(ROUND(ABS(A1+B1)|;2);3)");
    filter_snapshot(h, cx, &format!("{stage}-round"));
    press(h, cx, "escape");
    check(cx, "=SUM(ROUND(ABS(A1+B1)|;2);3)");
    press(h, cx, "enter");
    validate(cx);
    press(h, cx, "ctrl-z");
    assert_eq!(data(cx), initial, "one document edit for the whole formula");
    press(h, cx, "ctrl-y");
    validate(cx);
    wait_for(h, cx, "save formula catalog edit", |v| v.io.auto.saved()).await;
}
