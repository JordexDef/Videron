use videron_map::{
    Scene,
    board::{Board, Command, DropAt},
    folders::{self, FolderMap},
    ink::{Ink, InkShape},
    p,
};

#[test]
fn committed_map_changes_are_visible_even_after_the_undo_buffer_fills() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    maps[0].scene.select_all(true);
    maps[0].scene.camera.zoom = 2.;
    assert!(board.history(&mut maps, false).is_err());
    assert!(board.run(&mut maps, 0, Command::RemoveGrid(123)).is_err());
    board.run(&mut maps, 0, Command::DeleteInk).unwrap();
    assert_eq!(board.revision(), 0);

    let frame = Ink {
        id: 0,
        origin: p(-100., -50.),
        shape: InkShape::Rect(p(200., 100.)),
        style: Default::default(),
    };
    board.run(&mut maps, 0, Command::Draw(frame)).unwrap();
    maps[0].scene.nodes[0].selected = true;
    board.run(&mut maps, 0, Command::Group).unwrap();
    let drop = Command::Move {
        target: DropAt::Folder(1),
        leader: None,
    };
    board.run(&mut maps, 0, drop).unwrap();
    assert_eq!(board.revision(), 3);
    board.history(&mut maps, false).unwrap();
    assert_eq!(board.revision(), 4);
    board.history(&mut maps, true).unwrap();
    assert_eq!(board.revision(), 5);

    let track = Command::Track {
        center: p(0., 0.),
        title: String::new(),
        stages: vec!["First".into()],
        rows: 1,
    };
    let id = board.run(&mut maps, 0, track).unwrap().grid.unwrap();
    let edit = Command::RenameStage(id, 0, "Draft".into());
    board.run(&mut maps, 0, edit.clone()).unwrap();
    board.run(&mut maps, 0, edit).unwrap();
    assert_eq!(board.revision(), 7);
    for i in 1..=30 {
        let rename = Command::Rename(1, format!("Folder {i}"));
        board.run(&mut maps, 0, rename).unwrap();
        assert_eq!(board.revision(), 7 + i);
    }
}

#[test]
fn a_drop_and_final_relaxation_are_visible_without_saving_every_tick() {
    let mut board = Board::default();
    let mut maps = [FolderMap {
        scene: Scene::stress(2),
        ..Default::default()
    }];
    board.auto_or_pin(&mut maps, 0, false);
    board.finish(&mut maps);
    assert_eq!(board.revision(), 0);
    let from = maps[0].scene.nodes[0].pos;
    maps[0].scene.nodes[0].selected = true;
    let drag = Command::Move {
        target: DropAt::Free(p(-500., 0.)),
        leader: None,
    };
    board.run(&mut maps, 0, drag).unwrap();
    assert_eq!(board.revision(), 1);
    let dropped = maps[0].scene.nodes[0].pos;
    for _ in 0..8 {
        maps[0].scene.tick(1. / 60.);
        assert_eq!(board.revision(), 1);
    }
    assert_ne!(maps[0].scene.nodes[0].pos, dropped);
    board.finish(&mut maps);
    board.finish(&mut maps);
    assert_eq!(board.revision(), 2);
    board.history(&mut maps, false).unwrap();
    assert_eq!(board.revision(), 3);
    assert_eq!(maps[0].scene.nodes[0].pos, from);
    assert!(!board.can_undo());

    board.auto_or_pin(&mut maps, 0, true);
    assert_eq!(board.revision(), 4);
    board.finish(&mut maps);
    assert_eq!(board.revision(), 4);
}

#[test]
fn map_pinch_tracks_midpoint_and_preserves_anchor_at_zoom_limits() {
    use videron_map::Camera;
    let a = p(147., -24.);
    let b = p(-12., 185.);
    let mut camera = Camera {
        center: p(125., -100.),
        zoom: 1.75,
    };
    for (factor, zoom) in [
        (2., 3.5),
        (10., 5.),
        (2., 5.),
        (1., 5.),
        (0.001, 0.04),
        (0.5, 0.04),
    ] {
        let anchor = camera.world(a);
        camera.pinch(a, b, factor, 0.04..=5.);
        assert_eq!(camera.zoom, zoom);
        assert!((camera.screen(anchor) - b).norm2() < 1e-6);
    }
    let old = camera;
    // A fitted canvas may temporarily be below its manual zoom limit.
    camera.pinch(a, a, 1., 0.05..=8.);
    camera.pinch(a, b, 0., 0.05..=8.);
    camera.pinch(a, b, f32::NAN, 0.05..=8.);
    camera.pinch(a, p(f32::INFINITY, 0.), 2., 0.05..=8.);
    assert_eq!(camera, old);
}
