// Included by library_checks. Exercise real map controls in both themes.
async fn folder_camera_checks(
    h: WindowRef,
    cx: &mut AsyncApp,
    theme: &str,
    atlas: usize,
    shores: usize,
) {
    let views = |cx: &AsyncApp| {
        h.read_with(cx, |v, _| {
            v.maps
                .iter()
                .zip(&v.seen)
                .map(|(m, &seen)| (m.scene.camera, seen))
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    h.update(cx, |v, _, cx| {
        assert_eq!(v.idx, FOLDERS);
        v.scene_mut().camera = videron_map::Camera {
            center: p(-25., 10.),
            zoom: 0.63,
        };
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let original = views(cx);
    press(h, cx, "ctrl-k");
    global_query(h, cx, "маяк", &["beacon", "route", "journal"]).await;
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 3).await;
    assert_eq!(views(cx), original, "a useful overview should not move");
    camera_action(h, cx, Action::EnterFolder(atlas));
    highlighted_map(h, cx, atlas, 3).await;
    h.read_with(cx, |v, _| {
        // The only hit here is one level deeper. No direct note in this
        // folder matches, but the child marker and count must both be live.
        assert!(v.map_search_folder(shores));
        assert!((0..v.scene().nodes.len()).all(|i| !v.map_search_match(atlas, i)));
        assert_eq!(v.map_search_counter(200.), "1/3");
        assert_eq!(
            v.map_search_counter(460.),
            crate::tr_format("{here} из {total} здесь", &[("here", "1"), ("total", "3")],)
        );
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("map-search-branch-{theme}"));
    camera_action(h, cx, Action::EnterFolder(shores));
    highlighted_map(h, cx, shores, 3).await;
    visible_map_hits(h, cx, &[("journal", true), ("coast", false)]);
    camera_action(h, cx, Action::Zoom(1.2));
    press(h, cx, "escape");
    assert_eq!(views(cx), original);

    press(h, cx, "ctrl-k");
    global_query(h, cx, "маяк", &["beacon", "route", "journal"]).await;
    h.update(cx, |v, _, _| v.transition.freeze(120)).unwrap();
    click_filter(h, cx, "map-locate");
    highlighted_map(h, cx, FOLDERS, 1).await;
    h.read_with(cx, |v, _| {
        let scene = v.scene();
        let i = scene.nodes.iter().position(|n| n.id == "beacon").unwrap();
        assert_eq!(scene.camera.center, scene.nodes[i].pos);
        assert_eq!(scene.camera.zoom, 1.);
        assert!(v.map_search_match(FOLDERS, i));
        assert_eq!(scene.count(), 0, "search created a destructive selection");
        assert_eq!(v.transition.phase_name(), "cue");
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("map-search-cue-{theme}"));
    h.update(cx, |v, _, cx| {
        v.transition.freeze(800);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    h.update(cx, |v, _, _| {
        assert_eq!(v.transition.phase_name(), "idle");
        v.transition.unfreeze();
    })
    .unwrap();
    press(h, cx, "escape");
    assert_eq!(views(cx), original);
}

fn initial_grid_view(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    draw(h, cx);
    h.update(cx, |v, w, _| {
        assert_eq!(v.idx, FOLDERS);
        let grid = &v.maps[FOLDERS].grids[0];
        assert_eq!((grid.cols, grid.rows), (100, 100));
        let camera = v.scene().camera;
        assert!(camera.zoom >= 0.65);
        let extent = v.extent(w);
        let first = extent * 0.5 + camera.screen(grid.position(0));
        assert!((0. ..extent.x * 0.5).contains(&first.x));
        assert!((0. ..extent.y * 0.5).contains(&first.y));
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("map-initial-grid-{theme}"));
    camera_action(h, cx, Action::Fit);
    h.read_with(cx, |v, _| assert!(v.scene().camera.zoom < 0.38))
        .unwrap();
}

async fn saved_grid_view(h: WindowRef, cx: &mut AsyncApp, theme: &str, reopen: bool) {
    // Saving a deliberately distant view proves the first-page heuristic
    // runs only on a fresh grid, even across a separate process.
    let saved = h
        .update(cx, |v, _, cx| {
            let camera = videron_map::Camera {
                center: v.maps[FOLDERS].grids[0].position(5050),
                zoom: 0.31,
            };
            if reopen {
                assert_eq!(v.maps[FOLDERS].scene.camera, camera);
            } else {
                assert_eq!(v.idx, FOLDERS);
                v.scene_mut().camera = camera;
                v.flush_current_view(cx);
            }
            camera
        })
        .unwrap();
    if !reopen {
        return;
    }
    camera_action(h, cx, Action::Browse(Browse::Jump(0)));
    press(h, cx, "ctrl-k");
    set_global_query(h, cx, "Финальная запись");
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 1).await;
    h.read_with(cx, |v, _| {
        let grid = &v.maps[FOLDERS].grids[0];
        assert_eq!(v.scene().camera.center, grid.position(9999));
        assert_eq!(v.scene().camera.zoom, 1.);
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("map-search-last-cell-{theme}"));
    press(h, cx, "escape");
    h.read_with(cx, |v, _| assert_eq!(v.scene().camera, saved))
        .unwrap();
}
