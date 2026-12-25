// Real pointer events on a free canvas. Use local coordinates so the same
// gestures exercise projection, hit testing and resize on a rotated peer.
async fn sheet_gestures(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::canvas_model::world_point;
    active(h, cx, "Личное").await;
    h.update(cx, |v, w, cx| {
        v.dark = Some(stage == "sheets-dark");
        v.act(Action::Browse(Browse::Note(0, 0)), w, cx);
    })
    .unwrap();
    wait_for(h, cx, "open spreadsheet canvas", |v| v.preview.is_some()).await;
    let tables = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"]["elements"].clone();
    let check = |cx: &mut AsyncApp| {
        let all = tables(cx);
        assert_eq!(all[0]["cells"]["A3"], "Пн");
        assert_eq!(all[0]["cells"]["A4"], "Вт");
        assert_eq!(all[1]["rows"], 9);
        assert_eq!(all[1]["cols"], 4);
        assert_eq!(
            all[0]["cells"]["C1"],
            "=SUM('Таблица 2'::A1:B2,'Таблица 2'::C3)"
        );
        let data = videron_map::legacy_table::parse_all(all.as_array().unwrap());
        assert_eq!(data[0].as_ref().unwrap().cell(0, 2).text, "15");
    };
    if stage == "sheets-reopen" {
        check(cx);
        return;
    }
    let at = |cx: &mut AsyncApp, i: usize, x: f32, y: f32| {
        draw(h, cx);
        h.update(cx, |v, _, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            let el = &ed.doc.body[0]["board"]["elements"][i];
            let q = ed.check_canvas_screen(world_point(el, p(x, y)));
            (f32::from(q.x), f32::from(q.y))
        })
        .unwrap()
    };
    let hit = |cx: &mut AsyncApp, i, x, y| {
        let q = at(cx, i, x, y);
        click(h, cx, q.0, q.1);
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let button = MouseButton::Left;
    let hold = |cx: &mut AsyncApp, a: (f32, f32), b: (f32, f32)| {
        let position = point(px(a.0), px(a.1));
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
        );
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                click_count: 1,
                button,
                ..Default::default()
            }),
        );
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(b.0), px(b.1)),
                pressed_button: Some(button),
                ..Default::default()
            }),
        );
    };
    let release = |cx: &mut AsyncApp, b: (f32, f32), control: bool| {
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                position: point(px(b.0), px(b.1)),
                click_count: 1,
                button,
                modifiers: Modifiers {
                    control,
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
    };
    let original = tables(cx);
    let a = at(cx, 0, 75., 71.);
    let b = at(cx, 0, 75., 99.);
    let tip = at(cx, 0, 120., 113.);
    let end = at(cx, 0, 75., 155.);
    drag(h, cx, a, b);
    hold(cx, tip, end);
    assert_eq!(tables(cx), original, "preview is read-only");
    if stage == "sheets-light" {
        capture(h, cx, "canvas-sheet-series").await;
    }
    release(cx, end, true);
    let copy = tables(cx);
    assert_eq!(copy[0]["cells"]["A3"], "Сб");
    assert_eq!(copy[0]["cells"]["A4"], "Вс");
    press(h, cx, "ctrl-z");
    assert_eq!(tables(cx), original);
    drag(h, cx, a, b);
    drag(h, cx, tip, end);
    let filled = tables(cx);
    assert_eq!(filled[0]["cells"]["A3"], "Пн");
    assert_eq!(filled[0]["cells"]["A4"], "Вт");

    let far = at(cx, 0, 75., 267.);
    let start = at(cx, 0, 120., 169.);
    // The automatic fill after selecting A1:A4 must reach row eight.
    hold(cx, start, far);
    press(h, cx, "escape");
    release(cx, far, false);
    assert_eq!(tables(cx), filled, "escape must not extend or fill");
    let fourth = at(cx, 0, 75., 155.);
    drag(h, cx, a, fourth);
    drag(h, cx, start, far);
    let stretched = tables(cx);
    assert_eq!(stretched[0]["rows"], 8);
    assert_eq!(stretched[0]["cells"]["A8"], "Сб");
    press(h, cx, "ctrl-z");
    assert_eq!(tables(cx), filled, "one undo for extension and fill");
    let selected = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_sheet_selection()
                .unwrap()
        })
        .unwrap()
    };
    hit(cx, 1, 75., 71.);
    press(h, cx, "shift-space");
    press(h, cx, "shift-down");
    assert_eq!(selected(cx), (1, vec![0, 1], vec![0, 1, 2]));
    press(h, cx, "shift-up");
    assert_eq!(selected(cx), (1, vec![0], vec![0, 1, 2]));
    let toggle = |cx: &mut AsyncApp, x, y, platform| {
        let point = at(cx, 1, x, y);
        let mods = Modifiers {
            platform,
            control: !platform,
            ..Default::default()
        };
        drag_modified(h, cx, point, point, mods);
    };
    toggle(cx, 15., 127., false);
    assert_eq!(selected(cx), (1, vec![0, 2], vec![0, 1, 2]));
    toggle(cx, 15., 127., false);
    assert_eq!(selected(cx), (1, vec![0], vec![0, 1, 2]));
    press(h, cx, "shift-down");
    press(h, cx, "backspace");
    let cleared = tables(cx);
    assert_eq!(cleared[1]["rows"], 6);
    assert_eq!(cleared[1]["cells"], serde_json::json!({"C3":"5"}));
    press(h, cx, "ctrl-z");
    assert_eq!(tables(cx), filled);

    hit(cx, 1, 75., 71.);
    press(h, cx, "ctrl-space");
    press(h, cx, "shift-right");
    assert_eq!(selected(cx), (1, (0..6).collect::<Vec<_>>(), vec![0, 1]));
    press(h, cx, "shift-left");
    assert_eq!(selected(cx), (1, (0..6).collect::<Vec<_>>(), vec![0]));

    toggle(cx, 255., 45., true);
    assert_eq!(selected(cx), (1, (0..6).collect::<Vec<_>>(), vec![0, 2]));
    toggle(cx, 255., 45., true);
    assert_eq!(selected(cx), (1, (0..6).collect::<Vec<_>>(), vec![0]));

    // On the rotated table, hide both headers through the context menu.
    // Right-clicking either cell of A1:B2 must keep the original range.
    let menu = |cx: &mut AsyncApp, x, y| {
        let q = at(cx, 1, x, y);
        creation_pointer(h, cx, p(q.0, q.1), MouseButton::Right, 1);
    };
    menu(cx, 75., 71.);
    click_filter(h, cx, "sheet-act-7");
    menu(cx, 45., 71.);
    click_filter(h, cx, "sheet-act-8");
    let hidden = tables(cx);
    assert_eq!(hidden[1]["showRowNumbers"], false);
    assert_eq!(hidden[1]["showColumnLetters"], false);
    for (action, x, y) in [("sheet-act-10", 135., 75.), ("sheet-act-11", 45., 47.)] {
        let a = at(cx, 1, 45., 47.);
        let b = at(cx, 1, 135., 75.);
        drag(h, cx, a, b);
        menu(cx, x, y);
        assert_eq!(selected(cx), (1, vec![0, 1], vec![0, 1]));
        click_filter(h, cx, action);
        let reduced = tables(cx);
        if action == "sheet-act-10" {
            assert_eq!(reduced[1]["rows"], 4);
            assert_eq!(reduced[1]["cells"]["C1"], "5");
        } else {
            assert_eq!(reduced[1]["cols"], 1);
            assert_eq!(reduced[1]["cells"]["A3"], "5");
        }
        press(h, cx, "ctrl-z");
        assert_eq!(tables(cx), hidden);
    }
    press(h, cx, "ctrl-z");
    press(h, cx, "ctrl-z");
    assert_eq!(tables(cx), filled);
    hit(cx, 1, 75., 71.);
    let scale = (at(cx, 0, 100., 0.).0 - at(cx, 0, 0., 0.).0) / 100.;
    let start = at(cx, 1, 150., 225. + 16. / scale);
    let bottom = at(cx, 1, 150., 225. + 16. / scale + 84.);
    hold(cx, start, bottom);
    assert_eq!(tables(cx), filled);
    if stage == "sheets-light" {
        capture(h, cx, "canvas-sheet-growth").await;
    }
    press(h, cx, "escape");
    release(cx, bottom, false);
    assert_eq!(tables(cx), filled, "escape cancels preview");
    hit(cx, 1, 75., 71.);
    drag(h, cx, start, bottom);
    let taller = tables(cx);
    assert_eq!(taller[1]["rows"], 9);
    press(h, cx, "ctrl-z");
    assert_eq!(tables(cx), filled, "undo all three rows");
    press(h, cx, "ctrl-y");
    assert_eq!(tables(cx), taller);
    hit(cx, 1, 75., 71.);
    hit(cx, 1, 300. + 16. / scale, 154.5);
    let grown = tables(cx);
    assert_eq!(grown[1]["cols"], 4);
    let origin = |obj: &serde_json::Value| world_point(obj, p(0., 0.));
    assert!((origin(&grown[1]) - origin(&original[1])).norm2() < 0.001);
    hit(cx, 0, 255., 71.);
    h.update(cx, |v, w, cx| {
        let input = v
            .editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .widget_input()
            .unwrap();
        input.update(cx, |field, cx| {
            field.replace_text_in_range(None, "=s", w, cx)
        });
    })
    .unwrap();
    press(h, cx, "tab");
    let a = at(cx, 1, 75., 71.);
    let b = at(cx, 1, 165., 99.);
    drag(h, cx, a, b);
    hit(cx, 1, 255., 127.);
    check(cx);
    press(h, cx, "ctrl-z");
    assert_eq!(
        tables(cx)[0]["cells"]["C1"],
        "=SUM('Таблица 2'::A1:B2)",
        "undo only the last click before committing"
    );
    press(h, cx, "ctrl-y");
    check(cx);
    if stage == "sheets-light" {
        capture(h, cx, "canvas-sheet-references").await;
    }
    press(h, cx, "enter");
    press(h, cx, "ctrl-z");
    assert_eq!(
        tables(cx),
        grown,
        "one undo for formula and all picked cells"
    );
    press(h, cx, "ctrl-y");
    check(cx);
    wait_for(h, cx, "save linked sheets", |v| v.io.auto.saved()).await;
}
