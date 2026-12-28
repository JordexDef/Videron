// Smoke windows can be hidden and receive no OS frame callbacks. Drive
// the clock through real GPUI draws until the entrance or fade is complete.
async fn settle_reading_card(h: WindowRef, cx: &mut AsyncApp, expected: Option<&str>) {
    for _ in 0..80 {
        draw(h, cx);
        let done = h
            .update(cx, |v, _, _| match v.explorer.reading.info() {
                Some((node, _, _, _, opacity, _, _)) => {
                    expected == Some(v.scene().nodes[node].id.as_str()) && opacity >= 0.999
                }
                None => expected.is_none(),
            })
            .unwrap();
        if done {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    let current = h.update(cx, |v, _, _| v.explorer.reading.info()).unwrap();
    panic!("expected reading card {expected:?}, found {current:?}");
}

// Dispatch GPUI input, measuring each button from the live card, since
// its height changes with the selected passage and the theme.
async fn map_reading_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let dark = stage.ends_with("-dark");
    let reopen = stage.starts_with("map-reading-reopen-");
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        // Keep the camera centre on blank space to distinguish hover
        // from the ordinary note nearest the centre when zooming.
        v.scene_mut().camera.center = p(0., 0.);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let absent = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, _| {
            assert!(
                v.explorer.reading.info().is_none(),
                "{stage}: unexpected card"
            )
        })
        .unwrap();
    };
    let zoom = |cx: &mut AsyncApp, z: f32| {
        let factor = h.update(cx, |v, _, _| z / v.scene().camera.zoom).unwrap();
        camera_action(h, cx, Action::Zoom(factor));
    };
    let hover = |cx: &mut AsyncApp, id: &str| {
        let at = h
            .update(cx, |v, w, _| {
                let scene = v.scene();
                let relative = if id.is_empty() {
                    p(0., 0.)
                } else {
                    let node = scene.nodes.iter().find(|n| n.id == id).unwrap();
                    scene.camera.screen(node.pos)
                };
                v.center(w) + relative
            })
            .unwrap();
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: point(px(at.x), px(at.y)),
                        ..Default::default()
                    }),
                    cx,
                )
            })
            .unwrap();
        draw(h, cx);
    };
    let check = |cx: &mut AsyncApp, index: usize, pinned: bool| {
        h.update(cx, |v, _, _| {
            let (node, i, count, pin, alpha, _, _) =
                v.explorer.reading.info().expect("visible reading card");
            assert_eq!(v.scene().nodes[node].id, "coast");
            assert_eq!((i, count, pin), (index, 4, pinned), "{stage}");
            assert!(alpha > 0.99);
        })
        .unwrap();
    };
    let button = |cx: &mut AsyncApp, x: f32, y: f32| {
        let at = h
            .update(cx, |v, w, _| {
                let (_, _, _, _, _, origin, size) =
                    v.explorer.reading.info().expect("card before click");
                let x = if x < 0. { size.x + x } else { x };
                let y = if y < 0. { size.y + y } else { y };
                v.center(w) + origin + p(x, y)
            })
            .unwrap();
        click(h, cx, at.x, at.y);
        draw(h, cx);
    };
    absent(cx);
    if stage.starts_with("map-reading-folder-") {
        camera_action(h, cx, Action::EnterFolder(FOLDERS+1));
        if let Some(at) = h.update(cx, |v,w,_| v.show_tiles().then(|| v.center(w)-v.extent(w)*0.5+p(123.,30.))).unwrap(){
            click(h,cx,at.x,at.y);
            draw(h,cx);
        }
        h.update(cx, |v,_,_| {
            assert!(v.explorer.pane.open && !v.show_tiles());
            v.scene_mut().camera.center=p(0.,0.);
        }).unwrap();
        zoom(cx,2.);
        settle_reading_card(h,cx,Some("same")).await;
        // Allow already scheduled frames to drain before checking for an idle redraw loop.
        cx.background_executor().timer(Duration::from_millis(170)).await;
        let frames=h.read_with(cx,|v,_|v.frames).unwrap();
        cx.background_executor().timer(Duration::from_millis(500)).await;
        let extra=h.read_with(cx,|v,_|v.frames).unwrap()-frames;
        println!("{stage} idle frames in 500 ms = {extra}");
        assert!(extra<=2);
        switch(h,cx,"Работа");
        active(h,cx,"Работа").await;
        draw(h,cx);
        absent(cx);
        zoom(cx,2.);
        hover(cx,"same");
        settle_reading_card(h,cx,Some("same")).await;
        cx.update(|cx| session::lock_all(cx));
        wait_for(h,cx,"clear card on session lock",|v| v.access.frozen.is_some() && v.io.store.is_none()).await;
        absent(cx);
        return;
    }
    zoom(cx, 1.);
    hover(cx, "coast");
    absent(cx);
    if !reopen {
        // Zoom alone must not open a quick note under the camera centre.
        h.update(cx, |v, _, _| {
            let tide = v.scene().nodes.iter().find(|n| n.id == "tide").unwrap().pos;
            v.scene_mut().camera.center = tide;
        })
        .unwrap();
        zoom(cx, 2.);
        absent(cx);
        zoom(cx, 1.);
        h.update(cx, |v, _, _| {
            let at = v.scene().nodes.iter().find(|n| n.id == "coast").unwrap().pos;
            v.scene_mut().camera.center = at;
            // Opening an already zoomed-in map is not a request to read.
            v.scene_mut().camera.zoom = 2.;
        }).unwrap();
        draw(h, cx);
        absent(cx);
        zoom(cx, 1.7);
        absent(cx);
        zoom(cx, 1.8);
        settle_reading_card(h, cx, Some("coast")).await;
        zoom(cx, 1.685);
        let alpha = h.update(cx, |v, _, _| v.explorer.reading.info().unwrap().4).unwrap();
        assert!((0.48..0.52).contains(&alpha));
        zoom(cx, 1.60);
        absent(cx);
        zoom(cx, 2.);
        settle_reading_card(h, cx, Some("coast")).await;
        press(h, cx, "escape");
        draw(h,cx);
        absent(cx);
        for dx in [220.,230.] {
            let at = h.update(cx, |v,w,_| v.center(w) + p(dx,110.)).unwrap();
            AnyWindowHandle::from(h).update(cx, |_,w,cx| {
                w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(at.x),px(at.y)),
                    ..Default::default()
                }),cx)
            }).unwrap();
            draw(h,cx);
            absent(cx);
        }
        hover(cx, "coast");
        settle_reading_card(h, cx, Some("coast")).await;
        // Scroll on the card itself. It must forward the wheel once and
        // preserve the same world location under the cursor.
        let (at,rel,before) = h.update(cx, |v,w,_| {
            let info = v.explorer.reading.info().unwrap();
            let rel = info.5 + p(70., 60.);
            (v.center(w)+rel, rel, v.scene().camera)
        }).unwrap();
        AnyWindowHandle::from(h).update(cx, |_,w,cx| {
            let position = point(px(at.x),px(at.y));
            w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent {position,..Default::default()}),cx);
            w.dispatch_event(PlatformInput::Scroll(ScrollEvent {
                position,
                delta: ScrollDelta::Lines(point(0., 1.)),
                ..Default::default()
            }),cx);
        }).unwrap();
        draw(h,cx);
        let mut expected = before;
        expected.wheel(rel, p(0.,-24.), false);
        h.update(cx, |v,_,_| {
            assert_eq!(v.scene().camera,expected);
            assert!(v.explorer.reading.info().is_some());
        }).unwrap();
        // A two-finger pan over the same card moves the map exactly once
        // and must not arm a new card at high zoom.
        let pan = PlatformInput::Scroll(ScrollEvent {
            position: point(px(at.x), px(at.y)),
            delta: ScrollDelta::Pixels(point(px(8.), px(-5.))),
            ..Default::default()
        });
        let moved = map_camera_input(h, cx, pan);
        assert_eq!(moved.zoom, expected.zoom);
        assert!((moved.screen(expected.world(rel)) - rel - p(8., -5.)).norm2() < 0.001);
        absent(cx);
        zoom(cx, 1.);
        h.update(cx, |v, _, _| v.scene_mut().camera.center = p(0., 0.))
            .unwrap();
    }
    zoom(cx, 2.);
    if !reopen {
        camera_action(h, cx, Action::ReadOnZoom);
        hover(cx, "coast");
        absent(cx);
        camera_action(h, cx, Action::ReadOnZoom);
        hover(cx, "tide");
        settle_reading_card(h, cx, Some("tide")).await;
        hover(cx, "");
        settle_reading_card(h, cx, None).await;
    }
    hover(cx, "coast");
    settle_reading_card(h, cx, Some("coast")).await;
    if reopen {
        check(cx, 1, true);
        button(cx, -25., -23.);
        check(cx, 1, false);
        wait_for(h, cx, "unpin on restart", |v| v.io.auto.saved()).await;
        zoom(cx, 1.);
        absent(cx);
        return;
    }
    check(cx, 0, false);
    button(cx, 101., -23.);
    check(cx, 1, false);
    button(cx, 101., -23.);
    check(cx, 2, false);
    if dark {
        capture(h, cx, "map-reading-table").await;
    }
    button(cx, 101., -23.);
    check(cx, 3, false);
    if dark {
        capture(h, cx, "map-reading-image").await;
    }
    button(cx, 25., -23.);
    button(cx, 25., -23.);
    check(cx, 1, false);
    button(cx, -25., -23.);
    check(cx, 1, true);
    if dark {
        capture(h, cx, "map-reading").await;
    }
    wait_for(h, cx, "save selected fragment", |v| v.io.auto.saved()).await;
    button(cx, -23., 23.);
    absent(cx);
    zoom(cx, 1.);
    zoom(cx, 2.);
    hover(cx, "coast");
    settle_reading_card(h, cx, Some("coast")).await;
    check(cx, 1, true);
    button(cx, 60., 23.);
    absent(cx);
    h.update(cx, |v, _, cx| {
        assert_eq!(v.preview_id(), Some("coast"));
        let doc = &v.editors.current.as_ref().unwrap().read(cx).doc;
        // The empty paragraph between the two excerpts must still count.
        assert_eq!(doc.caret.row, 2);
        assert_eq!(doc.caret, doc.anchor);
        assert!(!doc.can_undo(false) && !doc.can_undo(true));
    })
    .unwrap();
    camera_action(h, cx, Action::Close);
    draw(h, cx);
    absent(cx);
    h.update(cx, |v, _, _| {
        assert!(v.preview.is_none() && !v.io.auto.dirty())
    })
    .unwrap();
}
