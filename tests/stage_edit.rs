use videron_map::{
    Scene,
    board::{Board, Command, grid_name, stage_name},
    folders::FolderMap,
    grid::Grid,
    p,
};

fn map(cols: usize, rows: usize, slots: impl IntoIterator<Item = usize>) -> [FolderMap; 1] {
    let mut grid = Grid::new(1, p(21., -34.), cols, rows);
    grid.stages = vec!["Этап".to_string(); cols];
    let slots: Vec<_> = slots.into_iter().collect();
    let mut scene = Scene::stress(slots.len());
    for (node, slot) in scene.nodes.iter().zip(slots) {
        grid.slots[slot] = Some(node.id.clone());
    }
    grid.align(&mut scene.nodes);
    [FolderMap {
        scene,
        grids: vec![grid],
        ..Default::default()
    }]
}

fn check(map: &FolderMap, slots: &[Option<usize>]) {
    let g = &map.grids[0];
    assert_eq!(map.scene.nodes.len(), slots.len());
    assert_eq!(
        g.slots.iter().flatten().count(),
        slots.iter().flatten().count()
    );
    for (node, &slot) in map.scene.nodes.iter().zip(slots) {
        if let Some(i) = slot {
            assert_eq!(g.slots[i].as_ref(), Some(&node.id));
            assert_eq!(node.pos, g.position(i));
        } else {
            assert!(!g.slots.iter().flatten().any(|id| id == &node.id));
        }
    }
}

fn seated(map: &FolderMap, slots: &[usize]) {
    check(map, &slots.iter().copied().map(Some).collect::<Vec<_>>());
}

#[test]
fn create_and_rename_track_and_repeated_stage_names_undo_one_command_at_a_time() {
    let mut maps = map(1, 1, [0]);
    let mut board = Board::default();
    let center = maps[0].grids[0].center;
    let cmd = Command::Track {
        center,
        title: "   ".into(),
        stages: vec![" Этап ".into(), "Этап".into()],
        rows: 3,
    };
    let id = board.run(&mut maps, 0, cmd).unwrap().grid.unwrap();
    let new = maps[0].grids[1].clone();
    assert_ne!(id, 1);
    assert_ne!(new.center, center);
    assert!(new.title.is_empty());
    assert_eq!(new.stages, ["Этап", "Этап"]);
    assert_eq!(new.step, p(144., 104.));
    assert_eq!(new.slots, vec![None; 6]);
    board
        .run(&mut maps, 0, Command::RenameGrid(id, " Релиз ".into()))
        .unwrap();
    board
        .run(&mut maps, 0, Command::RenameStage(id, 1, " Готово ".into()))
        .unwrap();
    assert_eq!(maps[0].grids[1].stages, ["Этап", "Готово"]);

    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids[1].stages, ["Этап", "Этап"]);
    assert_eq!(maps[0].grids[1].title, "Релиз");
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids[1], new);
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids.len(), 1);
    assert!(!board.can_undo());
    for _ in 0..3 {
        assert_eq!(board.history(&mut maps, true).unwrap().grid, Some(id));
    }
    assert_eq!(maps[0].grids[1].title, "Релиз");
    assert_eq!(maps[0].grids[1].stages, ["Этап", "Готово"]);

    // History of the preceding creation must remain available, even
    // when the camera (and thus the new track origin) is fractional.
    let mut maps = [FolderMap::default()];
    let mut board = Board::default();
    let cmd = Command::Track {
        center: p(13.14, -4.126),
        title: String::new(),
        stages: vec!["A".into(), "B".into()],
        rows: 3,
    };
    let id = board.run(&mut maps, 0, cmd).unwrap().grid.unwrap();
    let before = maps[0].grids[0].clone();
    board
        .run(&mut maps, 0, Command::InsertStage(id, 0, "Start".into()))
        .unwrap();
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids[0], before);
    board.history(&mut maps, false).unwrap();
    assert!(maps[0].grids.is_empty());
}

#[test]
fn invalid_or_unchanged_names_and_dimensions_do_not_pollute_history() {
    assert_eq!(grid_name("  "), Ok(String::new()));
    assert!(stage_name("  ").is_err());
    assert!(stage_name("а\nб").is_err());
    assert!(stage_name(&"🚀".repeat(40)).is_ok());
    assert!(stage_name(&"🚀".repeat(41)).is_err());
    let mut maps = map(2, 2, [0, 3]);
    let mut board = Board::default();
    let initial = maps[0].grids.clone();
    let track = |names: Vec<String>, rows| Command::Track {
        center: p(0., 0.),
        title: "".into(),
        stages: names,
        rows,
    };
    for command in [
        track(vec![], 1),
        track(vec!["Этап".into(); 101], 1),
        track(vec!["Этап".into(); 2], 0),
        track(vec!["Этап".into(); 2], 101),
        track(vec!["Этап".into(), " ".into()], 2),
        Command::InsertStage(1, 3, "Вне".into()),
        Command::InsertStage(1, 0, " ".into()),
        Command::RenameStage(1, 2, "Вне".into()),
        Command::RenameStage(1, 1, "".into()),
        Command::RenameGrid(1, "a".repeat(81)),
        Command::DeleteStage(1, 2, Some(0)),
        Command::DeleteStage(1, 1, Some(1)),
        Command::DeleteStage(1, 0, Some(2)),
    ] {
        assert!(board.run(&mut maps, 0, command).is_err());
        assert_eq!(maps[0].grids, initial);
        assert!(!board.can_undo());
    }
    board
        .run(&mut maps, 0, Command::RenameStage(1, 0, "А".into()))
        .unwrap();
    board.history(&mut maps, false).unwrap();
    board
        .run(&mut maps, 0, Command::RenameStage(1, 0, "  Этап ".into()))
        .unwrap();
    board
        .run(&mut maps, 0, Command::RenameGrid(1, " ".into()))
        .unwrap();
    assert!(!board.can_undo());
    assert!(board.can_redo());
    assert_eq!(maps[0].grids, initial);
}

#[test]
fn insert_at_both_ends_and_between_duplicate_labels_preserves_all_rows() {
    for gap in 0..=4 {
        let mut maps = map(4, 4, 0..16);
        let mut board = Board::default();
        let initial = maps[0].grids[0].clone();
        board
            .run(&mut maps, 0, Command::InsertStage(1, gap, " Этап ".into()))
            .unwrap();
        let inserted = maps[0].grids[0].clone();
        assert_eq!(inserted.stage_count(gap), 0);
        assert_eq!(inserted.position(0), initial.position(0));
        let slots: Vec<_> = (0..16)
            .map(|s| s / 4 * 5 + s % 4 + usize::from(s % 4 >= gap))
            .collect();
        seated(&maps[0], &slots);
        board.history(&mut maps, false).unwrap();
        assert_eq!(maps[0].grids[0], initial);
        board.history(&mut maps, true).unwrap();
        assert_eq!(maps[0].grids[0], inserted);
        seated(&maps[0], &slots);
        board
            .run(&mut maps, 0, Command::DeleteStage(1, gap, None))
            .unwrap();
        assert_eq!(maps[0].grids[0], initial);
    }
}

#[test]
fn merge_reserves_matching_rows_then_fills_gaps_and_grows_once() {
    let original_slots = [0, 4, 12, 2, 10, 1, 15];
    let mut maps = map(4, 4, original_slots);
    let mut board = Board::default();
    let before = maps[0].grids[0].clone();
    assert_eq!(before.stage_count(0), 3);
    assert_eq!(before.stage_count(4), 0);
    assert_eq!(before.rows_after_merge(0, 2), 5);
    let links = maps[0].scene.links.clone();
    board
        .run(&mut maps, 0, Command::DeleteStage(1, 0, Some(2)))
        .unwrap();
    assert_eq!(maps[0].grids[0].position(0), before.position(0));
    assert_eq!(maps[0].grids[0].rows, 5);
    seated(&maps[0], &[13, 4, 10, 1, 7, 0, 11]);
    maps[0].scene.nodes[0].plain = "Дописано".into();
    board
        .run(&mut maps, 0, Command::MoveStage(1, 2, 1))
        .unwrap();
    board.history(&mut maps, false).unwrap();
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids[0], before);
    assert!(!board.can_undo());
    seated(&maps[0], &original_slots);
    board.history(&mut maps, true).unwrap();
    seated(&maps[0], &[13, 4, 10, 1, 7, 0, 11]);
    assert_eq!(maps[0].scene.nodes[0].plain, "Дописано");
    assert_eq!(maps[0].scene.links, links);
}

#[test]
fn merge_left_uses_free_rows_before_growing_and_rejects_last_stage() {
    let mut maps = map(2, 4, [0, 1, 5]);
    let mut board = Board::default();
    board
        .run(&mut maps, 0, Command::DeleteStage(1, 1, Some(0)))
        .unwrap();
    assert_eq!(maps[0].grids[0].rows, 4);
    seated(&maps[0], &[0, 1, 2]);
    assert!(
        board
            .run(&mut maps, 0, Command::DeleteStage(1, 0, None))
            .is_err()
    );
    board.history(&mut maps, false).unwrap();
    seated(&maps[0], &[0, 1, 5]);
}

#[test]
fn release_preserves_order_spacing_and_links_outside_neighbouring_grid() {
    let mut maps = map(4, 4, [2, 10, 5]);
    maps[0].grids[0].step = p(24., 24.);
    maps[0].grids[0].align(&mut maps[0].scene.nodes);
    let neighbour = Grid::new(2, p(200., 0.), 3, 5);
    maps[0].grids.push(neighbour);
    maps[0].scene.nodes[0].pinned = true;
    let mut board = Board::default();
    let links = maps[0].scene.links.clone();
    board
        .run(&mut maps, 0, Command::DeleteStage(1, 2, None))
        .unwrap();
    check(&maps[0], &[None, None, Some(4)]);
    let a = maps[0].scene.nodes[0].pos;
    let b = maps[0].scene.nodes[1].pos;
    assert!(a.x > 200. + 3. * 48. + 82.);
    assert_eq!(b, a + p(0., 328.));
    maps[0].scene.nodes[1].pos.x += 9.;
    maps[0].grids[0].center = p(340., -25.);
    let first = maps[0].grids[0].position(0);
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids[0].position(0), first);
    seated(&maps[0], &[2, 10, 5]);
    assert!(maps[0].scene.nodes[0].pinned);
    assert_eq!(maps[0].scene.links, links);
    board.history(&mut maps, true).unwrap();
    check(&maps[0], &[None, None, Some(4)]);
}

#[test]
fn capacity_limits_are_atomic_but_map_release_is_always_available() {
    let mut maps = map(2, 100, [0].into_iter().chain((1..200).step_by(2)));
    let mut board = Board::default();
    let original = maps[0].grids[0].clone();
    assert_eq!(original.rows_after_merge(0, 1), 101);
    assert!(
        board
            .run(&mut maps, 0, Command::DeleteStage(1, 0, Some(1)))
            .is_err()
    );
    assert_eq!(maps[0].grids[0], original);
    assert!(!board.can_undo());
    board
        .run(&mut maps, 0, Command::DeleteStage(1, 0, None))
        .unwrap();
    assert_eq!(maps[0].grids[0].stage_count(0), 100);
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids[0], original);

    let mut maps = map(100, 100, 0..10_000);
    let original = maps[0].grids[0].clone();
    assert!(
        board
            .run(&mut maps, 0, Command::InsertStage(1, 49, "Лишний".into()))
            .is_err()
    );
    assert_eq!(maps[0].grids[0], original);
    assert!(!board.can_undo());
}

fn late_note(map: &mut FolderMap, slot: usize) {
    let mut note = Scene::stress(1).nodes.pop().unwrap();
    note.id = "late".into();
    note.title = "Новая заметка".into();
    note.pinned = true;
    let g = &mut map.grids[0];
    assert_eq!(g.slots[slot].replace(note.id.clone()), None);
    note.pos = g.position(slot);
    map.scene.nodes.push(note);
}

#[test]
fn undo_insertion_releases_later_note_and_redo_restores_it() {
    let mut maps = map(2, 2, 0..4);
    let mut board = Board::default();
    board
        .run(&mut maps, 0, Command::DeleteStage(1, 1, Some(0)))
        .unwrap();
    board
        .run(&mut maps, 0, Command::InsertStage(1, 1, "Later".into()))
        .unwrap();
    late_note(&mut maps[0], 7);
    board.history(&mut maps, false).unwrap();
    check(&maps[0], &[Some(0), Some(2), Some(1), Some(3), None]);
    assert!(maps[0].scene.nodes[4].pinned);
    board.history(&mut maps, false).unwrap();
    check(&maps[0], &[Some(0), Some(1), Some(2), Some(3), None]);
    for _ in 0..2 {
        board.history(&mut maps, true).unwrap();
    }
    seated(&maps[0], &[0, 4, 2, 6, 7]);
    assert_eq!(maps[0].scene.nodes[4].title, "Новая заметка");
}

#[test]
fn undo_deletion_uses_current_origin_and_keeps_newly_occupied_last_row() {
    let mut maps = map(3, 2, 0..6);
    let mut board = Board::default();
    board
        .run(&mut maps, 0, Command::DeleteStage(1, 0, Some(1)))
        .unwrap();
    late_note(&mut maps[0], 7);
    maps[0].grids[0].center = p(-100., -200.);
    let origin = maps[0].grids[0].position(0);
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids[0].position(0), origin);
    assert_eq!(maps[0].grids[0].rows, 4);
    seated(&maps[0], &[0, 1, 2, 3, 4, 5, 11]);
}

#[test]
fn changed_recipient_rejects_entire_undo() {
    let mut maps = map(3, 3, 0..6);
    let mut board = Board::default();
    board
        .run(&mut maps, 0, Command::DeleteStage(1, 0, Some(1)))
        .unwrap();
    maps[0].grids[0].slots.swap(4, 6);
    let before = maps[0].grids.clone();
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(maps[0].grids, before);
}
