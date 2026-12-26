include!("../tests/library/map_motion_checks.rs");

fn tile_control(h: WindowRef, cx: &mut AsyncApp, x: f32, y: f32) {
    let at = h
        .update(cx, |v, w, _| {
            let extent = v.extent(w);
            assert!(extent.x >= 540.);
            let x = if x < 0. { extent.x + x } else { x };
            v.center(w) - extent * 0.5 + p(x, y)
        })
        .unwrap();
    click(h, cx, at.x, at.y);
    draw(h, cx);
}

async fn tile_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::storage::FolderView;
    let dark = stage.ends_with("-dark");
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let reopen = stage.starts_with("tiles-reopen-");
    if !reopen {
        let folder = h
            .update(cx, |v, w, _| {
                let map = &v.maps[FOLDERS];
                v.center(w) + map.scene.camera.screen(map.markers[0].pos)
            })
            .unwrap();
        click(h, cx, folder.x, folder.y);
        draw(h, cx);
    }
    if stage.starts_with("tiles-loading-") {
        return tile_cover_motion(h, cx, stage).await;
    }

    let order = |cx: &mut AsyncApp, by_date: bool, size: u8| {
        h.update(cx, |v, _, _| {
            assert_eq!(v.maps[v.idx].id, "coast");
            assert!(v.show_tiles());
            assert_eq!(v.explorer.pane.open, !reopen);
            if reopen {
                assert!(v.explorer.tabs.contains(&Tab::Folder(v.idx - FOLDERS)));
            }
            assert_eq!(
                v.explorer.tiles.view,
                Some(FolderView {
                    tiles: true,
                    by_date,
                    size
                })
            );
            let ids: Vec<_> = v
                .explorer
                .entries
                .iter()
                .map(|r| {
                    let map = &v.maps[FOLDERS + r.page];
                    match r.note {
                        Some(i) => map.scene.nodes[i].id.as_str(),
                        None => map.id.as_str(),
                    }
                })
                .collect();
            let expected = if by_date {
                ["field", "drafts", "scheme", "drawing", "legs", "photo"]
            } else {
                ["drafts", "field", "photo", "drawing", "legs", "scheme"]
            };
            assert_eq!(ids, expected);
        })
        .unwrap();
    };
    if reopen {
        order(cx, true, 2);
        batch_selected(h, cx, &[], &[]);
        return;
    }
    let control = |cx: &mut AsyncApp, x, y| tile_control(h, cx, x, y);
    let tile = |cx: &mut AsyncApp, i: usize| {
        h.update(cx, |v, w, _| {
            let pt = v.tile_center(i, w);
            assert_eq!(v.tile_under(pt, w), Some(v.explorer.entries[i]));
            (pt.x, pt.y)
        })
        .unwrap()
    };
    let choose = |cx: &mut AsyncApp, i, shift: bool| {
        let at = tile(cx, i);
        drag_modified(
            h,
            cx,
            at,
            at,
            Modifiers {
                control: !shift,
                shift,
                ..Default::default()
            },
        );
    };

    order(cx, false, 1);
    click_filter(h, cx, "tiles-date");
    order(cx, true, 1);
    click_filter(h, cx, "tiles-name");
    order(cx, false, 1);
    click_filter(h, cx, "tiles-minus");
    order(cx, false, 0);
    press(h, cx, "0");
    order(cx, false, 1);
    click_filter(h, cx, "tiles-plus");
    order(cx, false, 2);
    // Visible covers decode one at a time. An idle cache between jobs does
    // not mean every onscreen row has received its first layout yet.
    for _ in 0..=4 {
        wait_for(h, cx, "folder covers", |v| v.explorer.tile_previews.idle()).await;
    }
    if dark {
        capture(h, cx, "folder-tiles").await;
    }

    choose(cx, 2, false);
    batch_selected(h, cx, &["photo"], &[]);
    choose(cx, 4, true);
    batch_selected(h, cx, &["photo", "drawing", "legs"], &[]);
    press(h, cx, "shift-left");
    batch_selected(h, cx, &["photo", "drawing"], &[]);
    press(h, cx, "shift-right");
    batch_selected(h, cx, &["photo", "drawing", "legs"], &[]);
    press(h, cx, "right");
    batch_selected(h, cx, &["scheme"], &[]);
    press(h, cx, "up");
    batch_selected(h, cx, &["photo"], &[]);
    press(h, cx, "down");
    batch_selected(h, cx, &["scheme"], &[]);
    choose(cx, 2, false);
    let at = tile(cx, 3);
    drag_modified(
        h,
        cx,
        at,
        at,
        Modifiers {
            control: true,
            shift: true,
            ..Default::default()
        },
    );
    batch_selected(h, cx, &["photo", "drawing", "scheme"], &[]);
    press(h, cx, "ctrl-a");
    batch_selected(
        h,
        cx,
        &["photo", "drawing", "legs", "scheme"],
        &["field", "drafts"],
    );
    press(h, cx, "escape");
    batch_selected(h, cx, &[], &[]);
    order(cx, false, 2);

    choose(cx, 2, false);
    control(cx, 6., 130.);
    batch_selected(h, cx, &[], &[]);
    choose(cx, 2, false);
    choose(cx, 3, true);
    let from = tile(cx, 2);
    let to = tile(cx, 0);
    let gap = h
        .update(cx, |v, w, _| v.center(w) - v.extent(w) * 0.5 + p(6., 130.))
        .unwrap();
    drag(h, cx, from, (gap.x, gap.y));
    h.update(cx, |v, _, _| assert!(!v.board.can_undo()))
        .unwrap();
    batch_selected(h, cx, &["photo", "drawing"], &[]);
    let right = PlatformInput::MouseDown(MouseDownEvent {
        position: point(px(from.0), px(from.1)),
        button: MouseButton::Right,
        click_count: 1,
        ..Default::default()
    });
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| w.dispatch_event(right, cx))
        .unwrap();
    draw(h, cx);
    h.update(cx, |v, _, _| assert!(v.explorer.selection.choosing))
        .unwrap();
    press(h, cx, "escape");
    batch_selected(h, cx, &["photo", "drawing"], &[]);
    row_drag_layers(h, cx, from, to, "drafts");
    batch_selected(h, cx, &["photo", "drawing"], &[]);
    drag(h, cx, from, to);
    h.update(cx, |v, _, _| {
        let maps = &v.maps[FOLDERS..];
        let drafts = maps.iter().find(|m| m.id == "drafts").unwrap();
        assert_eq!(drafts.scene.nodes.len(), 2);
        assert!(
            drafts
                .scene
                .nodes
                .iter()
                .all(|n| matches!(n.id.as_str(), "photo" | "drawing"))
        );
        assert_eq!(v.explorer.entries.len(), 4);
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    order(cx, false, 2);
    batch_selected(h, cx, &["photo", "drawing"], &[]);
    press(h, cx, "ctrl-y");
    h.update(cx, |v, _, _| {
        assert_eq!(v.maps[v.idx].id, "coast");
        assert_eq!(v.explorer.entries.len(), 4);
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    order(cx, false, 2);
    batch_selected(h, cx, &["photo", "drawing"], &[]);
    press(h, cx, "escape");
    click_filter(h, cx, "tiles-date");
    order(cx, true, 2);
    click_filter(h, cx, "folder-map");
    h.update(cx, |v, _, _| assert!(!v.show_tiles())).unwrap();
    control(cx, -149., 35.);
    order(cx, true, 2);
    h.update(cx, |v, w, cx| {
        v.act(Action::Browse(Browse::Dock(v.idx - FOLDERS, 0)), w, cx)
    })
    .unwrap();
    draw(h, cx);
    h.update(cx, |v, _, _| {
        assert!(v.show_tiles() && !v.explorer.pane.open)
    })
    .unwrap();
    press(h, cx, "ctrl-2");
    h.update(cx, |v, _, _| assert!(v.listing())).unwrap();
    press(h, cx, "ctrl-1");
    h.update(cx, |v, _, _| assert!(!v.listing() && !v.show_tiles()))
        .unwrap();
    click_filter(h, cx, "mode-tiles");
    draw(h, cx);
    click_filter(h, cx, "mode-map");
    draw(h, cx);
    h.update(cx, |v, _, _| assert!(!v.show_tiles())).unwrap();
    click_filter(h, cx, "mode-tiles");
    draw(h, cx);
    h.update(cx, |v, _, _| {
        assert!(v.show_tiles() && v.explorer.entries.len() == 6)
    })
    .unwrap();
    wait_for(h, cx, "undo tile move", |v| v.io.auto.saved()).await;
    h.update(cx, |v, w, cx| assert!(v.request_close(w, cx)))
        .unwrap();
}
