use serde_json::json;
use videron_map::{
    Appearance, BadgeSize, Scene, Shape, board::Board, folders, legacy_note, p,
    save_layout::Layout, storage::Store,
};

fn style() -> Appearance {
    Appearance {
        shape: Shape::Hexagon,
        color: Some(0x392fb7),
        radius: Some(74),
        icon: Some("phosphor/robot"),
        left_icon: Some("lucide/flag"),
        right_icon: Some("phosphor/heart"),
        badge_size: BadgeSize::Large,
    }
}

#[test]
fn one_step_edits_only_the_target_and_uses_live_content_on_undo() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    board.seed_demo(&mut maps);
    maps[0].scene.select_all(true);
    let frames = maps[0].frames.clone();
    let original = maps[0].scene.nodes[0].clone();
    let neighbor = maps[0].scene.nodes[1].appearance;
    let id = &original.id;
    assert!(board.change_appearance(&mut maps, 0, id, style()).unwrap());
    assert!(!board.change_appearance(&mut maps, 0, id, style()).unwrap());
    assert_eq!(board.revision(), 1);
    let scene = &mut maps[0].scene;
    assert_eq!(scene.nodes[0].shape, Shape::Hexagon);
    assert_eq!(scene.nodes[0].r, 74.);
    assert_eq!(scene.nodes[0].pos, original.pos);
    assert_eq!(scene.nodes[1].appearance, neighbor);
    assert_eq!(scene.count(), scene.nodes.len());

    scene.camera.center = p(5., 10.);
    scene.select_all(false);
    let note = &mut scene.nodes[0];
    note.title = "Renamed".into();
    note.plain = "New body".into();
    note.auto_radius = 31.;
    note.pinned = true;
    board.history(&mut maps, false).unwrap();
    assert!(!board.can_undo());
    assert!(
        !board
            .change_appearance(&mut maps, 0, id, original.appearance)
            .unwrap()
    );
    assert_eq!(board.revision(), 2);
    assert!(board.can_redo());
    let note = &maps[0].scene.nodes[0];
    assert_eq!(note.appearance, original.appearance);
    assert_eq!(note.shape, original.shape);
    assert_eq!(note.r, 31.);
    board.history(&mut maps, true).unwrap();
    let note = &maps[0].scene.nodes[0];
    assert_eq!(note.appearance, style());
    assert_eq!(note.title, "Renamed");
    assert_eq!(note.plain, "New body");
    assert!(note.pinned && !note.selected);
    assert_eq!(maps[0].frames, frames);
    assert_eq!(maps[0].scene.camera.center, p(5., 10.));
    assert_eq!(board.revision(), 3);
}

#[test]
fn applying_the_current_style_leaves_a_pending_layout_running() {
    let mut maps = [folders::FolderMap {
        scene: Scene::stress(2),
        ..Default::default()
    }];
    let mut board = Board::default();
    board.auto_or_pin(&mut maps, 0, false);
    let current = maps[0].scene.nodes[0].appearance;
    assert!(
        !board
            .change_appearance(&mut maps, 0, "stress-0", current)
            .unwrap()
    );
    assert!(maps[0].scene.settling());
    assert_eq!(board.revision(), 0);
    assert!(
        board
            .change_appearance(&mut maps, 0, "stress-0", style())
            .unwrap()
    );
    assert!(!maps[0].scene.settling());
    assert_eq!(board.revision(), 1);
}

#[test]
fn public_appearance_can_change_without_unlocking_a_protected_note() {
    let mut maps = [folders::FolderMap::default()];
    let mut board = Board::default();
    let record = json!({"id":"private","type":"credentials","title":"Private","plain":"Hidden"});
    let node = legacy_note::parse(&record, 0).unwrap();
    let title = node.title.clone();
    maps[0].scene.nodes.push(node);
    board
        .change_appearance(&mut maps, 0, "private", style())
        .unwrap();
    assert_eq!(maps[0].scene.nodes[0].appearance, style());
    for redo in [false, true] {
        board.history(&mut maps, redo).unwrap();
        let note = &maps[0].scene.nodes[0];
        assert!(note.locked && note.plain.is_empty());
        assert_eq!(note.title, title);
    }
}

#[test]
fn invalid_or_stale_edits_do_not_overwrite_live_changes_or_consume_history() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let marker = maps[0].markers.pop().unwrap();
    let page = marker.target;
    let id = maps[page].scene.nodes[0].id.clone();
    let original = maps[page].scene.nodes[0].appearance;
    assert!(
        board
            .change_appearance(&mut maps, page, &id, style())
            .is_err()
    );
    maps[0].markers.push(marker);
    let invalid = Appearance {
        radius: Some(0),
        ..style()
    };
    assert!(
        board
            .change_appearance(&mut maps, page, &id, invalid)
            .is_err()
    );
    assert!(board.change_appearance(&mut maps, 0, &id, style()).is_err());
    assert!(!board.can_undo());
    assert_eq!(board.revision(), 0);

    board
        .change_appearance(&mut maps, page, &id, style())
        .unwrap();
    let other = Appearance {
        color: None,
        ..style()
    };
    maps[page].scene.nodes[0].set_appearance(other);
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(maps[page].scene.nodes[0].appearance, other);
    assert!(board.can_undo() && !board.can_redo());
    assert_eq!(board.revision(), 1);
    maps[page].scene.nodes[0].set_appearance(style());
    maps[page].scene.nodes.swap(0, 1);
    assert_eq!(board.history(&mut maps, false).unwrap().page, page);
    assert_eq!(maps[page].scene.nodes[1].appearance, original);
}

#[test]
fn transfers_and_both_delete_paths_keep_the_style_and_grid_radius_limit() {
    for remove_folder in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let library = json!({"version":3,"active":"main","spaces":{"main":{
            "areas":[
                {"id":"folder","name":"Folder"},
                {"id":"grid","name":"Seats","parentId":"folder","color":"#55bd54",
                 "grid":{"cols":2,"rows":1,"spacing":64,"x":17,"y":31}}
            ],
            "notes":[{"id":"desk","areaId":"grid","slot":1,"title":"Desk"}]
        }}});
        std::fs::write(&path, library.to_string()).unwrap();
        let mut file = Store::open(&path, None).unwrap();
        let (store, board, maps) = (&mut file.store, &mut file.file.board, &mut file.file.maps);
        let ids = ["desk".to_owned()];
        let initial = Layout::capture(maps);
        let limit = maps[1].grids[0].radius_limit();
        let scene = &maps[1].scene;
        let desk = &scene.nodes[0];
        assert_eq!(scene.clamp_radius(desk, desk.styled_radius(style())), limit);
        assert_eq!(scene.clamp_radius(desk, 16.), 16_f32.min(limit));
        assert!(Layout::capture(maps) == initial);
        board.change_appearance(maps, 1, "desk", style()).unwrap();
        assert_eq!(maps[1].scene.radius(&maps[1].scene.nodes[0]), limit);
        board.move_batch(maps, 1, &ids, &[], 0).unwrap();
        assert_eq!(maps[0].scene.nodes[0].appearance, style());
        assert_eq!(maps[0].scene.radius(&maps[0].scene.nodes[0]), 74.);
        board.history(maps, false).unwrap();

        if remove_folder {
            board.delete_batch(maps, 1, &ids, &[1], store).unwrap();
        } else {
            board.delete_notes(maps, 1, &ids, store).unwrap();
        }
        store.flush(&Layout::capture(maps)).unwrap();
        board.history_with_store(maps, false, store).unwrap();
        let desk = &maps[1].scene.nodes[0];
        assert_eq!(desk.appearance, style());
        assert_eq!(desk.inherited_tint, Some(0x55bd54));
        assert_eq!(desk.r, 74.);
        assert_eq!(maps[1].scene.radius(desk), limit);
        assert_eq!(maps[1].grids[0].slots[1].as_deref(), Some("desk"));
        board.history(maps, false).unwrap();
        assert!(Layout::capture(maps) == initial);
        board.history(maps, true).unwrap();
        board.history_with_store(maps, true, store).unwrap();
        assert!(maps[1].scene.nodes.is_empty());
    }
}
