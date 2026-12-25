// Exercise a render between the second down and up. Opening the first tab
// changes the window-space origin of the map during this exact interval.
fn transition_double(h: WindowRef, cx: &mut AsyncApp, id: &str) {
    draw(h, cx);
    let (at, original) = h
        .update(cx, |v, w, _| {
            let scene = v.scene();
            let n = scene.nodes.iter().find(|n| n.id == id).unwrap();
            (v.center(w) + scene.camera.screen(n.pos), n.pos)
        })
        .unwrap();
    click(h, cx, at.x, at.y);
    h.update(cx, |v, _, _| v.transition.freeze(30)).unwrap();
    let position = point(px(at.x), px(at.y));
    let button = MouseButton::Left;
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
        h.update(cx, |v, _, cx| {
            assert_eq!(v.preview_id(), Some(id));
            assert_eq!(v.editors.current.as_ref().unwrap().read(cx).id, id);
            assert!(v.draft.is_none(), "double-click started a drag");
            assert_eq!(v.scene().nodes[v.preview.unwrap()].pos, original);
            assert_eq!(v.transition.phase_name(), "opening");
        })
        .unwrap();
    }
}

async fn map_transition_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let theme = stage.strip_prefix("map-transition-").unwrap();
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        assert_eq!(v.tab_height(), 0.);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    check_map_camera(h, cx, 0, false, false, true);
    let camera = |cx: &mut AsyncApp| h.read_with(cx, |v, _| v.scene().camera).unwrap();
    let initial = camera(cx);
    let freeze = |cx: &mut AsyncApp, ms: u64| {
        h.update(cx, |v, _, cx| {
            v.transition.freeze(ms);
            cx.notify()
        })
        .unwrap();
    };
    let phase = |cx: &mut AsyncApp, expected: &str| {
        draw(h, cx);
        h.update(cx, |v, _, _| {
            assert_eq!(v.transition.phase_name(), expected, "{stage}")
        })
        .unwrap();
    };
    let frame = |cx: &mut AsyncApp, ms: u64, expected: &str, shot: &str| {
        freeze(cx, ms);
        phase(cx, expected);
        // Keep this process in one theme for the entire animation, including
        // the frame immediately preceding the opening click.
        AnyWindowHandle::from(h)
            .update(cx, |_, w, _| {
                w.render_to_image()
                    .unwrap()
                    .save(format!("output/map-transition-{shot}-{theme}.png"))
                    .unwrap();
            })
            .unwrap();
    };
    let back = |cx: &mut AsyncApp| {
        freeze(cx, 30);
        press(h, cx, "escape");
        phase(cx, "closing");
        h.update(cx, |v, _, _| {
            assert!(v.preview.is_none() && v.editors.current.is_none())
        })
        .unwrap();
    };
    let settle = |cx: &mut AsyncApp| {
        freeze(cx, 800);
        phase(cx, "idle");
        h.update(cx, |v, _, _| v.transition.unfreeze()).unwrap();
    };

    transition_double(h, cx, "harbor");
    frame(cx, 65, "opening", "open");
    settle(cx);
    back(cx);
    frame(cx, 65, "closing", "close");
    frame(cx, 300, "cue", "cue");
    settle(cx);
    assert_eq!(camera(cx), initial);
    expect_tabs(h, cx, &["Старая гавань"], None);
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;
    let frames = h.read_with(cx, |v, _| v.frames).unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    let extra = h.read_with(cx, |v, _| v.frames).unwrap() - frames;
    println!("{stage} idle frames in 500 ms = {extra}");
    assert!(extra <= 2, "map still animating after return");

    // The tree must not produce either half of the map transition.
    freeze(cx, 30);
    let (x, y) = batch_row(h, cx, "beacon", false);
    click(h, cx, x, y);
    phase(cx, "idle");
    expect_tabs(h, cx, &["Старая гавань", "Маяк"], Some("beacon"));
    press(h, cx, "escape");
    phase(cx, "idle");
    assert_eq!(camera(cx), initial);

    // Switch mid-animation. A stale completion must not return to the map.
    transition_double(h, cx, "harbor");
    let (x, y) = tab_point(h, cx, 1);
    click(h, cx, x, y);
    phase(cx, "idle");
    expect_tabs(h, cx, &["Старая гавань", "Маяк"], Some("beacon"));
    press(h, cx, "ctrl-tab");
    phase(cx, "idle");
    expect_tabs(h, cx, &["Старая гавань", "Маяк"], Some("harbor"));
    press(h, cx, "escape");
    phase(cx, "idle");
    assert_eq!(camera(cx), initial);

    // A linked document inherits a map visit. Switching with Ctrl+Tab above
    // does not. Return to the *last* visited note, without flashing the map.
    transition_double(h, cx, "harbor");
    h.update(cx, |v, w, cx| {
        let other = v
            .scene()
            .nodes
            .iter()
            .position(|n| n.id == "beacon")
            .unwrap();
        v.follow_editor_link(0, other, w, cx);
    })
    .unwrap();
    phase(cx, "idle");
    expect_tabs(h, cx, &["Старая гавань", "Маяк"], Some("beacon"));
    back(cx);
    click(h, cx, 648., 708.);
    phase(cx, "idle");
    assert_eq!(camera(cx), initial);

    // Reduced motion still provides a stationary destination cue.
    let at = h
        .update(cx, |v, w, _| {
            let n = v.scene().nodes.iter().find(|n| n.id == "harbor").unwrap();
            v.center(w) + v.scene().camera.screen(n.pos)
        })
        .unwrap();
    click(h, cx, at.x, at.y);
    cx.update(|cx| cx.set_reduce_motion(true));
    press(h, cx, "enter");
    phase(cx, "idle");
    expect_tabs(h, cx, &["Старая гавань", "Маяк"], Some("harbor"));
    press(h, cx, "escape");
    phase(cx, "cue");
    settle(cx);
    cx.update(|cx| cx.set_reduce_motion(false));
    assert_eq!(camera(cx), initial);
    // A preference change while the editor is appearing must settle the
    // mask immediately, without losing the target of the return marker.
    transition_double(h, cx, "harbor");
    cx.update(|cx| cx.set_reduce_motion(true));
    phase(cx, "idle");
    press(h, cx, "escape");
    frame(cx, 30, "cue", "reduced");
    settle(cx);
    cx.update(|cx| cx.set_reduce_motion(false));
    assert_eq!(camera(cx), initial);

    // An immediate return can be interrupted with the first wheel event.
    transition_double(h, cx, "harbor");
    back(cx);
    let center = h.update(cx, |v, w, _| v.center(w)).unwrap();
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position: point(px(center.x), px(center.y)),
                    delta: ScrollDelta::Pixels(point(px(0.), px(24.))),
                    ..Default::default()
                }),
                cx,
            )
        })
        .unwrap();
    phase(cx, "idle");
    let zoomed = camera(cx);
    assert_ne!(zoomed.zoom, initial.zoom);
    settle(cx);
    assert_eq!(camera(cx), zoomed);

    for id in ["atlas", "shores"] {
        let page = h
            .read_with(cx, |v, _| v.maps.iter().position(|m| m.id == id).unwrap())
            .unwrap();
        camera_action(h, cx, Action::EnterFolder(page));
        check_map_camera(h, cx, page - FOLDERS, true, false, true);
    }
    let nested = camera(cx);
    transition_double(h, cx, "side");
    settle(cx);
    back(cx);
    settle(cx);
    assert_eq!(camera(cx), nested);
    h.update(cx, |v, _, _| {
        assert_eq!(v.maps[v.idx].id, "shores");
        assert!(v.explorer.pane.open && !v.show_tiles());
        assert_eq!(v.maps[FOLDERS].scene.camera, zoomed);
    })
    .unwrap();

    // Simulate a remote move by changing just the projected geometry. Only
    // this case should recenter. Restore the fixture before switching away.
    transition_double(h, cx, "side");
    settle(cx);
    let moved = p(2700., -1800.);
    let original = h
        .update(cx, |v, _, _| {
            std::mem::replace(&mut v.scene_mut().nodes[0].pos, moved)
        })
        .unwrap();
    back(cx);
    settle(cx);
    assert_eq!(camera(cx).center, moved);
    assert_eq!(camera(cx).zoom, nested.zoom);
    h.update(cx, |v, _, cx| {
        v.scene_mut().nodes[0].pos = original;
        v.scene_mut().camera = nested;
        cx.notify();
    })
    .unwrap();

    transition_double(h, cx, "side");
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "transition cleared by session lock", |v| {
        v.shielded() && v.io.store.is_none()
    })
    .await;
    phase(cx, "idle");
}
