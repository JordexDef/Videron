// No desktop clipboard or user profile is used. Send actual pointer events
// with the modifier down for the entire drag (including the final mouse-up).
async fn canvas_parity(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use gpui::EntityInputHandler;
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "board");
    let ed = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    let center = ed.read_with(cx, |e, _| e.check_surface().center());
    let at = |x: f32, y: f32| (f32::from(center.x) + x, f32::from(center.y) + y);
    let scene = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"].clone();
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };

    // The paper belongs to the document, even across a live theme switch.
    for theme in [dark, !dark, dark] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme);
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
        AnyWindowHandle::from(h)
            .update(cx, |_, w, _| {
                let frame = w.render_to_image().unwrap();
                let size = w.viewport_size();
                let x = (f32::from(center.x) * frame.width() as f32 / f32::from(size.width)) as u32;
                // The empty canvas hint covers the center. Sample the paper below it
                // in logical pixels so Retina and standard displays test the same area.
                let y = ((f32::from(center.y) + 32.) * frame.height() as f32
                    / f32::from(size.height)) as u32;
                let hits = (x..x + 12)
                    .flat_map(|x| (y..y + 12).map(move |y| (x, y)))
                    .filter(|&(x, y)| {
                        let c = frame.get_pixel(x, y).0;
                        c[0].abs_diff(0x98) < 4
                            && c[1].abs_diff(0xc4) < 4
                            && c[2].abs_diff(0xda) < 4
                    })
                    .count();
                assert!(hits > 80, "custom paper disappeared in {stage}");
            })
            .unwrap();
    }
    send(
        cx,
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke::parse("space").unwrap(),
            is_held: false,
            prefer_character_input: false,
        }),
    );
    assert!(ed.read_with(cx, |e, _| e.check_temporary_hand()));
    h.update(cx, |_, w, cx| w.blur(cx)).unwrap();
    draw(h, cx);
    assert!(!ed.read_with(cx, |e, _| e.check_temporary_hand()));
    h.update(cx, |_, w, cx| ed.read(cx).focus.clone().focus(w, cx))
        .unwrap();

    for x in [-250., 160.] {
        press(h, cx, "r");
        drag(h, cx, at(x, -45.), at(x + 90., 45.));
    }
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-g");
    let grouped = scene(cx);
    assert_eq!(
        videron_map::canvas_model::group_members(&grouped, 0),
        vec![0, 1]
    );
    for platform in [false, true] {
        let modifiers = Modifiers {
            platform,
            control: !platform,
            ..Default::default()
        };
        let (x, y) = at(-205., 0.);
        let start = point(px(x), px(y));
        // A 3px y-offset is normally snapped to the second shape.
        let end = point(px(x + 34.), px(y + 3.));
        let button = MouseButton::Left;
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: start,
                click_count: 1,
                modifiers,
                ..Default::default()
            }),
        );
        assert_eq!(ed.read_with(cx, |e, _| e.check_canvas_media().0), vec![0]);
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: end,
                pressed_button: Some(button),
                modifiers,
                ..Default::default()
            }),
        );
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: end,
                click_count: 1,
                modifiers,
                ..Default::default()
            }),
        );
        let moved = scene(cx);
        assert_eq!(grouped["elements"][1], moved["elements"][1]);
        assert_eq!(moved["elements"][0]["y"].as_f64(), Some(-42.));
        press(h, cx, "ctrl-z");
        assert_eq!(scene(cx), grouped);
    }
    press(h, cx, "a");
    for (x, y) in [at(-160., 0.), at(0., -80.), at(160., 0.)] {
        click(h, cx, x, y);
    }
    let arrow = scene(cx);
    assert_eq!(
        arrow["elements"][2]["endBinding"]["id"],
        grouped["elements"][1]["id"]
    );
    click_filter(h, cx, "style-panel");
    click_filter(h, cx, "canvas-style-rounded-1");
    assert_eq!(
        scene(cx)["elements"][2]["smoothPoints"],
        serde_json::json!([1])
    );
    press(h, cx, "ctrl-z");
    assert_eq!(scene(cx), arrow);
    press(h, cx, "ctrl-y");

    press(h, cx, "t");
    press(h, cx, "enter");
    let rich = ed
        .read_with(cx, |e, _| e.check_rich())
        .expect("rich canvas text");
    let item = &scene(cx)["elements"][3];
    assert_eq!(item["x"].as_f64(), Some(-180.));
    assert_eq!(item["y"].as_f64(), Some(-80.));
    h.update(cx, |_, w, cx| {
        rich.update(cx, |v, cx| {
            v.replace_text_in_range(None, "План · Plan", w, cx)
        })
    })
    .unwrap();
    press(h, cx, "escape");
    click_filter(h, cx, "style-panel");
    for (i, font) in [(2, 3), (1, 2), (0, 5)] {
        click_filter(h, cx, &format!("canvas-style-fontFamily-{i}"));
        assert_eq!(scene(cx)["elements"][3]["fontFamily"], font);
    }
    for (i, align) in [(2, "right"), (0, "left"), (1, "center")] {
        click_filter(h, cx, &format!("canvas-style-textAlign-{i}"));
        assert_eq!(scene(cx)["elements"][3]["textAlign"], align);
    }
    filter_snapshot(h, cx, stage);
    press(h, cx, "escape");
    press(h, cx, "enter");
    let rich = ed.read_with(cx, |e, _| e.check_rich()).unwrap();
    press(h, cx, "ctrl-shift-i");
    assert_eq!(
        rich.read_with(cx, |v, _| v.check_insert_items()),
        vec!["image", "code"]
    );
    press(h, cx, "down");
    press(h, cx, "enter");
    h.update(cx, |_, w, cx| {
        rich.update(cx, |v, cx| {
            v.replace_text_in_range(None, "print(42)", w, cx)
        })
    })
    .unwrap();
    press(h, cx, "ctrl-enter");
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(48, 24)
        .write_to(&mut buf, image::ImageFormat::Png)
        .unwrap();
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, buf.into_inner());
    h.update(cx, |_, w, cx| {
        rich.update(cx, |v, cx| {
            v.paste(gpui::ClipboardItem::new_image(&image), w, cx)
        })
    })
    .unwrap();
    draw(h, cx);
    let full = scene(cx);
    assert!(
        full["elements"][3]["body"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["type"] == "image")
    );
    press(h, cx, "escape");
    press(h, cx, "q");
    assert_eq!(scene(cx)["elements"][4]["text"], "q");
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert_eq!(scene(cx), full);
    let simulated = std::rc::Rc::new(std::cell::RefCell::new("Раз\r\nДва".to_string()));
    ed.update(cx, |e, _| e.check_board_clipboard(simulated.clone()));
    press(h, cx, "ctrl-v");
    assert_eq!(
        scene(cx)["elements"][4]["body"][1]["runs"][0]["text"],
        "Два"
    );
    press(h, cx, "ctrl-z");
    assert_eq!(scene(cx), full);
    wait_for(h, cx, "save canvas media", |v| v.io.auto.saved()).await;
    filter_snapshot(h, cx, &format!("{stage}-media"));

    visit_undo_note(h, cx, "prose");
    let inline = h
        .update(cx, |v, w, cx| {
            v.editors.current.as_ref().unwrap().update(cx, |v, cx| {
                v.expand_drawing(1, w, cx);
                v.expanded_board().unwrap()
            })
        })
        .unwrap();
    draw(h, cx);
    *simulated.borrow_mut() = "Быстрый набросок".to_string();
    inline.update(cx, |e, _| e.check_board_clipboard(simulated));
    press(h, cx, "ctrl-v");
    press(h, cx, "enter");
    assert!(inline.read_with(cx, |e, _| e.check_rich()).is_none());
    let doc = editor_doc(h, cx);
    let caption = &doc[1]["board"]["elements"][0];
    assert_eq!(caption["text"], "Быстрый набросок");
    assert!(caption["body"].is_null());
    assert_eq!(caption["frameBorder"], "none");
    press(h, cx, "escape");
    press(h, cx, "escape");
    wait_for(h, cx, "save inline caption", |v| v.io.auto.saved()).await;
}
