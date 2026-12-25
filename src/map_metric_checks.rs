async fn map_metric_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::map_metrics_ui::{Command as M, Menu, Target};
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    let (target, grid) = h
        .update(cx, |v, _, cx| {
            v.dark = Some(dark);
            let s = v.scene_mut();
            s.camera.center = p(0., 0.);
            s.camera.zoom = 1.12;
            let i = s.nodes.iter().position(|n| n.id == "target").unwrap();
            cx.notify();
            (Target::Note(FOLDERS, i), v.maps[FOLDERS].grids[0].id)
        })
        .unwrap();
    draw(h, cx);
    let open = |cx: &mut AsyncApp, t| {
        h.update(cx, |v, w, cx| v.open_metric(t, w, cx)).unwrap();
        draw(h, cx);
        assert!(h.update(cx, |v, _, _| v.metrics.open()).unwrap());
    };
    let command = |cx: &mut AsyncApp, c| {
        h.update(cx, |v, w, cx| v.metric_command(c, w, cx)).unwrap();
        draw(h, cx);
    };
    let field = |cx: &mut AsyncApp, i, text: &str| {
        h.update(cx, |v, w, cx| {
            let f = v.metrics.check_field(i);
            f.update(cx, |f, cx| {
                f.focus_and_select(w, cx);
                f.replace_text_in_range(Some(0..usize::MAX), text, w, cx);
            });
        })
        .unwrap();
        draw(h, cx);
    };
    let address = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| v.metrics.check_field(0).read(cx).value())
            .unwrap()
    };
    let verify = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, _| {
            assert!(!v.metrics.open());
            assert_eq!(
                v.note_metric("target").unwrap(),
                &[Some(2.), Some(4.), Some(0.), Some(3.), Some(5.)]
            );
            assert_eq!(v.area_metric("materials"), Some(0.625));
            assert_eq!(v.grid_metric(grid), Some(0.7));
        })
        .unwrap();
    };
    if stage.starts_with("map-metrics-reopen-") {
        verify(cx);
        h.update(cx, |v,w,cx| v.browse(crate::explorer::Browse::List(true),w,cx)).unwrap();
        filter_snapshot(h, cx, if dark { "map-metric-list-dark" } else { "map-metric-list-light" });
        verify(cx);
        h.update(cx, |v,w,cx| v.browse(crate::explorer::Browse::List(false),w,cx)).unwrap();
        draw(h,cx);
        open(cx, target);
        assert_eq!(address(cx), "B2:B6");
        command(cx, M::Unlink);
        wait_for(h, cx, "unlink chart", |v| v.io.auto.saved()).await;
        assert!(
            h.update(cx, |v, _, _| v.note_metric("target").is_none())
                .unwrap()
        );
        return;
    }
    let pos = h
        .update(cx, |v, w, _| {
            let s = v.scene();
            v.center(w)
                + s.camera
                    .screen(s.nodes.iter().find(|n| n.id == "target").unwrap().pos)
        })
        .unwrap();
    click(h, cx, pos.x, pos.y);
    if dark {
        capture(h, cx, "map-metric-button").await;
    }
    click_filter(h, cx, "bind-metric");
    assert!(
        h.update(cx, |v, _, _| v.metrics.open()).unwrap(),
        "Graph button should open the picker"
    );
    command(cx, M::Toggle(Menu::Source));
    command(cx, M::Choose(Menu::Source, 0));
    click(h, cx, 748., 281.);
    assert!(h.update(cx, |v, _, _| v.metrics.open()).unwrap());
    command(cx, M::Choose(Menu::Table, 1));
    assert_eq!(address(cx), "A1");
    command(cx, M::Choose(Menu::Table, 0));
    field(cx, 0, "B2:C6");
    press(h, cx, "enter");
    assert_eq!(address(cx), "B2:C6");
    if dark {
        capture(h, cx, "map-metric-invalid").await;
    }
    // The full-size window is 1220 x 840, the picker is centred.
    drag(h, cx, (530., 364.), (530., 460.));
    draw(h, cx);
    assert_eq!(address(cx), "B2:B6");
    if dark {
        capture(h, cx, "map-metric-range").await;
    }
    filter_snapshot(h,cx,if dark { "map-metric-preview-dark" } else { "map-metric-preview-light" });
    click(h, cx, 759., 626.);
    wait_for(h, cx, "linked chart", |v| {
        !v.metrics.open() && v.io.auto.saved()
    })
    .await;
    open(cx, Target::Folder(FOLDERS + 1));
    click(h, cx, 530., 460.);
    field(cx, 1, "0");
    press(h, cx, "enter");
    assert_eq!(address(cx), "B6");
    field(cx, 1, "8");
    if dark {
        capture(h, cx, "map-metric-goal").await;
    }
    press(h, cx, "enter");
    wait_for(h, cx, "folder metric", |v| {
        !v.metrics.open() && v.io.auto.saved()
    })
    .await;
    open(cx, Target::Grid(grid));
    click(h, cx, 530., 365.);
    drag_modified(
        h,
        cx,
        (530., 460.),
        (530., 460.),
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(address(cx), "B6");
    field(cx, 0, "AZ500");
    assert_eq!(
        h.update(cx, |v, _, _| v.metrics.check_position()).unwrap(),
        (494, 46)
    );
    field(cx, 1, "20");
    press(h, cx, "enter");
    wait_for(h, cx, "grid metric", |v| {
        !v.metrics.open() && v.io.auto.saved()
    })
    .await;
    verify(cx);
    let hover = |cx: &mut AsyncApp| {
        let at = h
            .update(cx, |v, w, _| {
                let s = v.scene();
                v.center(w)
                    + s.camera
                        .screen(s.nodes.iter().find(|n| n.id == "target").unwrap().pos)
            })
            .unwrap();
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
    };
    h.update(cx, |v, _, cx| {
        v.notice = None;
        v.labels = false;
        cx.notify();
    })
    .unwrap();
    hover(cx);
    assert!(
        h.update(cx, |v, _, _| v.hover_metric(p(900., 720.), DARK).is_some())
            .unwrap()
    );
    h.update(cx, |v, _, cx| {
        v.labels = true;
        cx.notify();
    })
    .unwrap();
    if dark {
        capture(h, cx, "map-metric-overview").await;
    }
    camera_action(h, cx, Action::Zoom(1.65));
    hover(cx);
    settle_reading_card(h, cx, Some("target")).await;
    if dark {
        capture(h, cx, "map-metric-reading").await;
    }
    press(h, cx, "escape");
    open(cx, target);
    click(h, cx, 530., 365.);
    drag_modified(
        h,
        cx,
        (530., 460.),
        (530., 460.),
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(address(cx), "B2:B6");
    field(cx, 0, "C2:C6");
    press(h, cx, "escape");
    verify(cx);
    open(cx, target);
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "metric picker cleared", |v| {
        v.shielded() && !v.metrics.open() && !v.metrics.has_charts()
    })
    .await;
}
