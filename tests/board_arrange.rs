use serde_json::json;
use videron_map::{
    Scene,
    board::{Board, Command, DropAt, FrameGroup},
    folder_layout::Mode,
    folders::FolderMap,
    grid::Grid,
    legacy_workspace::{self, Loaded},
    p,
    save_layout::Layout,
};

fn project() -> Loaded {
    let data = json!({
        "areas":[
            {"id":"main", "name":"Import"},
            {"id":"child", "name":"Child", "parentId":"main", "anchor":{"x":2000,"y":5000}},
            {"id":"fixed", "name":"Fixed", "parentId":"main", "pinned":true, "anchor":{"x":0,"y":0}}
        ],
        "notes":[
            {"id":"one","title":"One","areaId":"main","x":4000,"y":5000},
            {"id":"two","title":"Two","areaId":"main","x":4000,"y":5000},
            {"id":"stay","areaId":"main","pinned":true,"x":100,"y":50},
            {"id":"deep","areaId":"child","x":57,"y":-89}
        ]
    });
    legacy_workspace::read(&data.to_string()).unwrap()
}

#[test]
fn one_step_moves_notes_and_folder_icons_without_owning_live_content_or_view() {
    let Loaded {
        mut board,
        mut maps,
        ..
    } = project();
    let before = Layout::capture(&maps);
    assert!(board.arrange_folder(&mut maps, 1, Mode::Arrange).unwrap());
    let after = Layout::capture(&maps);
    assert!(board.history_arrangement(false));
    assert!(!board.history_arrangement(true));
    assert_eq!(board.revision(), 1);
    assert_ne!(maps[1].markers[0].pos, p(2000., 5000.));
    assert_ne!(maps[1].scene.nodes[0].pos, p(4000., 5000.));
    assert_eq!(maps[1].markers[1].pos, p(0., 0.));
    assert_eq!(maps[1].scene.nodes[2].pos, p(100., 50.));
    assert_eq!(maps[2].scene.nodes[0].pos, p(57., -89.));
    let map = &mut maps[1];
    map.scene.nodes[0].selected = true;
    map.scene.nodes[0].plain = "Typing in another window".into();
    map.scene.nodes[0].title = "New name".into();
    map.scene.camera.center = p(-8., 13.);
    map.scene.nodes.swap(0, 1);
    map.markers.swap(0, 1);
    assert_eq!(board.history(&mut maps, false).unwrap().page, 1);
    assert!(Layout::capture(&maps) == before);
    assert!(!board.can_undo() && board.history_arrangement(true));
    assert_eq!(board.history(&mut maps, true).unwrap().page, 1);
    assert!(Layout::capture(&maps) == after);
    let map = &maps[1];
    assert_eq!(map.scene.nodes[1].plain, "Typing in another window");
    assert_eq!(map.scene.nodes[1].title, "New name");
    assert!(map.scene.nodes[1].selected);
    assert_eq!(map.scene.camera.center, p(-8., 13.));
    assert_eq!(board.revision(), 3);
}

#[test]
fn stale_positions_pins_slots_and_groups_refuse_the_whole_step_without_consuming_it() {
    let Loaded {
        mut board,
        mut maps,
        ..
    } = project();
    board.arrange_folder(&mut maps, 1, Mode::Arrange).unwrap();
    let arranged = Layout::capture(&maps);
    let pos = maps[1].markers[0].pos;
    maps[1].markers[0].pos.x += 8.;
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(maps[1].markers[0].pos.x, pos.x + 8.);
    maps[1].markers[0].pos = pos;
    maps[1].markers[0].pinned = true;
    assert!(board.history(&mut maps, false).is_err());
    maps[1].markers[0].pinned = false;
    maps[1].scene.nodes[1].pinned = true;
    assert!(board.history(&mut maps, false).is_err());
    maps[1].scene.nodes[1].pinned = false;
    let mut grid = Grid::new(1, maps[1].scene.nodes[1].pos, 1, 1);
    grid.slots[0] = Some("two".into());
    maps[1].grids.push(grid);
    assert!(board.history(&mut maps, false).is_err());
    maps[1].grids.clear();
    maps[1].frames.push(FrameGroup {
        id: 2,
        members: vec!["one".into(), "two".into()],
        ink: vec![],
    });
    assert!(board.history(&mut maps, false).is_err());
    maps[1].frames.clear();
    assert!(Layout::capture(&maps) == arranged);
    assert_eq!(board.revision(), 1);
    assert!(board.history_arrangement(false));
    board.history(&mut maps, false).unwrap();
    maps[1].scene.nodes[0].pos.y = 99.;
    let peer = Layout::capture(&maps);
    assert!(board.history(&mut maps, true).is_err());
    assert!(Layout::capture(&maps) == peer);
    assert!(board.history_arrangement(true));
    maps[1].scene.nodes[0].pos.y = 5000.;
    board.history(&mut maps, true).unwrap();
    assert!(Layout::capture(&maps) == arranged);
}

#[test]
fn old_stack_repair_is_reversible_and_never_reapplies_after_undo() {
    let Loaded {
        mut board,
        mut maps,
        ..
    } = project();
    assert!(!board.prepare_folder(&mut maps, 0).unwrap());
    assert!(!board.prepare_folder(&mut maps, 2).unwrap());
    assert_eq!(board.revision(), 0);
    assert!(!maps[2].layout_prepared);
    assert!(board.prepare_folder(&mut maps, 1).unwrap());
    assert_eq!(board.revision(), 1);
    assert!(maps[1].layout_prepared);
    let repaired = maps[1].scene.nodes[1].pos;
    assert_ne!(repaired, p(4000., 5000.));
    assert!(!board.arrange_folder(&mut maps, 1, Mode::Separate).unwrap());
    // Another client moved the first note that the repair left alone.
    maps[1].scene.nodes[0].pos.x = 170.;
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[1].scene.nodes[1].pos, p(4000., 5000.));
    assert_eq!(maps[1].scene.nodes[0].pos.x, 170.);
    maps[1].scene.nodes[0].pos.x = 4000.;
    assert!(!board.prepare_folder(&mut maps, 1).unwrap());
    assert_eq!(board.revision(), 2);
    assert!(maps[1].layout_prepared && board.history_arrangement(true));
    board.history(&mut maps, true).unwrap();
    assert_eq!(maps[1].scene.nodes[1].pos, repaired);
}

#[test]
fn moving_a_child_around_the_layout_step_keeps_pinned_siblings_intact() {
    let Loaded {
        mut board,
        mut maps,
        ..
    } = project();
    let original = Layout::capture(&maps);
    board.arrange_folder(&mut maps, 1, Mode::Arrange).unwrap();
    let rows = Layout::capture(&maps);
    board
        .run(&mut maps, 1, Command::MoveFolder(2, DropAt::Folder(3)))
        .unwrap();
    assert!(maps[1].markers[0].pinned);
    assert!(!board.history_arrangement(false));
    // A conflicting transfer must not expose the earlier arrangement.
    let dest = maps[3].markers[0].pos;
    maps[3].markers[0].pos.x += 8.;
    assert!(board.history(&mut maps, false).is_err());
    assert!(board.can_undo() && !board.history_arrangement(false));
    assert_eq!(board.revision(), 2);
    maps[3].markers[0].pos = dest;
    board.history(&mut maps, false).unwrap();
    assert!(Layout::capture(&maps) == rows);
    assert!(board.history_arrangement(false));
    board.history(&mut maps, false).unwrap();
    assert!(Layout::capture(&maps) == original);
    board.history(&mut maps, true).unwrap();
    maps[1].markers[0].pinned = true;
    assert!(board.history(&mut maps, true).is_err());
    assert!(board.can_redo());
    maps[1].markers[0].pinned = false;
    board.history(&mut maps, true).unwrap();
    assert!(maps[1].markers[0].pinned && !maps[3].markers[0].pinned);
}

#[test]
fn rejected_rename_stage_and_link_replays_keep_their_own_places_in_history() {
    let Loaded {
        mut board,
        mut maps,
        ..
    } = project();
    let mut grid = Grid::new(1, p(-400., 0.), 2, 1);
    grid.stages = vec!["Todo".into(), "Done".into()];
    maps[1].grids.push(grid);
    board.arrange_folder(&mut maps, 1, Mode::Arrange).unwrap();
    let rows = Layout::capture(&maps);
    board
        .run(&mut maps, 1, Command::Rename(2, "Project".into()))
        .unwrap();
    board
        .run(&mut maps, 1, Command::RenameStage(1, 0, "Draft".into()))
        .unwrap();
    board.record_link("one", "two", 1, true);
    // A missing store must not let a second undo rename the stage.
    for _ in 0..2 {
        assert!(board.history(&mut maps, false).is_err());
        assert_eq!(maps[1].grids[0].stages[0], "Draft");
    }
    board.forget_link("one", "two");
    maps[1].grids[0].stages[0] = "Remote".into();
    assert!(board.history(&mut maps, false).is_err());
    maps[1].grids[0].stages[0] = "Draft".into();
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[1].grids[0].stages[0], "Todo");
    maps[2].title = "Remote".into();
    assert!(board.history(&mut maps, false).is_err());
    assert!(!board.history_arrangement(false));
    maps[2].title = "Project".into();
    board.history(&mut maps, false).unwrap();
    assert!(Layout::capture(&maps) == rows);
    assert!(board.history_arrangement(false));
}

#[test]
fn import_undo_includes_passive_physics_and_redo_restores_the_last_visible_frame() {
    let data = json!({
        "areas":[{"id":"main","name":"Import"}],
        "notes":[
            {"id":"a","areaId":"main","x":4000,"y":5000,"links":["b"]},
            {"id":"b","areaId":"main","x":4000,"y":5000},
            {"id":"c","areaId":"main","x":4000,"y":5000,"links":["a"]}
        ]
    });
    let positions = |map: &FolderMap| map.scene.nodes.iter().map(|n| n.pos).collect::<Vec<_>>();
    for migration in [true, false] {
        let Loaded {
            mut board,
            mut maps,
            ..
        } = legacy_workspace::read(&data.to_string()).unwrap();
        maps[1].scene.restore_automatic(true);
        let original = positions(&maps[1]);
        if migration {
            assert!(board.prepare_folder(&mut maps, 1).unwrap());
        } else {
            assert!(board.arrange_folder(&mut maps, 1, Mode::Arrange).unwrap());
        }
        let rows = positions(&maps[1]);
        assert_ne!(rows, original);
        board.auto_or_pin(&mut maps, 1, false);
        board.auto_or_pin(&mut maps, 1, false);
        assert!(maps[1].scene.tick(1. / 60.));
        if migration {
            while maps[1].scene.tick(1. / 60.) {}
            board.finish(&mut maps);
            assert!(board.history_arrangement(false));
        }
        let settled = positions(&maps[1]);
        assert_ne!(settled, rows);
        board.history(&mut maps, false).unwrap();
        assert_eq!(positions(&maps[1]), original);
        assert!(!board.can_undo() && board.history_arrangement(true));
        assert!(maps[1].scene.automatic() && !maps[1].scene.settling());
        board.history(&mut maps, true).unwrap();
        assert_eq!(positions(&maps[1]), settled);
    }
}

#[test]
fn passive_physics_cannot_adopt_a_peer_move_as_part_of_a_folder_arrangement() {
    let mut maps = [FolderMap {
        scene: Scene::stress(3),
        ..Default::default()
    }];
    let mut board = Board::default();
    assert!(board.arrange_folder(&mut maps, 0, Mode::Arrange).unwrap());
    maps[0].scene.nodes[1].pos.x += 500.;
    let remote = Layout::capture(&maps);
    board.auto_or_pin(&mut maps, 0, false);
    maps[0].scene.tick(1. / 60.);
    assert!(Layout::capture(&maps) != remote);
    board.history(&mut maps, false).unwrap();
    assert!(Layout::capture(&maps) == remote);
    assert!(board.history_arrangement(false));
    assert!(board.history(&mut maps, false).is_err());
    assert!(Layout::capture(&maps) == remote);
}

#[test]
fn arranging_finishes_live_physics_but_keeps_the_previous_drag_as_its_own_step() {
    let mut board = Board::default();
    let mut maps = [FolderMap {
        scene: Scene::stress(2),
        ..Default::default()
    }];
    board.auto_or_pin(&mut maps, 0, false);
    assert!(!board.arrange_folder(&mut maps, 0, Mode::Separate).unwrap());
    assert!(maps[0].scene.settling());
    board.finish(&mut maps);
    let original = Layout::capture(&maps);
    maps[0].scene.nodes[0].selected = true;
    board
        .run(
            &mut maps,
            0,
            Command::Move {
                target: DropAt::Free(p(-500., 0.)),
                leader: None,
            },
        )
        .unwrap();
    maps[0].scene.tick(1. / 60.);
    let dragged = Layout::capture(&maps);
    assert!(board.arrange_folder(&mut maps, 0, Mode::Arrange).unwrap());
    assert!(maps[0].scene.automatic() && !maps[0].scene.settling());
    assert!(!maps[0].scene.tick(1. / 60.));
    board.history(&mut maps, false).unwrap();
    assert!(Layout::capture(&maps) == dragged);
    board.history(&mut maps, false).unwrap();
    assert!(Layout::capture(&maps) == original);
    assert!(!board.can_undo());
}

#[test]
fn stale_forward_arrangement_and_empty_plan_leave_both_history_stacks_untouched() {
    let Loaded {
        mut board,
        mut maps,
        ..
    } = project();
    board
        .run(&mut maps, 1, Command::Rename(2, "Renamed".into()))
        .unwrap();
    let before = Layout::capture(&maps);
    board.arrange_folder(&mut maps, 1, Mode::Arrange).unwrap();
    let arranged = Layout::capture(&maps);
    board.history(&mut maps, false).unwrap();
    let revision = board.revision();
    maps[1].scene.nodes[1].pos.x += 11.;
    let peer = Layout::capture(&maps);
    assert!(board.history(&mut maps, true).is_err());
    assert!(!board.arrange_folder(&mut maps, 2, Mode::Separate).unwrap());
    assert!(board.can_undo() && board.can_redo());
    assert_eq!(board.revision(), revision);
    assert!(peer == Layout::capture(&maps));
    maps[1].scene.nodes[1].pos.x -= 11.;
    assert!(before == Layout::capture(&maps));
    board.history(&mut maps, true).unwrap();
    assert!(arranged == Layout::capture(&maps));
    board.history(&mut maps, false).unwrap();
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[2].title, "Child");
}
