// Exercise the shortcuts and actual text fields, not the search controller.
async fn board_find(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::canvas_model::world_point;

    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage == "find-dark");
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "canvas");
    let panel = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_canvas_find()
        })
        .unwrap()
    };
    let count = |cx: &mut AsyncApp| {
        let (_, active, total) = panel(cx).expect("canvas search panel");
        (active, total)
    };
    let type_field = |cx: &mut AsyncApp, index: usize, value: &str| {
        let fields = panel(cx).expect("canvas search fields").0;
        h.update(cx, |_, w, cx| {
            assert!(
                fields[index].read(cx).focus_handle(cx).is_focused(w),
                "field {index} not focused"
            );
            fields[index].update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..usize::MAX), value, w, cx);
            });
        })
        .unwrap();
        draw(h, cx);
    };
    let project = |cx: &mut AsyncApp, q: Pos| {
        h.update(cx, |v, _, cx| {
            let editor = v.editors.current.as_ref().unwrap().read(cx);
            editor.check_canvas_screen(q)
        })
        .unwrap()
    };
    let snapshot = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"].clone();
    let initial = snapshot(cx);
    let left = world_point(&initial["elements"][0], p(145., 68.));
    let cell = |y| world_point(&initial["elements"][2], p(142., y));
    let original = [project(cx, left), project(cx, cell(75.))];

    assert!(panel(cx).is_none());
    press(h, cx, "ctrl-f");
    if stage == "find-reopen" {
        type_field(cx, 0, "ОРИОН");
        assert_eq!(
            count(cx),
            (0, 4),
            "rebuild search from saved rich runs, label, cell and plain text"
        );
        type_field(cx, 0, "маяк");
        assert_eq!(count(cx), (0, 1), "only locked text remains");
        press(h, cx, "escape");
        assert_eq!(snapshot(cx), initial);
        for inline in [false, true] {
            canvas_regex_checks(h, cx, stage, inline).await;
        }
        return;
    }

    type_field(cx, 0, "несуществующая строка");
    assert_eq!(count(cx).1, 0);
    // The cell shows 360. Its source is searchable but must not be rewritten.
    type_field(cx, 0, "sum");
    assert_eq!(count(cx), (0, 1));
    press(h, cx, "ctrl-h");
    type_field(cx, 1, "MIN");
    press(h, cx, "enter");
    press(h, cx, "ctrl-alt-enter");
    assert_eq!(
        snapshot(cx),
        initial,
        "a formula is not a text replacement target"
    );
    press(h, cx, "escape");
    assert!(panel(cx).is_none());
    press(h, cx, "ctrl-f");
    type_field(cx, 0, "маяк");
    assert_eq!(count(cx), (0, 5));
    if stage == "find-light" {
        capture(h, cx, "canvas-find").await;
    }
    // A longer replacement should grow a rotated frame from its local
    // top-left corner, then undo text and geometry as one edit.
    press(h, cx, "ctrl-h");
    type_field(cx, 1, &"длинная строка ".repeat(20));
    press(h, cx, "enter");
    let grown = snapshot(cx);
    let frame = &grown["elements"][0];
    let start = &initial["elements"][0];
    assert!(frame["h"].as_f64().unwrap() > start["h"].as_f64().unwrap());
    assert!((world_point(frame, p(0., 0.)) - world_point(start, p(0., 0.))).norm2() < 0.01);
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), initial);
    press(h, cx, "escape");
    press(h, cx, "ctrl-f");
    type_field(cx, 0, "маяк");
    let first = project(cx, left);
    let in_view = |cx: &mut AsyncApp, pt: Point<Pixels>| {
        h.update(cx, |v, _, cx| {
            let bounds = v.editors.current.as_ref().unwrap().read(cx).check_surface();
            assert!(
                bounds.contains(&pt),
                "match outside viewport: {pt:?} in {bounds:?}"
            );
        })
        .unwrap()
    };
    in_view(cx, first);
    press(h, cx, "shift-enter");
    assert_eq!(count(cx), (4, 5), "backwards wrap");
    press(h, cx, "enter");
    assert_eq!(count(cx), (0, 5), "forwards wrap");
    press(h, cx, "enter");
    assert_eq!(count(cx), (1, 5));
    press(h, cx, "enter");
    assert_eq!(count(cx), (2, 5));
    assert!(
        (pos(first) - pos(project(cx, left))).norm2() > 100. * 100.,
        "camera stayed on text"
    );
    let a1 = project(cx, cell(75.));
    let a2 = project(cx, cell(111.));
    in_view(cx, a1);
    in_view(cx, a2);
    // Sample the free space on the right of each value, away from grid lines
    // and text. The warm active-cell fill must follow the rotated table.
    AnyWindowHandle::from(h)
        .update(cx, |_, w, _| {
            let viewport = w.viewport_size();
            let image = w.render_to_image().unwrap();
            let warmth = |q: Point<Pixels>| {
                let pixel = image
                    .get_pixel(
                        (f32::from(q.x) * image.width() as f32 / f32::from(viewport.width)) as u32,
                        (f32::from(q.y) * image.height() as f32 / f32::from(viewport.height))
                            as u32,
                    )
                    .0;
                i16::from(pixel[0]) - i16::from(pixel[2])
            };
            assert!(
                warmth(a1) > warmth(a2) + 20,
                "missing A1 fill: {} vs {} in {stage}",
                warmth(a1),
                warmth(a2)
            );
        })
        .unwrap();
    assert_eq!(
        snapshot(cx),
        initial,
        "navigation must not touch the drawing"
    );
    press(h, cx, "ctrl-h");
    type_field(cx, 1, "Орион");
    if stage == "find-light" {
        capture(h, cx, "canvas-find-cell").await;
    }
    press(h, cx, "enter");
    let mut single = initial.clone();
    single["elements"][2]["cells"]["A1"] = "Орион".into();
    assert_eq!(snapshot(cx), single, "only active cell changes");
    assert_eq!(count(cx).1, 4);
    press(h, cx, "ctrl-alt-enter");
    let all = snapshot(cx);
    assert_eq!(count(cx), (0, 1));
    assert_eq!(all["elements"][3], initial["elements"][3], "locked frame");
    assert_eq!(
        all["elements"][2], single["elements"][2],
        "protect formula and numbers"
    );
    assert_eq!(all["elements"][1]["label"], "Орион · редакция");
    assert_eq!(all["elements"][4]["text"], "Издание «Орион»");
    let body = &all["elements"][0]["body"];
    assert_eq!(crate::editor_doc::block_text(&body[1]), "Проверить «Орион»");
    assert_eq!(body[1]["listStyle"], "task");
    assert_eq!(body[1]["runs"][1]["text"], "Орион");
    assert_eq!(
        body[1]["runs"][1]["bold"], true,
        "retain the leading run's style"
    );
    assert_eq!(body[2], initial["elements"][0]["body"][2]);
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), single, "replace all takes exactly one undo");
    assert_eq!(count(cx).1, 4);
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), initial, "undo single replacement");
    assert_eq!(count(cx).1, 5);
    press(h, cx, "ctrl-y");
    assert_eq!(snapshot(cx), single);
    press(h, cx, "ctrl-y");
    assert_eq!(snapshot(cx), all);
    assert_eq!(count(cx), (0, 1));
    press(h, cx, "escape");
    assert!(panel(cx).is_none());
    let restored = [project(cx, left), project(cx, cell(75.))];
    for (a, b) in original.into_iter().zip(restored) {
        assert!((pos(a) - pos(b)).norm2() < 1., "Esc restores the camera");
    }
    wait_for(h, cx, "save canvas replacements", |v| v.io.auto.saved()).await;
    for inline in [false, true] {
        canvas_regex_checks(h, cx, stage, inline).await;
    }
    canvas_find_switch_checks(h, cx).await;
}

async fn ready_canvas_find(h: WindowRef, cx: &mut AsyncApp) {
    crate::editor::Editor::wait_find(h, cx).await;
    draw(h, cx);
}

// Keep a handle to the old editor so destroying the tab alone cannot hide
// a missing cancellation. Exercise the embedded drawing's teardown as well.
async fn canvas_find_switch_checks(h: WindowRef, cx: &mut AsyncApp) {
    for (id, inline) in [
        ("prepress", false),
        ("photo-story", true),
        ("canvas", false),
    ] {
        visit_undo_note(h, cx, id);
        let surface = h
            .update(cx, |v, w, cx| {
                let note = v.editors.current.as_ref().unwrap();
                if inline {
                    note.update(cx, |ed, cx| ed.expand_drawing(1, w, cx));
                    note.read(cx).expanded_board().unwrap()
                } else {
                    note.clone()
                }
            })
            .unwrap();
        draw(h, cx);
        press(h, cx, "ctrl-f");
        h.update(cx, |_, w, cx| {
            let field = surface.read(cx).check_canvas_find().unwrap().0[0].clone();
            field.update(cx, |f, cx| {
                f.replace_text_in_range(Some(0..usize::MAX), ".", w, cx)
            });
        })
        .unwrap();
        press(h, cx, "alt-r");
        cx.update(|cx| assert!(surface.read(cx).find_pending()));
        if id == "canvas" {
            cx.update(|cx| session::lock_all(cx));
            wait_for(h, cx, "canvas search on lock", |v| {
                v.access.frozen.is_some() && v.io.store.is_none()
            })
            .await;
        } else {
            visit_undo_note(h, cx, "canvas");
            // Let the old request and its possible continuation yield.
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
        }
        cx.update(|cx| {
            let old = surface.read(cx);
            assert!(!old.find_pending() && old.check_canvas_find().is_none());
        });
    }
}

// Run the same commands in a canvas and in a drawing owned by a text note.
// In the second case also inspect the live document outside the child editor.
async fn canvas_regex_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str, inline: bool) {
    let theme = if stage == "find-dark" {
        "dark"
    } else {
        "light"
    };
    visit_undo_note(h, cx, if inline { "photo-story" } else { "prepress" });
    let parent = editor_doc(h, cx);
    let initial = &parent[usize::from(inline)]["board"];
    if inline {
        h.update(cx, |v, w, cx| {
            let note = v.editors.current.as_ref().unwrap();
            note.update(cx, |ed, cx| ed.expand_drawing(1, w, cx));
        })
        .unwrap();
        draw(h, cx);
    }
    let surface = h
        .read_with(cx, |v, cx| {
            let note = v.editors.current.as_ref().unwrap();
            if inline {
                note.read(cx).expanded_board().expect("expanded drawing")
            } else {
                note.clone()
            }
        })
        .unwrap();
    let scene = |cx: &mut AsyncApp| {
        let board = h
            .read_with(cx, |_, cx| surface.read(cx).doc.body[0]["board"].clone())
            .unwrap();
        if inline {
            assert_eq!(editor_doc(h, cx)[1]["board"], board, "live parent drawing");
        }
        board
    };
    let panel = |cx: &mut AsyncApp| {
        h.read_with(cx, |_, cx| {
            surface.read(cx).check_canvas_find().expect("find panel")
        })
        .unwrap()
    };
    let fill = |cx: &mut AsyncApp, i: usize, text: &str| {
        press(h, cx, if i == 0 { "ctrl-f" } else { "ctrl-h" });
        let field = panel(cx).0[i].clone();
        h.update(cx, |_, w, cx| {
            field.update(cx, |f, cx| {
                assert!(f.focus_handle(cx).is_focused(w));
                f.replace_text_in_range(Some(0..usize::MAX), text, w, cx);
            })
        })
        .unwrap();
        draw(h, cx);
    };
    assert_eq!(&scene(cx), initial);
    if stage != "find-reopen" {
        h.update(cx, |_, w, cx| {
            surface.update(cx, |v, cx| v.open_sheet_at(2, 0, 0, w, cx))
        })
        .unwrap();
        fill(cx, 0, "кадр");
        fill(cx, 1, "снимок");
        click_filter(h, cx, "canvas-scope");
        assert_eq!(panel(cx).2, 1, "only A1, not the entire table");
        press(h, cx, "alt-r");
        click_filter(h, cx, "canvas-scope");
        click_filter(h, cx, "canvas-scope");
        ready_canvas_find(h, cx).await;
        assert_eq!(
            panel(cx).2,
            1,
            "a cancelled scan cannot restore global hits"
        );
        press(h, cx, "alt-r");
        filter_snapshot(
            h,
            cx,
            &format!(
                "{}-cells-{theme}",
                if inline { "drawing" } else { "canvas" }
            ),
        );
        press(h, cx, "ctrl-alt-enter");
        let mut cell_edit = initial.clone();
        cell_edit["elements"][2]["cells"]["A1"] = "снимок 06".into();
        assert_eq!(scene(cx), cell_edit);
        press(h, cx, "ctrl-z");
        assert_eq!(&scene(cx), initial);
        assert_eq!(panel(cx).2, 1);
        press(h, cx, "escape");
        h.update(cx, |_, _, cx| {
            surface.update(cx, |v, _| v.check_select_for_find(vec![2, 1]))
        })
        .unwrap();
    }
    fill(cx, 0, "кадр");
    if stage == "find-reopen" {
        press(h, cx, "alt-r");
        fill(cx, 0, r"(\d+) · кадр");
        ready_canvas_find(h, cx).await;
        assert_eq!(panel(cx).2, 3, "reopen rich text, label and cell");
        press(h, cx, "escape");
        if inline {
            press(h, cx, "escape");
        }
        assert_eq!(editor_doc(h, cx), parent);
        return;
    }

    assert_eq!(panel(cx).2, 6);
    click_filter(h, cx, "canvas-word");
    assert_eq!(panel(cx).2, 4, "skip Кадровка and кадр_03");
    click_filter(h, cx, "canvas-case");
    assert_eq!(panel(cx).2, 1);
    press(h, cx, "alt-с");
    assert_eq!(panel(cx).2, 4);
    press(h, cx, "alt-ц");
    assert_eq!(panel(cx).2, 6);
    press(h, cx, "alt-w");
    fill(cx, 1, "снимок");
    click_filter(h, cx, "canvas-preserve");
    click_filter(h, cx, "canvas-scope");
    assert_eq!(panel(cx).2, 2);
    press(h, cx, "ctrl-alt-enter");
    let subset = scene(cx);
    assert_eq!(subset["elements"][0], initial["elements"][0]);
    assert_eq!(subset["elements"][1]["label"], "снимок 04");
    assert_eq!(subset["elements"][2]["cells"]["A1"], "СНИМОК 06");
    assert_eq!(subset["elements"][2]["cells"]["B3"], "=SUM(B1,B2)");
    press(h, cx, "ctrl-z");
    assert_eq!(&scene(cx), initial);
    assert_eq!(panel(cx).2, 2);
    click_filter(h, cx, "canvas-scope");
    filter_snapshot(
        h,
        cx,
        &format!("{}-case-{theme}", if inline { "drawing" } else { "canvas" }),
    );
    press(h, cx, "ctrl-alt-enter");
    let changed = scene(cx);
    let elements = &changed["elements"];
    assert_eq!(elements[0]["body"][1]["runs"][0]["text"], "Снимок");
    assert_eq!(elements[0]["body"][1]["runs"][0]["bold"], true);
    assert_eq!(
        elements[0]["body"][1]["runs"][0]["href"],
        "https://example.org/photos"
    );
    assert_eq!(elements[1]["label"], "снимок 04");
    assert_eq!(elements[2]["cells"]["A1"], "СНИМОК 06");
    assert_eq!(elements[2]["cells"]["B3"], "=SUM(B1,B2)");
    assert_eq!(elements[3], initial["elements"][3]);
    press(h, cx, "ctrl-z");
    assert_eq!(&scene(cx), initial);
    let read = |cx: &mut AsyncApp, i: usize| {
        let field = panel(cx).0[i].clone();
        h.read_with(cx, |_, cx| field.read(cx).value()).unwrap()
    };
    fill(cx, 1, "черновик");
    press(h, cx, "up");
    assert_eq!(read(cx, 1), "снимок");
    press(h, cx, "down");
    assert_eq!(read(cx, 1), "черновик");
    fill(cx, 0, "фото");
    press(h, cx, "up");
    assert_eq!(read(cx, 0), "кадр");
    assert_eq!(panel(cx).2, 4);
    press(h, cx, "down");
    assert_eq!(read(cx, 0), "фото");
    press(h, cx, "escape");
    fill(cx, 0, "новое");
    press(h, cx, "up");
    assert_eq!(read(cx, 0), "новое", "closing must drop panel history");
    press(h, cx, "alt-w");
    click_filter(h, cx, "canvas-regex");
    fill(cx, 0, "кадр (");
    fill(cx, 1, "$2 · $1");
    ready_canvas_find(h, cx).await;
    assert!(
        h.read_with(cx, |_, cx| surface.read(cx).check_canvas_find_error())
            .unwrap()
    );
    assert_eq!(panel(cx).2, 0);
    press(h, cx, "ctrl-alt-enter");
    assert_eq!(&scene(cx), initial);
    press(h, cx, "alt-к");
    assert!(
        !h.read_with(cx, |_, cx| surface.read(cx).check_canvas_find_error())
            .unwrap()
    );
    press(h, cx, "alt-r");
    fill(cx, 0, r"(кадр) (\d+)|SUM");
    cx.update(|cx| assert!(surface.read(cx).find_pending()));
    assert_eq!(panel(cx).2, 0);
    press(h, cx, "ctrl-alt-enter");
    assert_eq!(&scene(cx), initial, "no replacement while scanning");
    ready_canvas_find(h, cx).await;
    assert_eq!(panel(cx).2, 5, "including a formula and a locked object");
    // The replacement still matches. Advance past the insertion exactly once.
    fill(cx, 1, "$&!");
    press(h, cx, "enter");
    ready_canvas_find(h, cx).await;
    assert_eq!((panel(cx).1, panel(cx).2), (1, 5));
    press(h, cx, "ctrl-z");
    ready_canvas_find(h, cx).await;
    assert_eq!(&scene(cx), initial);
    fill(cx, 1, "$2 · $1");
    press(h, cx, "ctrl-h");
    let name = if inline {
        "drawing-regex"
    } else {
        "canvas-regex"
    };
    filter_snapshot(h, cx, &format!("{name}-{theme}"));

    press(h, cx, "enter");
    let single = scene(cx);
    let el = &single["elements"];
    assert_eq!(el[0]["text"], "План съёмки\n03 · Кадр\nПроверить свет");
    let runs = el[0]["body"][1]["runs"].as_array().unwrap();
    assert_eq!(runs[0], initial["elements"][0]["body"][1]["runs"][2]);
    let linked = runs
        .iter()
        .find(|r| r["text"].as_str().unwrap().contains("Кадр"))
        .unwrap();
    assert_eq!(linked["bold"], true);
    assert_eq!(linked["href"], "https://example.org/photos");
    for i in 1..4 {
        assert_eq!(el[i], initial["elements"][i]);
    }
    press(h, cx, "ctrl-z");
    assert_eq!(&scene(cx), initial);
    press(h, cx, "ctrl-y");
    assert_eq!(scene(cx), single);
    press(h, cx, "ctrl-z");
    assert_eq!(&scene(cx), initial);

    ready_canvas_find(h, cx).await;
    click_filter(h, cx, "canvas-replace-all");
    ready_canvas_find(h, cx).await;
    let edited = scene(cx);
    let mut expected = single;
    expected["elements"][1]["label"] = "04 · кадр".into();
    expected["elements"][2]["cells"]["A1"] = "06 · КАДР".into();
    assert_eq!(edited, expected, "replace only editable fields");
    assert_eq!(panel(cx).2, 2, "formula and locked text remain visible");
    press(h, cx, "ctrl-z");
    assert_eq!(&scene(cx), initial);
    press(h, cx, "ctrl-y");
    assert_eq!(scene(cx), edited);

    // Typing into a field must take undo back from the canvas.
    fill(cx, 1, "черновик");
    press(h, cx, "ctrl-z");
    let replacement = panel(cx).0[1].clone();
    assert_eq!(
        h.read_with(cx, |_, cx| replacement.read(cx).value())
            .unwrap(),
        "$2 · $1"
    );
    assert_eq!(scene(cx), edited);
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert_eq!(&scene(cx), initial);
    press(h, cx, "ctrl-y");
    assert_eq!(scene(cx), edited);
    if inline {
        press(h, cx, "escape");
        assert!(
            h.read_with(cx, |v, cx| v
                .editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .expanded_board()
                .is_none())
                .unwrap()
        );
        let final_note = editor_doc(h, cx);
        assert_eq!(final_note[1]["board"], edited);
        assert_eq!(final_note[2], parent[2]);
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), parent, "one undo in the parent");
        press(h, cx, "ctrl-y");
        assert_eq!(editor_doc(h, cx), final_note);
    }
    wait_for(h, cx, "autosave regex replacements", |v| v.io.auto.saved()).await;
}
