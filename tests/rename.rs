use videron_map::{
    board::{Board, Command, DropAt, folder_name, parent},
    folders::{self, FolderMap},
    ink::{Ink, InkShape},
    p,
};

fn title(maps: &[FolderMap], target: usize, expected: &str) {
    let owner = parent(maps, target).unwrap();
    let tile = maps[owner]
        .markers
        .iter()
        .find(|tile| tile.target == target)
        .unwrap();
    assert_eq!(tile.title, expected);
    assert_eq!(maps[target].title, expected);
}

fn move_folder(child: usize, dest: usize) -> Command {
    Command::MoveFolder(child, DropAt::Folder(dest))
}

fn move_selection(dest: usize) -> Command {
    Command::Move {
        target: DropAt::Folder(dest),
        leader: None,
    }
}

#[test]
fn folder_names_are_single_line_and_limited_by_characters_not_bytes() {
    let valid = "Я🍵".repeat(40);
    assert_eq!(folder_name(&format!("  {valid}  ")).unwrap(), valid);
    assert!(folder_name(&(valid + "!")).is_err());
    for name in [
        "",
        "  ",
        "План\n",
        "А\rБ",
        "\u{2028}План",
        "а\u{2029}б",
        "а\0б",
    ] {
        assert!(folder_name(name).is_err());
    }
}

#[test]
fn rename_in_parent_or_folder_is_one_step_and_leaves_other_changes_alone() {
    for src in [0, 2] {
        let mut maps = folders::demo();
        let mut board = Board::demo();
        let old = maps[2].title.clone();
        let result = board
            .run(&mut maps, src, Command::Rename(2, "  Идеи  ".into()))
            .unwrap();
        assert_eq!(result.page, src);
        title(&maps, 2, "Идеи");
        maps[2].scene.nodes[0].title = "Правка".into();
        maps[2].scene.nodes[0].selected = true;
        maps[2].scene.nodes[0].pos.x = 771.;
        maps[0].markers[1].pos.y = -700.;
        assert_eq!(board.history(&mut maps, false).unwrap().page, src);
        title(&maps, 2, &old);
        assert!(!board.can_undo());
        board.run(&mut maps, src, Command::Rename(2, old)).unwrap();
        assert!(board.can_redo());
        assert_eq!(board.history(&mut maps, true).unwrap().page, src);
        title(&maps, 2, "Идеи");
        assert!(maps[2].scene.nodes[0].selected);
        assert_eq!(maps[2].scene.nodes[0].title, "Правка");
        assert_eq!(maps[2].scene.nodes[0].pos.x, 771.);
        assert_eq!(maps[0].markers[1].pos.y, -700.);
    }
}

#[test]
fn invalid_or_stale_renames_do_not_modify_either_side() {
    for change in 0..4 {
        let mut maps = folders::demo();
        let mut board = Board::demo();
        for (src, child, name) in [
            (0, 0, "Root"),
            (1, 2, "Neighbour"),
            (0, 1, " "),
            (0, 77, "Unknown"),
        ] {
            assert!(
                board
                    .run(&mut maps, src, Command::Rename(child, name.into()))
                    .is_err()
            );
        }
        assert!(!board.can_undo());
        board
            .run(&mut maps, 0, Command::Rename(1, "Local".into()))
            .unwrap();
        match change {
            0 => maps[1].title = "Remote".into(),
            1 => maps[0].markers[0].title = "Remote".into(),
            2 => maps[1].id = "replacement".into(),
            _ => {
                let tile = maps[0].markers.remove(0);
                maps[2].markers.push(tile);
            }
        }
        let current = maps[1].title.clone();
        let tiles: Vec<_> = maps.iter().map(|map| map.markers.clone()).collect();
        assert!(board.history(&mut maps, false).is_err());
        assert_eq!(maps[1].title, current);
        for (map, before) in maps.iter().zip(tiles) {
            assert_eq!(map.markers, before);
        }
    }
}

#[test]
fn undoing_a_move_keeps_newer_names_in_both_branches() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    board.run(&mut maps, 0, move_folder(1, 2)).unwrap();
    let mut elsewhere = Board::demo();
    elsewhere
        .run(&mut maps, 2, Command::Rename(1, "Новые идеи".into()))
        .unwrap();
    elsewhere
        .run(&mut maps, 0, Command::Rename(3, "Задачи".into()))
        .unwrap();
    for redo in [false, true] {
        board.history(&mut maps, redo).unwrap();
        assert_eq!(parent(&maps, 1), Some(if redo { 2 } else { 0 }));
        title(&maps, 1, "Новые идеи");
        title(&maps, 3, "Задачи");
    }
}

#[test]
fn create_rename_move_and_unpack_replay_in_both_directions() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let i = maps.len();
    maps.push(FolderMap {
        id: "fourth".into(),
        title: "Черновик".into(),
        ..Default::default()
    });
    board
        .run(&mut maps, 2, Command::Folder(i, p(0., 0.)))
        .unwrap();
    board
        .run(&mut maps, i, Command::Rename(i, "Записи".into()))
        .unwrap();
    board.run(&mut maps, 2, move_folder(i, 0)).unwrap();
    board.run(&mut maps, 0, Command::Unpack(i)).unwrap();
    assert_eq!(parent(&maps, i), None);
    for cmd in [
        Command::Rename(i, "Пропало".into()),
        move_selection(i),
        move_folder(1, i),
    ] {
        maps[0].scene.nodes[0].selected = true;
        assert!(board.run(&mut maps, 0, cmd).is_err());
    }
    for (redo, owner, name) in [
        (false, 0, "Записи"),
        (false, 2, "Записи"),
        (false, 2, "Черновик"),
    ] {
        board.history(&mut maps, redo).unwrap();
        assert_eq!(parent(&maps, i), Some(owner));
        title(&maps, i, name);
    }
    board.history(&mut maps, false).unwrap();
    assert_eq!(parent(&maps, i), None);
    assert!(!board.can_undo());
    for (owner, name) in [(2, "Черновик"), (2, "Записи"), (0, "Записи")] {
        board.history(&mut maps, true).unwrap();
        assert_eq!(parent(&maps, i), Some(owner));
        title(&maps, i, name);
    }
    board.history(&mut maps, true).unwrap();
    assert_eq!(parent(&maps, i), None);
}

#[test]
fn mixed_group_can_skip_levels_and_move_to_a_sibling_branch() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    board.run(&mut maps, 0, move_folder(1, 2)).unwrap();
    let label = Ink {
        id: 0,
        origin: p(10., 20.),
        shape: InkShape::Text {
            text: "Сегодня".into(),
            size: 22.,
        },
        style: Default::default(),
    };
    board.run(&mut maps, 1, Command::Draw(label)).unwrap();
    let note = maps[1].scene.nodes[0].id.clone();
    maps[1].scene.nodes[0].selected = true;
    board.run(&mut maps, 1, Command::Group).unwrap();
    let group = maps[1].frames[0].clone();
    let offset = maps[1].ink[0].origin - maps[1].scene.nodes[0].pos;
    let check = |maps: &[FolderMap], page: usize| {
        let node = maps[page]
            .scene
            .nodes
            .iter()
            .find(|n| n.id == note)
            .unwrap();
        assert_eq!(maps[page].frames[0], group);
        assert_eq!(maps[page].ink[0].id, group.ink[0]);
        assert!((maps[page].ink[0].origin - node.pos - offset).norm2() < 1e-5);
        assert_eq!(maps.iter().map(|m| m.ink.len()).sum::<usize>(), 1);
    };
    for (src, dst) in [(1, 0), (0, 1), (1, 3)] {
        assert_eq!(
            board.run(&mut maps, src, move_selection(dst)).unwrap().page,
            dst
        );
        check(&maps, dst);
    }
    for page in [1, 0, 1] {
        assert_eq!(board.history(&mut maps, false).unwrap().page, page);
        check(&maps, page);
    }
}

#[test]
fn moving_into_a_detached_branch_or_creating_a_cycle_on_undo_is_rejected() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    board.run(&mut maps, 0, move_folder(3, 1)).unwrap();
    let branch = maps[0].markers.remove(0);
    maps[0].scene.nodes[0].selected = true;
    assert!(board.run(&mut maps, 0, move_selection(3)).is_err());
    assert!(board.run(&mut maps, 0, move_folder(2, 3)).is_err());
    assert!(
        board
            .run(&mut maps, 1, Command::Rename(3, "Invalid".into()))
            .is_err()
    );
    maps[0].markers.insert(0, branch);
    board.run(&mut maps, 1, move_folder(3, 2)).unwrap();
    Board::demo().run(&mut maps, 0, move_folder(1, 3)).unwrap();
    // Putting 3 under 1 again would now create 3 -> 1 -> 3.
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(parent(&maps, 3), Some(2));
    assert_eq!(parent(&maps, 1), Some(3));
}
