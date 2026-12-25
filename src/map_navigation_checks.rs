// Drive the regular GPUI pan gesture and zoom action. Both workspaces have the
// same folder and note ids but different camera positions on all three maps.
fn camera_action(h: WindowRef, cx: &mut AsyncApp, action: Action) {
    h.update(cx, |v, w, cx| v.act(action, w, cx)).unwrap();
    draw(h, cx);
}

fn check_map_camera(
    h: WindowRef,
    cx: &mut AsyncApp,
    page: usize,
    floating: bool,
    office: bool,
    move_camera: bool,
) {
    let n = page as f32;
    let zoom = (if office { 0.74 } else { 1.17 }) + n * 0.12;
    let target = p(34. + 13. * n, -29. - n * 7.) * if office { -1. } else { 1. };
    if move_camera {
        if h.read_with(cx, |v, _| v.show_tiles()).unwrap() {
            if floating {
                tile_control(h, cx, 123., 30.);
            } else {
                click_filter(h, cx, "mode-map");
                draw(h, cx);
            }
        }
        let factor = h
            .update(cx, |v, _, _| zoom / v.scene().camera.zoom)
            .unwrap();
        camera_action(h, cx, Action::Zoom(factor));
        camera_action(h, cx, Action::Hand(true));
        let (a, b) = h
            .update(cx, |v, w, _| {
                let camera = v.scene().camera;
                let delta = (camera.center - target) * camera.zoom;
                let a = v.center(w) - delta * 0.5;
                (a, a + delta)
            })
            .unwrap();
        drag(h, cx, (a.x, a.y), (b.x, b.y));
        camera_action(h, cx, Action::Hand(false));
    }
    h.update(cx, |v, _, _| {
        assert_eq!(v.idx, FOLDERS + page);
        assert_eq!(v.explorer.pane.open, floating);
        assert!(v.preview.is_none() && !v.explorer.list && !v.show_tiles());
        let camera = v.scene().camera;
        assert!(
            (camera.center - target).norm2() < 0.01 && (camera.zoom - zoom).abs() < 0.001,
            "office={office} page={page} floating={floating} expected {target:?} at {zoom}, got {camera:?}"
        );
        assert!(!v.io.auto.dirty(), "view changes must not edit a workspace");
    }).unwrap();
}

fn visit_map_cameras(h: WindowRef, cx: &mut AsyncApp, office: bool, first: bool) {
    draw(h, cx);
    let [parent, nested] = h
        .update(cx, |v, _, _| {
            ["private-folder-1", "private-folder-2"]
                .map(|id| v.maps[FOLDERS..].iter().position(|m| m.id == id).unwrap())
        })
        .unwrap();
    check_map_camera(h, cx, 0, false, office, first);
    camera_action(h, cx, Action::EnterFolder(FOLDERS + parent));
    check_map_camera(h, cx, parent, true, office, first);
    camera_action(h, cx, Action::Browse(Browse::Dock(parent, 0)));
    check_map_camera(h, cx, parent, false, office, false);
    camera_action(h, cx, Action::EnterFolder(FOLDERS + nested));
    check_map_camera(h, cx, nested, false, office, first);
    camera_action(h, cx, Action::Browse(Browse::List(true)));
    camera_action(h, cx, Action::Browse(Browse::List(false)));
    camera_action(h, cx, Action::Browse(Browse::Float(nested)));
    check_map_camera(h, cx, nested, true, office, false);
    camera_action(h, cx, Action::Browse(Browse::Dismiss));
    check_map_camera(h, cx, 0, false, office, false);
    camera_action(h, cx, Action::Browse(Browse::Float(parent)));
    check_map_camera(h, cx, parent, true, office, false);
    camera_action(h, cx, Action::Browse(Browse::Dismiss));
    check_map_camera(h, cx, 0, false, office, false);
}

async fn map_navigation_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let first = !stage.starts_with("map-nav-reopen-");
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        cx.notify();
    })
    .unwrap();
    active(h, cx, "Личное").await;
    visit_map_cameras(h, cx, false, first);
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    visit_map_cameras(h, cx, true, first);
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    visit_map_cameras(h, cx, false, false);
    // The smoke harness exits programmatically, bypassing normal window close.
    h.update(cx, |v, _, cx| v.flush_cameras(cx)).unwrap();
}
