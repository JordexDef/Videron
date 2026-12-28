use super::*;
use crate::explorer::NAV;
#[path = "transition_bench.rs"]
mod transition_bench;
pub(super) fn check(handle: WindowHandle<MapView>, cx: &mut App) {
    let any = AnyWindowHandle::from(handle);
    let draw = |cx: &mut App| any.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    #[cfg(feature = "screenshots")]
    let shot = |cx: &mut App, file: &str| {
        any.update(cx, |_, w, _| {
            std::fs::create_dir_all("output").unwrap();
            w.render_to_image()
                .unwrap()
                .save(format!("output/{file}.png"))
                .unwrap()
        })
        .unwrap()
    };
    let click_button = |at: Pos, count: usize, button: MouseButton, cx: &mut App| {
        any.update(cx, |_, w, cx| {
            let position = point(px(at.x), px(at.y));
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    click_count: count,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position,
                    click_count: count,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap()
    };
    let click = |at, count, cx: &mut App| click_button(at, count, MouseButton::Left, cx);
    handle.update(cx, |v, _, _| v.dark = Some(true)).unwrap();
    draw(cx);
    #[cfg(feature = "screenshots")]
    shot(cx, "demo");
    let caption = handle
        .read(cx)
        .unwrap()
        .label_hits
        .borrow()
        .center(0)
        .expect("demo title visible");
    click(caption, 2, cx);
    assert_eq!(handle.read(cx).unwrap().preview, Some(0));
    handle
        .update(cx, |v, w, cx| {
            v.act(Action::Close, w, cx);
            v.act(Action::Labels, w, cx);
        })
        .unwrap();
    draw(cx);
    click(caption, 2, cx);
    assert_eq!(
        handle.read(cx).unwrap().preview,
        None,
        "hidden caption must not open"
    );
    handle
        .update(cx, |v, w, cx| v.act(Action::Labels, w, cx))
        .unwrap();
    draw(cx);
    let (before, at) = handle
        .update(cx, |v, w, _| {
            let loc = v.scene().nodes[0].pos;
            (loc, v.scene().camera.screen(loc) + v.center(w))
        })
        .unwrap();
    let start = point(px(at.x), px(at.y));
    let end = start + point(px(60.), px(20.));
    any.update(cx, |_, w, cx| {
        w.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        w.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                pressed_button: Some(MouseButton::Left),
                position: end,
                ..Default::default()
            }),
            cx,
        );
        w.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: end,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
    })
    .unwrap();
    draw(cx);
    handle
        .update(cx, |v, _, _| {
            assert_ne!(v.scene().nodes[0].pos, before, "mouse drag");
            assert!(v.scene().can_undo());
        })
        .unwrap();
    let key = |s: &'static str, cx: &mut App| {
        any.update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse(s).unwrap(), cx)
        })
        .unwrap()
    };
    key("ctrl-z", cx);
    assert_eq!(
        handle.read(cx).unwrap().scene().nodes[0].pos,
        before,
        "Ctrl+Z"
    );
    key("0", cx);
    assert_eq!(handle.read(cx).unwrap().scene().camera.zoom, 1.);
    key("f", cx);
    key("enter", cx);
    handle
        .update(cx, |v, w, cx| {
            assert_eq!(v.preview, Some(0));
            v.act(Action::Theme, w, cx);
        })
        .unwrap();
    draw(cx);
    #[cfg(feature = "screenshots")]
    shot(cx, "preview");
    handle
        .update(cx, |v, w, cx| v.act(Action::Scene(1), w, cx))
        .unwrap();
    draw(cx);
    #[cfg(feature = "screenshots")]
    shot(cx, "stress");
    handle
        .update(cx, |v, w, cx| {
            displace(v.scene_mut());
            v.act(Action::Fit, w, cx);
        })
        .unwrap();
    draw(cx);
    #[cfg(feature = "screenshots")]
    shot(cx, "irregular");
    let dense = |cx: &App| {
        handle.read(cx).unwrap().layers.borrow()[0]
            .as_ref()
            .map(|l| l.image_id())
    };
    let dark_id = dense(cx);
    handle
        .update(cx, |v, _, cx| {
            v.scene_mut().camera.center = v.scene().camera.center + p(73., 47.);
            cx.notify();
        })
        .unwrap();
    draw(cx);
    assert_eq!(dense(cx), dark_id);
    handle
        .update(cx, |v, _, cx| {
            v.scene_mut().nodes[42].pos.x += 88.;
            cx.notify();
        })
        .unwrap();
    draw(cx);
    let shifted = dense(cx);
    if dark_id.is_some() {
        assert_ne!(shifted, dark_id);
    }

    handle
        .update(cx, |v, w, cx| {
            v.act(Action::Theme, w, cx);
        })
        .unwrap();
    draw(cx);
    #[cfg(feature = "screenshots")]
    shot(cx, "irregular-alt");
    if shifted.is_some() {
        assert_ne!(shifted, dense(cx));
        check_zoom_overview(handle, cx);
    }
    handle
        .update(cx, |v, w, cx| v.act(Action::Theme, w, cx))
        .unwrap();
    let marker = handle
        .update(cx, |v, w, cx| {
            v.act(Action::Scene(FOLDERS), w, cx);
            let size = v.extent(w);
            v.maps[FOLDERS].fit(size);
            let m = &v.maps[FOLDERS].markers[1];
            v.scene().camera.screen(m.pos) + v.center(w)
        })
        .unwrap();
    draw(cx);
    #[cfg(feature = "screenshots")]
    shot(cx, "folders");
    click(marker, 1, cx);
    draw(cx);
    let at = handle
        .update(cx, |v, w, _| {
            assert_eq!(v.idx, FOLDERS + 2, "folder opens from map");
            let s = v.scene();
            s.camera.screen(s.nodes[0].pos) + v.center(w)
        })
        .unwrap();
    click(at, 2, cx);
    draw(cx);
    #[cfg(feature = "screenshots")]
    shot(cx, "folder-note");
    let before = handle.read(cx).unwrap().scene().camera;
    assert_eq!(handle.read(cx).unwrap().preview, Some(0));
    assert_eq!(
        handle.read(cx).unwrap().scene().nodes[0].title,
        "Полевой дневник"
    );
    // Hit the actual outgoing-link button in the 1220 x 840 smoke window.
    click(
        p(1010., 284. + NAV + videron_map::floating::TITLE + 8.),
        1,
        cx,
    );
    draw(cx);
    assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 1);
    assert_eq!(
        handle.read(cx).unwrap().scene().nodes[0].title,
        "Атлас форм"
    );
    key("backspace", cx);
    draw(cx);
    assert_eq!(handle.read(cx).unwrap().scene().camera, before);
    assert_eq!(handle.read(cx).unwrap().preview, Some(0));
    key("backspace", cx);
    draw(cx);
    // Cross both map boundaries with a real pointer sequence. Undo and
    // redo from the other map must each be one keyboard event.
    let drag = |a: Pos, b: Pos, cx: &mut App| {
        any.update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(a.x), px(a.y)),
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    pressed_button: Some(MouseButton::Left),
                    position: point(px(b.x), px(b.y)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        draw(cx);
    };
    let release = |b: Pos, cx: &mut App| {
        any.update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: point(px(b.x), px(b.y)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        draw(cx);
    };
    let list_at = |idx: usize, x: f32, cx: &App| {
        let state = handle.read(cx).unwrap().explorer.list_scroll.0.borrow();
        let base = &state.base_handle;
        let y = f32::from(base.bounds().origin.y + base.offset().y);
        p(x, y + (idx as f32 + 0.5) * 48.)
    };
    let select = |idx: usize, mods: Modifiers, cx: &mut App| {
        let at = list_at(idx, 450., cx);
        let position = point(px(at.x), px(at.y));
        any.update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: mods,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: mods,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        draw(cx);
    };
    let grip = |cx: &mut App| {
        handle
            .update(cx, |v, w, _| {
                let (lo, hi) = v.maps[v.idx].frames[0].bounds(&v.scene().nodes).unwrap();
                v.scene().camera.screen(p((lo.x + hi.x) * 0.5, lo.y)) + v.center(w)
            })
            .unwrap()
    };
    let positions = |cx: &App| {
        let v = handle.read(cx).unwrap();
        v.maps[FOLDERS..]
            .iter()
            .map(|m| {
                (
                    m.scene
                        .nodes
                        .iter()
                        .map(|n| (n.id.clone(), n.pos, n.pinned))
                        .collect::<Vec<_>>(),
                    m.frames.clone(),
                    m.grids.clone(),
                    m.scene.links.clone(),
                    m.outgoing.clone(),
                    m.ink.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    // Use real header, mouse and keyboard events on both legacy formats.
    // The test fixture has two notes in the first stage, one in the last.
    let folder_before = positions(cx);
    let point_grid = |grid: usize, kind: grid_ui::Handle, cx: &mut App| {
        handle
            .update(cx, |v, w, _| {
                v.center(w)
                    + grid_ui::Geometry::new(&v.maps[v.idx].grids[grid], v.scene().camera)
                        .grip(kind)
            })
            .unwrap()
    };
    let hover = |at: Pos, cx: &mut App| {
        any.update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(at.x), px(at.y)),
                    ..Default::default()
                }),
                cx,
            )
        })
        .unwrap();
        draw(cx);
    };
    for dark in [false, true] {
        use grid_ui::Handle::*;
        handle.update(cx, |v, _, _| v.dark = Some(dark)).unwrap();
        click(p(282., 27.), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().grids_open);
        let before = positions(cx);
        assert_eq!(before[0].2.len(), 2);
        let track = &before[0].2[0];
        let first = point_grid(0, Stage(0), cx);
        let end = point_grid(0, Pitch, cx);
        let to = p(end.x - 2., first.y);
        hover(first, cx);
        assert_eq!(
            handle.read(cx).unwrap().grid_hover.unwrap().handle,
            Some(Stage(0))
        );
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "stages-dark" } else { "stages-light" });
        drag(first, to, cx);
        assert_eq!(positions(cx), before);
        assert!(handle.read(cx).unwrap().grid_drag.is_some());
        #[cfg(feature = "screenshots")]
        shot(
            cx,
            if dark {
                "reorder-dark"
            } else {
                "reorder-light"
            },
        );
        key("escape", cx);
        release(to, cx);
        assert_eq!(positions(cx), before);
        for cancel in [first + p(25., 0.), p(to.x, end.y + 40.)] {
            drag(first, cancel, cx);
            release(cancel, cx);
            assert_eq!(positions(cx), before);
            assert!(!handle.read(cx).unwrap().board.can_undo());
        }
        drag(first, to, cx);
        release(to, cx);
        let moved = positions(cx);
        let after = &moved[0].2[0];
        assert_eq!(after.stages, ["В работе", "Проверка", "Готово", "Идеи"]);
        for row in 0..track.rows {
            assert_eq!(after.slots[row * 4 + 3], track.slots[row * 4]);
        }
        for (seat, id) in after.slots.iter().enumerate() {
            if let Some(id) = id {
                assert_eq!(
                    moved[0].0.iter().find(|n| &n.0 == id).unwrap().1,
                    after.position(seat)
                );
            }
        }
        assert_eq!(before[0].2[1], moved[0].2[1]);
        click(p(218., 27.), 1, cx);
        draw(cx);
        assert_eq!(positions(cx), folder_before);
        click(p(282., 27.), 1, cx);
        draw(cx);
        assert_eq!(positions(cx), moved);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), before);
        assert!(!handle.read(cx).unwrap().board.can_undo());
        key("ctrl-y", cx);
        assert_eq!(positions(cx), moved);
        key("ctrl-z", cx);
        draw(cx);
        let cam = handle.read(cx).unwrap().scene().camera;
        let smaller = end + p(-3.5 * 28., -2.5 * 14.) * cam.zoom;
        drag(end, smaller, cx);
        assert_eq!(positions(cx), before);
        assert_eq!(
            handle
                .read(cx)
                .unwrap()
                .grid_drag
                .as_ref()
                .unwrap()
                .preview
                .as_ref()
                .unwrap()
                .grid
                .step,
            p(112., 98.)
        );
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "pitch-dark" } else { "pitch-light" });
        key("escape", cx);
        release(smaller, cx);
        assert_eq!(positions(cx), before);
        drag(end, smaller, cx);
        release(smaller, cx);
        let resized = positions(cx);
        assert_eq!(resized[0].2[0].step, p(112., 98.));
        assert_eq!(resized[0].2[0].position(0), track.position(0));
        assert_eq!(handle.read(cx).unwrap().scene().camera, cam);
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(positions(cx), before);
        let rows = point_grid(0, Rows, cx);
        let too_few = rows - p(0., 2. * 112. * cam.zoom);
        drag(rows, too_few, cx);
        release(too_few, cx);
        assert_eq!(positions(cx), before);
        assert_eq!(handle.read(cx).unwrap().notice, Some(board::FULL_STAGE));
        assert!(!handle.read(cx).unwrap().board.can_undo());
        let less = rows - p(0., 112. * cam.zoom);
        drag(rows, less, cx);
        release(less, cx);
        assert_eq!(positions(cx)[0].2[0].rows, 2);
        key("ctrl-z", cx);
        draw(cx);
        let edge = point_grid(1, Columns, cx);
        let narrower = edge - p(184. * cam.zoom, 0.);
        hover(edge, cx);
        assert_eq!(handle.read(cx).unwrap().grid_hover.unwrap().handle, None);
        click(point_grid(1, Move, cx), 1, cx);
        hover(edge, cx);
        assert_eq!(
            handle.read(cx).unwrap().grid_hover.unwrap().handle,
            Some(Columns)
        );
        drag(edge, narrower, cx);
        release(narrower, cx);
        let narrow = positions(cx);
        assert_eq!(narrow[0].2[1].cols, 1);
        assert_eq!(narrow[0].2[1].slots.iter().flatten().count(), 2);
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(positions(cx), before);
        assert!(!handle.read(cx).unwrap().board.can_undo());

        // All stage edits go through the focused input or the pointer menu.
        // Never bypass the popup by running a board command in this test.
        let stage_name = |text: &str, second: bool, cx: &mut App| {
            key("ctrl-a", cx);
            handle
                .update(cx, |v, w, cx| {
                    let popup = v.stage_popup.as_ref().expect("stage editor open");
                    let input = if second { &popup.stages } else { &popup.input };
                    let input = input.as_ref().unwrap().clone();
                    assert!(input.read(cx).focus_handle(cx).is_focused(w));
                    input.update(cx, |field, cx| {
                        field.replace_text_in_range(None, text, w, cx)
                    });
                })
                .unwrap();
            draw(cx);
        };
        let undo_stage = |cx: &mut App| {
            assert!(handle.read(cx).unwrap().stage_popup.is_none());
            let changed = positions(cx);
            assert_ne!(changed, before);
            key("ctrl-z", cx);
            assert_eq!(positions(cx), before);
            assert!(!handle.read(cx).unwrap().board.can_undo());
            key("ctrl-y", cx);
            assert_eq!(positions(cx), changed);
            key("ctrl-z", cx);
            assert_eq!(positions(cx), before);
            key("f", cx);
            draw(cx);
        };
        #[cfg(feature = "screenshots")]
        let stage_shot = |name: &str, cx: &mut App| {
            let theme = if dark { "dark" } else { "light" };
            shot(cx, &format!("stage-{name}-{theme}"));
        };
        let (header, title, gap) = handle
            .update(cx, |v, w, _| {
                let geo = grid_ui::Geometry::new(track, v.scene().camera);
                let mid = v.center(w);
                (mid + geo.header(0), mid + geo.title, mid + geo.plus(1))
            })
            .unwrap();
        hover(gap, cx);
        #[cfg(feature = "screenshots")]
        stage_shot("gap", cx);
        click(gap, 1, cx);
        draw(cx);
        stage_name("Черновики", false, cx);
        key("escape", cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().stage_popup.is_none());
        assert_eq!(positions(cx), before);
        assert!(!handle.read(cx).unwrap().board.can_undo());
        hover(gap, cx);
        click(gap, 1, cx);
        draw(cx);
        stage_name("Обсуждение", false, cx);
        #[cfg(feature = "screenshots")]
        stage_shot("insert", cx);
        key("enter", cx);
        draw(cx);
        let inserted = positions(cx);
        let g = &inserted[0].2[0];
        assert_eq!(
            g.stages,
            ["Идеи", "Обсуждение", "В работе", "Проверка", "Готово"]
        );
        for row in 0..track.rows {
            assert!(g.slots[row * g.cols + 1].is_none());
            for col in 0..track.cols {
                let seat = row * g.cols + col + usize::from(col >= 1);
                assert_eq!(g.slots[seat], track.slots[row * track.cols + col]);
            }
        }
        undo_stage(cx);

        click(header, 2, cx);
        draw(cx);
        stage_name("   ", false, cx);
        key("enter", cx);
        draw(cx);
        assert!(
            handle
                .read(cx)
                .unwrap()
                .stage_popup
                .as_ref()
                .unwrap()
                .error
                .is_some()
        );
        assert_eq!(positions(cx), before);
        stage_name("Предложения", false, cx);
        key("ctrl-z", cx);
        draw(cx);
        handle
            .update(cx, |v, _, cx| {
                let input = v.stage_popup.as_ref().unwrap().input.as_ref().unwrap();
                assert!(input.read(cx).value().trim().is_empty());
                assert!(!v.board.can_undo());
            })
            .unwrap();
        key("ctrl-y", cx);
        key("enter", cx);
        draw(cx);
        assert_eq!(positions(cx)[0].2[0].stages[0], "Предложения");
        assert_eq!(positions(cx)[0].0, before[0].0);
        undo_stage(cx);
        click(title, 2, cx);
        draw(cx);
        stage_name("Публикация", false, cx);
        key("enter", cx);
        draw(cx);
        assert_eq!(positions(cx)[0].2[0].title, "Публикация");
        undo_stage(cx);

        let open_removal = |capture: bool, cx: &mut App| {
            click_button(header, 1, MouseButton::Right, cx);
            draw(cx);
            let origin = handle
                .update(cx, |v, w, _| v.stage_popup.as_ref().unwrap().origin(w))
                .unwrap();
            if capture {
                #[cfg(feature = "screenshots")]
                stage_shot("menu", cx);
            }
            click(origin + p(100., 114.), 1, cx);
            draw(cx);
            assert!(handle.read(cx).unwrap().stage_popup.is_some());
            if capture {
                #[cfg(feature = "screenshots")]
                stage_shot("delete", cx);
            }
        };
        open_removal(true, cx);
        key("escape", cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().stage_popup.is_none());
        assert_eq!(positions(cx), before);
        assert!(!handle.read(cx).unwrap().board.can_undo());
        // The default neighbour needs one extra row. Choosing a different
        // destination must instead keep the matching free row for "idea".
        for choice in ["default", "down", "end", "mouse"] {
            open_removal(false, cx);
            if choice == "mouse" {
                let origin = handle
                    .update(cx, |v, w, _| v.stage_popup.as_ref().unwrap().origin(w))
                    .unwrap();
                click(origin + p(82., 151.), 1, cx);
                draw(cx);
                click(origin + p(239., 232.), 1, cx);
            } else {
                if choice != "default" {
                    key(choice, cx);
                    draw(cx);
                }
                key("enter", cx);
            }
            draw(cx);
            let merged = positions(cx);
            let g = &merged[0].2[0];
            assert_eq!(g.stages, ["В работе", "Проверка", "Готово"]);
            assert_eq!(merged[0].0.len(), before[0].0.len());
            assert_eq!(merged[0].2[1], before[0].2[1]);
            assert_eq!(g.rows, track.rows + usize::from(choice == "default"));
            for (id, pos, _) in &merged[0].0 {
                let seat = g.slots.iter().position(|s| s.as_ref() == Some(id));
                if matches!(id.as_str(), "outline" | "idea") {
                    match choice {
                        "default" => assert_eq!(seat.unwrap() % g.cols, 0),
                        "down" => assert_eq!(seat, Some(if id == "idea" { 4 } else { 7 })),
                        "mouse" => assert_eq!(seat.unwrap() % g.cols, 2),
                        _ => {
                            assert!(seat.is_none());
                            assert!(merged[0].2.iter().all(|grid| grid.nearest(*pos).is_none()));
                        }
                    }
                }
                if let Some(i) = seat {
                    assert_eq!(*pos, g.position(i));
                }
            }
            undo_stage(cx);
        }
        key("escape", cx);
        draw(cx);
        click(p(1018., HEADER + NAV + 35.), 1, cx);
        draw(cx);
        stage_name("Редакция", false, cx);
        key("tab", cx);
        draw(cx);
        stage_name("Подготовка, Выпуск", true, cx);
        #[cfg(feature = "screenshots")]
        stage_shot("create", cx);
        key("enter", cx);
        draw(cx);
        let created = positions(cx);
        assert_eq!(created[0].2.len(), 3);
        assert_eq!(created[0].2[2].title, "Редакция");
        assert_eq!(created[0].2[2].stages, ["Подготовка", "Выпуск"]);
        assert!(created[0].2[2].slots.iter().all(Option::is_none));
        // Empty stages need no destination. The last stage cannot be removed.
        let empty_header = |cx: &mut App| {
            handle
                .update(cx, |v, w, _| {
                    v.center(w)
                        + grid_ui::Geometry::new(&v.maps[v.idx].grids[2], v.scene().camera)
                            .header(0)
                })
                .unwrap()
        };
        for _ in 0..2 {
            click_button(empty_header(cx), 1, MouseButton::Right, cx);
            draw(cx);
            key("delete", cx);
            draw(cx);
            assert_eq!(positions(cx)[0].2[2].stages, ["Выпуск"]);
        }
        assert!(handle.read(cx).unwrap().stage_popup.is_some());
        key("escape", cx);
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(positions(cx), created);
        undo_stage(cx);
        assert_eq!(handle.read(cx).unwrap().scene().camera, cam);
        assert!(!handle.read(cx).unwrap().board.can_undo());

        // The same note can be placed via tree, map or flat list. Recompute
        // live row coordinates after every edit and undo (rows may move).
        let initial = handle.read(cx).unwrap();
        let grid_selection = initial.selected_grid;
        let notes = initial
            .scene()
            .nodes
            .iter()
            .map(|n| n.selected)
            .collect::<Vec<_>>();
        key("ctrl-b", cx);
        draw(cx);
        key("f", cx);
        draw(cx);
        let tree = |note: Option<usize>, column: Option<usize>, cx: &App| {
            let nav = &handle.read(cx).unwrap().explorer;
            let row = nav
                .rows
                .iter()
                .position(|r| {
                    r.page == 0
                        && r.note == note
                        && r.column == column
                        && r.track.is_some() == note.is_none()
                })
                .expect("visible track, stage or loose note");
            let offset = f32::from(nav.scroll.0.borrow().base_handle.offset().y);
            p(118., HEADER + NAV + 8. + (row as f32 + 0.5) * 31. + offset)
        };
        let stage = |id: &str, column: usize, cx: &App| {
            let g = &handle.read(cx).unwrap().maps[FOLDERS].grids[0];
            let seat = g
                .slots
                .iter()
                .position(|s| s.as_deref() == Some(id))
                .expect("assigned note");
            assert_eq!(seat % g.cols, column, "stage of {id}");
        };
        let drop_on = |from: Pos, to: Pos, cx: &mut App| {
            drag(from, to, cx);
            release(to, cx);
        };
        #[cfg(feature = "screenshots")]
        stage_shot("tree", cx);
        let first = tree(None, Some(0), cx);
        let fold = p(44., first.y);
        click(fold, 1, cx);
        draw(cx);
        assert!(
            handle
                .read(cx)
                .unwrap()
                .explorer
                .rows
                .iter()
                .all(|r| r.note != Some(0))
        );
        click(fold, 1, cx);
        draw(cx);
        assert!(
            handle
                .read(cx)
                .unwrap()
                .explorer
                .rows
                .iter()
                .any(|r| r.note == Some(0))
        );
        let photo = tree(Some(7), None, cx);
        let target = handle
            .update(cx, |v, w, _| {
                v.center(w) + grid_ui::Geometry::new(track, v.scene().camera).header(2)
            })
            .unwrap();
        drag(photo, target, cx);
        assert!(handle.read(cx).unwrap().stage_drop.is_some());
        #[cfg(feature = "screenshots")]
        stage_shot("drop", cx);
        key("escape", cx);
        release(target, cx);
        assert_eq!(positions(cx), before);
        assert!(!handle.read(cx).unwrap().board.can_undo());
        drop_on(photo, target, cx);
        stage("archive-2", 2, cx);
        undo_stage(cx);
        drop_on(tree(Some(7), None, cx), tree(None, None, cx), cx);
        stage("archive-2", 0, cx);
        undo_stage(cx);
        let plan = handle
            .update(cx, |v, w, _| {
                v.center(w) + v.scene().camera.screen(v.scene().nodes[0].pos)
            })
            .unwrap();
        click_button(plan, 1, MouseButton::Right, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().explorer.row_menu.is_some());
        key("escape", cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().explorer.row_menu.is_none());
        drop_on(plan, tree(None, Some(2), cx), cx);
        stage("outline", 2, cx);
        undo_stage(cx);

        click(p(1170., HEADER + 22.), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().listing());
        let index = |note: usize, cx: &App| {
            handle
                .read(cx)
                .unwrap()
                .explorer
                .entries
                .iter()
                .position(|r| r.note == Some(note))
                .expect("flat list entry")
        };
        #[cfg(feature = "screenshots")]
        stage_shot("list", cx);
        let open_picker = |cx: &mut App| {
            click(list_at(index(0, cx), 1145., cx), 1, cx);
            draw(cx);
            assert!(handle.read(cx).unwrap().assignment.is_some());
        };
        open_picker(cx);
        key("escape", cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().listing());
        assert!(handle.read(cx).unwrap().assignment.is_none());
        assert_eq!(positions(cx), before);
        open_picker(cx);
        key("down", cx);
        draw(cx);
        #[cfg(feature = "screenshots")]
        stage_shot("pick", cx);
        key("enter", cx);
        draw(cx);
        stage("outline", 1, cx);
        undo_stage(cx);

        // Only one vacant seat in "В работе". A failed drop must leave
        // both notes selected and movable, without a partial undo entry.
        handle
            .update(cx, |v, _, _| v.scene_mut().select_all(false))
            .unwrap();
        for note in [0, 1] {
            select(
                index(note, cx),
                Modifiers {
                    control: true,
                    ..Default::default()
                },
                cx,
            );
        }
        let move_pair = |column: usize, cx: &mut App| {
            assert_eq!(handle.read(cx).unwrap().scene().count(), 2);
            drop_on(
                list_at(index(0, cx), 450., cx),
                tree(None, Some(column), cx),
                cx,
            );
        };
        // The menu must not allow a partial move either. Click a disabled
        // destination, then a different row in the same popup.
        open_picker(cx);
        let pick_row = |col: usize, cx: &App| {
            let at = list_at(index(0, cx), 1145., cx);
            at + p(-30., 6. + 5. + 32. + 33. * (col as f32 + 0.5))
        };
        click(pick_row(1, cx), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().assignment.is_some());
        assert_eq!(positions(cx), before);
        #[cfg(feature = "screenshots")]
        stage_shot("capacity", cx);
        click(pick_row(2, cx), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().assignment.is_none());
        stage("outline", 2, cx);
        stage("idea", 2, cx);
        undo_stage(cx);
        move_pair(1, cx);
        assert_eq!(positions(cx), before);
        assert!(!handle.read(cx).unwrap().board.can_undo());
        move_pair(3, cx);
        stage("outline", 3, cx);
        stage("idea", 3, cx);
        undo_stage(cx);

        // A drop on the track keeps existing members at their own stages.
        // Only one seat remains in the first stage, but only one is needed.
        handle
            .update(cx, |v, _, _| v.scene_mut().select_all(false))
            .unwrap();
        for note in [5, 7] {
            select(
                index(note, cx),
                Modifiers {
                    control: true,
                    ..Default::default()
                },
                cx,
            );
        }
        assert_eq!(handle.read(cx).unwrap().scene().count(), 2);
        drop_on(list_at(index(7, cx), 450., cx), tree(None, None, cx), cx);
        stage("archive-2", 0, cx);
        stage("search", 3, cx);
        undo_stage(cx);
        // The label itself must focus the column, not collapse its subtree.
        click(tree(None, Some(3), cx), 1, cx);
        draw(cx);
        let view = handle.read(cx).unwrap();
        assert!(!view.listing());
        assert_eq!(view.selected_grid, Some(track.id));
        assert!(view.scene().camera.screen(track.position(3)).x.abs() < 1.);
        assert!(!view.board.can_undo());
        key("escape", cx);
        key("ctrl-b", cx);
        draw(cx);
        key("f", cx);
        draw(cx);
        handle
            .update(cx, |v, _, _| {
                assert!(!v.explorer.tree && !v.listing() && !v.board.can_undo());
                v.selected_grid = grid_selection;
                for (n, selected) in v.scene_mut().nodes.iter_mut().zip(notes) {
                    n.selected = selected;
                }
            })
            .unwrap();
        assert_eq!(positions(cx), before);
        click(p(215., 27.), 1, cx);
        draw(cx);
        assert_eq!(positions(cx), folder_before);
    }
    let original = positions(cx);
    let at = grip(cx);
    drag(at, marker, cx);
    assert_eq!(handle.read(cx).unwrap().drop_folder(), Some(2));
    #[cfg(feature = "screenshots")]
    shot(cx, "drop-folder");
    key("escape", cx);
    release(marker, cx);
    assert_eq!(positions(cx), original);
    assert!(!handle.read(cx).unwrap().board.can_undo());
    drag(at, marker, cx);
    release(marker, cx);
    assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 2);
    assert_eq!(handle.read(cx).unwrap().scene().count(), 2);
    let inside = positions(cx);
    assert_eq!(inside[2].1, original[0].1);
    assert_eq!(inside[2].0.len(), 9);
    #[cfg(feature = "screenshots")]
    shot(cx, "frame-in-folder");
    key("ctrl-z", cx);
    draw(cx);
    assert_eq!(positions(cx), original);
    assert!(!handle.read(cx).unwrap().board.can_undo());
    key("ctrl-y", cx);
    draw(cx);
    assert_eq!(positions(cx), inside);
    let up = p(100., HEADER + NAV + 35.);
    drag(grip(cx), up, cx);
    assert_eq!(handle.read(cx).unwrap().drop_folder(), Some(0));
    #[cfg(feature = "screenshots")]
    shot(cx, "drop-parent");
    release(up, cx);
    assert_eq!(handle.read(cx).unwrap().idx, FOLDERS);
    assert_eq!(handle.read(cx).unwrap().scene().count(), 2);
    let outside = positions(cx);
    assert_eq!(outside[0].1, original[0].1);
    assert_eq!(outside[0].0.len(), 4);
    key("ctrl-z", cx);
    draw(cx);
    assert_eq!(positions(cx), inside);
    key("ctrl-z", cx);
    draw(cx);
    assert_eq!(positions(cx), original);
    click(at, 1, cx);
    key("ctrl-shift-g", cx);
    assert!(handle.read(cx).unwrap().maps[FOLDERS].frames.is_empty());
    key("ctrl-g", cx);
    assert_eq!(handle.read(cx).unwrap().maps[FOLDERS].frames.len(), 1);
    key("ctrl-shift-g", cx);
    key("escape", cx);
    draw(cx);
    click(p(1158., HEADER + NAV + 34.), 1, cx);
    draw(cx);
    assert!(handle.read(cx).unwrap().stage_popup.is_some());
    key("enter", cx);
    draw(cx);
    assert!(handle.read(cx).unwrap().stage_popup.is_none());
    let grid = handle.read(cx).unwrap().maps[FOLDERS].grids[0].clone();
    assert_eq!(grid.slots.len(), 24);
    let note = |cx: &mut App, index: usize| {
        handle
            .update(cx, |v, w, _| {
                v.scene().camera.screen(v.scene().nodes[index].pos) + v.center(w)
            })
            .unwrap()
    };
    let seat = handle
        .update(cx, |v, w, _| {
            v.scene().camera.screen(grid.position(1)) + v.center(w)
        })
        .unwrap();
    handle
        .update(cx, |v, w, cx| v.act(Action::Theme, w, cx))
        .unwrap();
    draw(cx);
    key("ctrl-a", cx);
    draw(cx);
    let loose = positions(cx);
    drag(note(cx, 0), seat, cx);
    assert_eq!(handle.read(cx).unwrap().slot_preview().unwrap().1.len(), 4);
    #[cfg(feature = "screenshots")]
    shot(cx, "grid-preview");
    release(seat, cx);
    assert_eq!(
        handle.read(cx).unwrap().maps[FOLDERS].grids[0]
            .slots
            .iter()
            .flatten()
            .count(),
        4
    );
    key("ctrl-z", cx);
    draw(cx);
    assert_eq!(positions(cx), loose);
    key("escape", cx);
    draw(cx);
    drag(note(cx, 0), seat, cx);
    release(seat, cx);
    assert_eq!(
        handle.read(cx).unwrap().scene().nodes[0].pos,
        grid.position(1)
    );
    let seated = positions(cx);
    let grip = handle
        .update(cx, |v, w, _| {
            board_paint::grid_handle(&grid, v.scene().camera) + v.center(w)
        })
        .unwrap();
    drag(grip, grip + p(80., 0.), cx);
    release(grip + p(80., 0.), cx);
    assert_ne!(positions(cx), seated);
    assert_eq!(handle.read(cx).unwrap().selected_grid, Some(grid.id));
    #[cfg(feature = "screenshots")]
    shot(cx, "grid");
    key("delete", cx);
    assert!(handle.read(cx).unwrap().maps[FOLDERS].grids.is_empty());
    assert_eq!(handle.read(cx).unwrap().scene().nodes.len(), 4);
    key("ctrl-z", cx);
    key("ctrl-z", cx);
    assert_eq!(positions(cx), seated);
    key("escape", cx);
    draw(cx);
    let (a, b) = handle
        .update(cx, |v, w, _| {
            let half = p(
                grid.cols as f32 * grid.step.x,
                grid.rows as f32 * grid.step.y,
            ) * 0.5;
            let mid = v.center(w);
            (
                mid + v.scene().camera.screen(grid.center - half) - p(10., 10.),
                mid + v.scene().camera.screen(grid.center + half) + p(10., 10.),
            )
        })
        .unwrap();
    drag(a, b, cx);
    release(b, cx);
    assert_eq!(handle.read(cx).unwrap().selected_grid, Some(grid.id));
    key("delete", cx);
    assert_eq!(handle.read(cx).unwrap().scene().count(), 0);
    key("ctrl-z", cx);
    key("escape", cx);
    draw(cx);
    // New folders and nesting use the same commands as the original markers.
    click(p(1095., HEADER + NAV + 35.), 1, cx);
    draw(cx);
    assert!(handle.read(cx).unwrap().explorer.naming.is_some());
    key("enter", cx);
    draw(cx);
    assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 4);
    key("backspace", cx);
    draw(cx);
    let folder_at = |cx: &mut App, i: usize| {
        handle
            .update(cx, |v, w, _| {
                v.scene().camera.screen(v.maps[v.idx].markers[i].pos) + v.center(w)
            })
            .unwrap()
    };
    assert_eq!(handle.read(cx).unwrap().maps[FOLDERS].markers.len(), 4);
    let target = folder_at(cx, 0);
    drag(folder_at(cx, 3), target, cx);
    release(target, cx);
    assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 1);
    assert_eq!(handle.read(cx).unwrap().maps[FOLDERS + 1].markers.len(), 1);
    key("ctrl-z", cx);
    draw(cx);
    assert_eq!(handle.read(cx).unwrap().maps[FOLDERS].markers.len(), 4);
    key("ctrl-z", cx);
    assert_eq!(handle.read(cx).unwrap().maps[FOLDERS].markers.len(), 3);

    // Draw and group by pointer, transfer by the actual painted edge, then
    // verify the complete journal snapshots after each individual shortcut.
    for dark in [false, true] {
        handle
            .update(cx, |v, w, cx| {
                v.act(Action::Scene(FOLDERS), w, cx);
                v.dark = Some(dark);
                v.drawing = Default::default();
                v.maps.truncate(FOLDERS);
                v.maps.extend(folders::demo());
                v.board = Board::demo();
                v.maps[FOLDERS].scene.nodes[0].pos = p(-102., -94.);
                v.maps[FOLDERS].scene.nodes[1].pos = p(16., -94.);
                let size = v.extent(w);
                v.maps[FOLDERS].fit(size);
                v.seen = vec![true; v.maps.len()];
            })
            .unwrap();
        draw(cx);
        let empty = positions(cx);
        let end = p(745., 365.);
        key("r", cx);
        drag(p(370., 182.), end, cx);
        key("escape", cx);
        release(end, cx);
        assert_eq!(positions(cx), empty);
        assert!(!handle.read(cx).unwrap().board.can_undo());
        // Use the visible button, not only the keyboard shortcut.
        key("v", cx);
        draw(cx);
        click(p(337., 758.), 1, cx);
        draw(cx);
        drag(p(370., 182.), end, cx);
        release(end, cx);
        let rect = positions(cx);
        assert_eq!(rect[0].5.len(), 1);
        drag(end, p(790., 395.), cx);
        release(p(790., 395.), cx);
        assert_ne!(positions(cx), rect);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), rect);
        draw(cx);
        // Preview the palette without modifying the saved stroke.
        any.update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(614.), px(758.)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        draw(cx);
        assert_eq!(positions(cx), rect);
        click(p(614., 758.), 1, cx);
        draw(cx);
        assert_eq!(
            positions(cx)[0].5[0].style.color,
            videron_map::ink::InkColor::Theme(1)
        );
        click(p(906., 758.), 1, cx);
        draw(cx);
        assert!(positions(cx)[0].5[0].style.glow);
        key("ctrl-z", cx);
        assert!(!positions(cx)[0].5[0].style.glow);
        key("ctrl-y", cx);
        let styled = positions(cx);
        assert!(styled[0].5[0].style.glow);
        let open_color = |cx: &mut App| {
            click(p(734., 758.), 1, cx);
            draw(cx);
            handle
                .update(cx, |v, w, cx| {
                    let color = v
                        .color_edit
                        .as_ref()
                        .expect("HEX opens the native color panel");
                    assert!(color.input.read(cx).focus_handle(cx).is_focused(w));
                    v.color_origin(w)
                })
                .unwrap()
        };
        let code = |text: &str, cx: &mut App| {
            key("ctrl-a", cx);
            handle
                .update(cx, |v, w, cx| {
                    let input = v.color_edit.as_ref().unwrap().input.clone();
                    input.update(cx, |t, cx| t.replace_text_in_range(None, text, w, cx));
                })
                .unwrap();
            draw(cx);
        };
        let hex = videron_map::ink::InkColor::Rgb(0x1ba983);
        draw(cx);
        open_color(cx);
        code("#ZZ12", cx);
        key("enter", cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().color_edit.is_some());
        code("#1ba983", cx);
        let v = handle.read(cx).unwrap();
        assert_eq!(v.color_edit.as_ref().unwrap().preview(v), Some(hex));
        assert_eq!(positions(cx), styled, "preview does not write ink");
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "color-dark" } else { "color-light" });
        key("escape", cx);
        draw(cx);
        assert_eq!(positions(cx), styled);
        open_color(cx);
        code("1BA983", cx);
        key("enter", cx);
        draw(cx);
        assert_eq!(positions(cx)[0].5[0].style.color, hex);
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(positions(cx), styled, "one undo for all samples");
        let top = open_color(cx);
        let hue = top + p(244., 78.);
        drag(hue, hue + p(0., 18.), cx);
        release(hue + p(0., 18.), cx);
        assert_eq!(positions(cx), styled);
        let hsv = |cx: &App| handle.read(cx).unwrap().color_edit.as_ref().unwrap().hsv;
        let old = hsv(cx);
        key("shift-down", cx);
        key("right", cx);
        draw(cx);
        assert!((hsv(cx).v - old.v + 0.1).abs() < 0.0001);
        assert!((hsv(cx).s - old.s - 0.01).abs() < 0.0001);
        let field = top + p(87., 49.);
        drag(field, field + p(26., 15.), cx);
        assert_eq!(positions(cx), styled);
        let picked = hsv(cx).rgb();
        release(field + p(26., 15.), cx);
        assert_eq!(
            positions(cx)[0].5[0].style.color,
            videron_map::ink::InkColor::Rgb(picked)
        );
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(positions(cx), styled);
        // A live edit made after opening the palette has priority.
        open_color(cx);
        code("#111111", cx);
        handle
            .update(cx, |v, _, _| v.maps[v.idx].ink[0].style.width = 7.)
            .unwrap();
        key("enter", cx);
        draw(cx);
        assert_eq!(positions(cx)[0].5[0].style.width, 7.);
        assert_eq!(
            positions(cx)[0].5[0].style.color,
            styled[0].5[0].style.color
        );
        handle
            .update(cx, |v, _, _| {
                v.maps[v.idx].ink[0].style.width = styled[0].5[0].style.width
            })
            .unwrap();
        key("t", cx);
        click(p(400., 196.), 1, cx);
        draw(cx);
        let input = handle.read(cx).unwrap().drawing.editor();
        any.update(cx, |_, w, cx| {
            assert!(input.read(cx).focus_handle(cx).is_focused(w))
        })
        .unwrap();
        let type_text = |value: &str, cx: &mut App| {
            handle
                .update(cx, |_, w, cx| {
                    input.update(cx, |field, cx| {
                        field.replace_text_in_range(None, value, w, cx)
                    })
                })
                .unwrap();
        };
        type_text("На этой неделе", cx);
        draw(cx);
        key("ctrl-z", cx);
        assert_eq!(input.read(cx).value(), "");
        assert_eq!(positions(cx), styled);
        key("ctrl-y", cx);
        assert_eq!(input.read(cx).value(), "На этой неделе");
        key("ctrl-enter", cx);
        draw(cx);
        assert!(!handle.read(cx).unwrap().drawing.editing());
        let titled = positions(cx);
        assert_eq!(titled[0].5.len(), 2);
        click(p(420., 206.), 2, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().drawing.editing());
        key("ctrl-a", cx);
        key("backspace", cx);
        assert_eq!(
            handle.read(cx).unwrap().drawing.editor().read(cx).value(),
            ""
        );
        key("escape", cx);
        assert_eq!(positions(cx), titled);
        key("b", cx);
        drag(p(403., 238.), p(490., 234.), cx);
        release(p(574., 238.), cx);
        key("v", cx);
        drag(p(350., 150.), p(760., 384.), cx);
        release(p(760., 384.), cx);
        assert_eq!(handle.read(cx).unwrap().scene().count(), 2);
        assert_eq!(handle.read(cx).unwrap().maps[FOLDERS].selected_ink.len(), 3);
        key("ctrl-g", cx);
        draw(cx);
        let grouped = positions(cx);
        assert_eq!(grouped[0].1[0].ink.len(), 3);
        let popup = open_color(cx);
        code("#1ba983", cx);
        click(popup + p(202., 174.), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().color_edit.is_none());
        assert!(positions(cx)[0].5.iter().all(|obj| obj.style.color == hex));
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(
            positions(cx),
            grouped,
            "undo restores each group member's own colour"
        );
        open_color(cx);
        code("#ccff00", cx);
        click(p(30., 440.), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().color_edit.is_none());
        assert_eq!(
            positions(cx),
            grouped,
            "outside click cancels the group preview"
        );
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "ink-dark" } else { "ink-light" });
        click(p(340., 420.), 1, cx);
        draw(cx);
        drag(p(370., 261.), marker, cx);
        assert_eq!(handle.read(cx).unwrap().drop_folder(), Some(2));
        release(marker, cx);
        let nested = positions(cx);
        assert!(nested[0].5.is_empty());
        assert_eq!(nested[2].5.len(), 3);
        assert_eq!(nested[2].1, grouped[0].1);
        assert_eq!(nested[2].0.len(), 9);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), grouped);
        key("ctrl-y", cx);
        assert_eq!(positions(cx), nested);
        draw(cx);
        let edge = handle
            .update(cx, |v, w, _| {
                assert_eq!(v.idx, FOLDERS + 2);
                let ink = &v.maps[v.idx].ink[0];
                v.scene().camera.screen(ink.handles()[7]) + v.center(w)
            })
            .unwrap();
        drag(edge, up, cx);
        assert_eq!(handle.read(cx).unwrap().drop_folder(), Some(0));
        release(up, cx);
        let back = positions(cx);
        assert_eq!(back[0].1, grouped[0].1);
        assert_eq!(back[0].5.len(), 3);
        assert_eq!(back[0].0.len(), 4);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), nested);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), grouped);
        key("ctrl-y", cx);
        key("ctrl-y", cx);
        assert_eq!(positions(cx), back);
        key("ctrl-shift-g", cx);
        assert!(positions(cx)[0].1.is_empty());
        key("delete", cx);
        assert!(positions(cx)[0].5.is_empty());
        assert_eq!(positions(cx)[0].0, back[0].0);
        key("ctrl-z", cx);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), back);
        draw(cx);
        key("o", cx);
        drag(p(82., 599.), p(257., 695.), cx);
        release(p(257., 695.), cx);
        let oval = positions(cx);
        assert_eq!(oval[0].5.len(), 4);
        key("e", cx);
        let border = p(82., 647.);
        drag(border, p(180., 647.), cx);
        release(p(180., 647.), cx);
        assert_eq!(positions(cx), oval);
        click(border, 1, cx);
        assert_eq!(positions(cx), back);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), oval);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), back);
        key("escape", cx);
        // Trace a second frame as one closed freehand path. Group it with
        // the existing composition and pull the whole thing by the path.
        let (lo, hi, to) = handle
            .update(cx, |v, w, _| {
                let m = &v.maps[FOLDERS];
                let (lo, hi) = m.ink[0].bounds();
                let point_at = |pos| v.scene().camera.screen(pos) + v.center(w);
                (
                    point_at(lo) - p(25., 25.),
                    point_at(hi) + p(25., 25.),
                    point_at(m.markers[1].pos),
                )
            })
            .unwrap();
        key("b", cx);
        drag(lo, p(hi.x, lo.y + 4.), cx);
        any.update(cx, |_, w, cx| {
            for at in [hi, p(lo.x + 5., hi.y)] {
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        pressed_button: Some(MouseButton::Left),
                        position: point(px(at.x), px(at.y)),
                        ..Default::default()
                    }),
                    cx,
                );
            }
        })
        .unwrap();
        release(lo, cx);
        key("v", cx);
        drag(lo - p(10., 10.), hi + p(10., 10.), cx);
        release(hi + p(10., 10.), cx);
        key("ctrl-g", cx);
        let traced = positions(cx);
        assert_eq!(traced[0].1[0].ink.len(), 4);
        click(p(30., 420.), 1, cx);
        draw(cx);
        drag(p((lo.x + hi.x) * 0.5, lo.y + 2.), to, cx);
        release(to, cx);
        assert_eq!(positions(cx)[2].5.len(), 4);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), traced);
        // Returning to a folder with the group selected must not turn
        // Backspace (navigation) into a deletion of all its drawings.
        key("ctrl-y", cx);
        let last = positions(cx);
        key("backspace", cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS);
        assert_eq!(positions(cx), last);

        // Render the middle of a long stroke on an otherwise empty part
        // of the map. The visible span crosses multiple sample blocks.
        use videron_map::ink::{Ink, InkColor, InkShape, InkStyle};
        handle
            .update(cx, |v, _, _| {
                let map = &mut v.maps[FOLDERS];
                map.scene.camera.center = p(50_000., 50_000.);
                map.ink.push(Ink {
                    id: u64::MAX,
                    origin: p(0., 50_000.),
                    style: InkStyle {
                        width: 5.,
                        color: InkColor::Rgb(0xe34594),
                        glow: false,
                    },
                    shape: InkShape::Pen(
                        (0..=100_000)
                            .map(|i| {
                                let x = i as f32;
                                p(x, ((x - 50_000.) * 0.03).sin() * 12.)
                            })
                            .collect(),
                    ),
                });
            })
            .unwrap();
        for zoom in [0.05, 1., 8.] {
            handle
                .update(cx, |v, _, _| v.maps[FOLDERS].scene.camera.zoom = zoom)
                .unwrap();
            draw(cx);
            let scene = handle.read(cx).unwrap().scene();
            assert!(
                handle.read(cx).unwrap().maps[FOLDERS]
                    .ink
                    .last()
                    .unwrap()
                    .hit(scene.camera.center, zoom)
            );
            #[cfg(feature = "screenshots")]
            if zoom >= 1. {
                any.update(cx, |_, w, _| {
                    let frame = w.render_to_image().unwrap();
                    assert!(
                        frame
                            .pixels()
                            .filter(|pixel| {
                                let [r, g, b, _] = pixel.0;
                                r.abs_diff(227) < 5 && g.abs_diff(69) < 5 && b.abs_diff(148) < 5
                            })
                            .count()
                            > 500,
                        "long stroke should paint across the viewport at zoom {zoom}"
                    );
                })
                .unwrap();
            }
        }
    }

    // Window-level navigation and drops share the same history as the map.
    for dark in [false, true] {
        handle
            .update(cx, |v, w, cx| {
                v.maps.truncate(FOLDERS);
                v.maps.extend(folders::demo());
                v.board = Board::demo();
                v.board.seed_demo(&mut v.maps[FOLDERS..]);
                v.explorer = Explorer::new(&v.maps[FOLDERS..]);
                v.seen = vec![false; v.maps.len()];
                v.dark = Some(dark);
                v.act(Action::Scene(FOLDERS), w, cx);
            })
            .unwrap();
        draw(cx);
        click(p(45., HEADER + 21.), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().explorer.tree);
        drag(p(222., 255.), p(286., 255.), cx);
        release(p(286., 255.), cx);
        assert_eq!(handle.read(cx).unwrap().explorer.width, 286.);
        key("f", cx);
        draw(cx);
        let name = |value: &str, cx: &mut App| {
            handle
                .update(cx, |v, w, cx| {
                    let editor = v.explorer.naming.as_ref().unwrap().input.clone();
                    assert!(editor.read(cx).focus_handle(cx).is_focused(w));
                    editor.update(cx, |t, cx| t.replace_text_in_range(None, value, w, cx));
                })
                .unwrap();
            draw(cx);
        };
        key("ctrl-shift-n", cx);
        draw(cx);
        name("   ", cx);
        key("enter", cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().explorer.naming.is_some());
        assert_eq!(handle.read(cx).unwrap().maps.len(), FOLDERS + 4);
        key("ctrl-a", cx);
        name("  Черновик  ", cx);
        key("enter", cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 4);
        assert_eq!(handle.read(cx).unwrap().maps[FOLDERS + 4].title, "Черновик");
        key("f2", cx);
        draw(cx);
        name("Планы на неделю", cx);
        #[cfg(feature = "screenshots")]
        if !dark {
            shot(cx, "rename");
        }
        key("enter", cx);
        draw(cx);
        assert_eq!(
            handle.read(cx).unwrap().maps[FOLDERS].markers[3].title,
            "Планы на неделю"
        );
        key("ctrl-z", cx);
        assert_eq!(handle.read(cx).unwrap().maps[FOLDERS + 4].title, "Черновик");
        key("ctrl-y", cx);
        assert_eq!(
            handle.read(cx).unwrap().maps[FOLDERS + 4].title,
            "Планы на неделю"
        );
        key("ctrl-shift-n", cx);
        draw(cx);
        name("Эскизы", cx);
        key("enter", cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 5);
        let tree_item = |id: usize, note: Option<usize>, cx: &App| {
            let nav = &handle.read(cx).unwrap().explorer;
            let index = nav
                .rows
                .iter()
                .position(|r| r.page == id && r.note == note)
                .unwrap();
            p(118., HEADER + NAV + 8. + (index as f32 + 0.5) * 31.)
        };
        click(tree_item(0, None, cx), 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS);
        let before = positions(cx);
        let target = tree_item(5, None, cx);
        drag(grip_for_group(handle, cx), target, cx);
        assert_eq!(handle.read(cx).unwrap().drop_folder(), Some(5));
        #[cfg(feature = "screenshots")]
        if dark {
            shot(cx, "tree-drop");
        }
        release(target, cx);
        let inside = positions(cx);
        assert_eq!(inside[5].1, before[0].1);
        assert_eq!(inside[5].0.len(), 2);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), before);
        key("ctrl-y", cx);
        draw(cx);
        assert_eq!(positions(cx), inside);
        let dest = tree_item(2, None, cx);
        drag(grip_for_group(handle, cx), dest, cx);
        release(dest, cx);
        assert_eq!(positions(cx)[2].1, before[0].1);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), inside);
        draw(cx);
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "tree-dark" } else { "tree-light" });
        let camera = handle.read(cx).unwrap().scene().camera;
        click(p(1170., HEADER + 22.), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().listing());
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 5);
        // Escape the carried map selection before opening a single row.
        if !handle.read(cx).unwrap().explorer.selection.is_empty() {
            key("escape", cx);
            draw(cx);
        }
        click(list_at(0, 455., cx), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().preview.is_some());
        key("escape", cx);
        click(p(1105., HEADER + 22.), 1, cx);
        draw(cx);
        assert!(!handle.read(cx).unwrap().listing());
        assert_eq!(handle.read(cx).unwrap().scene().camera, camera);
        click(tree_item(5, Some(0), cx), 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().preview, Some(0));
        key("escape", cx);
        key("ctrl-w", cx);
        draw(cx);
        assert!(
            !handle
                .read(cx)
                .unwrap()
                .explorer
                .tabs
                .contains(&Tab::Folder(5))
        );
        assert!(handle.read(cx).unwrap().explorer.index.contains(5));
        key("ctrl-shift-t", cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 5);
        let item = tree_item(5, Some(0), cx);
        let other = tree_item(2, None, cx);
        drag(item, other, cx);
        release(other, cx);
        assert_eq!(positions(cx)[2].1, before[0].1);
        assert_eq!(positions(cx)[2].0.len(), 9);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), inside);
        draw(cx);
        let bad = tree_item(5, None, cx);
        drag(tree_item(4, None, cx), bad, cx);
        assert!(handle.read(cx).unwrap().drop_folder().is_none());
        release(bad, cx);
        assert_eq!(positions(cx), inside);
        let other = tree_item(2, None, cx);
        drag(tree_item(5, None, cx), other, cx);
        release(other, cx);
        assert_eq!(
            board::parent(&handle.read(cx).unwrap().maps[FOLDERS..], 5),
            Some(2)
        );
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(
            board::parent(&handle.read(cx).unwrap().maps[FOLDERS..], 5),
            Some(4)
        );
        click(tree_item(0, None, cx), 1, cx);
        click(p(1170., HEADER + 22.), 1, cx);
        draw(cx);
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "list-dark" } else { "list-light" });
        select(
            4,
            Modifiers {
                control: true,
                ..Default::default()
            },
            cx,
        );
        assert_eq!(handle.read(cx).unwrap().scene().count(), 1);
        select(
            5,
            Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        assert_eq!(handle.read(cx).unwrap().scene().count(), 2);
        let dest = list_at(0, 446., cx);
        drag(list_at(4, 446., cx), dest, cx);
        assert_eq!(handle.read(cx).unwrap().drop_folder(), Some(1));
        release(dest, cx);
        assert_eq!(positions(cx)[1].0.len(), 13);
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(positions(cx), inside);
        key("escape", cx);
        handle
            .update(cx, |v, w, cx| {
                for id in [1, 2, 3, 4, 5, 0] {
                    v.act(Action::Browse(Browse::Jump(id)), w, cx);
                }
                v.explorer
                    .scroll
                    .scroll_to_item(v.explorer.rows.len() - 1, ScrollStrategy::Bottom);
            })
            .unwrap();
        draw(cx);
        draw(cx);
        let offset = f32::from(
            handle
                .read(cx)
                .unwrap()
                .explorer
                .scroll
                .0
                .borrow()
                .base_handle
                .offset()
                .y,
        );
        assert!(offset < -30., "tree scrolled {offset}");
        let at = tree_item(5, None, cx) + p(0., offset);
        assert_eq!(
            handle
                .read(cx)
                .unwrap()
                .explorer
                .target_row(at.y - HEADER - NAV, 692.),
            Some(5)
        );
        drag(p(284., 260.), p(510., 260.), cx);
        release(p(510., 260.), cx);
        assert_eq!(handle.read(cx).unwrap().explorer.width, 480.);
        key("f", cx);
        key("r", cx);
        draw(cx);
        #[cfg(feature = "screenshots")]
        if dark {
            shot(cx, "tree-wide");
        }
        key("escape", cx);
        click(p(478., 226.), 2, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().explorer.width, 224.);
        key("ctrl-b", cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS);
    }

    // Real GPUI pointer routing, including the empty tab strip, a scrolled
    // sidebar and a release on a different element from the original press.
    for dark in [false, true] {
        handle
            .update(cx, |v, w, cx| {
                v.maps.truncate(FOLDERS);
                v.maps.extend(folders::demo());
                v.board = Board::demo();
                v.board.seed_demo(&mut v.maps[FOLDERS..]);
                v.explorer = Explorer::new(&v.maps[FOLDERS..]);
                v.seen = vec![false; v.maps.len()];
                v.dark = Some(dark);
                v.act(Action::Scene(FOLDERS), w, cx);
                if dark {
                    v.act(Action::Browse(Browse::ToggleTree), w, cx);
                }
            })
            .unwrap();
        draw(cx);
        let before = positions(cx);
        let root_cam = handle.read(cx).unwrap().scene().camera;
        let markers = handle.read(cx).unwrap().maps[FOLDERS].markers.clone();
        let marker_at = |id: usize, cx: &mut App| {
            handle
                .update(cx, |v, w, _| {
                    let map = &v.maps[FOLDERS];
                    let m = map.markers.iter().find(|m| m.target == id).unwrap();
                    map.scene.camera.screen(m.pos) + v.map_origin(w) + v.map_size(w) * 0.5
                })
                .unwrap()
        };
        let panel = |cx: &mut App| {
            handle
                .update(cx, |v, w, _| {
                    let frame = v.panel(w).expect("floating folder");
                    (v.map_origin(w) + frame.origin, frame.size)
                })
                .unwrap()
        };
        let tab = |id: usize, cx: &App| {
            let nav = &handle.read(cx).unwrap().explorer;
            let index = nav.tabs.iter().position(|i| i == &Tab::Folder(id)).unwrap();
            let b = nav.tab_scroll.bounds_for_item(index).expect("tab bounds");
            pos(b.center()) + pos(nav.tab_scroll.offset()) - p(9., 0.)
        };
        let first = marker_at(2, cx);
        click(first, 1, cx);
        draw(cx);
        let (initial, size) = panel(cx);
        assert!(handle.read(cx).unwrap().explorer.tabs.is_empty());
        let grip = initial + p(108., 21.);
        let header = p(405., 27.);
        drag(grip, grip + p(3., 1.), cx);
        release(grip + p(3., 1.), cx);
        assert_eq!(panel(cx).0, initial);
        drag(grip, header, cx);
        assert!(handle.read(cx).unwrap().explorer.pane.moving_window());
        key("escape", cx);
        release(header, cx);
        assert_eq!(panel(cx).0, initial);
        // A missing button on a move means pointer capture has been lost.
        drag(grip, header, cx);
        any.update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(header.x), px(header.y)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        release(header, cx);
        assert_eq!(panel(cx).0, initial);
        assert!(handle.read(cx).unwrap().explorer.pane.drag.is_none());
        let shift = p(-118., 63.);
        drag(grip, grip + shift, cx);
        release(grip + shift, cx);
        assert_eq!(panel(cx).0, initial + shift);
        key("ctrl-w", cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS);
        assert_eq!(handle.read(cx).unwrap().scene().camera, root_cam);
        click(first, 1, cx);
        draw(cx);
        assert_eq!(
            panel(cx).0,
            initial + shift,
            "restore prior window position"
        );
        key("-", cx);
        draw(cx);
        let cam = handle.read(cx).unwrap().scene().camera;
        let center = handle.update(cx, |v, w, _| v.center(w)).unwrap();
        let note = center + cam.screen(handle.read(cx).unwrap().scene().nodes[0].pos);
        click(note, 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().scene().nodes[0].selected);
        #[cfg(feature = "screenshots")]
        shot(
            cx,
            if dark {
                "floating-dark"
            } else {
                "floating-light"
            },
        );
        drag(grip + shift, header, cx);
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "dock-dark" } else { "dock-light" });
        release(header, cx);
        assert!(!handle.read(cx).unwrap().explorer.pane.open);
        assert_eq!(handle.read(cx).unwrap().explorer.tabs, [2].map(Tab::Folder));
        assert_eq!(handle.read(cx).unwrap().scene().camera, cam);
        assert!(handle.read(cx).unwrap().scene().nodes[0].selected);
        let dest = p(492., 218.);
        drag(tab(2, cx), dest, cx);
        key("escape", cx);
        release(dest, cx);
        assert_eq!(handle.read(cx).unwrap().explorer.tabs, [2].map(Tab::Folder));
        drag(tab(2, cx), dest, cx);
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "detach-dark" } else { "detach-light" });
        release(dest, cx);
        let detached = panel(cx).0;
        assert_eq!(detached, dest - p(100., 21.));
        assert!(handle.read(cx).unwrap().explorer.tabs.is_empty());
        assert_eq!(handle.read(cx).unwrap().scene().camera, cam);
        assert!(handle.read(cx).unwrap().scene().nodes[0].selected);
        assert_eq!(before, positions(cx));
        assert_eq!(handle.read(cx).unwrap().maps[FOLDERS].markers, markers);
        assert!(
            !handle.read(cx).unwrap().board.can_undo(),
            "moving the window is not a map edit"
        );
        let dock_button = detached + p(size.x - 104., 21.);
        click(dock_button, 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().explorer.tabs, [2].map(Tab::Folder));
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "tab-dark" } else { "tab-light" });
        click(p(885., HEADER + 22.), 1, cx);
        draw(cx);
        assert_eq!(panel(cx).0, detached, "button restores position");
        click(detached + p(size.x - 21., 21.), 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS);
        let second = marker_at(1, cx);
        click(second, 1, cx);
        draw(cx);
        let (other, _) = panel(cx);
        assert_eq!(other, initial, "another folder has its own position");
        drag(other + p(60., 21.), header, cx);
        release(header, cx);
        key("backspace", cx);
        draw(cx);
        click(first, 1, cx);
        draw(cx);
        let front = tab(1, cx) - p(12., 0.);
        drag(detached + p(60., 21.), front, cx);
        release(front, cx);
        assert_eq!(
            handle.read(cx).unwrap().explorer.tabs,
            [2, 1].map(Tab::Folder)
        );
        click(tab(1, cx), 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 1);
        let end = tab(1, cx) + p(26., 0.);
        let from = tab(2, cx);
        let visible = handle.read(cx).unwrap().explorer.tab_scroll.bounds();
        for at in [from, end] {
            assert!(
                visible.contains(&point(px(at.x), px(at.y))),
                "folder drag target {at:?} outside tab strip {visible:?}"
            );
        }
        drag(from, end, cx);
        release(end, cx);
        assert_eq!(
            handle.read(cx).unwrap().explorer.tabs,
            [1, 2].map(Tab::Folder)
        );
        drag(tab(2, cx), dest, cx);
        release(dest, cx);
        assert_eq!(panel(cx).0, detached);
        assert_eq!(handle.read(cx).unwrap().explorer.tabs, [1].map(Tab::Folder));
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 2);
        // Verify the transformed body remains editable and Ctrl+Z crosses
        // a presentation change without consuming an extra undo step.
        let node = handle
            .update(cx, |v, w, _| {
                v.center(w) + cam.screen(v.scene().nodes[0].pos)
            })
            .unwrap();
        let to = node + p(-39., 28.);
        drag(node, to, cx);
        release(to, cx);
        assert_ne!(before, positions(cx));
        drag(detached + p(100., 21.), header, cx);
        release(header, cx);
        key("ctrl-z", cx);
        draw(cx);
        assert_eq!(before, positions(cx));
        assert_eq!(handle.read(cx).unwrap().maps[FOLDERS].markers, markers);
        assert_eq!(
            handle.read(cx).unwrap().maps[FOLDERS].scene.camera,
            root_cam
        );
        // Opening a child uses the presentation of the parent. A list is
        // another view of that same folder, including inside the panel.
        handle
            .update(cx, |v, w, cx| {
                v.act(Action::Browse(Browse::Float(2)), w, cx);
                v.create_folder("Вложенная".into(), w, cx);
            })
            .unwrap();
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 4);
        assert!(handle.read(cx).unwrap().explorer.pane.open);
        key("backspace", cx);
        draw(cx);
        assert_eq!(panel(cx).0, detached);
        click(p(1170., HEADER + 22.), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().listing());
        assert_eq!(panel(cx).0, detached);
        key("escape", cx);
        draw(cx);
        let child = handle
            .update(cx, |v, w, _| {
                v.center(w) + v.scene().camera.screen(v.maps[v.idx].markers[0].pos)
            })
            .unwrap();
        click(child, 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 4);
        assert!(handle.read(cx).unwrap().explorer.pane.open);
        key("backspace", cx);
        draw(cx);
        click(dock_button, 1, cx);
        draw(cx);
        assert!(!handle.read(cx).unwrap().explorer.pane.open);
        let child = handle
            .update(cx, |v, w, _| {
                v.center(w) + v.scene().camera.screen(v.maps[v.idx].markers[0].pos)
            })
            .unwrap();
        click(child, 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 4);
        assert!(!handle.read(cx).unwrap().explorer.pane.open);
        assert_eq!(
            handle.read(cx).unwrap().explorer.tabs,
            [1, 2, 4].map(Tab::Folder)
        );
        // Overflow the strip and hit a previously off-screen tab. The insertion
        // marker must account for the scrolled part of the strip.
        handle
            .update(cx, |v, w, cx| {
                for i in 0..5 {
                    v.create_folder(format!("Папка с длинным названием {i}"), w, cx);
                }
            })
            .unwrap();
        draw(cx);
        draw(cx);
        let scroll = handle.read(cx).unwrap().explorer.tab_scroll.clone();
        let offset = scroll.offset().x;
        assert!(offset < px(-10.), "end of overflowing tab strip");
        let edge = pos(scroll.bounds().origin) + p(6., 17.);
        drag(tab(9, cx), edge, cx);
        draw(cx);
        assert!(scroll.offset().x > offset, "autoscroll toward earlier tabs");
        key("escape", cx);
        release(edge, cx);
        assert_eq!(
            handle.read(cx).unwrap().explorer.tabs,
            [1, 2, 4, 5, 6, 7, 8, 9].map(Tab::Folder)
        );
        // Roving focus never opens an intermediate map. Reordering and
        // closing a background tab leave the current folder and undo intact.
        key("tab", cx);
        draw(cx);
        assert_eq!(
            handle.read(cx).unwrap().explorer.focused_tab,
            Some(Tab::Folder(9))
        );
        key("home", cx);
        draw(cx);
        assert_eq!(
            handle.read(cx).unwrap().explorer.focused_tab,
            Some(Tab::Folder(1))
        );
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 9);
        assert_eq!(scroll.offset().x, px(0.));
        key("right", cx);
        key("alt-left", cx);
        draw(cx);
        assert_eq!(
            handle.read(cx).unwrap().explorer.tabs,
            [2, 1, 4, 5, 6, 7, 8, 9].map(Tab::Folder)
        );
        key("alt-left", cx);
        key("alt-right", cx);
        key("left", cx);
        key("delete", cx);
        draw(cx);
        assert_eq!(
            handle.read(cx).unwrap().explorer.tabs,
            [2, 4, 5, 6, 7, 8, 9].map(Tab::Folder)
        );
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 9);
        assert!(handle.read(cx).unwrap().explorer.index.contains(1));
        key("ctrl-shift-t", cx);
        draw(cx);
        assert_eq!(
            handle.read(cx).unwrap().explorer.tabs,
            [1, 2, 4, 5, 6, 7, 8, 9].map(Tab::Folder)
        );
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 1);
        key("tab", cx);
        key("end", cx);
        draw(cx);
        #[cfg(feature = "screenshots")]
        shot(
            cx,
            if dark {
                "tabs-focus-dark"
            } else {
                "tabs-focus-light"
            },
        );
        key("enter", cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 9);
        let picker_button = || pos(scroll.bounds().bottom_right()) + p(22., -15.);
        click(picker_button(), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().explorer.picker.is_some());
        #[cfg(feature = "screenshots")]
        shot(cx, if dark { "tabs-dark" } else { "tabs-light" });
        let query = |text: &str, cx: &mut App| {
            key("ctrl-a", cx);
            handle
                .update(cx, |v, w, cx| {
                    let editor = v.explorer.picker.as_ref().unwrap().input.clone();
                    assert!(editor.read(cx).focus_handle(cx).is_focused(w));
                    editor.update(cx, |field, cx| {
                        field.replace_text_in_range(None, text, w, cx)
                    });
                })
                .unwrap();
            draw(cx);
        };
        query("ничего похожего", cx);
        key("enter", cx);
        assert!(
            handle
                .read(cx)
                .unwrap()
                .explorer
                .picker
                .as_ref()
                .unwrap()
                .matches
                .is_empty()
        );
        query("вложенная длинным", cx);
        assert_eq!(
            handle
                .read(cx)
                .unwrap()
                .explorer
                .picker
                .as_ref()
                .unwrap()
                .matches
                .len(),
            5
        );
        key("down", cx);
        draw(cx);
        #[cfg(feature = "screenshots")]
        shot(
            cx,
            if dark {
                "tab-search-dark"
            } else {
                "tab-search-light"
            },
        );
        key("enter", cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 6);
        assert!(handle.read(cx).unwrap().explorer.picker.is_none());
        key("tab", cx);
        key("down", cx);
        draw(cx);
        key("escape", cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().explorer.picker.is_none());
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 6);
        click(picker_button(), 1, cx);
        draw(cx);
        query("визуальный", cx);
        let menu = &handle.read(cx).unwrap().explorer.picker.as_ref().unwrap();
        let choice = pos(menu.scroll.0.borrow().base_handle.bounds().origin) + p(55., 20.);
        click(choice, 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 1);
        assert!(handle.read(cx).unwrap().explorer.picker.is_none());
        click(picker_button(), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().explorer.picker.is_some());
        click(p(1160., 450.), 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().explorer.picker.is_none());
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 1);

        handle
            .update(cx, |v, w, cx| v.act(Action::Scene(FOLDERS), w, cx))
            .unwrap();
        draw(cx);
    }

    // A floating folder occludes the root map. Verify that controls in
    // its body still get motion events, including the live resize preview.
    for dark in [false, true] {
        handle
            .update(cx, |v, w, cx| {
                v.dark = Some(dark);
                v.act(Action::Scene(FOLDERS), w, cx);
                v.maps.truncate(FOLDERS);
                v.maps.extend(folders::demo());
                v.board = Board::demo();
                v.explorer = Explorer::new(&v.maps[FOLDERS..]);
                v.seen = vec![false; v.maps.len()];
                v.act(Action::EnterFolder(FOLDERS + 1), w, cx);
                v.act(Action::Edit(Edit::NewGrid), w, cx);
                assert!(v.stage_popup.is_some());
                v.submit_stage(w, cx);
                assert!(v.explorer.pane.open);
            })
            .unwrap();
        draw(cx);
        let original = positions(cx);
        let corner = point_grid(0, grid_ui::Handle::Pitch, cx);
        let to = corner - p(46., 23.);
        hover(corner, cx);
        drag(corner, to, cx);
        assert!(
            handle
                .read(cx)
                .unwrap()
                .grid_drag
                .as_ref()
                .and_then(|d| d.preview.as_ref())
                .is_some(),
            "live resize inside a floating folder"
        );
        release(to, cx);
        assert_ne!(positions(cx), original);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), original);
        handle
            .update(cx, |v, w, cx| v.act(Action::NewTrack, w, cx))
            .unwrap();
        draw(cx);
        key("enter", cx);
        draw(cx);
        let with_track = positions(cx);
        let edge = handle
            .update(cx, |v, w, _| {
                assert!(v.explorer.pane.open);
                let geo = grid_ui::Geometry::new(&v.maps[v.idx].grids[1], v.scene().camera);
                assert!(geo.stages());
                v.center(w) + geo.plus(0)
            })
            .unwrap();
        hover(edge, cx);
        click(edge, 1, cx);
        draw(cx);
        assert!(handle.read(cx).unwrap().stage_popup.is_some());
        key("enter", cx);
        draw(cx);
        assert_eq!(
            positions(cx)[1].2[1].stages,
            ["Этап 1", "Идеи", "В работе", "Готово"]
        );
        key("ctrl-z", cx);
        assert_eq!(positions(cx), with_track);
        key("ctrl-z", cx);
        assert_eq!(positions(cx), original);
        assert!(handle.read(cx).unwrap().explorer.pane.open);
        handle
            .update(cx, |v, w, cx| v.act(Action::Scene(FOLDERS), w, cx))
            .unwrap();
        draw(cx);
    }
    handle
        .update(cx, |v, w, cx| v.act(Action::Theme, w, cx))
        .unwrap();
    handle
        .update(cx, |v, w, cx| {
            assert_eq!(v.idx, FOLDERS);
            v.act(Action::Scene(0), w, cx);
            v.act(Action::Automatic, w, cx);
            for _ in 0..800 {
                if !v.scene_mut().tick(1. / 60.) {
                    break;
                }
            }
            assert!(!v.scene().settling());
        })
        .unwrap();
    draw(cx);
    #[cfg(feature = "screenshots")]
    shot(cx, "automatic");
    key("ctrl-z", cx);
    let original = Scene::demo();
    assert!(
        handle
            .read(cx)
            .unwrap()
            .scene()
            .nodes
            .iter()
            .zip(original.nodes)
            .all(|(a, b)| a.pos == b.pos)
    );
    // Keep recovery files from another run out of the compatibility test.
    // The external file reader must only see this run's disposable copies.
    let scratch = tempfile::tempdir().unwrap();
    for dark in [false, true] {
        let name = if dark {
            "legacy.space"
        } else {
            "legacy-v3.json"
        };
        let path = scratch.path().join(name);
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join(name);
        std::fs::copy(source, &path).unwrap();
        let data = workspace_file::load(&path).unwrap();
        handle
            .update(cx, |v, w, cx| {
                *v = MapView::initial(w, cx, Some(data));
                v.dark = Some(dark);
                assert!(v.imported && v.explorer.tree && !v.board.can_undo());
                assert_eq!(v.maps.len(), FOLDERS + 3);
                assert_eq!(v.scene().nodes.len(), 6);
                cx.notify();
            })
            .unwrap();
        draw(cx);
        #[cfg(feature = "screenshots")]
        shot(
            cx,
            if dark {
                "workspace-dark"
            } else {
                "workspace-light"
            },
        );
        let (source, folder) = handle
            .update(cx, |v, w, _| {
                let at = |point| v.center(w) + v.scene().camera.screen(point);
                (at(v.scene().nodes[0].pos), at(v.maps[v.idx].markers[0].pos))
            })
            .unwrap();
        drag(source, folder, cx);
        release(folder, cx);
        draw(cx);
        let folder_view = handle.read(cx).unwrap();
        assert_eq!(folder_view.idx, FOLDERS + 1);
        assert_eq!(folder_view.scene().nodes.len(), 5);
        assert_eq!(folder_view.maps[FOLDERS + 1].ink.len(), 3);
        key("ctrl-z", cx);
        draw(cx);
        let v = handle.read(cx).unwrap();
        assert_eq!(v.idx, FOLDERS);
        assert!(!v.board.can_undo());
        assert_eq!(v.maps[FOLDERS].frames[0].members.len(), 2);
        assert_eq!(v.maps[FOLDERS].outgoing.len(), 2);
        // The transfer already opened a tab. Its tile must reuse that tab.
        assert!(v.explorer.tabs.contains(&Tab::Folder(1)));
        click(folder, 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 1);
        assert!(!handle.read(cx).unwrap().explorer.pane.open);
        key("ctrl-w", cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS);
        // After closing that tab the tile opens its floating folder again.
        click(folder, 1, cx);
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().idx, FOLDERS + 1);
        assert!(handle.read(cx).unwrap().explorer.pane.open);
        #[cfg(feature = "screenshots")]
        shot(
            cx,
            if dark {
                "workspace-folder-dark"
            } else {
                "workspace-folder-light"
            },
        );
        handle
            .update(cx, |v, w, cx| v.act(Action::Follow(FOLDERS + 2, 0), w, cx))
            .unwrap();
        draw(cx);
        assert_eq!(handle.read(cx).unwrap().preview, Some(0));
        assert!(
            handle.read(cx).unwrap().scene().nodes[0]
                .plain
                .contains("Маяк,12")
        );
        #[cfg(feature = "screenshots")]
        shot(
            cx,
            if dark {
                "workspace-preview-dark"
            } else {
                "workspace-preview-light"
            },
        );
    }
    println!(
        "GPUI smoke passed: themes, imported workspace + links + frame movement and undo, preview, caption hit + hiding, drag, undo, 10k, folders, frame round trip + cancel/undo/redo, grid and legacy stage reordering, resize, track creation, stage insert, rename, delete to another stage or map, tree/list stage assignment, capacity, independent undo, navigation, auto layout, HEX, live color, stale preview, long stroke, ink + caption round trip, folder names, tree, tabs, list, range selection, cross-branch drops, floating window, docking, tab order, keyboard focus, tab search, detach and undo in both themes"
    );
}

fn grip_for_group(handle: WindowHandle<MapView>, cx: &mut App) -> Pos {
    handle
        .update(cx, |v, w, _| {
            let (lo, hi) = v.maps[v.idx].frames[0].bounds(&v.scene().nodes).unwrap();
            v.scene().camera.screen(p(lo.x, (lo.y + hi.y) * 0.5)) + v.center(w)
        })
        .unwrap()
}
fn check_zoom_overview(handle: WindowHandle<MapView>, cx: &mut App) {
    let original = handle.read(cx).unwrap().scene().camera;
    let state = |cx: &App| {
        let v = handle.read(cx).unwrap();
        let layers = v.layers.borrow();
        let mask = layers[0].as_ref().unwrap();
        (mask.image_id(), mask.previewing())
    };
    let wheel = |v: &mut MapView, w: &mut Window, cx: &mut Context<MapView>, pan: bool| {
        let center = v.center(w);
        let mut event = ScrollEvent {
            position: point(px(center.x), px(center.y)),
            delta: ScrollDelta::Pixels(point(px(0.), px(8.))),
            ..Default::default()
        };
        event.modifiers.shift = pan;
        event.modifiers.control = !pan;
        v.scroll(&event, w, cx);
    };
    let draw = |cx: &mut App| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            })
            .unwrap();
    };
    let exact = state(cx);
    assert!(!exact.1);
    for _ in 0..3 {
        handle
            .update(cx, |v, w, cx| wheel(v, w, cx, false))
            .unwrap();
        draw(cx);
        assert_eq!(state(cx), (exact.0, true));
    }
    draw(cx);
    let idle = state(cx);
    assert!(!idle.1 && idle.0 != exact.0);
    handle.update(cx, |v, w, cx| wheel(v, w, cx, true)).unwrap();
    draw(cx);
    assert_eq!(state(cx), idle, "a pan keeps the exact translated raster");
    for hover in [false, true] {
        handle
            .update(cx, |v, w, cx| {
                wheel(v, w, cx, false);
                v.scene_mut().nodes[50].selected = !hover;
                v.label_hits.borrow_mut().hover = hover.then_some(50);
            })
            .unwrap();
        draw(cx);
        assert!(!state(cx).1);
        assert!(
            handle
                .read(cx)
                .unwrap()
                .label_hits
                .borrow()
                .center(50)
                .is_some()
        );
    }
    // Hidden windows do not animate. Exercise the same visible-frame
    // scheduler directly while a real simulation is still running.
    handle
        .update(cx, |v, w, cx| {
            v.label_hits.borrow_mut().hover = None;
            let positions = |scene: &Scene| scene.nodes.iter().map(|n| n.pos).collect::<Vec<_>>();
            let before = positions(v.scene());
            v.scene_mut().set_automatic(true);
            for _ in 0..3 {
                let previous = v.scene().camera.zoom;
                wheel(v, w, cx, false);
                assert!(v.scene().camera.zoom > previous);
                assert!(v.advance_layout(true));
                assert!(v.scene().settling());
                assert_eq!(positions(v.scene()), before);
            }
            v.advance_layout(true);
            assert_ne!(positions(v.scene()), before);
            v.scene_mut().set_automatic(false);
            v.scene_mut().history(false);
            assert_eq!(positions(v.scene()), before);
            v.scene_mut().camera = original;
            cx.notify();
        })
        .unwrap();
    draw(cx);
    assert!(!state(cx).1);
}

fn displace(scene: &mut Scene) {
    for (i, node) in scene.nodes.iter_mut().enumerate() {
        node.pos = node.pos + p((i as f32 * 1.72).cos(), (i as f32 * 2.35).sin()) * 15.;
    }
}
/// Forced full draw of a hidden GPUI window. Does not include presentation
/// or driver completion. Wall time is deliberately distinct from CPU time.
pub(super) async fn measure(handle: WindowHandle<MapView>, cx: &mut AsyncApp) {
    let any = AnyWindowHandle::from(handle);
    let redraw = |cx: &mut AsyncApp| {
        any.update(cx, |_, w, cx| {
            w.refresh();
            let start = Instant::now();
            w.draw(cx).clear(cx);
            start.elapsed().as_secs_f64() * 1000.
        })
        .unwrap()
    };
    #[cfg(feature = "screenshots")]
    if std::env::var("VD_TEST_IDLE").as_deref() == Ok("sample") {
        handle
            .update(cx, |v, w, cx| {
                v.act(Action::Scene(1), w, cx);
                v.links = true;
                v.act(Action::Fit, w, cx);
            })
            .unwrap();
        redraw(cx);
        let sample = |cx: &AsyncApp| {
            handle
                .read_with(cx, |v, _| (v.frames, v.scene().nodes.len()))
                .unwrap()
        };
        cx.background_executor()
            .timer(std::time::Duration::from_secs(2))
            .await;
        let (first, count) = sample(cx);
        println!("idle ready {count}");
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
        cx.background_executor()
            .timer(std::time::Duration::from_secs(14))
            .await;
        let extra = sample(cx).0 - first;
        println!("idle 14s extra renders {extra}");
        assert!(
            extra <= 2,
            "unexpected steady rendering on a stationary map"
        );
        return;
    }
    // Repeat the large case with displaced nodes. This exercises the
    // diagonal renderer independently of the aligned grid optimization.
    for index in 0..3 {
        let displaced = index == 2;
        let (count, edges, camera) = handle
            .update(cx, |v, w, cx| {
                v.dark = Some(true);
                assert_eq!(viewport(w), p(1220., 736.));
                v.act(Action::Scene(index.min(1)), w, cx);
                if displaced {
                    displace(v.scene_mut());
                }
                v.links = true;
                v.grid = true;
                v.act(Action::Fit, w, cx);
                let scene = v.scene();
                (scene.nodes.len(), scene.links.len(), scene.camera)
            })
            .unwrap();
        redraw(cx);
        let frames = |cx: &AsyncApp| handle.read_with(cx, |v, _| v.frames).unwrap();
        // The performance harness can sample process counters during this
        // pause without counting the setup, event dispatch or forced draws.
        println!("idle begin {index}");
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
        let before = frames(cx);
        cx.background_executor()
            .timer(std::time::Duration::from_secs(2))
            .await;
        println!(
            "{count} nodes {edges} edges, displaced={displaced}, hidden window extra renders in 2s = {}",
            frames(cx) - before
        );
        let image_id = |cx: &AsyncApp| {
            handle
                .read_with(cx, |v, _| {
                    v.layers.borrow()[0].as_ref().map(|l| l.image_id())
                })
                .unwrap()
        };
        let texture = image_id(cx);
        for &(pan, links, grid) in &[
            (false, true, true),
            (true, true, true),
            (true, false, true),
            (true, false, false),
        ] {
            handle
                .update(cx, |v, _, _| {
                    v.links = links;
                    v.grid = grid;
                })
                .unwrap();
            let mut times = vec![];
            for n in [10, 60] {
                let initial = handle.read_with(cx, |v, _| v.frames).unwrap();
                times.clear();
                for i in 0..n {
                    let angle = std::f32::consts::TAU * i as f32 / 60.;
                    let offset = if pan {
                        p(48. * angle.cos(), 24. * angle.sin()) * (1. / camera.zoom)
                    } else {
                        Pos::default()
                    };
                    handle
                        .update(cx, |v, _, _| {
                            v.scene_mut().camera.center = camera.center + offset
                        })
                        .unwrap();
                    times.push(redraw(cx));
                }
                assert!(handle.read_with(cx, |v, _| v.frames).unwrap() >= initial + n);
            }
            if displaced && links {
                println!(
                    "dense layer reused {}",
                    texture.is_some() && texture == image_id(cx)
                );
            }
            times.sort_by(f64::total_cmp);
            println!(
                "pan={pan} links={links} grid={grid} draw ms p50 {:.3} p95 {:.3} max {:.3}",
                (times[29] + times[30]) * 0.5,
                times[56],
                times[59]
            )
        }
        // Camera translation above bypasses input and can reuse dense layers.
        // In addition to returning to two familiar scales, optionally sample
        // a continuous zoom where no prior raster can match the new scale.
        let sweep_enabled = std::env::var_os("VD_ZOOM_SWEEP").is_some();
        for (links, sweep) in [(true, false), (false, false), (true, true)] {
            if sweep && !sweep_enabled {
                continue;
            }
            let position = handle
                .update(cx, |v, w, _| {
                    v.links = links;
                    v.grid = true;
                    v.scene_mut().camera = camera;
                    let center = v.center(w);
                    point(px(center.x), px(center.y))
                })
                .unwrap();
            redraw(cx);
            let mut expected = camera;
            let mut timings: [Vec<f64>; 7] = std::array::from_fn(|_| Vec::with_capacity(60));
            let mut previews = 0;
            for i in 0..70 {
                let dy = if sweep {
                    2.4
                } else if i % 2 == 0 {
                    24.
                } else {
                    -24.
                };
                let event = PlatformInput::Scroll(ScrollEvent {
                    position,
                    modifiers: Modifiers::control(),
                    delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                    ..Default::default()
                });
                let before = frames(cx);
                crate::draw::begin_sample();
                let start = Instant::now();
                any.update(cx, |_, w, cx| w.dispatch_event(event, cx))
                    .unwrap();
                redraw(cx);
                let elapsed = start.elapsed().as_secs_f64() * 1000.;
                let phases = crate::draw::end_sample();
                let previous_zoom = expected.zoom;
                expected.wheel(Pos::default(), p(0., -dy), false);
                assert!(!sweep || previous_zoom < expected.zoom);
                assert!(frames(cx) > before);
                assert_eq!(
                    handle.read_with(cx, |v, _| v.scene().camera).unwrap(),
                    expected
                );
                if i >= 10 {
                    if sweep
                        && displaced
                        && handle
                            .read_with(cx, |v, _| {
                                v.layers.borrow()[0]
                                    .as_ref()
                                    .is_some_and(|l| l.previewing())
                            })
                            .unwrap()
                    {
                        previews += 1;
                    }
                    timings[0].push(elapsed);
                    for (i, t) in phases.into_iter().enumerate() {
                        timings[i + 1].push(t);
                    }
                }
            }
            let mode = if sweep {
                "continuous zoom"
            } else if links {
                "wheel to draw"
            } else {
                "wheel no links"
            };
            if sweep && displaced {
                let final_ms = redraw(cx);
                assert!(
                    handle
                        .read_with(cx, |v, _| {
                            !v.layers.borrow()[0]
                                .as_ref()
                                .is_some_and(|l| l.previewing())
                        })
                        .unwrap()
                );
                println!("zoom previews {previews}/60, exact idle redraw {final_ms:.3} ms");
                // Preserve the phase breakdown of the same frame before
                // sorting each phase separately for percentiles.
                let phases = |i: usize| {
                    let [total, prep_links, prep_nodes, links, nodes, raster, submit] =
                        timings.each_ref().map(|samples| samples[i]);
                    format!(
                        "total={total:.3} prepare_links={prep_links:.3} prepare_nodes={prep_nodes:.3} paint_links={links:.3} paint_nodes={nodes:.3} raster={raster:.3} submit={submit:.3} ms"
                    )
                };
                let mut frames_over_budget = 0;
                for (i, &total) in timings[0].iter().enumerate() {
                    // Classify before rounding to milliseconds for the log.
                    let over_budget = usize::from(total > 1000. / 60.);
                    frames_over_budget += over_budget;
                    println!(
                        "zoom sample {} over_budget={over_budget} {}",
                        i + 1,
                        phases(i)
                    );
                }
                println!("zoom frames over 60 Hz budget {frames_over_budget}/60");
                for (metric, series) in [
                    ("frame", &timings[0]),
                    ("links", &timings[3]),
                    ("prepare_nodes", &timings[2]),
                    ("paint_nodes", &timings[4]),
                ] {
                    let i = (0..series.len())
                        .max_by(|&a, &b| series[a].total_cmp(&series[b]))
                        .unwrap();
                    println!("zoom peak {metric} sample={} {}", i + 1, phases(i));
                }
            }
            for (stage, mut samples) in [
                "",
                " prepare links",
                " prepare nodes",
                " paint links",
                " paint nodes",
                " raster links",
                " submit links",
            ]
            .into_iter()
            .take(if sweep && displaced { 7 } else { 5 })
            .zip(timings)
            {
                samples.sort_by(f64::total_cmp);
                println!(
                    "{mode}{stage} ms p50 {:.3} p95 {:.3} max {:.3}",
                    (samples[29] + samples[30]) * 0.5,
                    samples[56],
                    samples[59]
                );
            }
        }
    }
    transition_bench::run(handle, cx, redraw).await;
    crate::voice_ui::measure(handle, cx).await;
}
/// Exercise actual asynchronous image decoding and history indexing. Do not
/// fake a loaded reader. A synchronous smoke callback would starve the executor.
pub(super) async fn journal(handle: WindowHandle<MapView>, cx: &mut AsyncApp) {
    let any = AnyWindowHandle::from(handle);
    let frame = |cx: &mut AsyncApp, _name: &str| {
        any.update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            #[cfg(feature = "screenshots")]
            if !_name.is_empty() {
                w.render_to_image()
                    .unwrap()
                    .save(format!("output/{_name}.png"))
                    .unwrap();
            }
        })
        .unwrap()
    };
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/journal/Videron.space");
    for theme in ["light", "dark"] {
        let file = workspace_file::load(&path).unwrap();
        handle
            .update(cx, |v, w, cx| {
                *v = MapView::initial(w, cx, Some(file));
                v.dark = Some(theme == "dark");
                v.show_revision_note("log");
                cx.notify();
            })
            .unwrap();
        for index in 0..3 {
            for id in ["log", "scheme"] {
                handle
                    .update(cx, |v, _, cx| {
                        v.show_revision_note(id);
                        cx.notify()
                    })
                    .unwrap();
                frame(cx, "");
                for _ in 0..300 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                    if handle
                        .update(cx, |v, _, _| v.reader.current.is_some())
                        .unwrap()
                    {
                        break;
                    }
                }
                handle
                    .update(cx, |v, _, _| {
                        let page = v.reader.current.as_ref().expect("visible document");
                        assert_eq!(v.scene().nodes[v.preview.unwrap()].id, id);
                        let img = page.images[0].as_ref().expect("loaded image");
                        assert_eq!((img.size(0).width.0, img.size(0).height.0), (384, 112));
                        assert_eq!(
                            page.document.files[0].data.len(),
                            [40521, 40476, 1449][index]
                        );
                        assert_eq!(page.document.blocks.len(), if id == "log" { 6 } else { 1 });
                    })
                    .unwrap();
                frame(cx, &format!("journal-{index}-{id}-{theme}"));
            }
            if index == 0 {
                handle
                    .update(cx, |v, w, cx| v.act(Action::Versions, w, cx))
                    .unwrap();
                frame(cx, "");
                for _ in 0..300 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                    if handle
                        .update(cx, |v, _, _| v.archive.list.is_some())
                        .unwrap()
                    {
                        break;
                    }
                }
                handle
                    .update(cx, |v, w, cx| {
                        assert_eq!(v.archive.list.as_ref().unwrap().revisions.len(), 3);
                        v.version_key(&Keystroke::parse("down").unwrap(), w, cx);
                        assert_eq!(v.archive.cursor, 1);
                    })
                    .unwrap();
                frame(cx, &format!("journal-history-{theme}"));
                handle
                    .update(cx, |v, w, cx| {
                        let key = if theme == "light" { "enter" } else { "escape" };
                        v.version_key(&Keystroke::parse(key).unwrap(), w, cx);
                        assert!(!v.archive.open && v.reader.current.is_some());
                    })
                    .unwrap();
                if theme == "light" {
                    // Enter must open the selected older note in a second window
                    // without changing the open note or its version in the first.
                    let mut opened = false;
                    for _ in 0..300 {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(10))
                            .await;
                        let second = cx.update(|cx| {
                            cx.windows()
                                .into_iter()
                                .filter(|window| window.window_id() != any.window_id())
                                .find_map(|window| window.downcast::<MapView>())
                        });
                        if let Some(other) = second {
                            let child = AnyWindowHandle::from(other);
                            child.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
                            opened = other
                                .update(cx, |v, w, _| {
                                    let Some(page) = &v.reader.current else {
                                        return false;
                                    };
                                    assert_eq!(v.scene().nodes[v.preview.unwrap()].id, "scheme");
                                    assert_eq!(page.document.files[0].data.len(), 40476);
                                    w.remove_window();
                                    true
                                })
                                .unwrap();
                            if opened {
                                break;
                            }
                        }
                    }
                    assert!(opened, "version window not opened");
                    handle
                        .update(cx, |v, _, _| {
                            assert_eq!(
                                v.reader.current.as_ref().unwrap().document.files[0]
                                    .data
                                    .len(),
                                40521
                            );
                            assert!(v.archive.version.is_none());
                        })
                        .unwrap();
                }
            }
            if index < 2 {
                let base = workspace_file::load(&path)
                    .unwrap()
                    .history
                    .unwrap()
                    .unwrap();
                let revision = base.list().unwrap().revisions[index + 1].clone();
                let file = archive_ui::snapshot(base, revision).unwrap();
                handle
                    .update(cx, |v, w, cx| {
                        v.reader.release(cx);
                        *v = MapView::initial(w, cx, Some(file));
                        assert!(v.archive.version.is_some() && v.archive.source.is_none());
                        v.dark = Some(theme == "dark");
                    })
                    .unwrap();
            }
        }
        handle
            .update(cx, |v, w, cx| v.act(Action::Close, w, cx))
            .unwrap();
        frame(cx, "");
        assert!(
            handle
                .update(cx, |v, _, _| v.reader.current.is_none())
                .unwrap()
        );
    }
    println!("Workspace history and media smoke passed");
    protected_library(handle, cx, &frame).await;
}

/// A local note unlock stays in the current window. Exercise the same native
/// text, background reader and save paths as the UI, on a fresh copy per theme.
async fn protected_library(
    handle: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    frame: &impl Fn(&mut AsyncApp, &str),
) {
    const PROJECT: &str = "workspace-fixture-only";
    const NOTE: &str = "document-fixture-only";
    const CANVAS: &str = "canvas-test-🌿";
    const RENAMED: &str = "Полевой журнал · после сохранения";
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/protected/library.json");
    let dialog_input = |v: &MapView| {
        v.io.dialog
            .as_ref()
            .and_then(|d| d.input.clone())
            .expect("visible storage input")
    };
    let press = |key: &'static str, cx: &mut AsyncApp| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx)
            })
            .unwrap()
    };
    let single_window = |cx: &mut AsyncApp| {
        assert_eq!(
            cx.update(|cx| cx.windows().len()),
            1,
            "unexpected extra window"
        );
    };
    for theme in ["light", "dark"] {
        single_window(cx);
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("library.json");
        std::fs::copy(&fixture, &path).unwrap();
        assert!(workspace_file::load(&path).is_err());
        // Exercise the file picker continuation as well as a direct load.
        if theme == "light" {
            handle
                .update(cx, |v, _, cx| v.load_path(path.clone(), None, cx))
                .unwrap();
            for _ in 0..500 {
                if handle.update(cx, |v, _, _| v.io.busy.is_none()).unwrap() {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(10))
                    .await;
            }
            frame(cx, "");
            handle
                .update(cx, |v, w, cx| {
                    dialog_input(v).update(cx, |field, cx| {
                        field.replace_text_in_range(None, PROJECT, w, cx)
                    });
                })
                .unwrap();
            press("enter", cx);
            wait_for_storage(handle, cx, false).await;
            let other = cx
                .update(|cx| {
                    cx.windows()
                        .into_iter()
                        .filter(|window| {
                            window.window_id() != AnyWindowHandle::from(handle).window_id()
                        })
                        .find_map(|window| window.downcast::<MapView>())
                })
                .expect("decrypted file window");
            other
                .update(cx, |v, w, _| {
                    let store = v.io.store.as_ref().unwrap();
                    assert!(store.library() && store.encrypted() && store.protected("log"));
                    assert!(v.io.private.is_none() && v.io.dialog.is_none());
                    w.remove_window();
                })
                .unwrap();
            frame(cx, "");
            single_window(cx);
        }
        let file = workspace_file::load_file(&path, Some(PROJECT)).unwrap();
        handle
            .update(cx, |v, w, cx| {
                *v = MapView::initial(w, cx, Some(file));
                v.dark = Some(theme == "dark");
                v.show_revision_note("log");
                cx.notify();
            })
            .unwrap();
        frame(cx, "");
        handle
            .update(cx, |v, w, cx| {
                assert!(v.io.private.is_none() && v.reader.current.is_none());
                v.act(Action::UnlockNote, w, cx);
            })
            .unwrap();
        frame(cx, "");
        // A failed attempt must clear the field and leave no readable preview.
        handle
            .update(cx, |v, w, cx| {
                let input = dialog_input(v);
                input.update(cx, |field, cx| {
                    field.replace_text_in_range(None, "wrong fixture password", w, cx)
                });
            })
            .unwrap();
        press("enter", cx);
        wait_for_storage(handle, cx, true).await;
        frame(cx, "");
        handle
            .update(cx, |v, _, cx| {
                assert!(dialog_input(v).read(cx).value().is_empty());
            })
            .unwrap();
        press("escape", cx);
        handle
            .update(cx, |v, w, cx| {
                assert!(v.io.dialog.is_none());
                v.act(Action::UnlockNote, w, cx);
            })
            .unwrap();
        frame(cx, "");
        handle
            .update(cx, |v, w, cx| {
                assert!(v.io.private.is_none() && v.reader.current.is_none());
                let input = dialog_input(v);
                assert!(input.read(cx).focus_handle(cx).is_focused(w));
                input.update(cx, |field, cx| {
                    field.replace_text_in_range(None, NOTE, w, cx);
                    let dots = "•".repeat(NOTE.len());
                    assert_eq!(field.value(), dots);
                    assert_eq!(
                        field.text_for_range(0..NOTE.len(), &mut None, w, cx),
                        Some(dots)
                    );
                });
            })
            .unwrap();
        // Undo is intentionally disabled for secrets. It must not reach the map either.
        press("ctrl-z", cx);
        frame(cx, &format!("vault-password-{theme}"));
        single_window(cx);
        handle
            .update(cx, |v, w, cx| v.act(Action::DialogOk, w, cx))
            .unwrap();
        wait_for_storage(handle, cx, false).await;
        frame(cx, "");
        wait_for_reader(handle, cx).await;
        handle
            .update(cx, |v, _, _| {
                assert_eq!(v.io.private.as_ref().unwrap().title(), "Полевой журнал");
                let page = v.reader.current.as_ref().expect("unlocked document");
                assert_eq!(page.document.blocks.len(), 6);
                assert_eq!(page.document.files.len(), 2);
                let image = page.images[0].as_ref().expect("decoded protected PNG");
                assert_eq!((image.size(0).width.0, image.size(0).height.0), (384, 112));
                assert_eq!(page.document.files[0].data.len(), 40521);
                assert_eq!(page.document.files[1].name, "route.csv");
                assert_eq!(
                    &page.document.files[1].data[..],
                    "Участок,км\nМаяк,4\nБухта,14\n".as_bytes()
                );
            })
            .unwrap();
        frame(cx, &format!("vault-note-{theme}"));
        single_window(cx);
        handle
            .update(cx, |v, w, cx| v.act(Action::RenameNote, w, cx))
            .unwrap();
        frame(cx, "");
        handle
            .update(cx, |v, w, cx| {
                let input = dialog_input(v);
                assert_eq!(input.read(cx).value(), "Полевой журнал");
                input.update(cx, |field, cx| {
                    field.replace_text_in_range(Some(0..usize::MAX), RENAMED, w, cx)
                });
                v.act(Action::DialogOk, w, cx);
            })
            .unwrap();
        wait_for_storage(handle, cx, false).await;
        handle
            .update(cx, |v, _, _| {
                assert_eq!(v.io.private.as_ref().unwrap().title(), RENAMED);
            })
            .unwrap();
        frame(cx, "");
        press("ctrl-s", cx);
        wait_for_storage(handle, cx, false).await;
        single_window(cx);
        handle
            .update(cx, |v, w, cx| v.act(Action::Close, w, cx))
            .unwrap();
        frame(cx, "");
        handle
            .update(cx, |v, _, _| {
                assert!(v.io.private.is_none() && v.reader.current.is_none());
                assert!(!v.reader.sources.contains_key("log"));
            })
            .unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains(RENAMED));
        assert!(workspace_file::load(&path).is_err());
        let reopened = workspace_file::load_file(&path, Some(PROJECT)).unwrap();
        let note = reopened.store.unwrap().unlock("log", NOTE).unwrap();
        assert_eq!(note.title(), RENAMED);
        assert_eq!(note.source().unwrap().open().files[0].data.len(), 40521);

        // Protect another note in the same file. The old canvas must disappear
        // from the live projection, not just from the serialized output.
        handle
            .update(cx, |v, _, cx| {
                v.show_revision_note("scheme");
                cx.notify();
            })
            .unwrap();
        frame(cx, "");
        wait_for_reader(handle, cx).await;
        handle
            .update(cx, |v, w, cx| {
                assert!(v.reader.current.is_some());
                v.act(Action::ProtectNote, w, cx);
            })
            .unwrap();
        frame(cx, "");
        handle
            .update(cx, |v, w, cx| {
                let again =
                    v.io.dialog
                        .as_ref()
                        .unwrap()
                        .again
                        .clone()
                        .expect("confirm password");
                for input in [dialog_input(v), again] {
                    input.update(cx, |field, cx| {
                        field.replace_text_in_range(None, CANVAS, w, cx);
                        assert_eq!(field.value(), "•".repeat(CANVAS.chars().count()));
                    });
                }
            })
            .unwrap();
        frame(cx, &format!("vault-protect-{theme}"));
        handle
            .update(cx, |v, w, cx| v.act(Action::DialogOk, w, cx))
            .unwrap();
        wait_for_storage(handle, cx, false).await;
        frame(cx, "");
        handle
            .update(cx, |v, _, _| {
                let store = v.io.store.as_ref().unwrap();
                let node = &v.scene().nodes[v.preview.unwrap()];
                assert_eq!(node.id, "scheme");
                assert_ne!(node.title, "Схема пути");
                assert!(v.io.private.is_none() && v.reader.current.is_none());
                for id in ["log", "scheme"] {
                    assert!(store.protected(id) && store.public_title(id).is_none());
                    assert!(!v.reader.sources.contains_key(id));
                }
            })
            .unwrap();
        let fresh = workspace_file::load_file(&path, Some(PROJECT))
            .unwrap()
            .store
            .unwrap();
        assert_eq!(fresh.unlock("log", NOTE).unwrap().title(), RENAMED);
        let canvas = fresh.unlock("scheme", CANVAS).unwrap();
        assert_eq!(canvas.title(), "Схема пути");
        assert_eq!(canvas.source().unwrap().open().files[0].data.len(), 40521);
        single_window(cx);
    }
    println!("Protected library and note smoke passed");
}

async fn wait_for_reader(handle: WindowHandle<MapView>, cx: &mut AsyncApp) {
    for _ in 0..300 {
        if handle
            .update(cx, |v, _, _| v.reader.current.is_some())
            .unwrap()
        {
            return;
        }
        cx.background_executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    panic!("document did not appear");
}

async fn wait_for_storage(handle: WindowHandle<MapView>, cx: &mut AsyncApp, expect_error: bool) {
    for _ in 0..1000 {
        if handle.update(cx, |v, _, _| v.io.busy.is_none()).unwrap() {
            handle
                .update(cx, |v, _, _| {
                    assert_eq!(
                        v.io.error.is_some(),
                        expect_error,
                        "unexpected storage result {:?}",
                        v.io.error
                    );
                    assert_eq!(
                        v.io.dialog.is_some(),
                        expect_error,
                        "unexpected storage dialog"
                    );
                })
                .unwrap();
            return;
        }
        cx.background_executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    panic!("storage worker timed out");
}
