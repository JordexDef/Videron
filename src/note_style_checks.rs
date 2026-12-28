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
    if h.update(cx, |v, _, _| v.explorer.row_menu.is_some())
        .unwrap()
    {
        click_filter(h, cx, "Внешний вид");
    }
    h.update(cx, |v, _, _| assert!(v.note_style.is_some()))
        .unwrap();
}

// Crop the painted map, in units of the expected marker radius. Never read
// the miniature in the dialog or assume a fixed Retina scale or map zoom.
fn style_patch(
    h: WindowRef,
    cx: &mut AsyncApp,
    radius: f32,
    (left, top, right, bottom): (f32, f32, f32, f32),
) -> Vec<[u8; 4]> {
    draw(h, cx);
    let (at, r) = h
        .update(cx, |v, w, _| {
            let scene = v.scene();
            let node = scene.nodes.iter().find(|n| n.id == "style").unwrap();
            (
                v.center(w) + scene.camera.screen(node.pos),
                radius * scene.camera.zoom,
            )
        })
        .unwrap();
    AnyWindowHandle::from(h)
        .update(cx, |_, w, _| {
            let image = w.render_to_image().unwrap();
            let view = w.viewport_size();
            let x = |dx: f32| {
                ((at.x + dx * r) * image.width() as f32 / f32::from(view.width)).round() as u32
            };
            let y = |dy: f32| {
                ((at.y + dy * r) * image.height() as f32 / f32::from(view.height)).round() as u32
            };
            let mut pixels = Vec::new();
            for j in y(top)..y(bottom) {
                for i in x(left)..x(right) {
                    pixels.push(image.get_pixel(i, j).0);
                }
            }
            assert!(!pixels.is_empty());
            pixels
        })
        .unwrap()
}

// The fixture starts coral, then becomes blue. The signed difference survives
// both themes, the modal scrim and antialiasing. Sample outside the icon.
fn style_tint(pixels: &[[u8; 4]]) -> f32 {
    pixels
        .iter()
        .map(|p| p[0] as f32 - p[2] as f32)
        .sum::<f32>()
        / pixels.len() as f32
}

fn style_art_changed(before: &[[u8; 4]], after: &[[u8; 4]]) -> bool {
    assert_eq!(before.len(), after.len());
    let changed = before
        .iter()
        .zip(after)
        .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 12))
        .count();
    changed * 50 > before.len()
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
    // The panel moves to keep its target visible. Use the actual track as
    // the origin on each visit, including when switching to the other note.
    let track = |cx: &mut AsyncApp| {
        draw(h, cx);
        h.read_with(cx, |v, _| v.note_style.as_ref().unwrap().track_bounds())
            .unwrap()
    };
    let choose = |cx: &mut AsyncApp, dx: f32, dy: f32| {
        let t = track(cx);
        click(
            h,
            cx,
            f32::from(t.left()) + dx,
            f32::from(t.center().y) + dy,
        );
    };
    let model = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            let node = v.scene().nodes.iter().find(|n| n.id == "style").unwrap();
            let store = v.io.store.as_ref().unwrap();
            (
                v.board.revision(),
                node.appearance,
                node.shape,
                node.color,
                node.r,
                node.pos,
                store.public_note("style").unwrap()["appearance"].clone(),
            )
        })
        .unwrap()
    };
    let side = |cx: &mut AsyncApp, r| style_tint(&style_patch(h, cx, r, (0.62, -0.1, 0.78, 0.1)));
    let top =
        |cx: &mut AsyncApp, r| style_tint(&style_patch(h, cx, r, (-0.14, -0.97, 0.14, -0.92)));
    let pt = at(cx, "style");
    let before = read(cx, "style");
    let protected_before = read(cx, "log");
    style_context(h, cx, pt);
    let original = model(cx);
    let original_radius = original.4;

    // Keep the pointer down while observing the actual note. A mouse-up-only
    // preview, a hidden marker, or a mutation of the model must all fail.
    let t = track(cx);
    let start = point(t.left() + px(10.), t.center().y);
    let end = point(t.left() + t.size.width * 0.6, t.center().y);
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: start,
            ..Default::default()
        }),
    );
    send(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            click_count: 1,
            ..Default::default()
        }),
    );
    assert!(draft(cx).radius.is_some_and(|r| r < 24));
    assert!(
        side(cx, 53.) < 2.,
        "small marker filled the large footprint"
    );
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: end,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        }),
    );
    let large = f32::from(draft(cx).radius.unwrap());
    assert!(
        (50. ..=58.).contains(&large),
        "radius while dragging: {large}, track {t:?}, pointer {end:?}"
    );
    assert_eq!(track(cx), t, "the slider moved during the gesture");
    assert!(side(cx, large) > 2., "map did not grow during drag");
    assert!(top(cx, large) > 2., "expected a round coral marker");
    assert_eq!(model(cx), original);
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: end,
            click_count: 1,
            ..Default::default()
        }),
    );
    choose(cx, 249., -40.);
    assert_eq!(draft(cx).shape, Shape::Hexagon);
    assert!(
        top(cx, large) < 2.,
        "hexagon still had the circle's curved top"
    );
    assert!(side(cx, large) > 2.);
    assert_eq!(model(cx), original);
    press(h, cx, "escape");
    assert_eq!(model(cx), original);
    assert!(side(cx, large) < 2., "cancel left the preview on the map");
    assert!(
        side(cx, original_radius) > 2.,
        "cancel lost the original note"
    );

    // Re-open using the actual selection action, including when it wraps.
    click(h, cx, pt.0, pt.1);
    click_filter(h, cx, "note-appearance");
    assert_eq!(draft(cx), before);
    choose(cx, 249., -40.);
    let t = track(cx);
    let slider = |fraction: f32| {
        (
            f32::from(t.left() + t.size.width * fraction),
            f32::from(t.center().y),
        )
    };
    drag(h, cx, slider(0.05), slider(0.6));
    let radius = draft(cx).radius.expect("manual size");
    assert!((50..=58).contains(&radius));
    let r = f32::from(radius);
    assert!(side(cx, r) > 2.);
    choose(cx, 266., 40.);
    change_field(cx, "#729fea");
    assert!(side(cx, r) < -5., "HEX input did not preview on the map");
    press(h, cx, "escape");
    assert!(
        side(cx, r) > 2.,
        "cancelled HEX color leaked into the preview"
    );
    assert_eq!(model(cx), original);
    choose(cx, 266., 40.);
    change_field(cx, "#729fea");
    press(h, cx, "enter");
    assert_eq!(draft(cx).color, Some(0x729fea));
    assert!(side(cx, r) < -5., "color missing before Apply");
    choose(cx, 152., 80.);
    assert_eq!(draft(cx).badge_size, videron_map::BadgeSize::Large);

    // Start from Phosphor, then type a Russian name from the other family.
    let icon = |cx: &mut AsyncApp| style_patch(h, cx, r, (-0.5, -0.5, 0.5, 0.5));
    let badge = |cx: &mut AsyncApp, x: f32| style_patch(h, cx, r, (x - 0.24, 0.2, x + 0.24, 0.68));
    let flag = icon(cx);
    choose(cx, -16., 170.);
    choose(cx, 148., 134.);
    change_field(cx, "ракета");
    press(h, cx, "down");
    press(h, cx, "enter");
    assert_eq!(draft(cx).icon, Some("lucide/rocket"));
    assert!(
        style_art_changed(&flag, &icon(cx)),
        "map icon did not change"
    );
    let left = badge(cx, -0.75);
    choose(cx, -108., 134.);
    press(h, cx, "ctrl-f");
    change_field(cx, "phosphor heart");
    press(h, cx, "enter");
    assert_eq!(draft(cx).left_icon, Some("phosphor/heart"));
    assert!(
        style_art_changed(&left, &badge(cx, -0.75)),
        "missing left badge"
    );
    let right = badge(cx, 0.75);
    choose(cx, 46., 134.);
    press(h, cx, "ctrl-f");
    change_field(cx, "lucide camera");
    choose(cx, -117., 208.);
    assert_eq!(draft(cx).right_icon, Some("lucide/camera"));
    let camera = badge(cx, 0.75);
    assert!(style_art_changed(&right, &camera), "missing right badge");
    choose(cx, 239., 80.);
    assert_eq!(draft(cx).badge_size, videron_map::BadgeSize::Hidden);
    assert!(
        style_art_changed(&camera, &badge(cx, 0.75)),
        "badge still visible"
    );
    choose(cx, 152., 80.);
    press(h, cx, "escape"); // Clear the search, leave the panel open.
    let after = draft(cx);
    assert_eq!(model(cx), original, "draft changed model or undo history");
    if dark {
        capture(h, cx, "note-appearance").await;
    }
    choose(cx, 241., 373.);
    assert_eq!(read(cx, "style"), after, "accept");
    assert!(side(cx, r) < -5., "applied appearance differs from preview");
    press(h, cx, "ctrl-z");
    assert_eq!(read(cx, "style"), before, "one step for the whole dialog");
    assert!(side(cx, r) < 2. && side(cx, original_radius) > 2.);
    press(h, cx, "ctrl-y");
    assert_eq!(read(cx, "style"), after);
    assert!(side(cx, r) < -5.);
    let row = batch_row(h, cx, "style", false);
    style_context(h, cx, row);
    choose(cx, -74., 373.);
    assert_eq!(draft(cx), videron_map::Appearance::default());
    press(h, cx, "enter");
    assert_eq!(read(cx, "style"), videron_map::Appearance::default());
    press(h, cx, "ctrl-z");
    assert_eq!(read(cx, "style"), after, "undo reset");

    let row = batch_row(h, cx, "log", false);
    style_context(h, cx, row);
    choose(cx, 78., -40.);
    choose(cx, 118., 40.);
    choose(cx, -117., 208.);
    let t = track(cx);
    let y = f32::from(t.center().y);
    let start = (f32::from(t.left()) + 12., y);
    drag(h, cx, start, (f32::from(t.center().x), y));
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
