// Hidden GPUI windows don't receive every animation tick. Drive frames
// through the same map paint path and inspect the fully visible card.
async fn route_arrival(
    h: WindowRef,
    cx: &mut AsyncApp,
    raw: usize,
    count: usize,
    note: &str,
    fragment: usize,
) {
    for _ in 0..110 {
        draw(h, cx);
        let done = h
            .update(cx, |v, _, _| {
                assert_eq!(v.explorer.routes.status(), ("play", raw, count));
                let Some((node, selected, _, _, opacity, _, _)) = v.explorer.reading.info() else {
                    return false;
                };
                if opacity < 0.999 || selected != fragment {
                    return false;
                }
                let scene = v.scene();
                if !(1.349..=2.251).contains(&scene.camera.zoom) {
                    return false;
                }
                if note == "side" {
                    // Both nested folders are closed. The outermost folder must
                    // be the destination, not the nested note's local (0,0).
                    assert_eq!(v.idx, FOLDERS);
                    let marker = &v.maps[FOLDERS].markers[0];
                    assert_eq!(marker.title, "Путеводитель");
                    scene.camera.screen(marker.pos).norm2() < 1.
                } else {
                    scene.nodes.get(node).is_some_and(|n| n.id == note)
                }
            })
            .unwrap();
        if done {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    let snapshot = h
        .update(cx, |v, _, _| (v.scene().camera, v.explorer.reading.info()))
        .unwrap();
    panic!("route did not settle on {note} #{fragment} ({raw}/{count}): {snapshot:?}");
}

async fn route_return(h: WindowRef, cx: &mut AsyncApp, original: videron_map::Camera) {
    for _ in 0..90 {
        draw(h, cx);
        let done = h
            .update(cx, |v, _, _| {
                if v.explorer.routes.status().0 == "return" {
                    return false;
                }
                assert_eq!(v.explorer.routes.status().0, "off");
                assert!(v.explorer.reading.info().is_none());
                assert_eq!(v.idx, FOLDERS);
                assert_eq!(v.scene().camera, original);
                assert!(v.preview.is_none());
                true
            })
            .unwrap();
        if done {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    panic!("return trip did not finish");
}

async fn map_routes_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::map_routes::Cmd;
    active(h, cx, "Личное").await;
    let reopen = stage.starts_with("map-routes-reopen-");
    let dark = stage.ends_with("-dark");
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        let camera = &mut v.scene_mut().camera;
        camera.center = p(12., -8.);
        camera.zoom = 1.08;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let status = |cx: &mut AsyncApp| h.update(cx, |v, _, _| v.explorer.routes.status()).unwrap();
    let command = |cx: &mut AsyncApp, cmd| {
        h.update(cx, |v, w, cx| v.route_cmd(cmd, w, cx)).unwrap();
        draw(h, cx);
    };
    let pick = |cx: &mut AsyncApp, id: &str| {
        let at = h
            .update(cx, |v, w, _| {
                let scene = v.scene();
                let node = scene.nodes.iter().find(|n| n.id == id).unwrap();
                v.center(w) + scene.camera.screen(node.pos)
            })
            .unwrap();
        click(h, cx, at.x, at.y);
        draw(h, cx);
    };
    let rename = |cx: &mut AsyncApp, name: &str| {
        h.update(cx, |v, w, cx| {
            let input = v.explorer.routes.input().unwrap();
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
            input.update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..usize::MAX), name, w, cx)
            });
        })
        .unwrap();
    };
    assert_eq!(status(cx).0, "off");
    // Open the actual View menu and select its Routes row.
    click_filter(h, cx, "map-view-menu");
    click_filter(h, cx, "map-routes");
    draw(h, cx);
    assert_eq!(status(cx).0, "list");
    let original = h.update(cx, |v, _, _| v.scene().camera).unwrap();

    if stage.starts_with("map-routes-refresh-") {
        // Publish revisions to the real store directly, bypassing the editor.
        // Deleted references are retained on disk but skipped in the player.
        let revise = |cx: &mut AsyncApp, a: usize, b: usize| {
            h.update(cx, |v, _, cx| {
                let store = v.io.store.as_mut().unwrap();
                let mut route = store.routes().remove(0);
                route.stops.swap(a, b);
                store.save_route(&route).unwrap();
                v.schedule_save(cx);
                cx.notify();
            })
            .unwrap();
            draw(h, cx);
        };
        cx.update(|cx| cx.set_reduce_motion(true));
        command(cx, Cmd::Play(0));
        h.update(cx, |v, _, _| {
            assert!(
                v.route_target().is_some(),
                "reduced motion must skip the camera flight"
            );
            let card = v.explorer.reading.info().expect("card on first frame");
            assert_eq!(card.4, 1., "reduced motion must also skip the card fade");
        })
        .unwrap();
        cx.update(|cx| cx.set_reduce_motion(false));
        route_arrival(h, cx, 0, 3, "start", 0).await;
        press(h, cx, "right");
        route_arrival(h, cx, 2, 3, "middle", 0).await;
        // The current slot became unavailable. Continue forward even
        // though the previous slot is closer.
        revise(cx, 1, 2);
        route_arrival(h, cx, 4, 3, "end", 0).await;
        // At the last slot, the fallback must be the last readable stop.
        revise(cx, 3, 4);
        route_arrival(h, cx, 3, 3, "end", 0).await;
        wait_for(h, cx, "updated stops saved during playback", |v| {
            v.io.auto.saved()
        })
        .await;
        press(h, cx, "home");
        route_arrival(h, cx, 0, 3, "start", 0).await;
        cx.update(|cx| session::lock_all(cx));
        wait_for(h, cx, "clear route during lock", |v| {
            v.access.frozen.is_some() && v.io.store.is_none()
        })
        .await;
        assert_eq!(status(cx), ("off", 0, 0));
        h.update(cx, |v, _, _| assert!(v.explorer.reading.info().is_none()))
            .unwrap();
        return;
    }
    if reopen {
        assert_eq!(status(cx), ("list", 0, 3));
        command(cx, Cmd::Play(2));
        route_arrival(h, cx, 0, 4, "harbor", 0).await;
        press(h, cx, "end");
        route_arrival(h, cx, 3, 4, "harbor", 1).await;
        command(cx, Cmd::Exit);
        route_return(h, cx, original).await;
        command(cx, Cmd::List);
        command(cx, Cmd::Remove(2));
        assert_eq!(status(cx).2, 3);
        command(cx, Cmd::CancelDelete);
        command(cx, Cmd::Delete(2));
        assert_eq!(status(cx).2, 3, "confirmation is required");
        command(cx, Cmd::Remove(2));
        command(cx, Cmd::Delete(2));
        assert_eq!(status(cx), ("list", 0, 2));
        wait_for(h, cx, "save route removal", |v| v.io.auto.saved()).await;
        return;
    }
    assert_eq!(status(cx), ("list", 0, 2));
    // The second route has no playable stops. Its Edit and Remove actions
    // remain accessible, but the disabled Play button is skipped both ways.
    for (key, selected) in [
        ("home", Cmd::Play(0)),
        ("up", Cmd::New),
        ("down", Cmd::Play(0)),
        ("down", Cmd::Edit(0)),
        ("down", Cmd::Remove(0)),
        ("down", Cmd::Edit(1)),
        ("up", Cmd::Remove(0)),
        ("enter", Cmd::CancelDelete),
        ("shift-tab", Cmd::Delete(0)),
        ("tab", Cmd::CancelDelete),
        ("up", Cmd::Delete(0)),
        ("escape", Cmd::Remove(0)),
    ] {
        press(h, cx, key);
        h.read_with(cx, |v, _| {
            assert_eq!(v.explorer.routes.status(), ("list", 0, 2));
            assert_eq!(
                v.explorer.routes.selected_command(),
                Some(selected),
                "{key}"
            );
        })
        .unwrap();
    }
    let outside = h.update(cx, |v, w, _| v.center(w) - p(170., 70.)).unwrap();
    click(h, cx, outside.x, outside.y);
    draw(h, cx);
    assert_eq!(status(cx).0, "off", "outside click closes the catalog");
    command(cx, Cmd::List);
    command(cx, Cmd::Play(1));
    assert_eq!(status(cx).0, "list", "all stops missing or private");
    command(cx, Cmd::Play(0));
    route_arrival(h, cx, 2, 2, "side", 0).await;
    press(h, cx, "right");
    // The fallback is the pinned paragraph, not the first one.
    route_arrival(h, cx, 4, 2, "harbor", 2).await;
    press(h, cx, "escape");
    route_return(h, cx, original).await;
    command(cx, Cmd::List);
    command(cx, Cmd::New);
    rename(cx, "Один день у моря");
    press(h, cx, "enter");
    pick(cx, "log");
    assert_eq!(status(cx), ("edit", 0, 0), "locked stop must stay private");
    command(cx, Cmd::Save);
    assert_eq!(status(cx).0, "edit", "empty route must not be stored");
    pick(cx, "harbor");
    pick(cx, "harbor");
    assert_eq!(status(cx), ("edit", 0, 1), "accidental double click");
    cx.background_executor()
        .timer(Duration::from_millis(480))
        .await;
    pick(cx, "harbor");
    assert_eq!(
        status(cx),
        ("edit", 1, 2),
        "an intentional consecutive visit is allowed"
    );
    command(cx, Cmd::Change(1, 0));
    pick(cx, "beacon");
    pick(cx, "ridge");
    pick(cx, "harbor");
    assert_eq!(status(cx), ("edit", 3, 4));
    draw(h, cx);
    let top_right = h
        .update(cx, |v, w, _| {
            v.center(w) + p(v.extent(w).x / 2., -v.extent(w).y / 2.)
        })
        .unwrap();
    click(h, cx, top_right.x - 245., top_right.y + 164.);
    draw(h, cx);
    command(cx, Cmd::Change(1, 1));
    draw(h, cx);
    click(h, cx, top_right.x - 281., top_right.y + 221.);
    draw(h, cx);
    if dark {
        capture(h, cx, "map-route-fragments").await;
    }
    command(cx, Cmd::Fragment(Some(0)));
    command(cx, Cmd::Choose(3));
    command(cx, Cmd::Fragment(Some(1)));
    if dark {
        capture(h, cx, "map-route-edit").await;
    }
    command(cx, Cmd::Save);
    assert_eq!(status(cx), ("list", 0, 3));
    if dark {
        capture(h, cx, "map-route-catalog").await;
    }
    wait_for(h, cx, "save route draft", |v| v.io.auto.saved()).await;

    // Esc in a text field only blurs the field. Closing the draft after
    // changing it must leave the saved name and all four visits intact.
    command(cx, Cmd::Edit(2));
    rename(cx, "Временный вариант");
    press(h, cx, "escape");
    assert_eq!(status(cx).0, "edit");
    command(cx, Cmd::Change(1, 0));
    assert_eq!(status(cx).2, 3);
    press(h, cx, "escape");
    assert_eq!(status(cx).0, "off");
    // Open the actual View menu and select its Routes row.
    click_filter(h, cx, "map-view-menu");
    click_filter(h, cx, "map-routes");
    draw(h, cx);
    assert_eq!(status(cx).0, "list");
    command(cx, Cmd::Play(2));
    route_arrival(h, cx, 0, 4, "harbor", 0).await;
    press(h, cx, "right");
    route_arrival(h, cx, 1, 4, "ridge", 0).await;
    command(cx, Cmd::Step(1));
    route_arrival(h, cx, 2, 4, "beacon", 0).await;
    press(h, cx, "left");
    assert_eq!(status(cx), ("play", 1, 4));
    // Redirect in mid-flight. The repeated stop should win over the
    // original label on the same note, without changing its map pin.
    press(h, cx, "end");
    route_arrival(h, cx, 3, 4, "harbor", 1).await;
    if dark {
        capture(h, cx, "map-routes").await;
    }
    press(h, cx, "home");
    route_arrival(h, cx, 0, 4, "harbor", 0).await;
    press(h, cx, "escape");
    route_return(h, cx, original).await;
    command(cx, Cmd::List);
    let grabbed = h
        .update(cx, |v, w, cx| {
            v.route_cmd(Cmd::Play(2), w, cx);
            v.check_route_midpoint();
            let before = v.scene().camera;
            let center = v.center(w);
            let at = point(px(center.x), px(center.y));
            let end = at + point(px(88.), px(-43.));
            v.down(
                &MouseDownEvent {
                    button: MouseButton::Left,
                    position: at,
                    click_count: 1,
                    ..Default::default()
                },
                w,
                cx,
            );
            assert_eq!(v.scene().camera, before);
            v.motion(
                &MouseMoveEvent {
                    pressed_button: Some(MouseButton::Left),
                    position: end,
                    ..Default::default()
                },
                w,
                cx,
            );
            v.up(
                &MouseUpEvent {
                    button: MouseButton::Left,
                    position: end,
                    click_count: 1,
                    ..Default::default()
                },
                w,
                cx,
            );
            let after = v.scene().camera;
            assert_eq!(before.zoom, after.zoom);
            assert!((after.screen(before.center) - p(88., -43.)).norm2() < 0.01);
            after
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(350))
        .await;
    draw(h, cx);
    assert_eq!(status(cx).0, "off");
    h.update(cx, |v, _, _| assert_eq!(v.scene().camera, grabbed))
        .unwrap();

    // Opening global search must tear down any outstanding flight and card.
    command(cx, Cmd::List);
    h.update(cx, |v, w, cx| {
        v.route_cmd(Cmd::Play(2), w, cx);
        v.check_route_midpoint();
        v.open_search(w, cx);
    })
    .unwrap();
    draw(h, cx);
    set_global_query(h, cx, "Старая гавань");
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 1).await;
    assert_eq!(status(cx).0, "off");
    h.update(cx, |v, _, _| {
        assert!(v.explorer.reading.info().is_none());
        assert!(!v.explorer.pane.open);
    })
    .unwrap();
    press(h, cx, "escape");
    draw(h, cx);
    h.update(cx, |v, _, _| assert!(!v.io.auto.dirty())).unwrap();
}
