include!("../tests/library/map_layers_checks.rs");

async fn map_box_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    if let Some(theme) = stage.strip_prefix("map-box-zoom-") {
        return zoom_layers(h, cx, theme);
    }
    if let Some(theme) = stage.strip_prefix("map-box-drag-") {
        return drag_layers(h, cx, theme);
    }
    if let Some(theme) = stage.strip_prefix("map-box-tree-") {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
        // Resolve the visible row again after each return. The tree keeps
        // keyboard focus on the last chosen item, even in a different branch.
        for id in ["root", "c", "a", "b"] {
            if !h
                .read_with(cx, |v, _| {
                    (0..v.explorer.rows.len()).any(|i| v.explorer.tree_focused(i))
                })
                .unwrap()
            {
                press(h, cx, "ctrl-shift-e");
            }
            press(h, cx, "home");
            if id == "c" {
                let folder = h
                    .read_with(cx, |v, _| {
                        v.explorer.rows.iter().position(|row| {
                            row.is_folder() && v.maps[FOLDERS + row.page].id == "folder"
                        })
                    })
                    .unwrap()
                    .unwrap();
                for _ in 0..folder {
                    press(h, cx, "down");
                }
                press(h, cx, "right");
                press(h, cx, "home");
            }
            let index = h
                .read_with(cx, |v, _| {
                    v.explorer.rows.iter().position(|row| {
                        row.note
                            .is_some_and(|i| v.maps[FOLDERS + row.page].scene.nodes[i].id == id)
                    })
                })
                .unwrap()
                .unwrap_or_else(|| panic!("missing tree row {id}"));
            for _ in 0..index {
                press(h, cx, "down");
            }
            assert!(
                h.read_with(cx, |v, _| v.explorer.tree_focused(index))
                    .unwrap()
            );
            press(h, cx, "enter");
            wait_for(h, cx, "open from tree", |v| v.preview_id() == Some(id)).await;
            press(h, cx, "escape");
            wait_for(h, cx, "return to tree", |v| v.preview.is_none()).await;
        }
        return;
    }
    let theme = stage.strip_prefix("map-box-").unwrap();
    let reset = |cx: &mut AsyncApp| {
        let mid = h
            .update(cx, |v, w, cx| {
                assert_eq!(v.idx, FOLDERS);
                v.dark = Some(theme == "dark");
                v.library.reveal = None;
                v.scene_mut().finish_layout();
                v.scene_mut().camera = Default::default();
                v.focus.focus(w, cx);
                cx.notify();
                v.center(w)
            })
            .unwrap();
        draw(h, cx);
        mid
    };
    let mid = reset(cx);
    let at = |x: f32, y: f32| (mid.x + x, mid.y + y);
    let verify = |cx: &mut AsyncApp, selected: &[&str], grids: usize| {
        h.read_with(cx, |v, _| {
            assert_eq!(v.idx, FOLDERS);
            let map = &v.maps[FOLDERS];
            assert_eq!(map.grids.len(), grids);
            assert_eq!(map.scene.count(), selected.len());
            for n in &map.scene.nodes {
                assert_eq!(n.selected, selected.contains(&n.id.as_str()), "{}", n.id);
            }
            assert!(v.io.dialog.is_none());
            assert!(v.preview.is_none());
        })
        .unwrap();
    };
    // Two fully enclosed grids. Reverse drag, release, Del and ensure
    // neither the containers nor their notes become deletion targets.
    drag(h, cx, at(239., 119.), at(-236., -72.));
    verify(cx, &[], 2);
    h.read_with(cx, |v, _| {
        assert!(v.selected_grid.is_none() && !v.can_delete_notes());
        assert!(v.notice.is_some());
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("map-box-grids-{theme}"));
    for key in ["delete", "backspace"] {
        press(h, cx, key);
        verify(cx, &[], 2);
    }
    // Both keys remove only the selected grid and release its occupant.
    for key in ["backspace", "delete"] {
        drag(h, cx, at(-233., -70.), at(-53., 115.));
        verify(cx, &[], 2);
        h.read_with(cx, |v, _| assert!(v.selected_grid.is_some()))
            .unwrap();
        press(h, cx, key);
        verify(cx, &[], 1);
        h.read_with(cx, |v, _| {
            assert_eq!(v.scene().nodes.len(), 2);
            assert!(v.selected_grid.is_none());
            assert_eq!(
                v.io.store
                    .as_ref()
                    .unwrap()
                    .public_links("a")
                    .collect::<Vec<_>>(),
                ["b"]
            );
            let grid = &v.maps[FOLDERS].grids[0];
            assert!(grid.slots.iter().flatten().any(|id| id == "b"));
            assert!(!grid.slots.iter().flatten().any(|id| id == "a"));
            assert!(v.scene().links.iter().any(|edge| edge.manual));
        })
        .unwrap();
        press(h, cx, "ctrl-z");
        press(h, cx, "escape");
        reset(cx);
        verify(cx, &[], 2);
    }
    // An empty part of the second grid can start a note selection.
    drag(h, cx, at(23., -2.), at(170., 40.));
    verify(cx, &["b"], 2);
    // Keep Ctrl intent even if it is released before mouse-up.
    let extend = Modifiers {
        control: true,
        ..Default::default()
    };
    drag_modified(h, cx, at(-234., -70.), at(-52., 116.), extend);
    verify(cx, &["a", "b"], 2);
    press(h, cx, "escape");
    // Only the marker centre counts, not its outer edge.
    drag(h, cx, at(-191., -193.), at(-119., -121.));
    h.read_with(cx, |v, _| assert!(v.explorer.selection.is_empty()))
        .unwrap();
    drag(h, cx, at(-191., -193.), at(-95., -123.));
    verify(cx, &[], 2);
    let folder = h
        .read_with(cx, |v, _| v.maps[FOLDERS].markers[0].target)
        .unwrap();
    let marker_selected = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| v.explorer.selection.folders.contains(&folder))
            .unwrap()
    };
    assert!(marker_selected(cx));
    filter_snapshot(h, cx, &format!("map-box-folder-{theme}"));
    drag_modified(h, cx, at(-88., 24.), at(-88., 24.), extend);
    verify(cx, &["a"], 2);
    assert!(marker_selected(cx));
    drag_modified(h, cx, at(-110., -156.), at(-110., -156.), extend);
    assert!(!marker_selected(cx));
    verify(cx, &["a"], 2);
    drag(h, cx, at(-191., -193.), at(-95., -123.));
    press(h, cx, "delete");
    h.read_with(cx, |v, _| assert!(v.io.dialog.is_some()))
        .unwrap();
    press(h, cx, "enter");
    wait_for(h, cx, "remove folder only", |v| {
        v.maps[FOLDERS].markers.is_empty()
    })
    .await;
    h.read_with(cx, |v, _| {
        assert!(v.maps[FOLDERS].scene.nodes.iter().any(|n| n.id == "c"))
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    wait_for(h, cx, "restore folder", |v| {
        !v.maps[FOLDERS].markers.is_empty()
    })
    .await;
    press(h, cx, "escape");
    reset(cx);
    // A rename made elsewhere invalidates only the top entry.
    // Esc dismisses the notice, while Skip must not edit the document.
    let revision = h
        .update(cx, |v, w, cx| {
            v.execute(0, board::Command::Rename(folder, "Пробы".into()), w);
            v.execute(0, board::Command::Rename(folder, "Черновики".into()), w);
            assert_eq!(v.maps[FOLDERS + folder].title, "Черновики");
            v.maps[FOLDERS + folder].title = "Пробы".into();
            v.maps[FOLDERS].markers[0].title = "Пробы".into();
            cx.notify();
            v.board.revision()
        })
        .unwrap();
    press(h, cx, "ctrl-z");
    h.read_with(cx, |v, _| {
        assert_eq!(v.notice, Some(note_delete::STALE_UNDO))
    })
    .unwrap();
    press(h, cx, "escape");
    h.read_with(cx, |v, _| assert_eq!(v.notice, None)).unwrap();
    press(h, cx, "ctrl-z");
    filter_snapshot(h, cx, &format!("map-box-history-{theme}"));
    click_filter(h, cx, "skip-stale-undo");
    h.read_with(cx, |v, _| {
        assert_eq!(v.board.revision(), revision);
        assert!(v.board.undo_conflict().is_none());
        assert_eq!(v.maps[FOLDERS + folder].title, "Пробы");
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    h.read_with(cx, |v, _| {
        assert_eq!(v.maps[FOLDERS + folder].title, "Работы")
    })
    .unwrap();
    reset(cx);
    // The pointer is inside the occupied cell but outside the painted node.
    let side = at(-88., 24.);
    h.read_with(cx, |v, _| assert_eq!(v.scene().hit(p(-88., 24.)), None))
        .unwrap();
    drag(h, cx, side, at(-63., 151.));
    h.read_with(cx, |v, _| {
        let m = &v.maps[FOLDERS];
        assert!(
            !m.grids
                .iter()
                .any(|g| g.slots.iter().flatten().any(|id| id == "a"))
        );
        assert!(
            m.grids
                .iter()
                .any(|g| g.slots.iter().flatten().any(|id| id == "b"))
        );
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    reset(cx);
    click(h, cx, side.0, side.1);
    verify(cx, &["a"], 2);
    let position = point(px(side.0), px(side.1));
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
    }
    h.update(cx, |v, _, cx| {
        assert_eq!(v.preview_id(), Some("a"));
        assert_eq!(v.editors.current.as_ref().unwrap().read(cx).id, "a");
        assert!(v.draft.is_none());
    })
    .unwrap();
}
