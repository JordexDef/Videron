// Called from the isolated (screenshots) native canvas smoke test.
async fn board_sheets(h: WindowRef, cx: &mut AsyncApp) {
    fn at(h: WindowRef, cx: &mut AsyncApp, x: f32, y: f32) -> (f32, f32) {
        draw(h, cx);
        h.update(cx, |v, _, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            let center = ed.check_surface().center();
            (
                f32::from(center.x) - 225. + x,
                f32::from(center.y) - 120. + y,
            )
        })
        .unwrap()
    }
    fn enter(h: WindowRef, cx: &mut AsyncApp, value: &str) {
        h.update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            let input = ed.widget_input().expect("board formula bar active");
            input.update(cx, |field, cx| {
                assert!(field.focus_handle(cx).is_focused(w), "sheet keyboard focus");
                field.replace_text_in_range(None, value, w, cx);
            });
        })
        .unwrap();
        draw(h, cx);
    }
    press(h, cx, "s");
    let (x, y) = at(h, cx, 0., 0.);
    click(h, cx, x, y);
    enter(h, cx, "12");
    press(h, cx, "tab");
    enter(h, cx, "8");
    press(h, cx, "tab");
    enter(h, cx, "=s");
    press(h, cx, "tab");
    let (x, y) = at(h, cx, 82., 71.);
    click(h, cx, x, y);
    let (x, y) = at(h, cx, 187., 71.);
    click(h, cx, x, y);
    let saved = editor_doc(h, cx);
    let t = &saved[0]["board"]["elements"][0];
    assert_eq!(t["cells"]["A1"], "12");
    assert_eq!(t["cells"]["B1"], "8");
    assert_eq!(t["cells"]["C1"], "=SUM(A1,B1)");
    assert_eq!(
        videron_map::legacy_table::parse(t).unwrap().cell(0, 2).text,
        "20"
    );
    capture(h, cx, "canvas-table").await;
    press(h, cx, "enter");
    let a = at(h, cx, 82., 71.);
    let b = at(h, cx, 187., 71.);
    click(h, cx, a.0, a.1);
    press(h, cx, "f2");
    enter(h, cx, "3");
    assert_eq!(
        editor_doc(h, cx)[0]["board"]["elements"][0]["cells"]["A1"],
        "123"
    );
    press(h, cx, "escape");
    assert_eq!(
        editor_doc(h, cx),
        saved,
        "Esc rolls back just the edited cell"
    );
    press(h, cx, "escape");
    drag(h, cx, a, b);
    press(h, cx, "delete");
    let after = editor_doc(h, cx);
    let cells = &after[0]["board"]["elements"][0]["cells"];
    assert_eq!(
        cells.as_object().unwrap().len(),
        1,
        "Delete clears only the dragged range"
    );
    assert_eq!(cells["C1"], "=SUM(A1,B1)");
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx),
        saved,
        "single undo restores the entire range"
    );
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), after);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), saved);
    h.update(cx, |v, w, cx| {
        v.editors.current.as_ref().unwrap().update(cx, |ed, cx| {
            ed.edit_canvas_cell(0, crate::p(82., 71.), w, cx);
            ed.drag_canvas_cell(crate::p(292., 71.), cx);
            ed.end_canvas_cell(w.modifiers(), w, cx);
        })
    })
    .unwrap();
    capture(h, cx, "canvas-range").await;
    h.update(cx, |v, w, cx| {
        v.editors
            .current
            .as_ref()
            .unwrap()
            .update(cx, |ed, cx| ed.make_chart(true, w, cx));
    })
    .unwrap();
    let chart_doc = editor_doc(h, cx);
    let linked = &chart_doc[0]["board"]["elements"][1];
    assert_eq!(linked["type"], "chart");
    assert_eq!(linked["chartType"], "bar");
    assert_eq!(linked["range"], "A1:C1");
    assert_eq!(linked["tableId"], t["id"]);
    capture(h, cx, "canvas-chart").await;
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx),
        saved,
        "single undo removes only the linked chart"
    );
    let (x, y) = at(h, cx, -48., -45.);
    click(h, cx, x, y);
}
