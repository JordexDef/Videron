// Only map shortcuts are dispatched. No text field or system clipboard is involved.
async fn note_copy_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    let camera = videron_map::Camera {
        center: p(34., 23.),
        zoom: 1.17,
    };
    h.update(cx, |v, w, cx| {
        v.dark = Some(dark);
        v.library.reveal = None;
        assert_eq!(v.idx, FOLDERS);
        v.scene_mut().camera = camera;
        v.focus.focus(w, cx);
        cx.notify();
    })
    .unwrap();
    let paste = if dark { "ctrl-М" } else { "ctrl-v" };
    press(h, cx, "ctrl-a");
    h.update(cx, |v, w, _| {
        assert!(v.focus.is_focused(w));
        assert_eq!(v.scene().count(), 2);
    })
    .unwrap();
    press(h, cx, if dark { "ctrl-С" } else { "ctrl-c" });
    // The pointer fits here but the copied pair would straddle the right edge.
    let edge = h
        .update(cx, |v, w, _| {
            let pos = v.center(w) + v.extent(w) * 0.5 - p(66., 74.);
            point(px(pos.x), px(pos.y))
        })
        .unwrap();
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: edge,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    press(h, cx, paste);
    wait_for(h, cx, "paste linked notes", |v| {
        v.idx == FOLDERS && v.scene().nodes.len() == 4
    })
    .await;
    h.read_with(cx, |v, _| {
        let scene = v.scene();
        let store = v.io.store.as_ref().unwrap();
        assert_eq!(scene.camera, camera);
        assert_eq!(scene.count(), 2);
        assert_eq!(scene.links.len(), 2);
        assert!(scene.links.iter().all(|edge| {
            edge.manual && scene.nodes[edge.a].selected == scene.nodes[edge.b].selected
        }));
        for (id, x) in [("a", -120.), ("b", 80.)] {
            let original = scene.nodes.iter().find(|n| n.id == id).unwrap();
            assert!(!original.selected);
            assert_eq!(original.pos, p(x, -75.));
        }
        assert!(store.public_links("a").eq(["b"]));
        let copy = |id: &str| {
            let body = &store.public_note(id).unwrap()["body"];
            scene
                .nodes
                .iter()
                .find(|n| n.selected && &store.public_note(&n.id).unwrap()["body"] == body)
                .unwrap()
                .id
                .as_str()
        };
        assert!(store.public_links(copy("a")).eq([copy("b")]));
    })
    .unwrap();
    h.update(cx, |v, w, _| {
        let extent = v.extent(w) * 0.5;
        for node in v.scene().nodes.iter().filter(|n| n.selected) {
            let at = camera.screen(node.pos);
            let radius = node.r * camera.zoom;
            assert!(at.x.abs() + radius <= extent.x && at.y.abs() + radius <= extent.y);
        }
        let (anchor, above) = v.selection_anchor(w);
        assert!(above && anchor.y <= 2. * extent.y - 124.);
    })
    .unwrap();
    filter_snapshot(h, cx, stage);
    press(h, cx, if dark { "ctrl-Я" } else { "ctrl-z" });
    wait_for(h, cx, "undo both copies", |v| {
        v.idx == FOLDERS && v.scene().nodes.len() == 2
    })
    .await;
    h.read_with(cx, |v, _| {
        let store = v.io.store.as_ref().unwrap();
        assert_eq!(store.public_notes().count(), 2);
        assert!(store.public_links("a").eq(["b"]));
        assert!(store.public_note("b").is_some());
    })
    .unwrap();

    // A one-step duplicate must not overwrite the two-note clipboard.
    h.update(cx, |v, w, cx| {
        v.scene_mut().nodes[0].selected = true;
        v.focus.focus(w, cx);
        cx.notify();
    })
    .unwrap();
    press(h, cx, if dark { "ctrl-В" } else { "ctrl-d" });
    wait_for(h, cx, "duplicate a note", |v| v.scene().nodes.len() == 3).await;
    h.read_with(cx, |v, _| {
        let copy = &v.scene().nodes[2];
        assert!(copy.selected && copy.id != "a");
        assert!(
            v.io.store
                .as_ref()
                .unwrap()
                .public_links(&copy.id)
                .eq(["b"])
        );
        assert_eq!(v.access.copied_notes.as_ref().unwrap().count(), 2);
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    wait_for(h, cx, "undo one duplicate", |v| v.scene().nodes.len() == 2).await;

    // Right-click actions share the same copy and paste path as the keyboard.
    let (a, free) = h
        .update(cx, |v, w, cx| {
            v.scene_mut().select_all(true);
            cx.notify();
            (
                v.center(w) + camera.screen(v.scene().nodes[0].pos),
                v.center(w) + p(40., 164.),
            )
        })
        .unwrap();
    draw(h, cx);
    creation_pointer(h, cx, a, MouseButton::Right, 1);
    click_filter(h, cx, "Копировать заметки");
    creation_pointer(h, cx, free, MouseButton::Right, 1);
    click_filter(h, cx, "Вставить заметки");
    wait_for(h, cx, "paste from context menu", |v| {
        v.scene().nodes.len() == 4
    })
    .await;
    press(h, cx, "ctrl-z");
    wait_for(h, cx, "undo paste from menu", |v| {
        v.scene().nodes.len() == 2
    })
    .await;

    // Undo must leave the note clipboard reusable across map navigation.
    camera_action(h, cx, Action::EnterFolder(FOLDERS + 1));
    h.update(cx, |v, w, cx| {
        assert_eq!(v.maps[v.idx].id, "desk");
        assert!(!v.show_tiles() && v.scene().nodes.is_empty());
        v.focus.focus(w, cx);
    })
    .unwrap();
    press(h, cx, paste);
    wait_for(h, cx, "paste inside folder", |v| {
        v.maps[v.idx].id == "desk" && v.scene().nodes.len() == 2
    })
    .await;
    h.read_with(cx, |v, _| {
        assert_eq!(v.maps[FOLDERS].scene.nodes.len(), 2);
        assert_eq!(v.scene().count(), 2);
        assert_eq!(v.scene().links.len(), 1);
        assert!(v.scene().links[0].manual);
    })
    .unwrap();
}
