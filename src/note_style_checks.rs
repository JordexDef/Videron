fn style_context(h: WindowRef, cx: &mut AsyncApp, (x, y): (f32, f32)) {
    draw(h, cx);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            let position = point(px(x), px(y));
            for e in [
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Right,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Right,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
            ] {
                w.dispatch_event(e, cx);
            }
        })
        .unwrap();
    draw(h, cx);
    if h.update(cx, |v,_,_|v.explorer.row_menu.is_some()).unwrap() {
        click_filter(h,cx,"Внешний вид");
    }
    h.update(cx, |v, _, _| assert!(v.note_style.is_some()))
        .unwrap();
}

async fn style_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::Shape;
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let read = |cx: &mut AsyncApp, id: &str| {
        h.update(cx, |v, _, _| {
            v.scene()
                .nodes
                .iter()
                .find(|n| n.id == id)
                .unwrap()
                .appearance
        })
        .unwrap()
    };
    if stage.starts_with("appearance-reopen-") {
        assert_eq!(read(cx, "style").shape, Shape::Hexagon);
        assert_eq!(read(cx, "style").icon, Some("lucide/rocket"));
        assert_eq!(read(cx, "style").left_icon, Some("phosphor/heart"));
        assert_eq!(read(cx, "style").right_icon, Some("lucide/camera"));
        assert_eq!(read(cx, "style").badge_size, videron_map::BadgeSize::Large);
        assert_eq!(read(cx, "style").color, Some(0x729fea));
        assert_eq!(read(cx, "log").shape, Shape::Diamond);
        assert_eq!(read(cx, "log").icon, Some("lucide/lightbulb"));
        return;
    }
    visit_undo_note(h, cx, "style");
    press(h, cx, "escape");
    let at = |cx: &mut AsyncApp, id: &str| {
        h.update(cx, |v, w, _| {
            let n = v.scene().nodes.iter().find(|n| n.id == id).unwrap();
            let pt = v.center(w) + v.scene().camera.screen(n.pos);
            (pt.x, pt.y)
        })
        .unwrap()
    };
    let change_field = |cx: &mut AsyncApp, s: &str| {
        draw(h, cx);
        h.update(cx, |v, w, cx| {
            let field = if let Some(color) = &v.color_edit {
                color.input.clone()
            } else {
                v.note_style.as_ref().unwrap().field.clone()
            };
            assert!(
                field.read(cx).focus_handle(cx).is_focused(w),
                "field not focused {s}"
            );
            field.update(cx, |f, cx| {
                f.replace_text_in_range(Some(0..usize::MAX), s, w, cx)
            });
        })
        .unwrap();
        draw(h, cx);
    };
    let draft = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, _| {
            v.note_style.as_ref().expect("style draft").style
        })
        .unwrap()
    };
    let pt = at(cx, "style");
    let before = read(cx, "style");
    let protected_before = read(cx, "log");
    style_context(h, cx, pt);
    let track = h
        .update(cx, |v, _, _| v.note_style.as_ref().unwrap().track_bounds())
        .unwrap();
    let y = f32::from(track.center().y);
    click(h, cx, 787., y - 40.);
    assert_eq!(draft(cx).shape, Shape::Hexagon);
    press(h, cx, "escape");
    assert_eq!(read(cx, "style"), before);

    // Re-open with the visible selection action in the top right.
    click(h, cx, pt.0, pt.1);
    click(h, cx, 1016., 178.);
    assert_eq!(draft(cx), before);
    click(h, cx, 787., y - 40.);
    drag(h, cx, (548., y), (666., y));
    let radius = draft(cx).radius.expect("manual size");
    assert!((50..=58).contains(&radius));
    click(h, cx, 804., y + 40.);
    change_field(cx, "#729fea");
    press(h, cx, "enter");
    assert_eq!(draft(cx).color, Some(0x729fea));
    click(h, cx, 690., y + 80.);
    assert_eq!(draft(cx).badge_size, videron_map::BadgeSize::Large);

    // Start from Phosphor, then type a Russian name from the other family.
    click(h, cx, 522., y + 170.);
    click(h, cx, 686., y + 134.);
    change_field(cx, "ракета");
    press(h, cx, "down");
    press(h, cx, "enter");
    assert_eq!(draft(cx).icon, Some("lucide/rocket"));
    click(h, cx, 430., y + 134.);
    press(h, cx, "ctrl-f");
    change_field(cx, "phosphor heart");
    press(h, cx, "enter");
    assert_eq!(draft(cx).left_icon, Some("phosphor/heart"));
    click(h, cx, 584., y + 134.);
    press(h, cx, "ctrl-f");
    change_field(cx, "lucide camera");
    click(h, cx, 421., y + 208.);
    assert_eq!(draft(cx).right_icon, Some("lucide/camera"));
    press(h, cx, "escape"); // Clear the search, leave the panel open.
    let after = draft(cx);
    assert_eq!(read(cx, "style"), before, "draft escaped to the map");
    if dark {
        capture(h, cx, "note-appearance").await;
    }
    click(h, cx, 779., y + 373.);
    assert_eq!(read(cx, "style"), after, "accept");
    press(h, cx, "ctrl-z");
    assert_eq!(read(cx, "style"), before, "one step for the whole dialog");
    press(h, cx, "ctrl-y");
    assert_eq!(read(cx, "style"), after);
    let row = batch_row(h, cx, "style", false);
    style_context(h, cx, row);
    click(h, cx, 464., y + 373.);
    assert_eq!(draft(cx), videron_map::Appearance::default());
    press(h, cx, "enter");
    assert_eq!(read(cx, "style"), videron_map::Appearance::default());
    press(h, cx, "ctrl-z");
    assert_eq!(read(cx, "style"), after, "undo reset");

    let row = batch_row(h, cx, "log", false);
    style_context(h, cx, row);
    click(h, cx, 616., y - 40.);
    click(h, cx, 656., y + 40.);
    click(h, cx, 421., y + 208.);
    drag(h, cx, (550., y), (644., y));
    let protected = draft(cx);
    assert_eq!(protected.shape, Shape::Diamond);
    assert_eq!(protected.icon, Some("lucide/lightbulb"));
    assert_eq!(protected.color, Some(0xdc9ab5));
    if dark {
        capture(h, cx, "note-appearance-locked").await;
    }
    press(h, cx, "enter");
    assert_eq!(read(cx, "log"), protected);
    press(h, cx, "ctrl-z");
    assert_eq!(read(cx, "log"), protected_before);
    press(h, cx, "ctrl-y");
    assert_eq!(read(cx, "log"), protected);
    h.update(cx, |v, _, _| {
        assert!(v.io.private.is_none() && v.io.dialog.is_none())
    })
    .unwrap();
    wait_for(h, cx, "autosave appearance", |v| v.io.auto.saved()).await;
    if dark {
        capture(h, cx, "note-style-map").await;
    }
}
