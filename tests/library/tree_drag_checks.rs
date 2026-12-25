// Real pointer events, with no synthetic motion while the tree is scrolling.
async fn tree_drag_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let theme = stage.strip_prefix("tree-drag-").unwrap();
    let (source, branch, end) = h
        .update(cx, |v, w, cx| {
            let page = |id: &str| v.maps[FOLDERS..].iter().position(|m| m.id == id).unwrap();
            let pages = (page("source"), page("branch"), page("part-39"));
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            v.act(Action::Browse(Browse::Jump(pages.0)), w, cx);
            v.scene_mut().camera = Default::default();
            v.focus.focus(w, cx);
            pages
        })
        .unwrap();
    draw(h, cx);
    let dispatch = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let button = MouseButton::Left;
    let point_at = |(x, y)| point(px(x), px(y));
    let down = |cx: &mut AsyncApp, at| {
        let position = point_at(at);
        dispatch(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
        );
        dispatch(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            }),
        );
    };
    let held = |cx: &mut AsyncApp, at| {
        dispatch(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point_at(at),
                pressed_button: Some(button),
                ..Default::default()
            }),
        )
    };
    let up = |cx: &mut AsyncApp, at| {
        dispatch(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                position: point_at(at),
                button,
                click_count: 1,
                ..Default::default()
            }),
        )
    };
    let expected = |cx: &mut AsyncApp, dest| {
        h.read_with(cx, |v, _| assert_eq!(v.drop_folder(), dest))
            .unwrap();
    };
    let in_folder = |cx: &mut AsyncApp, id: &str, page| {
        h.read_with(cx, |v, _| {
            let owners: Vec<_> = v.maps[FOLDERS..]
                .iter()
                .enumerate()
                .filter(|(_, m)| m.scene.nodes.iter().any(|n| n.id == id))
                .map(|(i, _)| i)
                .collect();
            assert_eq!(owners, [page], "{id}");
        })
        .unwrap();
    };
    let edge = |cx: &mut AsyncApp, top: bool| {
        h.read_with(cx, |v, _| {
            let bounds = v.explorer.scroll.0.borrow().base_handle.bounds();
            let y = if top {
                f32::from(bounds.top()) + 3.
            } else {
                f32::from(bounds.bottom()) - 3.
            };
            (f32::from(bounds.center().x), y)
        })
        .unwrap()
    };
    let offset = |v: &MapView| f32::from(v.explorer.scroll.0.borrow().base_handle.offset().y);
    let at_end = |v: &MapView| {
        let state = v.explorer.scroll.0.borrow();
        let list = &state.base_handle;
        v.drop_folder() == Some(end) && f32::from(list.max_offset().y + list.offset().y).abs() < 1.
    };
    let check_last_row = |cx: &mut AsyncApp, y: f32| {
        let (_, center) = batch_row(h, cx, "part-39", false);
        assert!((center - y).abs() < explorer::TREE_ROW * 0.5);
        expected(cx, Some(end));
    };
    let select_pair = |cx: &mut AsyncApp| {
        for id in ["first", "second"] {
            let row = batch_row(h, cx, id, false);
            drag_modified(
                h,
                cx,
                row,
                row,
                Modifiers {
                    control: true,
                    ..Default::default()
                },
            );
        }
        batch_selected(h, cx, &["first", "second"], &[]);
    };
    let seats = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, _| {
            let map = &v.maps[FOLDERS + source];
            let grid = &map.grids[0];
            let positions = [0, 1].map(|i| {
                let id = grid.slots[i].as_deref().unwrap();
                let note = map.scene.nodes.iter().find(|n| n.id == id).unwrap();
                assert_eq!(note.pos, grid.position(i));
                let at = v.center(w) + map.scene.camera.screen(note.pos);
                (at.x, at.y)
            });
            assert_eq!(grid.slots[0].as_deref(), Some("moving"));
            assert_eq!(grid.slots[1].as_deref(), Some("peer"));
            positions
        })
        .unwrap()
    };
    let [moving, peer] = seats(cx);
    let catalog = batch_row(h, cx, "branch", false);
    let revision = h.read_with(cx, |v, _| v.board.revision()).unwrap();

    // A seat swap preview is rolled back as soon as the drag enters the
    // sidebar. Escape cancels the delayed expansion as well as the drop.
    down(cx, moving);
    held(cx, peer);
    h.read_with(cx, |v, _| assert!(v.slot_preview().is_some()))
        .unwrap();
    held(cx, catalog);
    expected(cx, Some(branch));
    h.read_with(cx, |v, _| assert!(v.slot_preview().is_none()))
        .unwrap();
    seats(cx);
    press(h, cx, "escape");
    up(cx, catalog);
    cx.background_executor()
        .timer(Duration::from_millis(650))
        .await;
    expected(cx, None);
    h.read_with(cx, |v, _| {
        assert_eq!(v.board.revision(), revision);
        assert!(v.explorer.collapsed.contains(&branch));
    })
    .unwrap();

    // The branch opens and the target at the bottom changes under a fixed
    // pointer. Mouse-up must use the highlighted final row.
    down(cx, moving);
    held(cx, peer);
    let began = Instant::now();
    held(cx, catalog);
    wait_for(h, cx, "map hover opens the branch", |v| {
        !v.explorer.collapsed.contains(&branch)
    })
    .await;
    assert!(began.elapsed() >= Duration::from_millis(600));
    expected(cx, Some(branch));
    let bottom = edge(cx, false);
    held(cx, bottom);
    h.read_with(cx, |v, _| assert_ne!(v.drop_folder(), Some(end)))
        .unwrap();
    wait_for(h, cx, "stationary map drag reaches the last folder", at_end).await;
    check_last_row(cx, bottom.1);
    filter_snapshot(h, cx, &format!("tree-drag-last-{theme}"));
    up(cx, bottom);
    in_folder(cx, "moving", end);
    in_folder(cx, "peer", source);
    press(h, cx, "ctrl-z");
    in_folder(cx, "moving", source);
    seats(cx);
    h.update(cx, |v, w, cx| {
        assert_eq!(v.idx, source + FOLDERS);
        if !v.explorer.collapsed.contains(&branch) {
            v.act(Action::Browse(Browse::Fold(branch)), w, cx);
        }
        v.explorer.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);

    // Repeat from a selected pair in the tree. Opening the branch must not
    // prune either selected row or change the source of the drag.
    select_pair(cx);
    let first = batch_row(h, cx, "first", false);
    let catalog = batch_row(h, cx, "branch", false);
    down(cx, first);
    held(cx, catalog);
    wait_for(h, cx, "tree hover opens the branch", |v| {
        !v.explorer.collapsed.contains(&branch)
    })
    .await;
    let bottom = edge(cx, false);
    held(cx, bottom);
    wait_for(
        h,
        cx,
        "stationary tree drag reaches the last folder",
        at_end,
    )
    .await;
    check_last_row(cx, bottom.1);
    batch_selected(h, cx, &["first", "second"], &[]);
    up(cx, bottom);
    for id in ["first", "second"] {
        in_folder(cx, id, end);
    }

    let reveal_end = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| {
            v.explorer
                .scroll
                .scroll_to_item(v.explorer.rows.len() - 1, ScrollStrategy::Bottom);
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
    };
    reveal_end(cx);
    select_pair(cx);
    let first = batch_row(h, cx, "first", false);
    let top = edge(cx, true);
    let before = h
        .read_with(cx, |v, _| (offset(v), v.board.revision()))
        .unwrap();
    down(cx, first);
    held(cx, top);
    wait_for(h, cx, "scroll back toward root", |v| {
        offset(v) > before.0 + 62.
    })
    .await;
    press(h, cx, "escape");
    up(cx, top);
    let stopped = h.read_with(cx, |v, _| offset(v)).unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(120))
        .await;
    h.read_with(cx, |v, _| {
        assert_eq!(offset(v), stopped);
        assert_eq!(v.board.revision(), before.1);
        assert!(v.explorer.press.is_none());
    })
    .unwrap();
    batch_selected(h, cx, &["first", "second"], &[]);
    expected(cx, None);

    // Use the painted, fixed root target while the ordinary root row is
    // offscreen. The saved library is checked by the parent process.
    reveal_end(cx);
    let first = batch_row(h, cx, "first", false);
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    down(cx, first);
    held(cx, (first.0, first.1 - 48.));
    let root = FILTER_TARGETS.with(|buttons| {
        let at = buttons.borrow()["tree-drop-root"].center();
        (f32::from(at.x), f32::from(at.y))
    });
    held(cx, root);
    expected(cx, Some(0));
    h.read_with(cx, |v, _| assert!(offset(v) < -31.)).unwrap();
    filter_snapshot(h, cx, &format!("tree-drag-root-{theme}"));
    up(cx, root);
    for id in ["first", "second"] {
        in_folder(cx, id, 0);
    }
    wait_for(h, cx, "tree root transfer", |v| v.io.auto.saved()).await;
}
