// Real GPUI gestures on a disposable mixed-media board. Neither the cell editor
// nor the rich-text editor is opened by calling an internal editing command.
async fn board_rotation(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::canvas_model as cm;
    const ANGLES: [f32; 4] = [-18., 12., -16., 9.];

    active(h, cx, "Личное").await;
    h.update(cx, |v, w, cx| {
        v.dark = Some(stage == "rotation-dark");
        v.act(Action::Browse(Browse::Note(0, 0)), w, cx);
    })
    .unwrap();
    wait_for(h, cx, "open rotation board", |v| v.preview.is_some()).await;
    let snapshot = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"].clone();
    let initial = snapshot(cx);
    let (lo, hi) = cm::bounds(&initial, &[0, 1, 2, 3]).unwrap();
    // Fit leaves the four items at 100%. The formula bar can shift the
    // viewport center, so read it again before each interaction.
    let screen = |cx: &mut AsyncApp, q: Pos| {
        let center = h
            .update(cx, |v, _, cx| {
                v.editors
                    .current
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .check_surface()
                    .center()
            })
            .unwrap();
        let at = pos(center) + q - (lo + hi) * 0.5;
        (at.x, at.y)
    };
    let ready = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            ed.canvas_page()
                .is_some_and(|page| page.images.iter().any(Option::is_some))
                && ed.check_boxes().len() == 1
        })
        .unwrap()
    };
    draw(h, cx);
    for _ in 0..250 {
        if ready(cx) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(12))
            .await;
        draw(h, cx);
    }
    assert!(ready(cx), "canvas PNG and task box failed to load");

    let verify_angles = |b: &serde_json::Value| {
        for (i, expected) in ANGLES.into_iter().enumerate() {
            let item = &b["elements"][i];
            let angle = item["angle"].as_f64().unwrap() as f32;
            assert!(
                (angle - expected).abs() < 0.1,
                "{}: expected {expected}°, got {angle}°",
                item["type"]
            );
        }
    };
    if stage == "rotation-reopen" {
        verify_angles(&initial);
        assert_eq!(initial["elements"][1]["body"][0]["taskState"], "done");
        assert_eq!(initial["elements"][2]["cells"]["C2"], "18");
    } else {
        for (i, degrees) in ANGLES.into_iter().enumerate() {
            let before = snapshot(cx);
            let e = &before["elements"][i];
            let c = p(
                e["w"].as_f64().unwrap() as f32,
                e["h"].as_f64().unwrap() as f32,
            ) * 0.5;
            // Grab the title of the sheet instead of opening a cell.
            let grip = if i == 2 { p(c.x, 16.) } else { c };
            let (x, y) = screen(cx, cm::world_point(e, grip));
            click(h, cx, x, y);
            let (s, cos) = degrees.to_radians().sin_cos();
            let start = screen(cx, cm::world_point(e, p(c.x, -25.)));
            let end = screen(cx, cm::world_point(e, c) + p(s, -cos) * (c.y + 25.));
            drag(h, cx, start, end);
            let after = snapshot(cx);
            let angle = after["elements"][i]["angle"].as_f64().unwrap() as f32;
            assert!(
                (angle - degrees).abs() < 0.1,
                "rotation handle on {}: {angle}°",
                e["type"]
            );
            press(h, cx, "ctrl-z");
            assert_eq!(snapshot(cx), before, "undo rotation as a single gesture");
            press(h, cx, "ctrl-y");
            assert_eq!(
                snapshot(cx),
                after,
                "redo rotation without changing other items"
            );
        }
        let rotated = snapshot(cx);
        let image = &rotated["elements"][0];
        let (x, y) = screen(cx, cm::world_point(image, p(123., 72.)));
        click(h, cx, x, y);
        let corners = cm::corners(image);
        let from = screen(cx, corners[2]);
        let to = screen(cx, corners[2] + (corners[2] - corners[0]) * 0.1);
        drag(h, cx, from, to);
        let resized = snapshot(cx);
        let result = cm::corners(&resized["elements"][0]);
        assert!(
            (result[0] - corners[0]).norm2() < 0.01,
            "opposite rotated corner moved"
        );
        assert!(
            (result[2] - corners[2]).norm2() > 400.,
            "image resize missed"
        );
        press(h, cx, "ctrl-z");
        assert_eq!(snapshot(cx), rotated);

        // At +12° this checkbox is above the unrotated frame.
        let text = &rotated["elements"][1];
        let (x, y) = screen(cx, cm::world_point(text, p(17.5, 10. + 16. * 1.42 * 0.5)));
        click(h, cx, x, y);
        assert_eq!(snapshot(cx)["elements"][1]["body"][0]["taskState"], "done");
        press(h, cx, "ctrl-z");
        assert_eq!(snapshot(cx), rotated);
        press(h, cx, "ctrl-y");

        // A click in the middle must not just jump to the end of the row.
        let (x, y) = screen(cx, cm::world_point(text, p(82., 50.)));
        click(h, cx, x, y);
        let current = |cx: &mut AsyncApp| {
            h.update(cx, |v, _, cx| {
                let editor = v.editors.current.as_ref().unwrap().read(cx);
                let child = editor.check_rich().unwrap();
                let doc = &child.read(cx).doc;
                assert_eq!(doc.caret, doc.anchor);
                doc.caret
            })
            .unwrap()
        };
        let caret = current(cx);
        assert_eq!(caret.row, 1);
        assert!(caret.byte > 0 && caret.byte < "Подготовить макет".len());
        press(h, cx, "escape");
        let (x, y) = screen(cx, cm::world_point(text, p(200., 50.)));
        let position = point(px(x), px(y));
        let button = MouseButton::Left;
        click(h, cx, x, y);
        for event in [
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                click_count: 2,
                ..Default::default()
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                click_count: 2,
                ..Default::default()
            }),
        ] {
            AnyWindowHandle::from(h)
                .update(cx, |_, w, cx| w.dispatch_event(event, cx))
                .unwrap();
            draw(h, cx);
        }
        let caret = current(cx);
        assert_eq!((caret.row, caret.byte), (1, "Подготовить макет".len()));
        h.update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            let child = ed.check_rich().expect("double click on rotated frame");
            child.update(cx, |field, cx| {
                assert!(field.focus.is_focused(w));
                field.replace_text_in_range(None, " к пятнице", w, cx);
            });
        })
        .unwrap();
        press(h, cx, "escape");
        assert!(
            snapshot(cx)["elements"][1]["body"]
                .to_string()
                .contains("Подготовить макет к пятнице")
        );

        // The rotated C2 center projects into row 1 of the original sheet.
        let table = &rotated["elements"][2];
        let cell = |cx: &mut AsyncApp, row: f32| {
            screen(cx, cm::world_point(table, p(315., 73. + 32. * row)))
        };
        let (x, y) = cell(cx, 1.);
        click(h, cx, x, y);
        h.update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            let input = ed
                .widget_input()
                .expect("rotated cell activates formula bar");
            input.update(cx, |field, cx| {
                assert!(field.focus_handle(cx).is_focused(w));
                field.replace_text_in_range(None, "18", w, cx);
            });
        })
        .unwrap();
        press(h, cx, "enter");
        let typed = snapshot(cx);
        assert_eq!(typed["elements"][2]["cells"]["C2"], "18");
        assert_eq!(typed["elements"][2]["cells"]["C1"], "36");
        let a = cell(cx, 0.);
        let b = cell(cx, 1.);
        drag(h, cx, a, b);
        if stage == "rotation-light" {
            // capture() records both themes and restores the current one.
            capture(h, cx, "canvas-rotation-range").await;
        }
        press(h, cx, "delete");
        let deleted = snapshot(cx);
        let cells = &deleted["elements"][2]["cells"];
        assert!(cells["C1"].is_null() && cells["C2"].is_null());
        assert_eq!(cells.as_object().unwrap().len(), 4);
        press(h, cx, "ctrl-z");
        assert_eq!(snapshot(cx), typed, "undo range delete");
        let a = cell(cx, 0.);
        let b = cell(cx, 1.);
        drag(h, cx, a, b);
        let handle = screen(cx, cm::world_point(table, p(372., 121.)));
        let last = cell(cx, 3.);
        drag(h, cx, handle, last);
        let filled = snapshot(cx);
        assert_eq!(
            filled["elements"][2]["cells"]["C3"], "0",
            "continue 36, 18 vertically"
        );
        assert_eq!(filled["elements"][2]["cells"]["C4"], "-18");
        press(h, cx, "ctrl-z");
        assert_eq!(snapshot(cx), typed, "undo autofill as one edit");
        let (x, y) = screen(cx, p(-280., 128.));
        click(h, cx, x, y);
        verify_angles(&snapshot(cx));
        if stage == "rotation-light" {
            capture(h, cx, "canvas-rotation").await;
        }
        wait_for(h, cx, "save rotated objects", |v| v.io.auto.saved()).await;
    }

    // Sample the blue sky outside the original image, also after a cold start.
    let q = cm::world_point(&snapshot(cx)["elements"][0], p(218., 14.));
    let (x, y) = screen(cx, q);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, _| {
            let viewport = w.viewport_size();
            let image = w.render_to_image().unwrap();
            let pixel = image
                .get_pixel(
                    (x * image.width() as f32 / f32::from(viewport.width)) as u32,
                    (y * image.height() as f32 / f32::from(viewport.height)) as u32,
                )
                .0;
            assert!(
                pixel[0] < 110 && pixel[1] > 110 && pixel[2] > 190,
                "missing rotated PNG corner in {stage}: {pixel:?}"
            );
        })
        .unwrap();
}
