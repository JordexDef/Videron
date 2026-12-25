// Use painted bounds rather than predicting the font metrics of either theme.
fn canvas_header_bounds(h: WindowRef, cx: &mut AsyncApp, private: bool) {
    filter_target_center(h, cx, "ed-title");
    let (left, viewport) = h
        .update(cx, |v, w, _| (px(v.sidebar(w)), w.viewport_size()))
        .unwrap();
    FILTER_TARGETS.with(|buttons| {
        let buttons = buttons.borrow();
        let mut ids = vec![
            "ed-back",
            "ed-title",
            "ed-save",
            "ed-ai",
            "ed-lock",
            "ed-history",
            "ed-links",
            "ed-search",
        ];
        assert_eq!(buttons.contains_key("ed-password"), private);
        assert_eq!(buttons.contains_key("ed-unlocked"), private);
        if private {
            ids.push("ed-password");
            let status = buttons["ed-unlocked"];
            let password = buttons["ed-password"];
            assert!(status.size.width > px(0.) && status.size.height > px(0.));
            assert!(
                status.origin.x >= password.origin.x
                    && status.right() <= password.right()
                    && status.origin.y >= password.origin.y
                    && status.bottom() <= password.bottom(),
                "clipped status: {status:?} in {password:?}"
            );
        }
        assert!(
            buttons["ed-title"].size.width >= px(84.),
            "{:?}",
            buttons["ed-title"]
        );
        for (i, &id) in ids.iter().enumerate() {
            let rect = buttons[id];
            assert!(
                rect.size.width > px(0.)
                    && rect.size.height > px(0.)
                    && rect.origin.x >= left
                    && rect.right() <= viewport.width
                    && rect.origin.y >= px(0.)
                    && rect.bottom() <= viewport.height,
                "{id} outside the visible editor: {rect:?}, {left:?}..{viewport:?}"
            );
            for &other in &ids[..i] {
                assert!(
                    !rect.intersects(&buttons[other]),
                    "{id} overlaps {other}: {rect:?}, {:?}",
                    buttons[other]
                );
            }
        }
    });
}

async fn canvas_header_resize(h: WindowRef, cx: &mut AsyncApp, narrow: bool) {
    let width = if narrow { display::MIN_WIDTH } else { 1280. };
    h.update(cx, |_, w, _| w.resize(size(px(width), px(720.))))
        .unwrap();
    for _ in 0..100 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        draw(h, cx);
        if h.update(cx, |v, w, _| {
            (viewport(w).x - width).abs() <= 1. && v.sidebar(w) > 0.
        })
        .unwrap()
        {
            return;
        }
    }
    panic!("canvas window did not settle at width {width} with its sidebar open");
}

async fn canvas_header_checks(
    h: WindowRef,
    cx: &mut AsyncApp,
    path: &std::path::Path,
    stage: &str,
) {
    active(h, cx, "Личное").await;
    cx.update(|cx| cx.set_reduce_motion(true));
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.switch_file(path.to_owned(), None, cx);
    })
    .unwrap();
    active(h, cx, "Студия").await;
    let id = h
        .read_with(cx, |v, _| v.maps[FOLDERS].scene.nodes[0].id.clone())
        .unwrap();
    visit_undo_note(h, cx, &id);
    let check_title = |cx: &mut AsyncApp, name: &str, private: bool| {
        h.update(cx, |v, w, cx| {
            assert!(!v.access.menu && !v.archive.open && !v.io.blocked());
            assert_eq!(v.preview_id(), Some(id.as_str()));
            let editor = v.editors.current.as_ref().unwrap().read(cx);
            assert!(editor.is_canvas() && editor.focus.is_focused(w));
            assert_eq!(editor.private, private);
            assert_eq!(editor.title.read(cx).value(), name);
            assert_eq!(editor.name, name);
            assert_eq!(editor.title.read(cx).check_title_scroll(), px(0.));
            if private {
                assert_eq!(v.io.private.as_ref().unwrap().title(), name);
            } else {
                assert_eq!(v.io.store.as_ref().unwrap().public_title(&id), Some(name));
            }
        })
        .unwrap();
    };

    for (private, narrow, name) in [
        (false, false, "Маршрут вдоль реки"),
        (false, true, "Маршрут от моста до набережной"),
        (true, true, "Закрытый маршрут от моста до набережной"),
        (true, false, "Закрытый маршрут вдоль реки"),
    ] {
        let width = if narrow { "narrow" } else { "wide" };
        let kind = if private { "private" } else { "public" };
        let shot = format!("{stage}-{kind}-{width}");
        canvas_header_resize(h, cx, narrow).await;
        canvas_header_bounds(h, cx, private);
        click_filter(h, cx, "ed-title");
        press(h, cx, "ctrl-a");
        h.update(cx, |v, w, cx| {
            let title = v.editors.current.as_ref().unwrap().read(cx).title.clone();
            assert!(title.read(cx).focus_handle(cx).is_focused(w));
            title.update(cx, |field, cx| {
                field.replace_text_in_range(None, name, w, cx)
            });
        })
        .unwrap();
        press(h, cx, "enter");
        check_title(cx, name, private);
        assert!(h.read_with(cx, |v, _| v.io.auto.dirty()).unwrap());
        canvas_header_bounds(h, cx, private);
        if private && narrow {
            filter_snapshot(h, cx, &format!("{shot}-saving"));
        }
        click_filter(h, cx, "ed-save");
        wait_for(h, cx, "manual canvas save", |v| {
            v.io.auto.saved() && v.notice == Some("Файл сохранён")
        })
        .await;
        filter_snapshot(h, cx, &shot);

        // History in a folder is a list of workspace revisions. Returning
        // from it must preserve the live canvas, also when it is unlocked.
        click_filter(h, cx, "ed-history");
        wait_for(h, cx, "canvas history", |v| {
            assert!(v.archive.open && v.archive.error.is_none());
            v.archive
                .list
                .as_ref()
                .is_some_and(|list| !list.revisions.is_empty())
        })
        .await;
        if !private && narrow {
            filter_snapshot(h, cx, &format!("{shot}-history"));
        }
        press(h, cx, "escape");
        check_title(cx, name, private);
        click_filter(h, cx, "spaces");
        assert!(h.read_with(cx, |v, _| v.access.menu).unwrap());
        press(h, cx, "escape");
        check_title(cx, name, private);

        if private && narrow {
            // A fully extended tree leaves about 465 logical pixels for the editor.
            let (old, max, y) = h
                .update(cx, |v, w, _| {
                    (
                        v.sidebar(w),
                        MapView::max_tree(w),
                        v.tree_origin() + v.tree_height(w) / 2.,
                    )
                })
                .unwrap();
            drag(h, cx, (old - 3., y), (max + 30., y));
            assert_eq!(h.update(cx, |v, w, _| v.sidebar(w)).unwrap(), max);
            canvas_header_bounds(h, cx, true);
            filter_snapshot(h, cx, &format!("{shot}-tree"));
            click_filter(h, cx, "ed-search");
            assert!(h.read_with(cx, |v, _| v.search.open).unwrap());
            press(h, cx, "escape");
            drag(h, cx, (max - 3., y), (old, y));
            assert_eq!(h.update(cx, |v, w, _| v.sidebar(w)).unwrap(), old);
            check_title(cx, name, true);
        }

        click_filter(h, cx, if private { "ed-password" } else { "ed-lock" });
        h.read_with(cx, |v, _| {
            let form = v.io.dialog.as_ref().expect("canvas password form");
            assert_eq!(form.current.is_some(), private);
            assert!(form.input.is_some() && form.again.is_some());
        })
        .unwrap();
        if !private && narrow {
            apply_protection(h, cx, &[TEMP_PASSWORD, TEMP_PASSWORD]).await;
        } else {
            press(h, cx, "escape");
            check_title(cx, name, private);
            if !private {
                continue;
            }
            click_filter(h, cx, "ed-lock");
        }
        h.read_with(cx, |v, _| {
            assert!(v.io.private.is_none() && v.editors.current.is_none());
            assert!(v.io.store.as_ref().unwrap().protected(&id));
            assert!(!v.access.leases.contains_key(&id));
        })
        .unwrap();
        press(h, cx, "enter");
        apply_protection(h, cx, &[TEMP_PASSWORD]).await;
        check_title(cx, name, true);
    }
    click_filter(h, cx, "ed-back");
    h.read_with(cx, |v, _| {
        assert!(v.preview.is_none() && v.io.private.is_none() && v.editors.current.is_none());
    })
    .unwrap();
}
