// Use the measured block handle and native tab strip rather than invoking
// editor operations directly. The inactive document is checked in the Store.
enum BlockDrop {
    Locked,
    Cancel,
    Append,
    Before(usize),
}

async fn drag_block_between_tabs(
    h: WindowRef,
    cx: &mut AsyncApp,
    drop: BlockDrop,
    screenshot: bool,
) {
    let dispatch = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let grip = |cx: &mut AsyncApp, row| {
        h.update(cx, |v, _, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .block_grip_point(row)
        })
        .unwrap()
    };
    let tab = if matches!(drop, BlockDrop::Locked) {
        0
    } else {
        1
    };
    let button = MouseButton::Left;
    let start = grip(cx, 0);
    dispatch(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: start,
            ..Default::default()
        }),
    );
    dispatch(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: start,
            click_count: 1,
            ..Default::default()
        }),
    );
    h.update(cx, |v, _, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(ed.dragging_block(), Some(0), "grip at {start:?} on {:?}", ed.doc.body[0]["type"]);
    }).unwrap();
    let (x, y) = tab_point(h, cx, tab);
    let mut position = point(px(x), px(y));
    let motion = |cx: &mut AsyncApp, position| {
        dispatch(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(button),
                ..Default::default()
            }),
        )
    };
    motion(cx, position);
    match drop {
        BlockDrop::Locked => {
            wait_for(h, cx, "protected block destination", |v| v.notice.is_some()).await;
        }
        BlockDrop::Cancel => press(h, cx, "escape"),
        BlockDrop::Append => {}
        BlockDrop::Before(row) => {
            h.update(cx, |v, _, cx| {
                let ed = v.editors.current.as_ref().unwrap().read(cx);
                assert!(v.explorer.transfer.over(tab), "row {row}: timer missing, drag {:?}, notice {:?}",ed.dragging_block(),v.notice);
            }).unwrap();
            wait_for(h, cx, "open tab with block in hand", |v| {
                assert!(v.explorer.transfer.active(), "row {row}: lost pending transfer {:?}",v.notice);
                v.preview_id() == Some("plan")
            })
            .await;
            draw(h, cx);
            position = grip(cx, row) + point(px(220.), px(-10.));
            motion(cx, position);
            if screenshot {
                capture(h, cx, "editor-block-drop").await;
            }
        }
    }
    dispatch(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        }),
    );
    draw(h, cx);
    h.update(cx, |v, _, _| {
        assert!(v.io.dialog.is_none() && v.io.private.is_none());
        assert!(!v.explorer.transfer.active());
        let id = if matches!(drop, BlockDrop::Locked | BlockDrop::Cancel) {
            "draft"
        } else {
            "plan"
        };
        assert_eq!(v.preview_id(), Some(id));
    })
    .unwrap();
}

async fn block_transfer(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        cx.notify();
    })
    .unwrap();

    if stage.starts_with("block-transfer-reopen-") {
        for (id, count) in [("draft", 1), ("plan", 7)] {
            visit_undo_note(h, cx, id);
            let saved = editor_doc(h, cx);
            assert_eq!(saved.len(), count);
            // The move is durable. A different process has no undo pair.
            press(h, cx, "ctrl-z");
            assert_eq!(editor_doc(h, cx), saved);
        }
        return;
    }

    h.update(cx, |v, _, cx| {
        v.show_revision_note("log");
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    visit_undo_note(h, cx, "plan");
    let mut target = editor_doc(h, cx);
    visit_undo_note(h, cx, "draft");
    let mut source = editor_doc(h, cx);
    let verify = |cx: &mut AsyncApp, left: &[serde_json::Value], right: &[serde_json::Value]| {
        h.update(cx, |v, _, cx| {
            let store = v.io.store.as_ref().unwrap();
            let editor = v.editors.current.as_ref().unwrap().read(cx);
            for (id, expected) in [("draft", left), ("plan", right)] {
                assert_eq!(
                    store.editor_note(id).unwrap()["body"]
                        .as_array()
                        .unwrap()
                        .as_slice(),
                    expected,
                    "persisted {id}"
                );
                if editor.id == id {
                    assert_eq!(editor.doc.body.as_slice(), expected, "active {id}");
                }
            }
        })
        .unwrap();
    };
    for trial in [BlockDrop::Locked, BlockDrop::Cancel] {
        drag_block_between_tabs(h, cx, trial, false).await;
        verify(cx, &source, &target);
    }
    for i in 0..5 {
        let direct = i == 0;
        let to = if direct { target.len() } else { i };
        let drop = if direct {
            BlockDrop::Append
        } else {
            BlockDrop::Before(i)
        };
        let before = (source.clone(), target.clone());
        drag_block_between_tabs(h, cx, drop, dark && i == 3).await;
        target.insert(to, source.remove(0));
        verify(cx, &source, &target);
        // Undo once from the source, then exercise the destination's stack
        // for every other type. Neither side may retain a duplicate block.
        if direct {
            visit_undo_note(h, cx, "draft");
        }
        if i == 2 {
            h.update(cx, |v, _, cx| {
                let idx = v.editors.recent.iter().position(|ed| ed.read(cx).id == "draft").unwrap();
                let ed = v.editors.recent.remove(idx);
                v.undo_sessions.park(ed.read(cx), v.io.store.as_ref().unwrap(), None, cx);
            }).unwrap();
        }
        if i == 4 {
            switch(h, cx, "Работа");
            active(h, cx, "Работа").await;
            visit_undo_note(h, cx, "draft");
            history_text(h, cx, "Офис");
            switch(h, cx, "Личное");
            active(h, cx, "Личное").await;
            visit_undo_note(h, cx, "plan");
        }
        press(h, cx, "ctrl-z");
        verify(cx, &before.0, &before.1);
        press(h, cx, "ctrl-y");
        verify(cx, &source, &target);
        if i < 4 {
            visit_undo_note(h, cx, "draft");
            assert_eq!(editor_doc(h, cx), source);
        }
    }
    wait_for(h, cx, "save both sides of transfer", |v| v.io.auto.saved()).await;
    if dark {
        capture(h, cx, "editor-block-moved").await;
    }
}
