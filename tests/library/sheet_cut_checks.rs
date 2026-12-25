// Included in the screenshots binary. Only the clipboard storage is private
// to this editor. Selection and shortcuts go through the GPUI window.
async fn sheet_cut_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::{
        canvas_model::world_point,
        legacy_content::{Block, Kind},
    };

    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "album");
    let editor = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    editor.update(cx, |ed, _| {
        ed.check_board_clipboard(Rc::new(RefCell::new(String::new())));
    });
    let at = |cx: &mut AsyncApp, id: &str, local| {
        editor.read_with(cx, |ed, _| {
            let items = ed.doc.body[0]["board"]["elements"].as_array().unwrap();
            let item = items.iter().find(|e| e["id"] == id).unwrap();
            ed.check_canvas_screen(world_point(item, local))
        })
    };
    // Read the same drawing the editor paints, including its calculated
    // cells and chart projection. Pasting changes the stacking order.
    let check = |cx: &mut AsyncApp, cut: bool| {
        editor.read_with(cx, |ed, _| {
            let items = ed.doc.body[0]["board"]["elements"].as_array().unwrap();
            let index = |id: &str| items.iter().position(|e| e["id"] == id).unwrap();
            let Block::Drawing(drawing) = &ed.canvas_page().unwrap().document.blocks[0] else {
                panic!("expected canvas");
            };
            let cost = index("cost");
            let Kind::Table(table) = &drawing.items[cost].kind else {
                panic!("expected dependent table");
            };
            let chart = index("chart");
            assert_eq!(items[chart]["tableId"], "print");
            let Kind::Chart(chart) = &drawing.items[chart].kind else {
                panic!("expected linked chart");
            };
            if cut {
                assert_eq!(items.len(), 2);
                assert!(!items.iter().any(|e| e["id"] == "print"));
                assert_eq!(table.cell(1, 2).text, "#REF!");
                assert_eq!(chart.message, Some("Исходная таблица удалена"));
            } else {
                assert_eq!(items[index("print")]["name"], "Тираж");
                assert_eq!(items[cost]["cells"]["C2"], "='Тираж'::C2*B2");
                assert_eq!(table.cell(1, 2).number, Some(20.));
                assert_eq!(chart.message, None);
                assert_eq!(chart.series[0].1, [Some(3.), Some(7.), Some(10.)]);
            }
        });
    };
    check(cx, false);
    if !stage.starts_with("sheet-cut-reopen-") {
        // The title strip selects the object. A cell would cut only its value.
        let title = at(cx, "print", p(150., 16.));
        click(h, cx, title.x.into(), title.y.into());
        press(h, cx, "ctrl-x");
        check(cx, true);
        press(h, cx, "ctrl-v");
        check(cx, false);
        let moved = editor_doc(h, cx);
        press(h, cx, "ctrl-v");
        check(cx, false);
        let repeated = editor_doc(h, cx);
        let items = repeated[0]["board"]["elements"].as_array().unwrap();
        assert_eq!(items.len(), 4);
        let duplicate = items
            .iter()
            .find(|e| e["id"] != "print" && e["id"] != "cost" && e["id"] != "chart")
            .expect("second paste needs its own ID");
        assert!(duplicate["id"].as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(duplicate["type"], "table");
        assert_eq!(duplicate["name"], "Тираж 2");
        assert_eq!(duplicate["cells"]["C2"], "=SUM(A2,B2)");
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), moved, "undo only the copy");
        check(cx, false);
        wait_for(h, cx, "save moved sheet", |v| v.io.auto.saved()).await;
    }

    // Hover the sum in the third bar, including in the fresh process.
    let position = at(cx, "chart", p(305., 115.));
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            )
        })
        .unwrap();
    draw(h, cx);
    let hint = editor.read_with(cx, |ed, _| ed.chart_info());
    assert_eq!(hint.as_ref().map(|t| t.2.as_str()), Some("10"), "{stage}");
    filter_snapshot(h, cx, stage);
}
