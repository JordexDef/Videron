// Use the focused GPUI input, including a real Enter between two lines.
// Closed captures never retain a live input field.
fn quick_type(h: WindowRef, cx: &mut AsyncApp, expected: &str, insert: &str) {
    h.read_with(cx, |v, _| {
        assert!(v.preview.is_none() && v.editors.current.is_none())
    })
    .unwrap();
    capture_text(h, cx, expected, insert);
}

fn capture_text(h: WindowRef, cx: &mut AsyncApp, expected: &str, insert: &str) {
    h.update(cx, |v, w, cx| {
        assert!(v.quick.open());
        let input = v.quick.input().expect("map capture");
        assert!(
            input.read(cx).focus_handle(cx).is_focused(w),
            "quick input not focused for {insert:?} after {expected:?}"
        );
        assert_eq!(input.read(cx).as_str(), expected);
        if !insert.is_empty() {
            input.update(cx, |field, cx| {
                field.replace_text_in_range(None, insert, w, cx)
            });
        }
    })
    .unwrap();
    draw(h, cx);
}

fn quick_closed(h: WindowRef, cx: &mut AsyncApp, drafts: usize) {
    h.read_with(cx, |v, _| {
        assert!(!v.quick.open() && v.quick.input().is_none());
        assert_eq!(v.quick.draft_count(), drafts);
    })
    .unwrap();
}

// Moving the camera or pointer must not open the editor. Put the legacy
// note close to two edges before activating the rendered + button.
fn quick_hover(h: WindowRef, cx: &mut AsyncApp, id: &str, edge: bool) {
    let at = h
        .update(cx, |v, w, cx| {
            let node = v.scene().nodes.iter().find(|n| n.id == id).unwrap().pos;
            if edge {
                v.scene_mut().camera.zoom = 1.;
                v.scene_mut().camera.center = node - (v.extent(w) * 0.5 - p(59., 116.));
                cx.notify();
            }
            v.center(w) + v.scene().camera.screen(node)
        })
        .unwrap();
    quick_move(h, cx, at);
    assert!(!h.read_with(cx, |v, _| v.quick.open()).unwrap());
}

fn quick_move(h: WindowRef, cx: &mut AsyncApp, at: Pos) {
    draw(h, cx);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(at.x), px(at.y)),
                    ..Default::default()
                }),
                cx,
            )
        })
        .unwrap();
    draw(h, cx);
}

fn quick_in_bounds(h: WindowRef, cx: &mut AsyncApp, id: &str) -> Pos {
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    h.update(cx, |_, _, cx| cx.notify()).unwrap();
    draw(h, cx);
    let bounds = FILTER_TARGETS.with(|buttons| *buttons.borrow().get(id).expect("quick control"));
    let (a, b) = (pos(bounds.origin), pos(bounds.bottom_right()));
    h.update(cx, |v, w, _| {
        let min = v.center(w) - v.extent(w) * 0.5;
        let max = min + v.extent(w);
        assert!(
            a.x < b.x && a.y < b.y && a.x >= min.x && a.y >= min.y && b.x <= max.x && b.y <= max.y,
            "{id} {a:?}..{b:?} outside {min:?}..{max:?}"
        );
    })
    .unwrap();
    pos(bounds.center())
}

async fn quick_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = if stage.ends_with("-dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        assert!(v.preview.is_none() && v.explorer.reading.info().is_none());
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    if stage.starts_with("quick-capture-reopen-") {
        quick_closed(h, cx, 2);
        let id = h
            .read_with(cx, |v, _| {
                let node = v
                    .scene()
                    .nodes
                    .iter()
                    .find(|n| n.plain.contains("бинокль"))
                    .unwrap();
                assert!(node.plain.contains("Зарядить фонарь."));
                node.id.clone()
            })
            .unwrap();
        press(h, cx, "ctrl-k");
        global_query(h, cx, "#экипаж", &[&id]).await;
        global_query(h, cx, "08:15", &["port"]).await;
        global_query(h, cx, "Не сохранять", &[]).await;
        press(h, cx, "escape");
        for (target, text) in [
            ("port", "Не сохранять черновик"),
            (id.as_str(), "Не сохранять открытый текст"),
        ] {
            h.update(cx, |v, w, cx| v.start_quick(target.into(), w, cx))
                .unwrap();
            draw(h, cx);
            quick_type(h, cx, text, "");
            click_filter(h, cx, "quick-discard");
        }
        quick_closed(h, cx, 0);
        return;
    }
    quick_closed(h, cx, 0);

    camera_action(h, cx, Action::Hand(true));
    drag(h, cx, (472., 345.), (487., 368.));
    camera_action(h, cx, Action::Hand(false));
    quick_closed(h, cx, 0);
    click_filter(h, cx, "quick-create-menu");
    click_filter(h, cx, "quick-new");
    // A hidden smoke window needs a draw after the asynchronous file switch.
    wait_for(h, cx, "new quick note", |v| v.scene().nodes.len() == 4).await;
    draw(h, cx);
    assert!(h.read_with(cx, |v, _| v.quick.open()).unwrap());
    let id = h
        .read_with(cx, |v, _| {
            let node = v.scene().nodes.iter().find(|n| n.selected).unwrap();
            assert_ne!(node.id, "port");
            node.id.clone()
        })
        .unwrap();

    quick_type(h, cx, "", "   ");
    press(h, cx, "ctrl-enter");
    press(h, cx, "ctrl-a");
    quick_type(h, cx, "   ", "Проверить рацию. #экипаж");
    press(h, cx, "enter");
    quick_type(h, cx, "Проверить рацию. #экипаж\n", "Зарядить фонарь.");
    filter_snapshot(h, cx, stage);
    press(h, cx, "ctrl-enter");
    wait_for(h, cx, "quick save", |v| {
        !v.quick.open() && !v.io.auto.dirty()
    })
    .await;
    quick_closed(h, cx, 0);

    quick_hover(h, cx, &id, false);
    filter_snapshot(h, cx, &format!("quick-map-{theme}"));
    click_filter(h, cx, "quick-add");
    quick_type(h, cx, "", "Взять бинокль.");
    h.update(cx, |v, w, cx| assert!(!v.request_close(w, cx)))
        .unwrap();
    draw(h, cx);
    press(h, cx, "escape");
    draw(h, cx);
    quick_type(h, cx, "Взять бинокль.", "");
    press(h, cx, "escape");
    quick_closed(h, cx, 1);
    // A dismissed capture is still a draft, not an accepted entry.
    h.update(cx, |v, w, cx| {
        assert!(!v.request_close(w, cx));
        assert!(v.quick.showing() && !v.quick.open());
    }).unwrap();
    draw(h, cx);
    press(h, cx, "escape");
    quick_closed(h, cx, 1);
    click_filter(h, cx, "quick-drafts");
    filter_snapshot(h, cx, &format!("quick-drafts-{theme}"));
    click_filter(h, cx, "quick-resume");
    quick_type(h, cx, "Взять бинокль.", "");
    press(h, cx, "ctrl-s");
    wait_for(h, cx, "save resumed capture", |v| {
        !v.quick.open() && !v.io.auto.dirty()
    })
    .await;
    quick_closed(h, cx, 0);

    quick_hover(h, cx, &id, false);
    click_filter(h, cx, "quick-add");
    quick_type(h, cx, "", "Не сохранять после отказа");
    click(h, cx, 273., 229.);
    quick_closed(h, cx, 1);
    click_filter(h, cx, "quick-drafts");
    click_filter(h, cx, "quick-resume");
    quick_type(h, cx, "Не сохранять после отказа", "");
    click_filter(h, cx, "quick-discard");
    quick_closed(h, cx, 0);

    quick_hover(h, cx, "port", true);
    let add = quick_in_bounds(h, cx, "quick-add");
    // Repaint between hover and press to catch disappearing hover controls.
    quick_move(h, cx, add);
    click_filter(h, cx, "quick-add");
    quick_type(h, cx, "", "Встречаемся в 08:15.");
    quick_in_bounds(h, cx, "quick-panel");
    filter_snapshot(h, cx, &format!("quick-edge-{theme}"));
    click_filter(h, cx, "quick-save");
    wait_for(h, cx, "legacy quick entry", |v| {
        !v.quick.open() && !v.io.auto.dirty()
    })
    .await;
    quick_closed(h, cx, 0);

    // Lock with one hidden draft and a second active input. Both must
    // leave memory. Only the next session can reopen the separate drafts.
    quick_hover(h, cx, "port", false);
    click_filter(h, cx, "quick-add");
    quick_type(h, cx, "", "Не сохранять черновик");
    click_filter(h, cx, "quick-hide");
    quick_closed(h, cx, 1);
    quick_hover(h, cx, &id, false);
    click_filter(h, cx, "quick-add");
    quick_type(h, cx, "", "Не сохранять открытый текст");
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "locked quick capture", |v| v.access.frozen.is_some()).await;
    quick_closed(h, cx, 0);
}
