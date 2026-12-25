// Exercise actual GPUI controls, including opening the same cell twice
// and targeting a tree branch other than the one the editor came from.
fn creation_pointer(h: WindowRef, cx: &mut AsyncApp, at: Pos, button: MouseButton, count: usize) {
    quick_move(h, cx, at);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            let position = point(px(at.x), px(at.y));
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button,
                    click_count: count,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    button,
                    click_count: count,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    draw(h, cx);
}

async fn created_in(h: WindowRef, cx: &mut AsyncApp, folder: &str, count: usize, kind: &str) {
    wait_for(h, cx, "create at chosen destination", |v| {
        v.maps[v.idx].id == folder && v.scene().nodes.len() == count
    })
    .await;
    draw(h, cx);
    h.read_with(cx, |v, _| {
        let node = v.scene().nodes.last().unwrap();
        let note = v.io.store.as_ref().unwrap().public_note(&node.id).unwrap();
        assert_eq!(note["type"].as_str().unwrap_or("text"), kind);
        if kind == "quick" {
            assert!(v.quick.open());
        } else {
            assert_eq!(v.preview_id(), Some(node.id.as_str()));
        }
    })
    .unwrap();
    if kind == "quick" {
        quick_type(h, cx, "", "Проверить макет");
        press(h, cx, "ctrl-enter");
        wait_for(h, cx, "save quick entry", |v| {
            v.io.auto.saved() && !v.quick.open()
        })
        .await;
    } else if kind == "text" {
        press(h, cx, "escape");
        draw(h, cx);
        h.read_with(cx, |v, _| assert!(v.preview_id().is_none()))
            .unwrap();
    } else {
        camera_action(h, cx, Action::Close);
    }
}

async fn creation_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = if stage.ends_with("dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    if stage.starts_with("creation-grid-") {
        let target = |slot, cx: &mut AsyncApp| {
            let at = h
                .update(cx, |v, w, cx| {
                    let g = &v.maps[FOLDERS].grids[0];
                    let point = g.position(slot);
                    let center = g.center;
                    v.scene_mut().camera.center = center;
                    v.scene_mut().camera.zoom = 1.15;
                    cx.notify();
                    v.center(w) + v.scene().camera.screen(point)
                })
                .unwrap();
            draw(h, cx);
            at
        };
        let center_before = h
            .read_with(cx, |v, _| v.maps[FOLDERS].grids[0].center)
            .unwrap();
        let empty = target(1, cx);
        quick_move(h, cx, empty);
        h.read_with(cx, |v, _| {
            assert_eq!(v.grid_hover.and_then(|h| h.empty), Some(1))
        })
        .unwrap();
        filter_snapshot(h, cx, &format!("create-hover-{theme}"));
        click(h, cx, empty.x, empty.y);
        assert!(
            h.read_with(cx, |v, _| v.explorer.row_menu.is_some())
                .unwrap()
        );
        filter_snapshot(h, cx, &format!("create-cell-{theme}"));
        press(h, cx, "escape");
        h.read_with(cx, |v, _| {
            assert_eq!(v.scene().nodes.len(), 1);
            assert!(v.explorer.row_menu.is_none());
        })
        .unwrap();
        // Moving the same dot must still drag the grid, with a single undo.
        drag(h, cx, (empty.x, empty.y), (empty.x + 42., empty.y + 34.));
        assert!(
            h.read_with(cx, |v, _| v.explorer.row_menu.is_none()
                && v.maps[v.idx].grids[0].center != center_before)
                .unwrap()
        );
        press(h, cx, "ctrl-z");
        assert_eq!(
            h.read_with(cx, |v, _| v.maps[v.idx].grids[0].center)
                .unwrap(),
            center_before
        );
        let occupied = target(0, cx);
        creation_pointer(h, cx, occupied, MouseButton::Left, 2);
        h.read_with(cx, |v, _| assert_eq!(v.preview_id(), Some("keep")))
            .unwrap();
        camera_action(h, cx, Action::Close);
        let mut pending_cell_menu = None;
        for (slot, kind) in [
            (1, "text"),
            (2, "canvas"),
            (3, "data"),
            (4, "data"),
            (5, "quick"),
        ] {
            let at = target(slot, cx);
            if slot == 5 {
                // Preserve the actual context command as it was offered for
                // the last open seat. Another creation will take that seat.
                creation_pointer(h, cx, at, MouseButton::Right, 1);
                pending_cell_menu = h
                    .update(cx, |v, _, cx| {
                        cx.notify();
                        v.explorer.row_menu.take()
                    })
                    .unwrap();
                assert!(pending_cell_menu.is_some());
                draw(h, cx);
            }
            if slot == 1 {
                click(h, cx, at.x, at.y);
                creation_pointer(h, cx, at, MouseButton::Left, 2);
            } else {
                if slot == 3 {
                    creation_pointer(h, cx, at, MouseButton::Right, 1);
                } else {
                    click(h, cx, at.x, at.y);
                }
                if slot == 5 {
                    press(h, cx, "end");
                    press(h, cx, "enter");
                } else {
                    click_filter(h, cx, library_tools::NOTE_TYPES[slot - 1].1);
                }
            }
            created_in(h, cx, "", slot + 1, kind).await;
            h.read_with(cx, |v, _| {
                let g = &v.maps[FOLDERS].grids[0];
                let n = v.scene().nodes.last().unwrap();
                assert_eq!(g.slots[slot].as_ref(), Some(&n.id));
                assert_eq!(n.pos, g.position(slot));
            })
            .unwrap();
        }
        let before = h
            .update(cx, |v, _, cx| {
                let store = v.io.store.as_ref().unwrap();
                let state = (
                    std::fs::read(store.path()).unwrap(),
                    v.maps[FOLDERS].grids[0].slots.clone(),
                    v.board.revision(),
                );
                v.notice = None;
                v.explorer.row_menu = pending_cell_menu;
                cx.notify();
                state
            })
            .unwrap();
        let full = |cx: &mut AsyncApp, source: &str| {
            h.read_with(cx, |v, _| {
                assert_eq!(
                    v.notice,
                    Some(videron_map::board::FULL),
                    "{source}, context menu open: {}",
                    v.explorer.row_menu.is_some()
                );
                assert!(v.explorer.row_menu.is_none() && v.preview.is_none() && !v.quick.open());
                let store = v.io.store.as_ref().unwrap();
                assert_eq!(store.public_notes().count(), 6);
                assert_eq!(v.maps[FOLDERS].scene.nodes.len(), 6);
                assert_eq!(v.maps[FOLDERS].grids[0].slots, before.1);
                assert_eq!(v.board.revision(), before.2);
                assert_eq!(std::fs::read(store.path()).unwrap(), before.0);
            })
            .unwrap();
        };
        assert!(h.read_with(cx, |v, _| v.can_offer_note()).unwrap());
        press(h, cx, "home");
        press(h, cx, "enter");
        full(cx, "stale command");
        // A fresh right click in the free margin around a seated node
        // explains the same capacity limit without creating a loose note.
        h.update(cx, |v, _, _| v.notice = None).unwrap();
        let center = target(5, cx);
        let edge = h
            .update(cx, |v, w, _| {
                let g = &v.maps[FOLDERS].grids[0];
                let cam = v.scene().camera;
                [0.42, -0.42, 0.46, -0.46]
                    .into_iter()
                    .map(|dx| center + p(dx * g.step.x * cam.zoom, 0.))
                    .find(|&at| {
                        let local = at - v.center(w);
                        v.scene().hit(local).is_none()
                            && v.label_hits.borrow().hit(at).is_none()
                            && g.nearest(cam.world(local)) == Some(5)
                            && v.grid_hit(local)
                                .is_some_and(|h| h.handle.is_none() && h.insert.is_none())
                    })
                    .expect("free margin inside the last grid cell")
            })
            .unwrap();
        creation_pointer(h, cx, edge, MouseButton::Right, 1);
        full(cx, "fresh right click");
        filter_snapshot(h, cx, &format!("create-full-grid-{theme}"));
        return;
    }
    h.read_with(cx, |v, _| {
        let grid = &v.maps[FOLDERS].grids[0];
        assert_eq!(grid.slots[0].as_deref(), Some("keep"));
        assert!(grid.slots.iter().all(Option::is_some));
        if stage.starts_with("creation-reopen-") {
            assert_eq!(v.maps[FOLDERS].scene.nodes.len(), 7);
            assert_eq!(v.maps[FOLDERS + 1].scene.nodes.len(), 1);
            assert_eq!(v.maps[FOLDERS + 2].scene.nodes.len(), 4);
        }
    })
    .unwrap();
    if stage.starts_with("creation-reopen-") {
        return;
    }
    camera_action(h, cx, Action::Scene(FOLDERS));
    let at = h
        .update(cx, |v, w, cx| {
            v.scene_mut().camera.center = Pos::default();
            v.scene_mut().camera.zoom = 1.;
            cx.notify();
            v.center(w) + p(-254., 142.)
        })
        .unwrap();
    creation_pointer(h, cx, at, MouseButton::Right, 1);
    click_filter(h, cx, "Данные");
    created_in(h, cx, "", 7, "data").await;
    h.read_with(cx, |v, _| {
        assert_eq!(v.scene().nodes.last().unwrap().pos, p(-254., 142.))
    })
    .unwrap();
    camera_action(h, cx, Action::EnterFolder(FOLDERS + 1));
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, &format!("create-pane-{theme}"));
    click_filter(h, cx, "quick-create-menu");
    click_filter(h, cx, "add-canvas");
    created_in(h, cx, "studio", 1, "canvas").await;
    for (i, kind) in ["text", "canvas", "data", "quick"].into_iter().enumerate() {
        camera_action(h, cx, Action::Browse(Browse::Jump(0)));
        h.update(cx, |v, _, cx| {
            v.explorer.collapsed.clear();
            v.sync_explorer(false);
            cx.notify();
        })
        .unwrap();
        let (x, y) = batch_row(h, cx, "archive", false);
        if i == 1 {
            creation_pointer(h, cx, p(x, y), MouseButton::Right, 1);
            click_filter(h, cx, "Создать в папке");
        } else {
            let right = h
                .update(cx, |v, _, _| {
                    f32::from(v.explorer.scroll.0.borrow().base_handle.bounds().right())
                })
                .unwrap();
            let plus = p(right - 51., y);
            quick_move(h, cx, plus);
            if i == 0 {
                filter_snapshot(h, cx, &format!("create-tree-{theme}"));
            }
            click(h, cx, plus.x, plus.y);
        }
        assert!(
            h.read_with(cx, |v, _| v.explorer.row_menu.is_some())
                .unwrap(),
            "no tree creation menu"
        );
        if i == 0 {
            filter_snapshot(h, cx, &format!("create-folder-{theme}"));
        }
        click_filter(
            h,
            cx,
            library_tools::NOTE_TYPES[if i == 3 { 4 } else { i }].1,
        );
        created_in(h, cx, "archive", i + 1, kind).await;
    }
}
