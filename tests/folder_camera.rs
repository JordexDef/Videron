use videron_map::{Camera, Pos, Scene, folders::FolderMap, grid::Grid, p};

#[test]
fn first_grid_section_is_legible_but_manual_fit_still_fits_the_grid() {
    let mut map = FolderMap::default();
    let mut grid = Grid::new(1, p(-13_400., 27_800.), 100, 100);
    grid.step = p(112., 88.);
    grid.stages = (1..=100).map(|i| i.to_string()).collect();
    let first = grid.position(0);
    let last = grid.position(9999);
    map.grids.push(grid);
    for view in [p(1000., 680.), p(600., 300.)] {
        map.fit_initial(view);
        let camera = map.scene.camera;
        let at = view * 0.5 + camera.screen(first);
        assert!(camera.zoom >= 0.65);
        assert!((0. ..view.x * 0.5).contains(&at.x));
        assert!(at.y >= 122_f32.min(view.y * 0.4) && at.y < view.y);
        assert!(camera.screen(last).x > view.x);
    }
    let view = p(1000., 680.);
    map.fit(view);
    let camera = map.scene.camera;
    assert!(camera.zoom < 0.38);
    for at in [first, last] {
        let at = camera.screen(at);
        assert!(at.x.abs() < view.x * 0.5 && at.y.abs() < view.y * 0.5);
    }
}

#[test]
fn empty_and_small_maps_keep_their_overview() {
    let view = p(1000., 680.);
    let mut map = FolderMap::default();
    map.scene.camera.center = p(-11., 98.);
    map.fit_initial(view);
    assert_eq!(map.scene.camera, Camera::default());
    map.grids.push(Grid::new(1, Pos::default(), 6, 4));
    map.fit(view);
    let overview = map.scene.camera;
    map.fit_initial(view);
    assert_eq!(map.scene.camera, overview);
}

#[test]
fn a_large_free_map_opens_on_an_object_instead_of_the_gap_between_clusters() {
    let mut map = FolderMap {
        scene: Scene::stress(2),
        ..Default::default()
    };
    map.scene.nodes[0].pos = p(-35_000., 100.);
    map.scene.nodes[1].pos = p(39_000., 900.);
    let view = p(720., 480.);
    map.fit_initial(view);
    assert!(map.scene.camera.zoom >= 0.65);
    assert_eq!(map.scene.visible(view).count(), 1);
    assert!(
        map.scene
            .nodes
            .iter()
            .any(|n| n.pos == map.scene.camera.center)
    );
}

#[test]
fn mixed_layout_prefers_a_readable_cluster_of_loose_notes() {
    let mut map = FolderMap {
        scene: Scene::stress(4),
        grids: vec![Grid::new(3, p(28_000., 11_000.), 100, 100)],
        ..Default::default()
    };
    let view = p(720., 480.);
    map.fit_initial(view);
    assert_eq!(map.scene.visible(view).count(), 4);
    assert!(map.scene.camera.zoom >= 0.65);
}
