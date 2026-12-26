// Step only the control transitions. GPUI still lays out and paints the
// actual window and decodes each picture on the background executor.
fn motion_frame(h: WindowRef, cx: &mut AsyncApp, at: Instant) {
    crate::map_motion::CLOCK.set(Some(at));
    h.update(cx, |_, _, cx| cx.notify()).unwrap();
    draw(h, cx);
}

async fn stage_touch_motion(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use crate::grid_ui::{DOTS, Geometry, Handle, OPACITY};
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let opacity = |role, i| OPACITY.with(|v| v.borrow()[&(role, i)]);
    let (before, center, geo) = h
        .update(cx, |v, w, cx| {
            let track = v.maps[FOLDERS].grids[0].clone();
            v.scene_mut().camera.center = track.center;
            v.scene_mut().camera.zoom = 1.;
            let geo = Geometry::new(&track, v.scene().camera);
            cx.notify();
            (track, v.center(w), geo)
        })
        .unwrap();
    let frame = |cx: &mut AsyncApp, ms| motion_frame(h, cx, at(ms));
    frame(cx, 0);
    quick_move(h, cx, center + geo.header(0));
    frame(cx, 0);
    assert_eq!(opacity("stage-plus", 1), 0.);
    frame(cx, 60);
    let half = opacity("stage-edit", 0);
    assert!((0.6..0.8).contains(&half));
    assert_eq!(opacity("stage-plus", 1), half);
    frame(cx, 120);
    assert_eq!(opacity("stage-plus", 1), 1.);
    assert_eq!(opacity("stage-edit", 0), 1.);
    let grip = center + geo.grip(Handle::Stage(0));
    DOTS.with(|dots| {
        let dots = dots.borrow();
        assert_eq!(dots.len(), 6);
        for (i, dot) in dots.iter().enumerate() {
            let expected = grip + p((i / 3) as f32 * 5. - 2.5, (i % 3) as f32 * 5. - 5.);
            assert!((pos(*dot) - expected).norm2() <= 4.);
        }
    });
    filter_snapshot(h, cx, &format!("stage-hover-{theme}"));
    click_filter(h, cx, "stage-edit-0");
    h.read_with(cx, |v, _| {
        assert_eq!(v.stage_popup.as_ref().unwrap().column(), Some(0))
    })
    .unwrap();
    press(h, cx, "escape");
    let blank = center + p(210., 88.);
    quick_move(h, cx, blank);
    frame(cx, 240);
    assert_eq!(opacity("stage-plus", 1), 0.);
    let tap = |cx: &mut AsyncApp, id, point: Pos| {
        for phase in ["down", "up"] {
            crate::pen_input::inject(h, cx, id, phase, (point.x, point.y), None);
            draw(h, cx);
        }
    };
    tap(cx, 1, blank);
    frame(cx, 360);
    for gap in 0..=2 {
        assert_eq!(opacity("stage-plus", gap), 0.76);
        let button = FILTER_TARGETS.with(|t| t.borrow()[&format!("stage-plus-{gap}")]);
        assert!((pos(button.center()) - (center + geo.plus(gap))).norm2() < 1.);
    }
    filter_snapshot(h, cx, &format!("stage-touch-{theme}"));
    tap(cx, 2, center + geo.plus(1));
    h.update(cx, |v, w, cx| {
        let popup = v.stage_popup.as_ref().unwrap();
        assert_eq!(popup.gap(), Some(1));
        popup.input.as_ref().unwrap().update(cx, |input, cx| {
            assert!(input.focus_handle(cx).is_focused(w));
            input.replace_text_in_range(Some(0..usize::MAX), "Проверка", w, cx);
        });
    })
    .unwrap();
    press(h, cx, "enter");
    h.read_with(cx, |v, _| {
        let grid = &v.maps[FOLDERS].grids[0];
        assert_eq!(grid.stages, ["Проект", "Проверка", "Готово"]);
        assert_eq!(grid.slots[2].as_deref(), Some("keep"));
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    wait_for(h, cx, "undo touch insertion", |v| v.io.auto.saved()).await;
    h.read_with(cx, |v, _| assert_eq!(v.maps[FOLDERS].grids[0], before))
        .unwrap();
    cx.update(|cx| cx.set_reduce_motion(true));
    quick_move(h, cx, center + geo.header(0));
    frame(cx, 360);
    assert_eq!(opacity("stage-plus", 1), 1.);
    assert_eq!(opacity("stage-edit", 0), 1.);
    assert_eq!(opacity("stage-plus", 0), 0.);
    crate::map_motion::CLOCK.set(None);
}

async fn tile_cover_motion(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::tiles::TRACE;
    let start = Instant::now();
    let frame = |cx: &mut AsyncApp, ms| motion_frame(h, cx, start + Duration::from_millis(ms));
    let geometry = |i| {
        FILTER_TARGETS.with(|targets| {
            let targets = targets.borrow();
            (
                targets[&format!("tile-cover-{i}")],
                targets[&format!("tile-text-{i}")],
            )
        })
    };
    let sample = |i| TRACE.with(|trace| trace.borrow().as_ref().unwrap().visible[&i]);
    TRACE.with(|trace| trace.replace(Some(Default::default())));
    frame(cx, 0);
    click_filter(h, cx, "tiles-plus");
    quick_move(h, cx, p(2., 2.));
    frame(cx, 0);
    assert!(!sample(0).0);
    let first = geometry(0);
    filter_snapshot(h, cx, &format!("{stage}-cold"));
    wait_tile_previews(h, cx).await;
    assert_eq!(geometry(0), first);
    let (ready, border, shadow) = sample(0);
    assert!(ready && shadow == 0.);
    filter_snapshot(h, cx, &format!("{stage}-warm"));
    quick_move(h, cx, pos(first.0.center()));
    frame(cx, 0);
    frame(cx, 70);
    let middle = sample(0);
    assert_ne!(middle.1, border);
    assert!(middle.2 > 0. && middle.2 < 1. / 15.);
    assert_eq!(geometry(0).1, first.1);
    frame(cx, 140);
    let raised = geometry(0);
    assert_eq!(raised.0.size, first.0.size);
    assert_eq!(raised.0.top(), first.0.top() - px(2.));
    assert_eq!(raised.1, first.1);
    let full = sample(0);
    assert_ne!(full.1, middle.1);
    assert!((full.2 - 1. / 15.).abs() < 0.0001);
    filter_snapshot(h, cx, &format!("{stage}-raised"));
    quick_move(h, cx, p(2., 2.));
    frame(cx, 280);
    assert_eq!(geometry(0), first);
    assert_eq!(sample(0), (true, border, 0.));
    press(h, cx, "end");
    frame(cx, 280);
    let last = geometry(35);
    assert!(!sample(35).0);
    wait_tile_previews(h, cx).await;
    assert_eq!(geometry(35), last);
    assert!(sample(35).0);
    press(h, cx, "home");
    press(h, cx, "escape");
    wait_tile_previews(h, cx).await;
    assert_eq!(geometry(0), first);
    TRACE.with(|trace| {
        let trace = trace.borrow();
        let jobs = &trace.as_ref().unwrap().decodes;
        assert!(
            jobs.iter().all(|n| *n <= 1),
            "multiple image jobs in one frame: {jobs:?}"
        );
        assert!(jobs.iter().sum::<usize>() >= 6);
    });
    cx.update(|cx| cx.set_reduce_motion(true));
    quick_move(h, cx, pos(first.0.center()));
    frame(cx, 280);
    assert_eq!(geometry(0), raised);
    assert_eq!(sample(0), full);
    TRACE.with(|trace| trace.take());
    crate::map_motion::CLOCK.set(None);
}

async fn wait_tile_previews(h: WindowRef, cx: &mut AsyncApp) {
    for _ in 0..=36 {
        wait_for(h, cx, "tile cover decode", |v| {
            v.explorer.tile_previews.idle()
        })
        .await;
        let ready = crate::tiles::TRACE.with(|trace| {
            let trace = trace.borrow();
            let rows = &trace.as_ref().unwrap().visible;
            !rows.is_empty() && rows.values().all(|v| v.0)
        });
        if ready {
            return;
        }
    }
    panic!("visible tile covers did not finish loading");
}
