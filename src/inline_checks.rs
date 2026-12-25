// Exercise the normal note UI. The parent stays mounted throughout the
// drawing session and owns the only record that should reach the library.
async fn inline_drawing(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let dark = stage == "inline-dark";
    h.update(cx, |v, w, cx| {
        v.dark = Some(dark);
        v.act(Action::Browse(Browse::Note(0, 0)), w, cx);
    })
    .unwrap();
    wait_for(h, cx, "open illustrated note", |v| v.preview.is_some()).await;
    let before = editor_doc(h, cx);
    let row = 1;
    let mut button = None;
    for _ in 0..200 {
        draw(h, cx);
        button = h
            .update(cx, |v, _, cx| {
                let ed = v.editors.current.as_ref().unwrap().read(cx);
                ed.expand_point(row).map(|p| (p, ed.doc.revision()))
            })
            .unwrap();
        if button.is_some() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    let (expand, revision) = button.expect("expand button after drawing decoded");
    click(h, cx, expand.x.into(), expand.y.into());
    let center = h
        .update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            let canvas = ed.expanded_board().expect("expand inline drawing");
            let board = canvas.read(cx);
            assert!(board.focus.is_focused(w));
            if stage == "inline-legacy" {
                assert_eq!(board.doc.body[0]["board"]["elements"][0]["type"], "pen");
                assert_eq!(ed.doc.body, before);
            } else {
                assert_eq!(board.doc.body[0]["board"], before[row]["board"]);
            }
            board.check_surface().center()
        })
        .unwrap();
    let check_return = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().expect("return to note").read(cx);
            assert!(ed.expanded_board().is_none());
            assert!(ed.focus.is_focused(w));
            ed.doc.revision()
        })
        .unwrap()
    };
    if stage == "inline-reopen" {
        press(h, cx, "escape");
        assert_eq!(
            check_return(cx),
            revision,
            "viewing must not create an edit"
        );
        assert_eq!(editor_doc(h, cx), before);
        capture(h, cx, "canvas-inline-note").await;
        return;
    }

    if stage != "inline-legacy" {
        // Ctrl+H targets the expanded drawing. The first Esc only dismisses
        // search. Undo must propagate through to the owning note as well.
        press(h, cx, "ctrl-h");
        for (i, text) in ["идея", "Эскиз"].into_iter().enumerate() {
            if i == 1 {
                press(h, cx, "tab");
            }
            h.update(cx, |v, w, cx| {
                let ed = v.editors.current.as_ref().unwrap().read(cx);
                let child = ed.expanded_board().unwrap();
                let (fields, _, _) = child.read(cx).check_canvas_find().unwrap();
                fields[i].update(cx, |field, cx| {
                    assert!(field.focus_handle(cx).is_focused(w));
                    field.replace_text_in_range(None, text, w, cx);
                });
            })
            .unwrap();
            draw(h, cx);
        }
        press(h, cx, "enter");
        assert_eq!(
            editor_doc(h, cx)[row]["board"]["elements"][0]["label"],
            "Эскиз"
        );
        press(h, cx, "escape");
        press(h, cx, "ctrl-z");
        assert_eq!(
            editor_doc(h, cx),
            before,
            "undo after closing search in drawing"
        );
    }

    // Fit centres the existing elements. Draw to the right of the original
    // rectangle on the first launch, then left of the whole cluster on restart.
    let at = |x: f32, y: f32| (f32::from(center.x) + x, f32::from(center.y) + y);
    if stage != "inline-legacy" {
        // A two-finger gesture must not commit the first touch as a stroke
        // or a new table. The nested canvas, not the map, owns the camera.
        let send = |cx: &mut AsyncApp, id, phase, x, y, pressure| {
            crate::pen_input::inject(h, cx, id, phase, at(x, y), pressure);
            draw(h, cx);
        };
        let project = |cx: &mut AsyncApp| {
            h.update(cx, |v, _, cx| {
                let parent = v.editors.current.as_ref().unwrap().read(cx);
                let child = parent.expanded_board().unwrap();
                let screen = child
                    .read(cx)
                    .check_canvas_screen(videron_map::p(330., 112.));
                crate::draw::pos(screen - center)
            })
            .unwrap()
        };
        for tool in ["p", "s"] {
            press(h, cx, tool);
            let before_pinch = project(cx);
            send(cx, 41, "down", -42., 0., None);
            send(cx, 41, "move", -20., 0., None);
            send(cx, 42, "down", 20., 0., None);
            send(cx, 42, "move", 60., 0., None);
            let after_pinch = project(cx);
            assert!(
                (after_pinch - before_pinch * 2. - videron_map::p(20., 0.)).norm2() < 0.01,
                "expanded canvas follows midpoint and zoom"
            );
            send(cx, 42, "up", 60., 0., None);
            send(cx, 41, "move", -35., 0., None);
            send(cx, 41, "up", -35., 0., None);
            assert_eq!(editor_doc(h, cx), before, "pinching must not edit the note");
            press(h, cx, "f");
        }

        press(h, cx, "p");
        send(cx, 45, "down", -126., 118., Some(0.125));
        send(cx, 45, "move", -84., 84., Some(0.25));
        send(cx, 45, "move", -42., 100., Some(0.5));
        send(cx, 45, "move", 0., 132., Some(0.75));
        send(cx, 45, "move", 42., 122., Some(1.));
        send(cx, 45, "move", 84., 86., Some(0.25));
        assert_eq!(editor_doc(h, cx), before, "live stroke stays transient");
        send(cx, 45, "up", 126., 96., Some(0.));
        let with_pen = editor_doc(h, cx);
        let pen = with_pen[row]["board"]["elements"]
            .as_array()
            .unwrap()
            .last()
            .unwrap();
        assert_eq!(pen["type"], "pen");
        assert_eq!(
            pen["pressures"],
            serde_json::json!([0.125, 0.25, 0.5, 0.75, 1.0, 0.25, 0.25])
        );
        assert_eq!(pen["points"].as_array().unwrap().len(), 7);
        if !dark {
            capture(h, cx, "canvas-inline-pressure").await;
        }
        press(h, cx, "ctrl-z");
        assert_eq!(
            editor_doc(h, cx),
            before,
            "one undo for all pressure samples"
        );
        press(h, cx, "ctrl-y");
        assert_eq!(editor_doc(h, cx), with_pen);
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), before);
    }
    let (key, shape, x) = if dark {
        ("o", "ellipse", -260.)
    } else {
        ("d", "diamond", 176.)
    };
    press(h, cx, key);
    drag(h, cx, at(x - 48., -44.), at(x + 48., 44.));
    let with_shape = editor_doc(h, cx);
    if stage == "inline-legacy" {
        assert_eq!(with_shape[row]["board"]["elements"][1]["type"], shape);
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), before);
        press(h, cx, "ctrl-y");
        assert_eq!(editor_doc(h, cx), with_shape);
        let back = h
            .update(cx, |v, w, _| (v.sidebar(w) + 42., v.tab_height() + 29.))
            .unwrap();
        click(h, cx, back.0, back.1);
        check_return(cx);
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), before);
        wait_for(h, cx, "old strokes restored", |v| v.io.auto.saved()).await;
        return;
    }
    let index = before[row]["board"]["elements"].as_array().unwrap().len();
    assert_eq!(with_shape[row]["board"]["elements"][index]["type"], shape);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before, "undo one canvas gesture");
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), with_shape);

    if dark {
        press(h, cx, "s");
        let (x, y) = at(-225., 115.);
        click(h, cx, x, y);
        h.update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            let canvas = ed.expanded_board().unwrap();
            let input = canvas.read(cx).widget_input().expect("active table cell");
            input.update(cx, |field, cx| {
                assert!(field.focus_handle(cx).is_focused(w));
                field.replace_text_in_range(None, "12", w, cx);
            });
        })
        .unwrap();
        press(h, cx, "enter");
        capture(h, cx, "canvas-inline-table").await;
    } else {
        press(h, cx, "t");
        drag(h, cx, at(-62., 64.), at(222., 144.));
        h.update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            let canvas = ed.expanded_board().unwrap();
            let input = canvas.read(cx).check_caption().expect("active plain caption");
            input.update(cx, |field, cx| {
                assert!(field.focus_handle(cx).is_focused(w));
                field.replace_text_in_range(None, "Подготовить макет", w, cx);
            });
        })
        .unwrap();
        press(h, cx, "escape");
        capture(h, cx, "canvas-inline").await;
    }

    // Verify the file itself before pressing Back. Closing the drawing must
    // not be required for autosave, even while the formula bar has focus.
    let after = editor_doc(h, cx);
    let added = &after[row]["board"]["elements"][index + 1];
    if dark {
        assert_eq!(added["cells"]["A1"], "12");
    } else {
        assert_eq!(added["text"], "Подготовить макет");
        assert!(added["body"].is_null());
    }
    wait_for(h, cx, "save expanded drawing", |v| v.io.auto.saved()).await;
    let (path, x, y) = h
        .update(cx, |v, w, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            assert!(ed.expanded_board().is_some());
            (
                v.io.store.as_ref().unwrap().path().to_owned(),
                v.sidebar(w) + 42.,
                v.tab_height() + 29.,
            )
        })
        .unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        saved["spaces"]["personal"]["notes"][0]["body"]
            .as_array()
            .unwrap(),
        &after
    );
    click(h, cx, x, y);
    check_return(cx);
    assert_eq!(editor_doc(h, cx), after);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before, "undo the full drawing session");
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), after);
    wait_for(h, cx, "save restored drawing", |v| v.io.auto.saved()).await;
}
