// Real canvas, one asynchronous batch per paste, never the system clipboard.
// An intentionally missing destination exercises the system folder check
// without opening the real file manager or touching a user's directories.
async fn canvas_media_checks(h: WindowRef, cx: &mut AsyncApp, dir: &std::path::Path, stage: &str) {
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
    let scene = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"].clone();
    let blank = scene(cx);
    let status = |cx: &mut AsyncApp| ed.read_with(cx, |e, _| e.check_canvas_media());
    let paths = ["one.png", "two.png", "three.png"].map(|file| dir.join(file));
    let wait = async |cx: &mut AsyncApp| {
        for _ in 0..500 {
            if status(cx).0.len() == 3 {
                draw(h, cx);
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        panic!("canvas image batch did not arrive: {:?}", status(cx));
    };
    press(h, cx, "ctrl-0");
    let mut previous_zoom = None;
    for pasted in [false, true] {
        if pasted {
            press(h, cx, "ctrl-=");
            press(h, cx, "ctrl-=");
            let entries = paths
                .iter()
                .map(|p| {
                    gpui::ClipboardEntry::Image(gpui::Image::from_bytes(
                        gpui::ImageFormat::Png,
                        std::fs::read(p).unwrap(),
                    ))
                })
                .collect::<Vec<_>>();
            ed.update(cx, |v, cx| v.paste_canvas_media(entries.into_iter(), cx));
        } else {
            let mut list = paths.to_vec();
            list.insert(1, dir.join("недоступно.png"));
            ed.update(cx, |v, cx| v.import_paths(&list, 0, cx));
        }
        wait(cx).await;
        let (selected, warning) = status(cx);
        assert_eq!(selected, vec![0, 1, 2]);
        if !pasted {
            assert!(
                warning
                    .as_deref()
                    .is_some_and(|s| s.contains("недоступно.png"))
            );
        } else {
            assert_eq!(warning, None);
        }
        let [x, y, z] = ed.read_with(cx, |e, _| e.canvas_position().unwrap());
        assert_ne!(previous_zoom, Some(z));
        previous_zoom = Some(z);
        let full = scene(cx);
        let elements = full["elements"].as_array().unwrap();
        assert_eq!(elements.len(), 3);
        for (i, (width, height)) in [(480., 240.), (190., 380.), (96., 48.)]
            .into_iter()
            .enumerate()
        {
            let el = &elements[i];
            assert_eq!(el["type"], "image");
            let n = |key: &str| el[key].as_f64().unwrap() as f32;
            assert!((n("w") - width).abs() < 0.01 && (n("h") - height).abs() < 0.01);
            let d = 20. * i as f32;
            assert!(((n("x") + width * 0.5 - x) * z - d).abs() < 0.02);
            assert!(((n("y") + height * 0.5 - y) * z - d).abs() < 0.02);
        }
        press(h, cx, "ctrl-z");
        assert_eq!(scene(cx), blank, "one undo removes the complete batch");
        press(h, cx, "ctrl-y");
        assert_eq!(scene(cx), full);
        if !pasted {
            press(h, cx, "ctrl-z");
            assert_eq!(scene(cx), blank);
        }
    }
    press(h, cx, "ctrl-0");
    press(h, cx, "ctrl-a");
    capture(h, cx, "canvas-media").await;
    let folder = dir.join("Исходники");
    assert!(!folder.exists());
    let images = scene(cx);
    h.update(cx, |_, w, cx| {
        ed.update(cx, |v, cx| v.add_canvas_folder(&folder, w, cx))
    })
    .unwrap();
    draw(h, cx);
    let label = scene(cx);
    assert_eq!(label["elements"][3]["text"], "Исходники");
    assert_eq!(status(cx).0, vec![3]);
    let center = |cx: &mut AsyncApp| {
        ed.read_with(cx, |e, _| {
            let el = &e.doc.body[0]["board"]["elements"][3];
            let n = |k: &str| el[k].as_f64().unwrap() as f32;
            let pt =
                e.check_canvas_screen(videron_map::p(n("x") + n("w") * 0.5, n("y") + n("h") * 0.5));
            (f32::from(pt.x), f32::from(pt.y))
        })
    };
    let pos = center(cx);
    drag(h, cx, pos, (pos.0 - 153., pos.1 - 172.));
    let moved = scene(cx);
    assert_ne!(label, moved);
    assert_eq!(status(cx).1, None, "dragging must not visit the folder");
    capture(h, cx, "canvas-folder").await;
    press(h, cx, "ctrl-z");
    assert_eq!(scene(cx), label);
    press(h, cx, "ctrl-z");
    assert_eq!(scene(cx), images);
    press(h, cx, "ctrl-y");
    press(h, cx, "ctrl-y");
    assert_eq!(scene(cx), moved);
    let pos = center(cx);
    drag(h, cx, pos, (pos.0 + 2., pos.1));
    for _ in 0..400 {
        if ed.read_with(cx, |e, _| e.check_folder_link().1) == Some("Папка не найдена")
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    assert_eq!(
        ed.read_with(cx, |e, _| e.check_folder_link().1),
        Some("Папка не найдена")
    );
    assert_eq!(scene(cx), moved, "two pixels count as a click");
    wait_for(h, cx, "save canvas media", |v| v.io.auto.saved()).await;
}
