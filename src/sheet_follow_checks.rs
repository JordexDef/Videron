// Real pointer events exercise rotated chart markers, bars, formula input
// and edge scrolling on a large canvas table, without writing the user's data.
async fn sheet_follow_checks(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use videron_map::canvas_model::world_point;
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "album");
    let editor = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    let center = |cx: &mut AsyncApp, x, y| {
        editor.update(cx, |ed, cx| {
            ed.check_sheet_camera(p(x, y));
            cx.notify();
        });
        draw(h, cx);
    };
    let at = |cx: &mut AsyncApp, i: usize, x, y| {
        let pos = editor.read_with(cx, |ed, _| {
            let item = &ed.doc.body[0]["board"]["elements"][i];
            ed.check_canvas_screen(world_point(item, p(x, y)))
        });
        pos
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let button = MouseButton::Left;
    let hover = |cx: &mut AsyncApp, position| {
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
        );
    };
    center(cx, 406., -190.);
    for _ in 0..60 {
        if editor.read_with(cx, |ed, _| ed.canvas_page().is_some()) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        draw(h, cx);
    }
    draw(h, cx);
    for (i, x, y, name, expected) in [(1, 105., 241., "line", "-2"), (2, 305., 85., "bars", "2")] {
        let target = at(cx, i, x, y);
        hover(cx, target);
        let info = editor.read_with(cx, |ed, _| ed.chart_info());
        assert_eq!(
            info.as_ref().map(|t| t.2.as_str()),
            Some(expected),
            "{name} {target:?}"
        );
        filter_snapshot(h, cx, &format!("sheet-{name}-{theme}"));
        let away = at(cx, i, 22., 18.);
        hover(cx, away);
        assert!(editor.read_with(cx, |ed, _| ed.chart_info().is_none()));
    }
    let before = editor_doc(h, cx);
    center(cx, 380., 176.);
    for (source, expected) in [("=ABS(-7)", "=ABS(A1)"), ("=ROUND(7,2)", "=ROUND(7,A1)")] {
        let home = at(cx, 0, 345., 71.);
        click(h, cx, home.x.into(), home.y.into());
        h.update(cx, |_, w, cx| {
            let input = editor.read(cx).widget_input().unwrap();
            input.update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..usize::MAX), source, w, cx);
                let end = source.len() - 1;
                field.set_selected_text_range(end..end, w, cx);
            });
        })
        .unwrap();
        draw(h, cx);
        let other = at(cx, 0, 75., 71.);
        click(h, cx, other.x.into(), other.y.into());
        assert_eq!(
            editor_doc(h, cx)[0]["board"]["elements"][0]["cells"]["D1"],
            expected
        );
        press(h, cx, "enter");
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), before);
    }
    center(cx, 670., 490.);
    let (a, b) = editor.read_with(cx, |ed, _| {
        let bounds = ed.check_surface();
        (
            bounds.center(),
            // The zoom controls occlude this corner. A range drag must
            // still reach the edge instead of stopping above the controls.
            bounds.bottom_right() - point(px(18.), px(32.)),
        )
    });
    hover(cx, a);
    send(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            position: a,
            button,
            click_count: 1,
            ..Default::default()
        }),
    );
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: b,
            pressed_button: Some(button),
            ..Default::default()
        }),
    );
    let camera = |cx: &mut AsyncApp| editor.read_with(cx, |ed, _| ed.canvas_position().unwrap());
    let start = camera(cx);
    let edge = editor.read_with(cx, |ed, _| ed.check_sheet_edge());
    assert!(edge.is_some(), "no edge gesture {a:?} to {b:?}");
    for _ in 0..60 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        let here = camera(cx);
        if here[0] > start[0] + 22. && here[1] > start[1] + 22. {
            break;
        }
    }
    let end = camera(cx);
    assert!(
        end[0] > start[0] + 22. && end[1] > start[1] + 22.,
        "sheet did not pan {start:?} → {end:?}"
    );
    filter_snapshot(h, cx, &format!("sheet-follow-{theme}"));
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            position: b,
            button,
            ..Default::default()
        }),
    );
    let stop = camera(cx);
    cx.background_executor()
        .timer(Duration::from_millis(105))
        .await;
    assert_eq!(camera(cx), stop, "release stops the camera");
    assert_eq!(editor_doc(h, cx), before);
    wait_for(h, cx, "undo scalar references", |v| v.io.auto.saved()).await;
}
