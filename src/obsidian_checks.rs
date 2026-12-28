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

// Decoding the Markdown payload is asynchronous. Wait for the editable
// surface itself, not just for a preview or a loading animation.
async fn legacy_board(h: WindowRef, cx: &mut AsyncApp) -> (Point<Pixels>, serde_json::Value) {
    for _ in 0..1000 {
        draw(h, cx);
        if let Some(board) = h
            .read_with(cx, |v, cx| {
                let owner = v.editors.current.as_ref()?.read(cx);
                let child = owner.expanded_board()?;
                let canvas = child.read(cx);
                let surface = canvas.check_surface();
                if surface.size.width <= px(0.) || surface.size.height <= px(0.) {
                    return None;
                }
                assert!(v.preview_id() == Some("old-scene"));
                assert!(owner.id == "old-scene" && !owner.is_canvas() && canvas.is_canvas());
                Some((surface.center(), canvas.doc.body[0]["board"].clone()))
            })
            .unwrap()
        {
            return board;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    panic!("legacy drawing did not open in the canvas editor");
}

// Only the exact repository fixture may be captured. The same stages can run
// against a different one-note disposable profile without printing its data.
fn legacy_flow_fixture(note: &serde_json::Value) -> bool {
    let flow = include_str!("../fixtures/obsidian/Flow.excalidraw.md")
        .split_once("```compressed-json")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0
        .trim();
    note["title"] == "Flow.excalidraw"
        && note["body"]
            == serde_json::json!([
                {"type":"code","language":"yaml","text":"excalidraw-plugin: parsed"},
                {"type":"paragraph","runs":[{"text":"Excalidraw Data"}]},
                {"type":"heading","level":2,"runs":[{"text":"Drawing"}]},
                {"type":"code","language":"auto","text":flow}
            ])
}

async fn legacy_excalidraw(h: WindowRef, cx: &mut AsyncApp, reopen: bool) {
    active(h, cx, "Личное").await;
    let (at, title, mut body, fixture) = h
        .update(cx, |v, w, _| {
            let scene = v.scene();
            assert!(scene.nodes.len() == 1 && scene.nodes[0].id == "old-scene");
            let note =
                v.io.store
                    .as_ref()
                    .unwrap()
                    .public_note("old-scene")
                    .unwrap();
            assert!(note.get("type").is_none_or(|t| t == "text"));
            (
                v.center(w) + scene.camera.screen(scene.nodes[0].pos),
                note["title"].clone(),
                note["body"].as_array().unwrap().clone(),
                legacy_flow_fixture(note),
            )
        })
        .unwrap();
    assert!(!body.is_empty());
    let row = body.len() - usize::from(reopen);
    assert!(body[..row].iter().all(|block| block["type"] != "drawing"));
    creation_pointer(h, cx, at, MouseButton::Left, 1);
    h.read_with(cx, |v, _| assert!(v.preview.is_none()))
        .unwrap();
    creation_pointer(h, cx, at, MouseButton::Left, 2);
    let (_, mut board) = legacy_board(h, cx).await;
    if reopen {
        assert!(body[row]["type"] == "drawing" && board == body[row]["board"]);
    }
    assert!(editor_doc(h, cx) == body, "opening edited the note");
    if fixture {
        capture(h, cx, "legacy-obsidian-drawing").await;
    }

    // Reading the source and returning must neither convert the note nor
    // replace the edited board with a fresh decode of the original payload.
    let show_source = |cx: &mut AsyncApp| {
        click_filter(h, cx, "drawing-source");
        draw(h, cx);
        h.read_with(cx, |v, cx| {
            let owner = v.editors.current.as_ref().unwrap().read(cx);
            assert!(owner.id == "old-scene" && !owner.is_canvas());
            assert!(owner.expanded_board().is_none());
        })
        .unwrap();
    };
    show_source(cx);
    assert!(editor_doc(h, cx) == body, "source blocks changed");
    click_filter(h, cx, "drawing-source");
    let (center, visible) = legacy_board(h, cx).await;
    assert!(visible == board);
    drop(visible);

    // The existing elements themselves must be editable, not a flattened
    // picture underneath a new drawing layer. Undo restores even the first
    // unconverted version of the note.
    press(h, cx, "ctrl-a");
    press(h, cx, "right");
    let moved = editor_doc(h, cx);
    let original = board["elements"].as_array().unwrap();
    let shifted = moved[row]["board"]["elements"].as_array().unwrap();
    assert!(!original.is_empty() && original.len() == shifted.len());
    assert!(
        original
            .iter()
            .zip(shifted)
            .all(|(a, b)| { a["id"] == b["id"] && a["type"] == b["type"] && a["x"] != b["x"] })
    );
    press(h, cx, "ctrl-z");
    assert!(
        editor_doc(h, cx) == body,
        "undo failed after moving existing elements"
    );

    // Drive the tools and the pointer. The imported drawing can have any
    // number of elements. Both gestures must target the same trailing block.
    let y = f32::from(center.y) + if reopen { 60. } else { -60. };
    for (key, kind, dx) in [("d", "diamond", -112.), ("o", "ellipse", 112.)] {
        let x = f32::from(center.x) + dx;
        press(h, cx, key);
        drag(h, cx, (x - 44., y - 32.), (x + 44., y + 32.));
        let changed = editor_doc(h, cx);
        assert!(changed.len() == row + 1 && changed[..row] == body[..row]);
        let block = &changed[row];
        assert!(
            block["type"] == "drawing"
                && block["presentation"] == "drawing"
                && block["sourceFormat"] == "excalidraw"
        );
        let previous = board["elements"].as_array().unwrap();
        let elements = block["board"]["elements"].as_array().unwrap();
        assert!(elements.len() == previous.len() + 1 && elements.starts_with(previous));
        assert!(elements[previous.len()]["type"] == kind);
        press(h, cx, "ctrl-z");
        assert!(
            editor_doc(h, cx) == body,
            "undo failed to restore the prior note"
        );
        press(h, cx, "ctrl-y");
        assert!(editor_doc(h, cx) == changed, "redo changed the drawing");
        board = block["board"].clone();
        body = changed;
    }
    let check_saved = |cx: &mut AsyncApp| {
        let path = h
            .read_with(cx, |v, _| v.io.store.as_ref().unwrap().path().to_owned())
            .unwrap();
        let data = std::fs::read(path).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&data).unwrap();
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert!(notes.len() == 1 && notes[0]["id"] == "old-scene" && notes[0]["title"] == title);
        assert!(notes[0].get("type").is_none_or(|t| t == "text"));
        assert!(notes[0].get("board").is_none());
        assert!(
            notes[0]["body"].as_array() == Some(&body),
            "stored note changed"
        );
    };
    wait_for(h, cx, "autosave legacy drawing", |v| v.io.auto.saved()).await;
    check_saved(cx);
    show_source(cx);
    assert!(editor_doc(h, cx) == body);
    click_filter(h, cx, "drawing-source");
    let (_, visible) = legacy_board(h, cx).await;
    assert!(visible == board, "source toggle discarded the edits");
    press(h, cx, "escape");
    h.read_with(cx, |v, _| {
        assert!(v.preview.is_none() && v.editors.current.is_none());
        assert!(v.scene().nodes.len() == 1 && v.scene().nodes[0].id == "old-scene");
    })
    .unwrap();
    wait_for(h, cx, "close legacy drawing", |v| v.io.auto.saved()).await;
    check_saved(cx);
}
