use std::collections::HashMap;
use videron_map::{
    Pos, Scene,
    board::{Board, Command, DropAt, FULL_STAGE, GROUP_GRID},
    folders::FolderMap,
    grid::Grid,
    p,
};

fn track(cols: usize, rows: usize) -> Grid {
    let mut grid = Grid::new(1, p(-55.5, 70.5), cols, rows);
    grid.title = "Разработка".into();
    grid.stages = (0..cols).map(|i| format!("Этап {i}")).collect();
    grid
}

fn map(mut grid: Grid, seats: impl IntoIterator<Item = usize>) -> FolderMap {
    let mut map = FolderMap::default();
    let seats: Vec<_> = seats.into_iter().collect();
    map.scene = Scene::stress(seats.len());
    for (node, i) in map.scene.nodes.iter().zip(seats) {
        grid.slots[i] = Some(node.id.clone());
    }
    grid.align(&mut map.scene.nodes);
    map.grids.push(grid);
    map
}

fn check(map: &FolderMap, expected: &Grid) {
    assert_eq!(&map.grids[0], expected);
    let pos: HashMap<_, _> = map.scene.nodes.iter().map(|n| (&n.id, n.pos)).collect();
    for (i, id) in expected.slots.iter().enumerate() {
        if let Some(id) = id {
            assert_eq!(pos[id], expected.position(i));
        }
    }
}

#[test]
fn move_tracks_by_index_even_if_titles_repeat() {
    let mut board = Board::default();
    let mut grid = track(4, 3);
    grid.stages = ["Идеи", "Тест", "Тест", "Готово"]
        .map(String::from)
        .to_vec();
    let mut maps = [map(grid, [0, 1, 2, 3, 5, 7, 10])];
    maps[0].scene.nodes[4].pinned = true;
    let before = maps[0].grids[0].clone();
    let links = maps[0].scene.links.clone();
    let action = board
        .run(&mut maps, 0, Command::MoveStage(1, 2, 1))
        .unwrap();
    assert_eq!(action.grid, Some(1));
    let mut moved = before.clone();
    for i in [1, 5, 9] {
        moved.slots.swap(i, i + 1);
    }
    check(&maps[0], &moved);
    assert_eq!(maps[0].scene.links, links);
    maps[0].scene.nodes[4].plain = "Правка после переноса".into();
    assert_eq!(board.history(&mut maps, false).unwrap(), action);
    check(&maps[0], &before);
    assert!(!board.can_undo());
    assert_eq!(board.history(&mut maps, true).unwrap(), action);
    check(&maps[0], &moved);
    assert_eq!(maps[0].scene.nodes[4].plain, "Правка после переноса");
    assert!(maps[0].scene.nodes[4].pinned);
}

#[test]
fn full_100_by_100_moves_every_row_and_keeps_the_other_columns_in_order() {
    let mut board = Board::default();
    let mut maps = [map(track(100, 100), 0..10_000)];
    let original = maps[0].grids[0].clone();
    let mut shifted = original.clone();
    shifted.stages.rotate_left(1);
    for row in shifted.slots.chunks_exact_mut(100) {
        row.rotate_left(1);
    }
    board
        .run(&mut maps, 0, Command::MoveStage(1, 0, 99))
        .unwrap();
    check(&maps[0], &shifted);
    board
        .run(&mut maps, 0, Command::MoveStage(1, 99, 0))
        .unwrap();
    check(&maps[0], &original);
    board.history(&mut maps, false).unwrap();
    check(&maps[0], &shifted);
    board.history(&mut maps, false).unwrap();
    check(&maps[0], &original);
}

#[test]
fn unchanged_or_invalid_column_does_not_consume_history_or_clear_redo() {
    let mut board = Board::default();
    let mut maps = [map(track(3, 2), [1, 2, 5])];
    let original = maps[0].grids[0].clone();
    board
        .run(&mut maps, 0, Command::MoveStage(1, 0, 2))
        .unwrap();
    board.history(&mut maps, false).unwrap();
    board
        .run(&mut maps, 0, Command::MoveStage(1, 2, 2))
        .unwrap();
    for cmd in [
        Command::MoveStage(1, 3, 0),
        Command::MoveStage(1, 1, usize::MAX),
        Command::MoveStage(99, 0, 1),
    ] {
        assert!(board.run(&mut maps, 0, cmd).is_err());
    }
    check(&maps[0], &original);
    assert!(!board.can_undo());
    assert!(board.can_redo());
    maps[0].grids[0].stages.clear();
    assert!(
        board
            .run(&mut maps, 0, Command::MoveStage(1, 1, 0))
            .is_err()
    );
    let changed = maps[0].grids[0].clone();
    assert!(board.history(&mut maps, true).is_err());
    check(&maps[0], &changed);
}

#[test]
fn resize_never_spills_an_occupant_into_another_stage() {
    let mut board = Board::default();
    let mut maps = [map(track(3, 5), [1, 7, 13, 9, 12])];
    let original = maps[0].grids[0].clone();
    // Six seats for five notes, but three notes in a single stage.
    assert_eq!(
        board.run(&mut maps, 0, Command::Resize(1, 3, 2)),
        Err(FULL_STAGE)
    );
    assert!(board.run(&mut maps, 0, Command::Resize(1, 2, 5)).is_err());
    check(&maps[0], &original);
    assert!(!board.can_undo());
    board.run(&mut maps, 0, Command::Resize(1, 3, 3)).unwrap();
    let mut packed = original.clone();
    packed.center = packed.center - p(0., original.step.y);
    for (from, to) in [(13, 4), (9, 0), (12, 3)] {
        packed.slots.swap(from, to);
    }
    packed.slots.truncate(9);
    packed.rows = 3;
    check(&maps[0], &packed);
    board.history(&mut maps, false).unwrap();
    check(&maps[0], &original);
    board.history(&mut maps, true).unwrap();
    check(&maps[0], &packed);
    board.run(&mut maps, 0, Command::Resize(1, 3, 100)).unwrap();
    assert_eq!(maps[0].grids[0].position(0), original.position(0));
    assert_eq!(&maps[0].grids[0].slots[..9], packed.slots.as_slice());
    board.history(&mut maps, false).unwrap();
    check(&maps[0], &packed);
}

#[test]
fn moving_pitch_and_order_have_independent_undo_and_redo() {
    for (cols, rows) in [(1, 1), (1, 5), (5, 1), (4, 6)] {
        let mut maps = [map(track(cols, rows), 0..cols * rows)];
        let mut board = Board::default();
        let delta = p(50.5, -47.);
        let mut snapshots = vec![maps[0].grids[0].clone()];
        let first = snapshots[0].position(0);
        for cmd in [
            Command::ShiftGrid(1, delta),
            Command::Spacing(1, p(320., 24.)),
            Command::Spacing(1, p(24., 320.)),
            Command::MoveStage(1, 0, cols - 1),
        ] {
            let stage = matches!(cmd, Command::MoveStage(..));
            board.run(&mut maps, 0, cmd).unwrap();
            let grid = &maps[0].grids[0];
            assert_eq!(grid.position(0), first + delta);
            assert_eq!(
                grid.position(cols * rows - 1),
                first
                    + delta
                    + p(
                        (cols - 1) as f32 * grid.step.x,
                        (rows - 1) as f32 * grid.step.y
                    )
            );
            check(&maps[0], grid);
            if cols > 1 || !stage {
                snapshots.push(grid.clone());
            }
        }
        for state in snapshots.iter().rev().skip(1) {
            board.history(&mut maps, false).unwrap();
            check(&maps[0], state);
        }
        assert!(!board.can_undo());
        for state in snapshots.iter().skip(1) {
            board.history(&mut maps, true).unwrap();
            check(&maps[0], state);
        }
    }
}

#[test]
fn same_stage_swaps_and_cross_stage_drops_do_not_displace_other_notes() {
    let mut grid = track(3, 4);
    for (i, name) in [
        (0, "lead"),
        (1, "keep"),
        (4, "keep2"),
        (7, "keep3"),
        (9, "last"),
    ] {
        grid.slots[i] = Some(name.into());
    }
    let before = grid.clone();
    assert!(!grid.place(&["lead".into(), "last".into()], 4));
    assert_eq!(grid, before);
    assert_eq!(
        grid.plan(&["lead".into()], 4),
        Some(vec![(10, "lead".into())])
    );
    assert!(grid.place(&["lead".into()], 4));
    assert_eq!(grid.slots[4].as_deref(), Some("keep2"));
    assert_eq!(grid.slots[10].as_deref(), Some("lead"));
    assert!(!grid.place(&["last".into()], 4));
    assert!(grid.place(&["lead".into()], 4));
    assert_eq!(grid.slots[4].as_deref(), Some("lead"));
    assert_eq!(grid.slots[10].as_deref(), Some("keep2"));
    // The existing target-stage occupant contributes only one reusable seat.
    assert!(!grid.place(&["last".into(), "keep2".into()], 7));
    assert_eq!(grid.slots[7].as_deref(), Some("keep3"));
    assert_eq!(grid.slots[10].as_deref(), Some("keep2"));
    assert_eq!(grid.slots[1].as_deref(), Some("keep"));
}

#[test]
fn multi_selection_keeps_offsets_or_uses_nearest_rows_only_in_target_stage() {
    let mut grid = track(3, 5);
    grid.slots[0] = Some("first".into());
    grid.slots[9] = Some("last".into());
    let both = ["first".into(), "last".into()];
    assert_eq!(
        grid.plan(&both, 1),
        Some(vec![(1, "first".into()), (10, "last".into())])
    );
    assert!(grid.place(&both, 1));
    grid.slots[2] = Some("other".into());
    assert_eq!(
        grid.plan(&["last".into(), "other".into()], 7),
        Some(vec![(7, "last".into()), (10, "other".into())])
    );
}

#[test]
fn grouped_notes_stay_together_outside_the_track() {
    let mut board = Board::default();
    let mut maps = [map(track(3, 3), [1, 4, 0, 3])];
    let before = maps[0].grids[0].clone();
    for n in &mut maps[0].scene.nodes[..2] {
        n.selected = true;
    }
    board.run(&mut maps, 0, Command::Group).unwrap();
    let grouped = maps[0].grids[0].clone();
    assert!(grouped.slots[1].is_none() && grouped.slots[4].is_none());
    let frame = maps[0].frames[0].clone();
    let positions: Vec<Pos> = maps[0].scene.nodes[..2].iter().map(|n| n.pos).collect();
    let drop = Command::Move {
        target: DropAt::Slot(1, 2),
        leader: None,
    };
    assert_eq!(board.run(&mut maps, 0, drop), Err(GROUP_GRID));
    board
        .run(&mut maps, 0, Command::MoveStage(1, 0, 2))
        .unwrap();
    for (n, at) in maps[0].scene.nodes.iter().zip(positions) {
        assert_eq!(n.pos, at);
    }
    assert_eq!(maps[0].frames, [frame]);
    board.history(&mut maps, false).unwrap();
    check(&maps[0], &grouped);
    board.history(&mut maps, false).unwrap();
    assert!(maps[0].frames.is_empty());
    check(&maps[0], &before);
}

#[test]
fn new_grid_does_not_collide_with_imported_ids() {
    let mut maps = [map(track(2, 1), [0, 1])];
    let old = maps[0].grids[0].clone();
    let mut board = Board::default();
    let id = board
        .run(
            &mut maps,
            0,
            Command::Grid {
                center: p(0., 0.),
                cols: 3,
                rows: 4,
            },
        )
        .unwrap()
        .grid
        .unwrap();
    assert_ne!(id, old.id);
    board
        .run(&mut maps, 0, Command::ShiftGrid(id, p(100., 50.)))
        .unwrap();
    check(&maps[0], &old);
}

#[test]
fn tight_steps_limit_only_the_display_radius_and_restore_on_release_or_undo() {
    let mut maps = [map(track(2, 2), [0, 1, 2, 3])];
    maps[0].scene.nodes[0].r = 35.;
    let mut board = Board::default();
    let radius = |map: &FolderMap| map.scene.radius(&map.scene.nodes[0]);
    let origin = maps[0].scene.nodes[0].pos;
    for pitch in [p(24., 320.), p(24., 24.), p(320., 24.)] {
        board.run(&mut maps, 0, Command::Spacing(1, pitch)).unwrap();
        let scene = &maps[0].scene;
        assert_eq!(radius(&maps[0]), 24. * 0.38);
        assert_eq!(scene.nodes[0].r, 35.);
        assert_eq!(scene.hit(scene.camera.screen(origin - p(18., 0.))), None);
        for (i, n) in scene.nodes.iter().enumerate() {
            assert_eq!(scene.hit(scene.camera.screen(n.pos)), Some(i));
        }
    }
    maps[0].scene.nodes[0].selected = true;
    board
        .run(
            &mut maps,
            0,
            Command::Move {
                target: DropAt::Free(p(-100., 0.)),
                leader: None,
            },
        )
        .unwrap();
    assert_eq!(radius(&maps[0]), 35.);
    board.history(&mut maps, false).unwrap();
    assert_eq!(radius(&maps[0]), 24. * 0.38);
    board.run(&mut maps, 0, Command::RemoveGrid(1)).unwrap();
    assert_eq!(radius(&maps[0]), 35.);
    board.history(&mut maps, false).unwrap();
    assert_eq!(radius(&maps[0]), 24. * 0.38);
    maps[0].scene.nodes[0].r = 30.;
    while board.can_undo() {
        board.history(&mut maps, false).unwrap();
    }
    assert_eq!(radius(&maps[0]), 30.);
    assert_eq!(maps[0].scene.nodes[0].pos, origin);
}
