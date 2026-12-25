// Real keyboard, pointer and GPUI toolbar dispatch. Clipboard ownership stays
// with this editor, so test data never replaces the desktop clipboard.
async fn sheet_transfer_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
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
    let clip = Rc::new(RefCell::new(None));
    ed.update(cx, |v, _| v.check_sheet_clipboard(clip.clone()));
    let data = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"]["elements"][0].clone();
    let at = |cx: &mut AsyncApp, c: usize, r: usize| {
        draw(h, cx);
        ed.read_with(cx, |v, _| {
            let obj = &v.doc.body[0]["board"]["elements"][0];
            v.check_canvas_screen(world_point(
                obj,
                p(
                    75. + c as f32 * 90.,
                    if r == 0 {
                        44.
                    } else {
                        71. + (r - 1) as f32 * 28.
                    },
                ),
            ))
        })
    };
    let hit = |cx: &mut AsyncApp, c, r| {
        let q = at(cx, c, r);
        click(h, cx, q.x.into(), q.y.into());
    };
    let selection = |cx: &mut AsyncApp, rows: Vec<usize>, cols: Vec<usize>| {
        assert_eq!(
            ed.read_with(cx, |v, _| v.check_sheet_selection()),
            Some((0, rows, cols))
        );
    };
    let columns = |cx: &mut AsyncApp| {
        hit(cx, 0, 0);
        let position = at(cx, 2, 0);
        let button = MouseButton::Left;
        let modifiers = Modifiers {
            control: true,
            ..Default::default()
        };
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        modifiers,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        modifiers,
                        button,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        modifiers,
                        button,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
        draw(h, cx);
        selection(cx, (0..8).collect(), vec![0, 2]);
    };
    let validate = |cx: &mut AsyncApp| {
        let item = data(cx);
        assert_eq!(item["cells"]["B2"], "=A2+$A$1");
        assert_eq!(item["cells"]["B3"], "=A3+$A$1");
        assert_eq!(item["cells"]["C1"], "Цена\r\nза пару!");
        assert_eq!(item["cells"]["A9"], "=SUM(A1:A8;C1:C8)");
        let parsed = videron_map::legacy_table::parse_all(&[item]);
        let table = parsed[0].as_ref().unwrap();
        assert_eq!(table.cell(2, 1).number, Some(12.));
        assert_eq!(table.cell(8, 0).number, Some(45.));
    };
    if stage.starts_with("sheet-transfer-reopen-") {
        validate(cx);
        filter_snapshot(h, cx, stage);
        return;
    }
    let initial = data(cx);
    hit(cx, 0, 1);
    for row in [2, 5, 7] {
        press(h, cx, "ctrl-down");
        selection(cx, vec![row], vec![0]);
    }
    press(h, cx, "ctrl-shift-up");
    selection(cx, vec![5, 6, 7], vec![0]);
    hit(cx, 0, 1);
    press(h, cx, "shift-down");
    selection(cx, vec![0, 1], vec![0]);
    click_filter(h, cx, "sheet-average");
    assert_eq!(data(cx)["cells"]["A4"], "=AVERAGE(A1:A2)");
    assert_eq!(data(cx)["cells"]["A3"], "9");
    press(h, cx, "ctrl-z");
    assert_eq!(data(cx), initial);
    hit(cx, 2, 1);
    press(h, cx, "f2");
    h.update(cx, |_, w, cx| {
        let input = ed.read(cx).widget_input().unwrap();
        input.update(cx, |f, cx| f.replace_text_in_range(None, "!", w, cx));
    })
    .unwrap();
    press(h, cx, "enter");
    assert_eq!(data(cx)["cells"]["C1"], "Цена\r\nза пару!");
    press(h, cx, "ctrl-z");
    assert_eq!(data(cx), initial);
    press(h, cx, "ctrl-y");
    hit(cx, 1, 1);
    press(h, cx, "ctrl-c");
    assert_eq!(clip.borrow().as_ref().unwrap().text().as_deref(), Some("6"));
    hit(cx, 1, 2);
    press(h, cx, "shift-down");
    press(h, cx, "ctrl-v");
    selection(cx, vec![1, 2], vec![1]);
    let filled = data(cx);
    assert_eq!(filled["cells"]["B3"], "=A3+$A$1");
    columns(cx);
    press(h, cx, "ctrl-v");
    assert_eq!(
        data(cx),
        filled,
        "non-contiguous paste must not clobber the intervening column"
    );
    columns(cx);
    press(h, cx, "ctrl-x");
    let cut = data(cx);
    assert_eq!(cut["cells"]["B2"], "=A2+$A$1");
    assert_ne!(cut["cells"]["A1"], "3");
    press(h, cx, "ctrl-z");
    assert_eq!(data(cx), filled);
    selection(cx, (0..8).collect(), vec![0, 2]);
    filter_snapshot(h, cx, stage);
    click_filter(h, cx, "sheet-sum");
    validate(cx);
    press(h, cx, "ctrl-z");
    assert_eq!(data(cx), filled);
    press(h, cx, "ctrl-y");
    validate(cx);
    wait_for(h, cx, "save sheet totals", |v| v.io.auto.saved()).await;
}
