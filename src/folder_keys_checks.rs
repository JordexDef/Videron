// Actual GPUI keys on an isolated docked folder. Keep the parent camera
// and saved geometry unchanged through movement, deletion, and undo.
async fn folder_keys_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use folder_keys::Cursor;
    use videron_map::board::MapItem;

    active(h, cx, "Личное").await;
    let theme = stage.strip_prefix("folder-keys-").unwrap();
    let (page, root) = h
        .update(cx, |v, w, cx| {
            let page = v.maps[FOLDERS..]
                .iter()
                .position(|m| m.id == "desk")
                .unwrap();
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            let root = v.maps[FOLDERS].scene.camera;
            v.act(Action::Browse(Browse::Jump(page)), w, cx);
            v.scene_mut().camera = Default::default();
            v.focus.focus(w, cx);
            (page, root)
        })
        .unwrap();
    draw(h, cx);
    let mid = h
        .update(cx, |v, w, _| {
            assert!(v.free_folder_map());
            assert!(!v.lines_visible(v.idx));
            assert_eq!(v.scene().links.len(), 1);
            assert!(v.scene().links[0].manual);
            v.center(w)
        })
        .unwrap();
    let camera = |cx: &mut AsyncApp| h.read_with(cx, |v, _| v.scene().camera).unwrap();
    let positions = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            let map = &v.maps[v.idx];
            let note = |id: &str| map.scene.nodes.iter().find(|n| n.id == id).unwrap().pos;
            (note("a"), map.ink[0].origin, note("b"))
        })
        .unwrap()
    };
    let selection = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            (v.scene().count(), v.maps[v.idx].selected_ink.len())
        })
        .unwrap()
    };
    let focus = |cx: &mut AsyncApp| h.read_with(cx, |v, _| v.folder_cursor.clone()).unwrap();
    let original = positions(cx);
    let at = |x: f32, y: f32| (mid.x + x, mid.y + y);

    press(h, cx, "right");
    press(h, cx, "shift-up");
    assert_eq!(camera(cx).center, p(8., -30.));
    press(h, cx, "shift-down");
    press(h, cx, "left");
    drag(h, cx, at(-220., 120.), at(-196., 104.));
    assert_eq!(camera(cx).center, p(-24., 16.));
    assert_eq!(selection(cx), (0, 0));
    let scroll = |cx: &mut AsyncApp, dy| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position: point(px(mid.x + 55.), px(mid.y + 44.)),
                        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                        ..Default::default()
                    }),
                    cx,
                )
            })
            .unwrap();
        draw(h, cx);
    };
    let anchor = p(55., 44.);
    let world = camera(cx).world(anchor);
    scroll(cx, 300.);
    assert!((camera(cx).world(anchor) - world).norm2() < 0.0001);
    for _ in 0..3 {
        scroll(cx, 300.);
    }
    assert_eq!(camera(cx).zoom, 4.);
    for _ in 0..8 {
        scroll(cx, -300.);
    }
    assert_eq!(camera(cx).zoom, 0.08);
    press(h, cx, "0");
    assert_eq!(camera(cx).zoom, 1.);
    press(h, cx, "=");
    assert_eq!(camera(cx).zoom, 1.25);
    press(h, cx, "-");
    assert_eq!(camera(cx).zoom, 1.);
    press(h, cx, "f");
    assert!((0.08..=4.).contains(&camera(cx).zoom));

    h.update(cx, |v, _, cx| {
        v.scene_mut().camera.center = p(5000., -2200.);
        v.scene_mut().camera.zoom = 1.;
        cx.notify();
    })
    .unwrap();
    press(h, cx, "tab");
    assert!(matches!(focus(cx), Some(Cursor::Object(MapItem::Ink(_)))));
    assert_eq!(selection(cx), (0, 0));
    let center = h
        .read_with(cx, |v, _| {
            let (a, b) = v.maps[v.idx].ink[0].bounds();
            (a + b) * 0.5
        })
        .unwrap();
    assert_eq!(camera(cx).center, center);
    filter_snapshot(h, cx, &format!("folder-keys-ink-{theme}"));
    press(h, cx, "right");
    assert_eq!(
        positions(cx),
        (original.0 + p(8., 0.), original.1 + p(8., 0.), original.2)
    );
    assert_eq!(selection(cx), (0, 0));
    press(h, cx, "ctrl-z");
    assert_eq!(positions(cx), original);
    press(h, cx, "space");
    assert_eq!(selection(cx), (1, 1));
    press(h, cx, "tab");
    assert!(matches!(
        focus(cx),
        Some(Cursor::Object(MapItem::Folder(_)))
    ));
    press(h, cx, "shift-down");
    let down = (original.0 + p(0., 30.), original.1 + p(0., 30.), original.2);
    assert_eq!(
        positions(cx),
        down,
        "selection overrides a focused child folder"
    );
    press(h, cx, "ctrl-z");
    assert_eq!(positions(cx), original);
    press(h, cx, "ctrl-y");
    assert_eq!(positions(cx), down);
    press(h, cx, "ctrl-z");
    // Both keys remove the grouped rectangle, leaving the two notes and
    // their directed link intact. Undo restores the original map selection.
    for key in ["backspace", "delete"] {
        assert!(h.read_with(cx, |v, _| v.whole_frame_selected()).unwrap());
        press(h, cx, key);
        assert_eq!(selection(cx), (0, 0));
        h.read_with(cx, |v, _| {
            assert_eq!(v.idx, FOLDERS + page);
            assert!(v.io.dialog.is_none());
            let map = &v.maps[v.idx];
            assert!(map.frames.is_empty() && map.ink.is_empty());
            assert_eq!(map.scene.nodes.len(), 2);
            assert_eq!(map.scene.links.len(), 1);
            assert!(map.scene.links[0].manual);
            let store = v.io.store.as_ref().unwrap();
            assert_eq!(store.public_links("a").collect::<Vec<_>>(), ["b"]);
            for (id, pos) in [("a", original.0), ("b", original.2)] {
                let note = map.scene.nodes.iter().find(|n| n.id == id).unwrap();
                assert_eq!(note.pos, pos);
                assert!(store.public_note(id).is_some());
            }
        })
        .unwrap();
        press(h, cx, "ctrl-z");
        assert_eq!(positions(cx), original);
        assert_eq!(selection(cx), (1, 1));
    }
    press(h, cx, "escape");
    press(h, cx, "tab");
    press(h, cx, "enter");
    assert_eq!(selection(cx), (1, 1));
    press(h, cx, "ctrl-shift-g");
    assert_eq!(positions(cx), original, "ungroup keeps the drawing");
    assert!(
        h.read_with(cx, |v, _| v.maps[v.idx].frames.is_empty())
            .unwrap()
    );
    press(h, cx, "ctrl-z");
    assert_eq!(
        h.read_with(cx, |v, _| v.maps[v.idx].frames.len()).unwrap(),
        1
    );
    press(h, cx, "escape");

    // A keyboard activation retains its button. A pointer activation
    // returns the cursor to the map before the next arrow.
    press(h, cx, "shift-tab");
    press(h, cx, "shift-tab");
    assert_eq!(focus(cx), Some(Cursor::Zoom("plus")));
    press(h, cx, "enter");
    assert_eq!(focus(cx), Some(Cursor::Zoom("plus")));
    assert_eq!(camera(cx).zoom, 1.25);
    filter_snapshot(h, cx, &format!("folder-keys-zoom-{theme}"));
    click_filter(h, cx, "folder-camera-minus");
    draw(h, cx);
    assert_eq!(focus(cx), None);
    assert_eq!(camera(cx).zoom, 1.);
    h.update(cx, |v, w, cx| {
        assert!(v.focus.is_focused(w));
        v.scene_mut().camera = Default::default();
        cx.notify();
    })
    .unwrap();
    draw(h, cx);

    drag_modified(
        h,
        cx,
        at(68., -57.),
        at(170., 55.),
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(selection(cx), (1, 0));
    assert_eq!(camera(cx).center, Pos::default());
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke::parse("right").unwrap(),
                    is_held: false,
                    prefer_character_input: true,
                }),
                cx,
            )
        })
        .unwrap();
    draw(h, cx);
    assert_eq!(positions(cx), original);
    press(h, cx, "backspace");
    assert!(h.read_with(cx, |v, _| v.io.dialog.is_some()).unwrap());
    press(h, cx, "right");
    assert_eq!(positions(cx), original);
    press(h, cx, "escape");
    press(h, cx, "escape");
    assert_eq!(selection(cx), (0, 0));
    press(h, cx, "backspace");
    h.update(cx, |v, _, _| {
        assert_eq!(v.idx, FOLDERS);
        assert_eq!(v.scene().camera, root);
        assert!(v.folder_cursor.is_none());
        assert_eq!(v.maps[FOLDERS + page].scene.links.len(), 1);
    })
    .unwrap();
    wait_for(h, cx, "save folder keys after undo", |v| v.io.auto.saved()).await;
}
