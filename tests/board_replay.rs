use videron_map::{
    Scene,
    board::{Board, Command},
    folders::FolderMap,
    grid::Grid,
    ink::{Ink, InkShape},
    p,
};

fn grid_map(cols: usize, seats: &[usize]) -> [FolderMap; 1] {
    let mut scene = Scene::stress(seats.len());
    let mut grid = Grid::new(1, p(120., 60.), cols, 2);
    for (node, &i) in scene.nodes.iter().zip(seats) {
        grid.slots[i] = Some(node.id.clone());
    }
    grid.align(&mut scene.nodes);
    [FolderMap {
        scene,
        grids: vec![grid],
        ..Default::default()
    }]
}

fn add_note(map: &mut FolderMap, seat: usize, id: &str) {
    let mut node = map.scene.nodes[0].clone();
    node.id = id.into();
    node.pos = map.grids[0].position(seat);
    assert!(map.grids[0].slots[seat].replace(id.into()).is_none());
    map.scene.nodes.push(node);
}

#[test]
fn undo_shrink_restores_clipped_notes_at_the_live_origin_and_keeps_arrivals() {
    let mut maps = grid_map(3, &[0, 5]);
    let mut board = Board::default();
    let clipped = maps[0].scene.nodes[1].id.clone();
    board.run(&mut maps, 0, Command::Resize(1, 2, 2)).unwrap();
    let map = &mut maps[0];
    map.grids[0].center = p(800., 400.);
    map.grids[0].align(&mut map.scene.nodes);
    let origin = map.grids[0].position(0);
    add_note(map, 3, "new");
    let live = map.grids[0].clone();
    board.history(&mut maps, false).unwrap();
    let restored = &maps[0].grids[0];
    assert_eq!(restored.position(0), origin);
    assert_eq!(restored.slots[5].as_ref(), Some(&clipped));
    assert_eq!(restored.slots[4].as_deref(), Some("new"));
    assert_eq!(maps[0].scene.nodes[2].pos, restored.position(4));
    board.history(&mut maps, true).unwrap();
    assert_eq!(maps[0].grids[0], live);
}

#[test]
fn undo_growth_reseats_a_new_arrival_and_redo_preserves_its_address() {
    let mut maps = grid_map(2, &[0]);
    let mut board = Board::default();
    board.run(&mut maps, 0, Command::Resize(1, 3, 2)).unwrap();
    add_note(&mut maps[0], 5, "new");
    let live = maps[0].grids[0].clone();
    board.history(&mut maps, false).unwrap();
    let grid = &maps[0].grids[0];
    assert_eq!(grid.slots[1].as_deref(), Some("new"));
    assert_eq!(maps[0].scene.nodes[1].pos, grid.position(1));
    board.history(&mut maps, true).unwrap();
    assert_eq!(maps[0].grids[0], live);
}

#[test]
fn no_partial_resize_when_later_arrivals_need_more_room() {
    let mut maps = grid_map(1, &[0, 1]);
    let mut board = Board::default();
    board.run(&mut maps, 0, Command::Resize(1, 2, 2)).unwrap();
    add_note(&mut maps[0], 3, "new");
    let live = maps[0].grids[0].clone();
    assert!(board.history(&mut maps, false).is_err());
    assert!(board.undo_conflict().is_some());
    assert_eq!(maps[0].grids[0], live);
    assert_eq!(maps[0].scene.nodes[2].pos, live.position(3));
    assert_eq!(board.revision(), 1);
}

#[test]
fn undo_grid_presentation_preserves_live_contents_and_other_grid_edits() {
    let mut maps = grid_map(2, &[0]);
    let mut board = Board::default();
    let old = maps[0].grids[0].step;
    board
        .run(&mut maps, 0, Command::RenameGrid(1, "New".into()))
        .unwrap();
    board
        .run(&mut maps, 0, Command::Spacing(1, p(40., 70.)))
        .unwrap();
    add_note(&mut maps[0], 3, "new");
    maps[0].grids.push(Grid::new(2, p(1000., 0.), 2, 2));
    let live = maps[0].grids.clone();
    board.history(&mut maps, false).unwrap();
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids[0].title, "");
    assert_eq!(maps[0].grids[0].step, old);
    assert_eq!(maps[0].grids[0].slots[3].as_deref(), Some("new"));
    assert_eq!(maps[0].grids[1], live[1]);
    board.history(&mut maps, true).unwrap();
    board.history(&mut maps, true).unwrap();
    assert_eq!(maps[0].grids, live);
}

fn stroke(id: u64) -> Ink {
    Ink {
        id,
        origin: p(id as f32 * 80., 0.),
        shape: InkShape::Rect(p(40., 40.)),
        style: Default::default(),
    }
}

#[test]
fn undo_ink_delete_restores_runs_relative_to_live_neighbours() {
    let mut maps = [FolderMap::default()];
    let mut board = Board::default();
    maps[0].ink = (1..=6).map(stroke).collect();
    maps[0].selected_ink.extend([2, 3, 5]);
    board.run(&mut maps, 0, Command::DeleteInk).unwrap();
    maps[0].ink = [1, 7, 4, 8].map(stroke).to_vec();
    maps[0].ink[2].style.glow = true;
    let live = maps[0].ink.clone();
    board.history(&mut maps, false).unwrap();
    let ids: Vec<_> = maps[0].ink.iter().map(|item| item.id).collect();
    assert_eq!(ids, [1, 7, 2, 3, 4, 5, 8]);
    assert!(maps[0].ink[4].style.glow);
    board.history(&mut maps, true).unwrap();
    assert_eq!(maps[0].ink, live);
}

#[test]
fn reused_ink_id_rejects_the_whole_restore_and_allows_retry() {
    let mut maps = [FolderMap::default(), FolderMap::default()];
    let mut board = Board::default();
    maps[0].ink = (1..=3).map(stroke).collect();
    maps[0].selected_ink.extend([1, 3]);
    board.run(&mut maps, 0, Command::DeleteInk).unwrap();
    maps[1].ink.push(stroke(3));
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(maps[0].ink, [stroke(2)]);
    assert_eq!(maps[1].ink, [stroke(3)]);
    maps[1].ink.clear();
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].ink, [stroke(1), stroke(2), stroke(3)]);
}
