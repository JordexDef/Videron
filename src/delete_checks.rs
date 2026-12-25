// Hit-test a loose note and an occupied seat. The inactive folder also
// contains an incoming reference, while a different cross-folder link stays.
async fn delete_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let check = |cx: &mut AsyncApp, restored: bool| {
        h.update(cx, |v, _, _| {
            assert_eq!(v.idx, FOLDERS);
            assert!(v.preview.is_none() && v.io.dialog.is_none());
            let map = &v.maps[FOLDERS];
            let folder = &v.maps[FOLDERS + 1];
            let store = v.io.store.as_ref().unwrap();
            assert_eq!(map.scene.nodes.len(), if restored { 3 } else { 1 });
            assert_eq!(folder.scene.nodes[0].id, "hotel");
            assert_eq!(map.grids.len(), 1);
            assert_eq!(
                map.grids[0].slots[0].as_deref(),
                restored.then_some("ticket")
            );
            assert_eq!(map.scene.links.len(), if restored { 2 } else { 0 });
            assert_eq!(map.outgoing.len(), 1);
            assert_eq!(map.outgoing[0].to, "hotel");
            assert_eq!(folder.outgoing.len(), usize::from(restored));
            for id in ["brief", "ticket"] {
                assert_eq!(store.public_note(id).is_some(), restored);
            }
            assert_eq!(
                store.public_links("guide").any(|id| id == "brief"),
                restored
            );
            assert_eq!(
                store.public_links("hotel").any(|id| id == "ticket"),
                restored
            );
            assert!(store.public_links("guide").any(|id| id == "hotel"));
            if restored {
                let brief = map.scene.nodes.iter().find(|n| n.id == "brief").unwrap();
                assert_eq!(brief.pos, p(-238., -56.));
                assert!(brief.plain.contains("Встреча на вокзале"));
                assert_eq!(&*v.reader.sources["brief"].open().files[0].data, b"Hi");
                let ticket = map.scene.nodes.iter().find(|n| n.id == "ticket").unwrap();
                assert_eq!(ticket.pos, map.grids[0].position(0));
                assert!(ticket.pinned);
            }
        })
        .unwrap();
    };
    check(cx, stage != "batch-removed");
    if matches!(stage, "batch-removed" | "batch-restored") {
        return;
    }

    h.update(cx, |v, _, cx| {
        v.dark = Some(stage == "batch-dark");
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let at = |cx: &mut AsyncApp, id: &str| {
        h.update(cx, |v, w, _| {
            let node = v.scene().nodes.iter().find(|n| n.id == id).unwrap();
            v.center(w) + v.scene().camera.screen(node.pos)
        })
        .unwrap()
    };
    if stage == "batch-light" {
        use videron_map::ink::{Ink, InkShape};
        let a = at(cx, "brief");
        let b = at(cx, "guide");
        click(h, cx, a.x, a.y);
        drag_modified(
            h,
            cx,
            (b.x, b.y),
            (b.x, b.y),
            Modifiers {
                control: true,
                ..Default::default()
            },
        );
        press(h, cx, "ctrl-g");
        assert!(h.update(cx, |v, _, _| v.auto_frame_selected()).unwrap());
        press(h, cx, "delete");
        check(cx, true);
        h.update(cx, |v, _, _| {
            assert!(v.maps[FOLDERS].frames.is_empty());
            assert_eq!(v.scene().count(), 0);
        })
        .unwrap();
        press(h, cx, "ctrl-z");
        assert!(h.update(cx, |v, _, _| v.auto_frame_selected()).unwrap());
        press(h, cx, "ctrl-z");
        h.update(cx, |v, w, cx| {
            v.execute(
                0,
                board::Command::Draw(Ink {
                    id: 0,
                    origin: p(-140., 52.),
                    shape: InkShape::Rect(p(210., 48.)),
                    style: Default::default(),
                }),
                w,
            );
            cx.notify();
        })
        .unwrap();
        press(h, cx, "ctrl-a");
        press(h, cx, "delete");
        check(cx, true);
        assert!(
            h.update(cx, |v, _, _| v.maps[FOLDERS].ink.len() == 1
                && v.notice.is_some())
                .unwrap()
        );
        press(h, cx, "ctrl-z");
        press(h, cx, "escape");
        check(cx, true);
    }
    let a = at(cx, "brief");
    click(h, cx, a.x, a.y);
    let b = at(cx, "ticket");
    drag_modified(
        h,
        cx,
        (b.x, b.y),
        (b.x, b.y),
        Modifiers {
            control: true,
            ..Default::default()
        },
    );
    h.update(cx, |v, _, _| {
        assert_eq!(v.scene().count(), 2);
        assert!(v.selected_grid.is_none());
    })
    .unwrap();

    // Let each change reach the file before undoing it. Only one keystroke
    // is allowed per direction, even after the writer advances its baseline.
    for (key, restored) in [("delete", false), ("ctrl-z", true), ("ctrl-y", false)] {
        press(h, cx, key);
        if key == "delete" {
            h.update(cx, |v, _, _| {
                assert!(v.io.dialog.is_some());
                assert_eq!(v.scene().count(), 2);
            })
            .unwrap();
            if stage == "batch-dark" {
                capture(h, cx, "map-delete-confirm").await;
            }
            press(h, cx, "escape");
            check(cx, true);
            if stage == "batch-light" {
                h.update(cx, |v, w, cx| {
                    v.act(Action::Browse(Browse::List(true)), w, cx)
                })
                .unwrap();
                batch_selected(h, cx, &["brief","ticket"], &[]);
                press(h, cx, "delete");
                assert!(h.update(cx, |v, _, _| v.io.dialog.is_some()).unwrap());
                press(h, cx, "escape");
                h.update(cx, |v, w, cx| {
                    v.act(Action::Browse(Browse::List(false)), w, cx)
                })
                .unwrap();
            }
            press(h, cx, "delete");
            press(h, cx, "enter");
        }
        check(cx, restored);
        if stage == "batch-dark" && key != "ctrl-y" {
            capture(
                h,
                cx,
                if restored {
                    "map-restore"
                } else {
                    "map-delete"
                },
            )
            .await;
        }
        wait_for(h, cx, key, |v| v.io.auto.saved()).await;
        check(cx, restored);
    }
    if stage == "batch-dark" {
        // Click the undo action in the toast, independently of Ctrl+Z.
        let (x, y) = h
            .update(cx, |v, w, _| {
                let size = w.viewport_size();
                (
                    (v.sidebar(w) + f32::from(size.width)) * 0.5 + 62.,
                    f32::from(size.height) - 96.,
                )
            })
            .unwrap();
        click(h, cx, x, y);
        wait_for(h, cx, "restore batch", |v| v.io.auto.saved()).await;
        check(cx, true);
    }
}
