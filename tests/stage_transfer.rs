use videron_map::{
    Node,
    board::{Board, Command, FULL_STAGE, FrameGroup, GROUP_GRID, stage_plan},
    folders::{self, FolderMap},
    grid::Grid,
    ink::{Ink, InkShape},
    p,
};

fn track(rows: usize) -> Grid {
    let mut grid = Grid::new(8, p(630., 50.), 3, rows);
    grid.stages = ["Идеи", "В работе", "Готово"].map(String::from).into();
    grid
}

fn add(map: &mut FolderMap, mut grid: Grid, occupied: &[(usize, &str)]) {
    for &(seat, id) in occupied {
        grid.slots[seat] = Some(id.into());
    }
    grid.align(&mut map.scene.nodes);
    map.grids.push(grid);
}

fn note<'a>(map: &'a FolderMap, id: &str) -> &'a Node {
    map.scene.nodes.iter().find(|n| n.id == id).unwrap()
}

fn send(ids: &[&str], page: usize, column: usize) -> Command {
    Command::SetStage {
        notes: ids.iter().map(|s| s.to_string()).collect(),
        page,
        grid: 8,
        column,
    }
}

#[test]
fn preview_reserves_matching_rows_before_free_notes_or_collisions() {
    let mut g = track(5);
    for (seat, id) in [(0, "collision"), (2, "keep"), (4, "moving"), (8, "same")] {
        g.slots[seat] = Some(id.into());
    }
    let ids = ["arrival", "collision", "moving", "same"].map(String::from);
    assert_eq!(
        stage_plan(&g, 2, &ids).unwrap(),
        [11, 14, 5, 8].into_iter().zip(ids).collect::<Vec<_>>()
    );
    assert!(
        stage_plan(
            &g,
            2,
            &[
                "new".into(),
                "another".into(),
                "more".into(),
                "extra".into()
            ]
        )
        .is_none()
    );
}

#[test]
fn invalid_plans_fail_without_indexing_bad_slots() {
    let mut g = track(2);
    let id = ["note".to_string()];
    assert!(stage_plan(&g, usize::MAX, &id).is_none());
    assert!(stage_plan(&g, 1, &[]).is_none());
    assert!(stage_plan(&g, 1, &[String::new()]).is_none());
    assert!(stage_plan(&g, 1, &["note".into(), "note".into()]).is_none());
    g.slots[0] = Some("note".into());
    g.slots[1] = Some("note".into());
    assert!(stage_plan(&g, 1, &id).is_none());
    g.slots.pop();
    assert!(stage_plan(&g, 1, &["new".into()]).is_none());
    g.cols = 0;
    assert!(stage_plan(&g, 0, &id).is_none());
    assert!(stage_plan(&Grid::new(1, p(0., 0.), 3, 2), 1, &id).is_none());
}

#[test]
fn same_page_uses_only_requested_ids_and_noop_keeps_redo() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let [incoming, changing, same, keep] = [
        "demo-loose-0",
        "demo-loose-1",
        "demo-loose-2",
        "demo-loose-3",
    ];
    add(
        &mut maps[0],
        Grid::new(5, p(-100., 5.), 1, 1),
        &[(0, incoming)],
    );
    add(
        &mut maps[0],
        track(4),
        &[(1, changing), (5, same), (11, keep)],
    );
    maps[0].scene.select_all(true);
    let original = maps[0].grids.clone();
    let result = board
        .run(&mut maps, 0, send(&[incoming, changing, same], 0, 2))
        .unwrap();
    assert_eq!((result.page, result.grid), (0, None));
    let g = &maps[0].grids[1];
    assert!(maps[0].grids[0].slots[0].is_none());
    assert!(g.slots[1].is_none());
    for (seat, id) in [(2, changing), (5, same), (8, incoming), (11, keep)] {
        assert_eq!(g.slots[seat].as_deref(), Some(id));
        let n = note(&maps[0], id);
        assert_eq!(n.pos, g.position(seat));
        assert_eq!(n.selected, id != keep);
    }
    let moved = maps[0].grids.clone();
    board
        .run(&mut maps, 0, send(&[changing, same], 0, 2))
        .unwrap();
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids, original);
    assert!(!board.can_undo());
    board.run(&mut maps, 0, send(&[same], 0, 2)).unwrap();
    assert!(board.can_redo());
    board.history(&mut maps, true).unwrap();
    assert_eq!(maps[0].grids, moved);
}

#[test]
fn across_folders_rebuilds_links_preserves_pin_and_undo_keeps_later_edits() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let [a, b] = ["demo-1-0", "demo-1-1"];
    add(&mut maps[2], track(2), &[(0, a), (3, b)]);
    add(&mut maps[1], track(3), &[(1, "demo-0-0")]);
    let original = maps[2].grids.clone();
    let original_links = maps[2].outgoing.clone();
    let markers = maps[0].markers.clone();
    let result = board.run(&mut maps, 2, send(&[b, a], 1, 1)).unwrap();
    assert_eq!((result.page, result.grid), (1, None));
    assert!(maps[2].grids[0].slots.iter().all(Option::is_none));
    let target = &maps[1];
    let g = &target.grids[0];
    for (seat, id) in [(4, b), (7, a)] {
        let n = note(target, id);
        assert!(n.selected);
        assert_eq!(n.group.as_deref(), Some(target.id.as_str()));
        assert_eq!(n.pos, g.position(seat));
        assert_eq!(g.slots[seat].as_deref(), Some(id));
    }
    assert!(note(target, a).pinned);
    assert!(target.scene.links.iter().any(|e| {
        let ids = [&target.scene.nodes[e.a].id, &target.scene.nodes[e.b].id];
        e.manual && ids.iter().any(|s| **s == a) && ids.iter().any(|s| **s == "demo-0-0")
    }));
    assert_eq!(maps[0].markers[0].count, markers[0].count + 2);
    assert_eq!(maps[0].markers[1].count, markers[1].count - 2);
    let moved = target.grids.clone();
    let edited = maps[1].scene.nodes.iter_mut().find(|n| n.id == a).unwrap();
    edited.title = "New title".into();
    edited.plain = "Later edit".into();
    assert_eq!(board.history(&mut maps, false).unwrap().page, 2);
    assert!(!board.can_undo());
    assert_eq!(maps[2].grids, original);
    assert_eq!(maps[2].outgoing, original_links);
    assert_eq!(maps[0].markers, markers);
    assert!(note(&maps[2], a).pinned);
    assert_eq!(note(&maps[2], a).title, "New title");
    assert_eq!(board.history(&mut maps, true).unwrap().page, 1);
    assert_eq!(maps[1].grids, moved);
    assert_eq!(note(&maps[1], a).plain, "Later edit");
}

#[test]
fn full_or_invalid_target_never_partially_commits() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let [a, b] = ["demo-loose-0", "demo-loose-1"];
    add(
        &mut maps[0],
        Grid::new(8, p(0., 0.), 2, 1),
        &[(0, a), (1, b)],
    );
    add(&mut maps[1], track(2), &[(2, "demo-0-0")]);
    let source = maps[0].grids.clone();
    let target = maps[1].grids.clone();
    assert_eq!(
        board.run(&mut maps, 0, send(&[a, b], 1, 2)).unwrap_err(),
        FULL_STAGE
    );
    for cmd in [
        send(&[a], 0, 1),
        send(&[], 1, 1),
        send(&[a, a], 1, 1),
        send(&[a, "unknown"], 1, 1),
        send(&[a], usize::MAX, 0),
        send(&[a], 1, 3),
    ] {
        assert!(board.run(&mut maps, 0, cmd).is_err());
    }
    assert!(!board.can_undo());
    assert_eq!(maps[0].grids, source);
    assert_eq!(maps[1].grids, target);
    assert_eq!(note(&maps[0], a).pos, source[0].position(0));
    assert_eq!(note(&maps[0], b).pos, source[0].position(1));
}

#[test]
fn rejects_partial_groups_and_mixed_ink_but_ignores_unrelated_selection() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let [a, b, c, d] = [
        "demo-loose-0",
        "demo-loose-1",
        "demo-loose-2",
        "demo-loose-3",
    ];
    add(&mut maps[1], track(4), &[]);
    maps[0].frames.push(FrameGroup {
        id: 91,
        members: vec![a.into(), b.into()],
        ink: vec![],
    });
    maps[0].ink.push(Ink {
        id: 92,
        origin: p(90., 0.),
        shape: InkShape::Text {
            text: "label".into(),
            size: 19.,
        },
        style: Default::default(),
    });
    maps[0].selected_ink.insert(92);
    maps[0]
        .scene
        .nodes
        .iter_mut()
        .find(|n| n.id == c)
        .unwrap()
        .selected = true;
    for ids in [&[a][..], &[a, b], &[c]] {
        assert_eq!(
            board.run(&mut maps, 0, send(ids, 1, 1)).unwrap_err(),
            GROUP_GRID
        );
    }
    assert!(!board.can_undo());
    board.run(&mut maps, 0, send(&[d], 1, 1)).unwrap();
    assert_eq!(maps[0].frames[0].members, [a, b]);
    assert_eq!(maps[0].ink[0].id, 92);
    assert!(maps[1].ink.is_empty());
    assert!(note(&maps[1], d).selected);
    board.history(&mut maps, false).unwrap();
    assert!(maps[0].selected_ink.contains(&92));
    assert!(note(&maps[0], c).selected);
}

#[test]
fn duplicate_assignments_and_detached_targets_are_not_silently_repaired() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let a = "demo-loose-0";
    add(&mut maps[0], track(2), &[(0, a)]);
    add(&mut maps[0], Grid::new(9, p(-530., 0.), 2, 1), &[(0, a)]);
    add(&mut maps[1], track(1), &[]);
    assert!(board.run(&mut maps, 0, send(&[a], 0, 1)).is_err());
    assert!(board.run(&mut maps, 0, send(&[a], 1, 1)).is_err());
    maps[0].grids.pop();
    maps[1].grids[0].slots[2] = Some(a.into());
    assert!(board.run(&mut maps, 0, send(&[a], 1, 1)).is_err());
    maps[1].grids[0].slots[2] = None;
    maps[1].grids.push(track(2));
    assert!(board.run(&mut maps, 0, send(&[a], 1, 1)).is_err());
    maps[1].grids.pop();
    maps[0].markers.retain(|m| m.target != 1);
    assert!(board.run(&mut maps, 0, send(&[a], 1, 1)).is_err());
    assert_eq!(maps[0].grids[0].slots[0].as_deref(), Some(a));
    assert!(!board.can_undo());
}

#[test]
fn stage_edit_then_transfer_undo_and_redo_each_cover_one_operation() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let a = "demo-loose-0";
    add(&mut maps[1], track(2), &[(1, "demo-0-0")]);
    let original = maps[1].grids.clone();
    board
        .run(&mut maps, 1, Command::InsertStage(8, 1, "Review".into()))
        .unwrap();
    let inserted = maps[1].grids.clone();
    board.run(&mut maps, 0, send(&[a], 1, 1)).unwrap();
    let moved = maps[1].grids.clone();
    assert_eq!(moved[0].slots[1].as_deref(), Some(a));
    assert_eq!(moved[0].slots[2].as_deref(), Some("demo-0-0"));
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[1].grids, inserted);
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[1].grids, original);
    assert!(!board.can_undo());
    board.history(&mut maps, true).unwrap();
    board.history(&mut maps, true).unwrap();
    assert_eq!(maps[1].grids, moved);
    assert_eq!(note(&maps[1], a).pos, moved[0].position(1));
}
