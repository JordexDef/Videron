// Exercise real key down / key up pairs. dispatch_keystroke alone cannot
// distinguish tapping Space from a pan with a held key.
async fn quick_look_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, w, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.focus.focus(w, cx);
        v.scene_mut().camera.center = p(0., 0.);
        v.scene_mut().camera.zoom = 1.;
        v.scene_mut().finish_layout();
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let at = |cx: &mut AsyncApp, id: &str| {
        h.update(cx, |v, w, _| {
            let n = v.scene().nodes.iter().find(|n| n.id == id).unwrap();
            let loc = v.center(w) + v.scene().camera.screen(n.pos);
            (loc.x, loc.y)
        })
        .unwrap()
    };
    let input = |cx: &mut AsyncApp, event: PlatformInput| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
    };
    let hover = |cx: &mut AsyncApp, (x, y): (f32, f32)| {
        input(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(y)),
                ..Default::default()
            }),
        );
        draw(h, cx);
    };
    let down = |cx: &mut AsyncApp, is_held: bool| {
        input(
            cx,
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke::parse("space").unwrap(),
                is_held,
                prefer_character_input: false,
            }),
        )
    };
    let up = |cx: &mut AsyncApp| {
        input(
            cx,
            PlatformInput::KeyUp(KeyUpEvent {
                keystroke: Keystroke::parse("space").unwrap(),
            }),
        );
        draw(h, cx);
    };
    let tap = |cx: &mut AsyncApp| {
        down(cx, false);
        up(cx)
    };
    let check = |cx: &mut AsyncApp, expected: Option<(&str, usize, usize)>| {
        h.update(cx, |v, w, _| {
            assert_eq!(
                v.explorer.look.selected(),
                expected,
                "{stage} at {:?}, map focus {}, page {}, tiles {}, listing {}",
                w.mouse_position(),
                v.focus.is_focused(w),
                v.idx,
                v.show_tiles(),
                v.listing()
            );
            assert!(v.io.dialog.is_none() && v.io.private.is_none() && v.editors.current.is_none());
            assert!(!v.space && v.preview.is_none());
        })
        .unwrap();
    };
    let camera = |cx: &mut AsyncApp| h.update(cx, |v, _, _| v.scene().camera).unwrap();
    let trip = at(cx, "trip");
    hover(cx, trip);
    let initial = camera(cx);
    tap(cx);
    check(cx, Some(("trip", 0, 3)));
    // GPUI does not schedule frames for hidden windows. Let each media
    // worker complete and draw the result before inspecting the next one.
    for _ in 0..200 {
        draw(h, cx);
        if h.update(cx, |v, _, cx| v.explorer.look.loaded_media(cx) == 2)
            .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(12))
            .await;
    }
    h.update(cx, |v, _, cx| {
        assert_eq!(v.explorer.look.loaded_media(cx), 2)
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("quick-{stage}"));
    press(h, cx, "delete");
    press(h, cx, "ctrl-k");
    check(cx, Some(("trip", 0, 3)));
    press(h, cx, "left");
    check(cx, Some(("log", 2, 3)));
    filter_snapshot(h, cx, &format!("quick-private-{stage}"));
    click_filter(h, cx, "look-next");
    check(cx, Some(("trip", 0, 3)));
    press(h, cx, "right");
    check(cx, Some(("csv", 1, 3)));
    filter_snapshot(h, cx, &format!("quick-csv-{stage}"));
    tap(cx);
    check(cx, None);
    assert_eq!(camera(cx), initial);
    // Hover wins over an unrelated selection, a keyboard tap on empty
    // space uses exactly one selected node. Multi-selection stays intact.
    click(h, cx, trip.0, trip.1);
    let csv = at(cx, "csv");
    hover(cx, csv);
    tap(cx);
    check(cx, Some(("csv", 1, 3)));
    press(h, cx, "escape");
    hover(cx, (trip.0, trip.1 + 145.));
    tap(cx);
    check(cx, Some(("trip", 0, 3)));
    click_filter(h, cx, "look-close");
    check(cx, None);
    press(h, cx, "ctrl-a");
    tap(cx);
    check(cx, None);
    press(h, cx, "escape");
    hover(cx, trip);
    down(cx, false);
    cx.background_executor()
        .timer(Duration::from_millis(370))
        .await;
    down(cx, true);
    up(cx);
    check(cx, None);
    down(cx, false);
    drag(h, cx, trip, (trip.0 + 58., trip.1 + 12.));
    up(cx);
    check(cx, None);
    assert_ne!(camera(cx), initial);
    let pos = at(cx, "trip");
    hover(cx, pos);
    down(cx, false);
    input(
        cx,
        PlatformInput::Scroll(ScrollEvent {
            position: point(px(pos.0), px(pos.1)),
            delta: ScrollDelta::Pixels(point(px(0.), px(24.))),
            ..Default::default()
        }),
    );
    up(cx);
    check(cx, None);
    // List order is by name rather than the map's record order.
    camera_action(h, cx, Action::Browse(Browse::List(true)));
    let row = batch_row(h, cx, "csv", true);
    hover(cx, row);
    let index = h
        .update(cx, |v, _, _| {
            v.explorer
                .entries
                .iter()
                .filter_map(|row| row.note)
                .position(|i| v.scene().nodes[i].id == "csv")
                .unwrap()
        })
        .unwrap();
    tap(cx);
    check(cx, Some(("csv", index, 3)));
    press(h, cx, "escape");
    check(cx, None);
    camera_action(h, cx, Action::Browse(Browse::List(false)));
    if h.read_with(cx, |v, _| v.explorer.collapsed.contains(&1))
        .unwrap()
    {
        camera_action(h, cx, Action::Browse(Browse::Fold(1)));
    }
    let row = batch_row(h, cx, "one", false);
    hover(cx, row);
    tap(cx);
    check(cx, Some(("one", 0, 1)));
    press(h, cx, "right");
    check(cx, Some(("one", 0, 1)));
    click_filter(h, cx, "look-open");
    wait_for(h, cx, "open quick look in editor", |v| {
        v.preview_id() == Some("one") && v.editors.current.is_some()
    })
    .await;
    press(h, cx, "escape");
    draw(h, cx);
    h.update(cx, |v, _, _| {
        assert!(v.show_tiles() && !v.explorer.look.open());
    })
    .unwrap();
    press(h, cx, "home");
    tap(cx);
    check(cx, Some(("one", 0, 1)));
    press(h, cx, "enter");
    wait_for(h, cx, "enter opens editor", |v| {
        v.preview_id() == Some("one") && v.editors.current.is_some()
    })
    .await;
    press(h, cx, "escape");
    camera_action(h, cx, Action::Browse(Browse::Jump(0)));
    let pos = at(cx, "trip");
    hover(cx, pos);
    tap(cx);
    check(cx, Some(("trip", 0, 3)));
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    check(cx, None);
    let pos = at(cx, "trip");
    hover(cx, pos);
    tap(cx);
    check(cx, Some(("trip", 0, 1)));
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "clear quick look on lock", |v| {
        v.access.frozen.is_some() && v.io.store.is_none() && !v.explorer.look.open()
    })
    .await;
}
