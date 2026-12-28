async fn obsidian_drawing(h: WindowRef, cx: &mut AsyncApp, dir: &std::path::Path, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, w, cx| {
        v.dark = Some(true);
        v.act(Action::Browse(Browse::Note(0, 0)), w, cx)
    })
    .unwrap();
    wait_for(h, cx, "open Obsidian canvas", |v| v.preview.is_some()).await;
    let before = editor_doc(h, cx);
    let expected = videron_map::canvas_exchange::import(include_bytes!(
        "../fixtures/obsidian/Flow.excalidraw"
    ))
    .unwrap();
    if stage == "obsidian-reopen" {
        assert_eq!(before[0]["board"], expected);
        return;
    }
    h.update(cx, |v, w, cx| {
        v.editors.current.as_ref().unwrap().update(cx, |ed, cx| {
            ed.focus.focus(w, cx);
            ed.import_paths(&[dir.join("Flow.excalidraw.md")], 0, cx);
        });
    })
    .unwrap();
    for _ in 0..500 {
        draw(h, cx);
        if editor_doc(h, cx) != before {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    let inserted = editor_doc(h, cx);
    assert_eq!(inserted[0]["board"], expected);
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx),
        before,
        "undo the entire Obsidian drawing"
    );
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), inserted);
    wait_for(h, cx, "save imported Obsidian drawing", |v| {
        v.io.auto.saved()
    })
    .await;
    capture(h, cx, "canvas-obsidian").await;
    // The test drawing has white paper and a single 40px-high title.
    // In dark mode its empty tail must still be white, and the glyphs
    // must fit inside the box with whitespace below the baseline.
    let (a, b) = h
        .update(cx, |v, _, cx| {
            let canvas = v.editors.current.as_ref().unwrap().read(cx);
            (
                canvas.check_canvas_screen(p(180., 72.)),
                canvas.check_canvas_screen(p(628., 112.)),
            )
        })
        .unwrap();
    AnyWindowHandle::from(h)
        .update(cx, |_, w, _| {
            let view = w.viewport_size();
            let image = w.render_to_image().unwrap();
            let x = |t: Pixels| {
                (f32::from(t) * image.width() as f32 / f32::from(view.width)).round() as u32
            };
            let y = |t: Pixels| {
                (f32::from(t) * image.height() as f32 / f32::from(view.height)).round() as u32
            };
            let (x0, x1, y0, y1) = (x(a.x), x(b.x), y(a.y), y(b.y));
            assert!(
                image.get_pixel(x1 - 20, (y0 + y1) / 2).0[0] > 240,
                "dark panel over white drawing"
            );
            let glyph_rows = (y0..y1)
                .filter(|&j| (x0..x1).any(|i| image.get_pixel(i, j).0[0] < 150))
                .collect::<Vec<_>>();
            assert!(
                glyph_rows.len() as u32 > (y1 - y0) / 3 && glyph_rows.last().unwrap() < &(y1 - 1),
                "clipped title"
            );
        })
        .unwrap();
}

// A legacy import stays a text note. Read the one note from the disposable
// profile without logging any of its content or taking screenshots.
async fn legacy_excalidraw(h: WindowRef, cx: &mut AsyncApp) {
    active(h, cx, "Личное").await;
    let (at, id, body) = h
        .update(cx, |v, w, _| {
            let scene = v.scene();
            assert_eq!(scene.nodes.len(), 1);
            let node = &scene.nodes[0];
            let note = v.io.store.as_ref().unwrap().public_note(&node.id).unwrap();
            assert!(note.get("type").is_none_or(|t| t == "text"));
            (
                v.center(w) + scene.camera.screen(node.pos),
                node.id.clone(),
                note["body"].as_array().unwrap().clone(),
            )
        })
        .unwrap();
    creation_pointer(h, cx, at, MouseButton::Left, 1);
    h.read_with(cx, |v, _| assert!(v.preview.is_none()))
        .unwrap();
    creation_pointer(h, cx, at, MouseButton::Left, 2);

    for visit in 0..2 {
        // Decoding may complete on a later frame, including after switching
        // back from the source. Never mistake a loading state for a drawing.
        for _ in 0..1000 {
            draw(h, cx);
            if h.read_with(cx, |v, cx| v.legacy_drawing_visible(cx))
                .unwrap()
            {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        h.read_with(cx, |v, cx| {
            assert!(v.preview_id() == Some(id.as_str()));
            assert!(
                v.legacy_drawing_visible(cx),
                "missing drawing on visit {visit}"
            );
        })
        .unwrap();
        if visit == 0 {
            // Capture only the repository fixture, never a user's imported scene.
            if body
                .get(3)
                .and_then(|b| b["text"].as_str())
                .is_some_and(|s| {
                    let fixture = include_str!("../fixtures/obsidian/Flow.excalidraw.md");
                    fixture
                        .split_once("```compressed-json")
                        .unwrap()
                        .1
                        .split_once("```")
                        .unwrap()
                        .0
                        .trim()
                        == s
                })
            {
                capture(h, cx, "legacy-obsidian-drawing").await;
            }
            click_filter(h, cx, "drawing-source");
            draw(h, cx);
            h.read_with(cx, |v, cx| {
                assert!(!v.legacy_drawing_visible(cx));
                let editor = v.editors.current.as_ref().unwrap().read(cx);
                assert!(editor.id == id && !editor.is_canvas());
                assert!(editor.doc.body == body, "source blocks changed");
            })
            .unwrap();
            click_filter(h, cx, "drawing-source");
        }
    }

    press(h, cx, "escape");
    h.read_with(cx, |v, cx| {
        assert!(v.preview.is_none() && v.editors.current.is_none());
        assert!(!v.legacy_drawing_visible(cx));
        let note = v.io.store.as_ref().unwrap().public_note(&id).unwrap();
        assert!(note.get("type").is_none_or(|t| t == "text"));
        assert!(note.get("board").is_none());
        assert!(
            note["body"].as_array() == Some(&body),
            "stored source changed"
        );
    })
    .unwrap();
}
