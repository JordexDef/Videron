//! Workspace-level regression tests. Snapshots exercise both ends of a
//! transfer, including structural state that cannot be observed by looking
//! only at the selected notes or the currently visible page.
use videron_map::{
    Edge, Node, Pos,
    board::{Board, Command, DropAt, FrameGroup, parent},
    folders::{self, CrossLink, FolderMap, Marker},
    grid::Grid,
    p,
};

#[derive(Debug, PartialEq)]
struct Layout {
    nodes: Vec<(String, Pos, bool, Option<String>)>,
    frames: Vec<FrameGroup>,
    markers: Vec<Marker>,
    grids: Vec<Grid>,
    links: Vec<Edge>,
    tags: Vec<Vec<usize>>,
    outgoing: Vec<CrossLink>,
}

fn read(maps: &[FolderMap]) -> Vec<Layout> {
    maps.iter()
        .map(|m| Layout {
            nodes: m
                .scene
                .nodes
                .iter()
                .map(|n| (n.id.clone(), n.pos, n.pinned, n.group.clone()))
                .collect(),
            frames: m.frames.clone(),
            markers: m.markers.clone(),
            grids: m.grids.clone(),
            links: m.scene.links.clone(),
            tags: m.scene.tag_sets.clone(),
            outgoing: m.outgoing.clone(),
        })
        .collect()
}

fn select(map: &mut FolderMap, ids: &[&str]) {
    for node in &mut map.scene.nodes {
        node.selected = ids.contains(&node.id.as_str());
    }
    assert_eq!(map.scene.count(), ids.len());
}

fn note<'a>(map: &'a FolderMap, id: &str) -> &'a Node {
    map.scene.nodes.iter().find(|n| n.id == id).unwrap()
}

fn movement(target: DropAt, leader: &str) -> Command {
    Command::Move {
        target,
        leader: Some(leader.into()),
    }
}

fn add_grid(board: &mut Board, maps: &mut [FolderMap], page: usize) -> u64 {
    board
        .run(
            maps,
            page,
            Command::Grid {
                center: p(560., 90.),
                cols: 3,
                rows: 2,
            },
        )
        .unwrap()
        .grid
        .unwrap()
}

fn add_child(board: &mut Board, maps: &mut Vec<FolderMap>, page: usize) -> usize {
    let child = maps.len();
    maps.push(FolderMap {
        id: format!("test-{child}"),
        title: format!("Folder {child}"),
        ..Default::default()
    });
    board
        .run(maps, page, Command::Folder(child, p(-520., 144.)))
        .unwrap();
    child
}

#[test]
fn frame_goes_into_a_folder_and_back_one_history_step_per_drop() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let initial = read(&maps);
    let ids = ["demo-loose-0", "demo-loose-1", "demo-loose-2"];
    select(&mut maps[0], &ids);
    board.run(&mut maps, 0, Command::Group).unwrap();
    let grouped = read(&maps);
    let frame = maps[0].frames[0].clone();
    assert_eq!(frame.members, ids);
    let before = ids.map(|id| note(&maps[0], id).pos);
    // Catching one member of a frame should pick up the whole group.
    select(&mut maps[0], &ids[1..2]);
    let drop = board
        .run(&mut maps, 0, movement(DropAt::Folder(2), ids[1]))
        .unwrap();
    assert_eq!(drop.page, 2);
    assert!(maps[0].frames.is_empty());
    assert_eq!(maps[0].scene.nodes.len(), 1);
    assert_eq!(maps[0].markers[1].count, 10);
    assert_eq!(maps[2].frames, [frame.clone()]);
    let delta = note(&maps[2], ids[0]).pos - before[0];
    for (id, original) in ids.into_iter().zip(before) {
        let n = note(&maps[2], id);
        assert!(n.selected);
        assert_eq!(n.group.as_deref(), Some("research"));
        assert!((n.pos - original - delta).norm2() < 1e-6);
    }
    let inside = read(&maps);
    select(&mut maps[2], &ids[0..1]);
    let returned = board
        .run(&mut maps, 2, movement(DropAt::Folder(0), ids[0]))
        .unwrap();
    assert_eq!(returned.page, 0);
    assert_eq!(maps[0].frames, [frame]);
    assert!(maps[2].frames.is_empty());
    let back = read(&maps);

    // Selection and camera changes on another map do not create an undo step.
    maps[0].scene.select_all(false);
    maps[1].scene.camera.center = p(125., -30.);
    let edited = maps[0]
        .scene
        .nodes
        .iter_mut()
        .find(|n| n.id == ids[1])
        .unwrap();
    edited.title = "New title".into();
    edited.plain = "A more recent edit".into();
    edited.r += 12.; // Largest layout change derived from text is the note radius.
    let radius = edited.r;
    assert_eq!(board.history(&mut maps, false).unwrap().page, 2);
    assert_eq!(read(&maps), inside);
    assert_eq!(note(&maps[2], ids[1]).plain, "A more recent edit");
    assert_eq!(board.history(&mut maps, false).unwrap().page, 0);
    assert_eq!(read(&maps), grouped);
    assert_eq!(note(&maps[0], ids[1]).title, "New title");
    assert_eq!(note(&maps[0], ids[1]).r, radius);
    assert_eq!(board.history(&mut maps, true).unwrap().page, 2);
    assert_eq!(read(&maps), inside);
    assert_eq!(board.history(&mut maps, true).unwrap().page, 0);
    assert_eq!(read(&maps), back);
    assert_eq!(note(&maps[0], ids[1]).plain, "A more recent edit");
    assert_eq!(maps[1].scene.camera.center, p(125., -30.));
    for _ in 0..3 {
        board.history(&mut maps, false).unwrap();
    }
    assert_eq!(read(&maps), initial);
    assert!(!board.can_undo());
}

#[test]
fn frame_from_a_child_preserves_pins_and_cross_links() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let ids = ["demo-1-0", "demo-1-1"];
    select(&mut maps[2], &ids);
    board.run(&mut maps, 2, Command::Group).unwrap();
    let grouped = read(&maps);
    board
        .run(&mut maps, 2, movement(DropAt::Folder(0), ids[0]))
        .unwrap();
    assert_eq!(maps[0].frames[0].members, ids);
    assert!(note(&maps[0], ids[0]).pinned);
    assert!(maps[2].outgoing.is_empty());
    assert!(
        maps[0]
            .outgoing
            .iter()
            .any(|e| e.from == ids[0] && e.to == "demo-0-0" && e.target == 1)
    );
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), grouped);
}

#[test]
fn another_edit_to_one_member_prevents_partial_undo() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let ids = ["demo-loose-0", "demo-loose-1"];
    select(&mut maps[0], &ids);
    board.run(&mut maps, 0, Command::Group).unwrap();
    board
        .run(&mut maps, 0, movement(DropAt::Folder(1), ids[0]))
        .unwrap();
    maps[1]
        .scene
        .nodes
        .iter_mut()
        .find(|n| n.id == ids[1])
        .unwrap()
        .pos
        .x += 90.;
    let edited = read(&maps);
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(read(&maps), edited);
    assert!(!board.can_redo());
}

#[test]
fn grid_transfer_restores_exact_seats_and_existing_occupants() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let grid = add_grid(&mut board, &mut maps, 0);
    let ids = ["demo-loose-0", "demo-loose-1", "demo-loose-2"];
    select(&mut maps[0], &ids);
    board
        .run(&mut maps, 0, movement(DropAt::Slot(grid, 2), ids[1]))
        .unwrap();
    let seats = &maps[0].grids[0];
    assert_eq!(seats.slots[2].as_deref(), Some(ids[1]));
    for (i, id) in seats.slots.iter().enumerate() {
        if let Some(id) = id {
            assert_eq!(note(&maps[0], id).pos, seats.position(i));
        }
    }
    select(&mut maps[0], &ids[..2]);
    let seated = read(&maps);
    board
        .run(&mut maps, 0, movement(DropAt::Folder(3), ids[1]))
        .unwrap();
    assert_eq!(
        maps[0].grids[0].slots.iter().flatten().collect::<Vec<_>>(),
        [ids[2]]
    );
    assert_eq!(maps[3].scene.count(), 2);
    let moved = read(&maps);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), seated);
    board.history(&mut maps, true).unwrap();
    assert_eq!(read(&maps), moved);
}

#[test]
fn grouping_frees_seats_and_a_rejected_drop_creates_no_step() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let grid = add_grid(&mut board, &mut maps, 0);
    let ids = ["demo-loose-0", "demo-loose-1"];
    select(&mut maps[0], &ids);
    board
        .run(&mut maps, 0, movement(DropAt::Slot(grid, 1), ids[0]))
        .unwrap();
    let seated = read(&maps);
    board.run(&mut maps, 0, Command::Group).unwrap();
    assert!(maps[0].grids[0].slots.iter().all(Option::is_none));
    let grouped = read(&maps);
    assert!(
        board
            .run(&mut maps, 0, movement(DropAt::Slot(grid, 4), ids[1]))
            .is_err()
    );
    assert_eq!(read(&maps), grouped);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), seated);
}
#[test]
fn nested_branches_keep_their_contents_and_cycles_are_refused() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let child = add_child(&mut board, &mut maps, 2);
    let initial = read(&maps);
    board
        .run(&mut maps, 0, Command::MoveFolder(1, DropAt::Folder(child)))
        .unwrap();
    assert_eq!(parent(&maps, 1), Some(child));
    assert_eq!(parent(&maps, child), Some(2));
    let nested = read(&maps);
    assert_eq!(nested[1], initial[1]);
    for target in [2, child, 1] {
        assert!(
            board
                .run(&mut maps, 0, Command::MoveFolder(2, DropAt::Folder(target)))
                .is_err()
        );
        assert_eq!(read(&maps), nested);
    }
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), initial);
    board.history(&mut maps, true).unwrap();
    assert_eq!(read(&maps), nested);
}

#[test]
fn unpack_moves_notes_with_frames_grids_and_subfolders_without_deletion() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let child = add_child(&mut board, &mut maps, 2);
    let grid = add_grid(&mut board, &mut maps, 2);
    select(&mut maps[2], &["demo-1-0", "demo-1-1"]);
    board.run(&mut maps, 2, Command::Group).unwrap();
    select(&mut maps[2], &["demo-1-2"]);
    board
        .run(&mut maps, 2, movement(DropAt::Slot(grid, 4), "demo-1-2"))
        .unwrap();
    let packed = read(&maps);
    let before = note(&maps[2], "demo-1-1").pos - note(&maps[2], "demo-1-0").pos;
    board.run(&mut maps, 0, Command::Unpack(2)).unwrap();
    assert_eq!(parent(&maps, 2), None);
    assert_eq!(parent(&maps, child), Some(0));
    assert!(maps[2].scene.nodes.is_empty());
    assert!(maps[2].frames.is_empty());
    assert!(maps[2].grids.is_empty());
    assert!(maps[2].markers.is_empty());
    assert_eq!(maps[0].scene.nodes.len(), 11);
    assert_eq!(maps[0].frames, packed[2].frames);
    assert_eq!(maps[0].grids[0].slots, packed[2].grids[0].slots);
    assert_eq!(note(&maps[0], "demo-1-2").pos, maps[0].grids[0].position(4));
    let after = note(&maps[0], "demo-1-1").pos - note(&maps[0], "demo-1-0").pos;
    assert!((before - after).norm2() < 1e-6);
    let unpacked = read(&maps);
    assert_eq!(board.history(&mut maps, false).unwrap().page, 2);
    assert_eq!(read(&maps), packed);
    assert_eq!(board.history(&mut maps, true).unwrap().page, 0);
    assert_eq!(read(&maps), unpacked);
}

#[test]
fn inactive_folder_is_not_a_valid_drop_target() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let child = add_child(&mut board, &mut maps, 0);
    board.history(&mut maps, false).unwrap();
    let inactive = read(&maps);
    select(&mut maps[0], &["demo-loose-0"]);
    assert!(
        board
            .run(
                &mut maps,
                0,
                movement(DropAt::Folder(child), "demo-loose-0")
            )
            .is_err()
    );
    assert!(
        board
            .run(&mut maps, 0, Command::MoveFolder(1, DropAt::Folder(child)))
            .is_err()
    );
    assert_eq!(read(&maps), inactive);
    board.history(&mut maps, true).unwrap();
    assert_eq!(parent(&maps, child), Some(0));
}

#[test]
fn removing_a_grid_releases_its_notes_and_undo_restores_the_grid() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let grid = add_grid(&mut board, &mut maps, 0);
    select(&mut maps[0], &["demo-loose-0", "demo-loose-1"]);
    board
        .run(
            &mut maps,
            0,
            movement(DropAt::Slot(grid, 0), "demo-loose-0"),
        )
        .unwrap();
    let seated = read(&maps);
    assert!(
        board
            .run(&mut maps, 0, Command::Resize(grid, 1, 1))
            .is_err()
    );
    assert_eq!(read(&maps), seated);
    board
        .run(&mut maps, 0, Command::ShiftGrid(grid, p(-72., 125.)))
        .unwrap();
    board
        .run(&mut maps, 0, Command::Spacing(grid, p(88., 95.)))
        .unwrap();
    board
        .run(&mut maps, 0, Command::Resize(grid, 2, 3))
        .unwrap();
    assert_eq!(
        note(&maps[0], "demo-loose-0").pos,
        maps[0].grids[0].position(0)
    );
    let adjusted = read(&maps);
    board.run(&mut maps, 0, Command::RemoveGrid(grid)).unwrap();
    assert!(maps[0].grids.is_empty());
    assert_eq!(read(&maps)[0].nodes, adjusted[0].nodes);
    assert!(maps[0].scene.nodes.iter().all(|n| !n.selected));
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), adjusted);
    for _ in 0..3 {
        board.history(&mut maps, false).unwrap();
    }
    assert_eq!(read(&maps), seated);
}

#[test]
fn free_drag_expands_the_frame_even_when_only_one_note_is_picked() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let ids = ["demo-loose-0", "demo-loose-1"];
    select(&mut maps[0], &ids);
    board.run(&mut maps, 0, Command::Group).unwrap();
    let grouped = read(&maps);
    select(&mut maps[0], &ids[1..]);
    let delta = p(95., -250.);
    board
        .run(&mut maps, 0, movement(DropAt::Free(delta), ids[1]))
        .unwrap();
    for (id, pos, _, _) in &grouped[0].nodes {
        let expected = if ids.contains(&id.as_str()) {
            *pos + delta
        } else {
            *pos
        };
        assert_eq!(note(&maps[0], id).pos, expected);
    }
    board.run(&mut maps, 0, Command::Ungroup).unwrap();
    assert!(maps[0].frames.is_empty());
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].frames, grouped[0].frames);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), grouped);
}
#[test]
fn demo_frame_is_draggable_by_its_border_at_different_zoom_levels() {
    use videron_map::board::frame_at;
    let mut board = Board::demo();
    let mut maps = folders::demo();
    board.seed_demo(&mut maps);
    let frame = &maps[0].frames[0];
    let (a, b) = frame.bounds(&maps[0].scene.nodes).unwrap();
    let center = (a + b) * 0.5;
    let id = frame.id;
    for zoom in [0.6, 1., 2.5] {
        maps[0].scene.camera.center = p(90., 24.);
        maps[0].scene.camera.zoom = zoom;
        let camera = maps[0].scene.camera;
        assert_eq!(
            frame_at(&maps[0], camera.screen(p(center.x, a.y)))
                .unwrap()
                .id,
            id
        );
        assert_eq!(
            frame_at(&maps[0], camera.screen(p(b.x, center.y)))
                .unwrap()
                .id,
            id
        );
        assert!(frame_at(&maps[0], camera.screen(center)).is_none());
    }
}

#[test]
fn layout_keeps_seats_and_frames_fixed_and_undo_includes_displaced_neighbours() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let grid = add_grid(&mut board, &mut maps, 2);
    let ids = ["demo-1-1", "demo-1-2", "demo-1-3", "demo-1-4"];
    select(&mut maps[2], &ids[..2]);
    board.run(&mut maps, 2, Command::Group).unwrap();
    select(&mut maps[2], &ids[2..]);
    board
        .run(&mut maps, 2, movement(DropAt::Slot(grid, 0), ids[2]))
        .unwrap();
    let fixed = ids.map(|id| note(&maps[2], id).pos);
    board.auto_or_pin(&mut maps, 2, false);
    for _ in 0..800 {
        if !maps[2].scene.tick(1. / 60.) {
            break;
        }
    }
    board.finish(&mut maps);
    assert_eq!(ids.map(|id| note(&maps[2], id).pos), fixed);
    let before = read(&maps);
    let loose = note(&maps[2], "demo-1-5").pos;
    select(&mut maps[2], &ids[..1]);
    board
        .run(
            &mut maps,
            2,
            movement(DropAt::Free(loose - fixed[0]), ids[0]),
        )
        .unwrap();
    for _ in 0..8 {
        maps[2].scene.tick(1. / 60.);
    }
    assert_ne!(note(&maps[2], "demo-1-5").pos, loose);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), before);
    assert!(!maps[2].scene.settling());
}
#[test]
fn an_external_removal_while_settling_never_becomes_a_local_history_step() {
    for tick in [true, false] {
        let mut board = Board::demo();
        let mut maps = folders::demo();
        board.auto_or_pin(&mut maps, 1, false);
        assert!(maps[1].scene.settling());
        maps[1].scene.nodes.pop();
        if tick {
            maps[1].scene.tick(1. / 60.);
        }
        board.finish(&mut maps);
        assert!(!board.can_undo());
        assert_eq!(maps[1].scene.nodes.len(), 10);
    }
}

#[test]
fn flat_manual_edges_preserve_tagged_projection_order_and_priority() {
    // The tagged implementation is also the reference for reversed links,
    // duplicate input and self loops. The empty tag emits no edges.
    let manual: Vec<_> = (0..10000).map(|i| (i % 43, (i * 3 + 7) % 61)).collect();
    let plain = videron_map::edges(&manual, &[]);
    assert_eq!(plain, videron_map::edges(&manual, &[vec![]]));
    assert!(plain.iter().all(|e| e.a < e.b && e.manual));
    let mixed = videron_map::edges(&[(3, 1), (3, 3), (1, 3)], &[vec![1, 3, 4]]);
    assert_eq!(
        mixed,
        vec![
            Edge {
                a: 1,
                b: 3,
                manual: true
            },
            Edge {
                a: 1,
                b: 4,
                manual: false
            },
            Edge {
                a: 3,
                b: 4,
                manual: false
            }
        ]
    );
}
