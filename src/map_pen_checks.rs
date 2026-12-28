fn map_camera_input(h: WindowRef, cx: &mut AsyncApp, event: PlatformInput) -> videron_map::Camera {
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
    draw(h, cx);
    h.read_with(cx, |v, _| v.scene().camera).unwrap()
}

// Exercise the actual map hit target, including the free folder's zoom limits.
fn check_map_trackpad(h: WindowRef, cx: &mut AsyncApp, limit: f32) {
    use gpui::TouchPhase::{Ended, Moved, Started};
    let positions = |v: &MapView| v.scene().nodes.iter().map(|n| n.pos).collect::<Vec<_>>();
    let anchor = p(-84., -96.);
    let (saved, notes, at) = h
        .update(cx, |v, w, cx| {
            let saved = v.scene().camera;
            v.scene_mut().camera.zoom = 1.25;
            cx.notify();
            (saved, positions(v), v.center(w) + anchor)
        })
        .unwrap();
    draw(h, cx);
    let position = point(px(at.x), px(at.y));
    let scroll = |touch_phase, delta, platform| {
        PlatformInput::Scroll(ScrollEvent {
            position,
            touch_phase,
            delta,
            modifiers: Modifiers {
                platform,
                ..Default::default()
            },
            ..Default::default()
        })
    };
    let mut camera = h.read_with(cx, |v, _| v.scene().camera).unwrap();
    for (touch_phase, d) in [
        (Started, p(0., 0.)),
        (Moved, p(12., -7.5)),
        (Moved, p(-3., 0.)),
        (Ended, p(0., 0.)),
        (Started, p(1., 2.)),
        (Ended, p(0., -3.)),
    ] {
        let before = camera;
        let delta = ScrollDelta::Pixels(point(px(d.x), px(d.y)));
        camera = map_camera_input(h, cx, scroll(touch_phase, delta, false));
        assert_eq!(camera.zoom, 1.25);
        assert!((camera.screen(before.world(anchor)) - anchor - d).norm2() < 0.001);
    }
    let fixed = camera.world(anchor);
    for (platform, delta) in [
        (true, ScrollDelta::Pixels(point(px(0.), px(24.)))),
        (false, ScrollDelta::Lines(point(0., 1.))),
    ] {
        let before = camera.zoom;
        camera = map_camera_input(h, cx, scroll(Moved, delta, platform));
        assert!(camera.zoom > before);
        assert!((camera.screen(fixed) - anchor).norm2() < 0.001);
    }
    let zoom = camera.zoom;
    for (phase, delta, expected) in [
        (Started, 0.25, zoom * 1.25),
        (Moved, -0.2, zoom),
        (Ended, 0.25, zoom * 1.25),
        (Started, 0., zoom * 1.25),
        (Moved, 3., limit),
        (Ended, 0., limit),
    ] {
        let pinch = PlatformInput::Pinch(PinchEvent {
            position,
            phase,
            delta,
            modifiers: Modifiers::default(),
        });
        camera = map_camera_input(h, cx, pinch);
        assert!((camera.zoom - expected).abs() < 0.0001);
        assert!((camera.screen(fixed) - anchor).norm2() < 0.001);
    }
    h.update(cx, |v, _, cx| {
        assert_eq!(positions(v), notes);
        v.scene_mut().camera = saved;
        v.explorer.reading.reset();
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
}

// The native input bridge dispatches into the same active map as the mouse.
// Inject logical points relative to its actual centre, independent of DPI.
async fn map_pen(h: WindowRef, cx: &mut AsyncApp) {
    use videron_map::{ink::InkShape, stroke::Profile};
    check_map_trackpad(h, cx, 5.);
    let (center, camera, original) = h
        .update(cx, |v, w, cx| {
            v.act(Action::Ink(InkAction::Tool(sketch::Tool::Pen)), w, cx);
            (v.center(w), v.scene().camera, v.maps[v.idx].ink.clone())
        })
        .unwrap();
    draw(h, cx);
    let send = |cx: &mut AsyncApp, id, phase: &'static str, x: f32, y: f32, pressure| {
        crate::pen_input::inject(h, cx, id, phase, (center.x + x, center.y + y), pressure);
        draw(h, cx);
    };
    let current = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, _| {
            (
                v.scene().camera,
                v.maps[v.idx].ink.clone(),
                v.drawing.active(),
            )
        })
        .unwrap()
    };
    let anchor = camera.world(p(190., -55.));
    send(cx, 1, "down", 100., -72., None);
    send(cx, 1, "move", 120., -55., None);
    assert!(current(cx).2, "first touch should begin a pen preview");
    send(cx, 2, "down", 260., -55., None);
    assert!(!current(cx).2, "second touch cancels the draft");
    send(cx, 1, "move", 100., -75., None);
    send(cx, 2, "move", 280., -75., None);
    let pinched = current(cx).0;
    assert!((pinched.zoom - camera.zoom * 180. / 140.).abs() < 0.0001);
    assert!((pinched.screen(anchor) - p(190., -75.)).norm2() < 0.001);
    send(cx, 2, "up", 280., -75., None);
    send(cx, 1, "move", 220., -85., None);
    send(cx, 1, "up", 220., -85., None);
    assert_eq!(
        current(cx),
        (pinched, original.clone(), false),
        "no ink from a pinch"
    );
    // A canceled stroke and a palm contact during the next stroke must
    // neither produce a second mark nor invalidate the pressure samples.
    send(cx, 3, "down", 120., -40., Some(0.25));
    send(cx, 3, "move", 150., -20., Some(0.75));
    send(cx, 3, "cancel", 150., -20., Some(0.));
    assert_eq!(
        current(cx),
        (pinched, original.clone(), false),
        "cancel should discard preview"
    );
    send(cx, 4, "down", 110., 10., Some(0.125));
    send(cx, 4, "move", 135., -20., Some(0.25));
    let pan = PlatformInput::Scroll(ScrollEvent {
        position: point(px(center.x + 135.), px(center.y - 20.)),
        delta: ScrollDelta::Pixels(point(px(18.), px(-12.))),
        ..Default::default()
    });
    assert_eq!(map_camera_input(h, cx, pan), pinched);
    assert!(current(cx).2, "scroll must not interrupt a pen stroke");
    send(cx, 5, "down", 160., 90., None);
    send(cx, 4, "move", 168., -40., Some(0.5));
    send(cx, 5, "up", 160., 90., None);
    send(cx, 4, "move", 191., -24., Some(0.875));
    send(cx, 4, "move", 212., 22., Some(1.));
    send(cx, 4, "move", 232., 33., Some(0.625));
    send(cx, 4, "move", 260., 14., Some(0.25));
    send(cx, 4, "up", 284., -19., Some(0.));
    let finished = current(cx);
    assert_eq!(finished.0, pinched);
    assert!(!finished.2);
    assert_eq!(finished.1.len(), original.len() + 1);
    let InkShape::Pen(points) = &finished.1.last().unwrap().shape else {
        panic!("missing map stroke")
    };
    assert_eq!(points.len(), 8);
    assert_eq!(
        points.profile(),
        &Profile::Recorded([0.125, 0.25, 0.5, 0.875, 1., 0.625, 0.25, 0.25].into())
    );
    capture(h, cx, "canvas-map-pen").await;
    press(h, cx, "ctrl-z");
    assert_eq!(current(cx), (pinched, original.clone(), false));
    press(h, cx, "ctrl-y");
    assert_eq!(current(cx), finished);
    press(h, cx, "ctrl-z");
    assert_eq!(current(cx), (pinched, original, false));
    h.update(cx, |v, w, cx| {
        v.act(Action::Ink(InkAction::Done), w, cx);
        v.scene_mut().camera = camera;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    // Taking over a note drag must also revert its temporary position.
    let note = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, _| (v.scene().nodes[0].pos, v.draft.is_some()))
            .unwrap()
    };
    let original = note(cx);
    let at = camera.screen(original.0);
    send(cx, 6, "down", at.x, at.y, None);
    send(cx, 6, "move", at.x + 52., at.y - 16., None);
    let moved = note(cx);
    assert!(moved.1 && moved.0 != original.0, "preview the note drag");
    send(cx, 7, "down", at.x + 170., at.y, None);
    assert_eq!(note(cx), original, "pinch rolls back a pending note move");
    send(cx, 6, "up", at.x + 52., at.y - 16., None);
    send(cx, 7, "up", at.x + 170., at.y, None);
    assert_eq!(note(cx), original);
}
