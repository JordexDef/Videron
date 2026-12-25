use videron_map::{
    Node,
    board::{Board, Command, FrameGroup, GROUP_GRID},
    folders::{self, FolderMap},
    grid::Grid,
    ink::{Ink, InkShape},
    p,
};

fn place(id: &str, page: usize, seat: Option<(u64, usize)>) -> Command {
    Command::PlaceNote {
        id: id.into(),
        page,
        seat,
    }
}

fn note<'a>(map: &'a FolderMap, id: &str) -> &'a Node {
    map.scene.nodes.iter().find(|n| n.id == id).unwrap()
}

fn grid(map: &mut FolderMap, id: u64, occupant: &str, slot: usize) {
    let mut grid = Grid::new(id, p(501., 101.), 3, 2);
    assert!(grid.set_step(p(76., 98.)));
    grid.slots[slot] = Some(occupant.into());
    grid.align(&mut map.scene.nodes);
    map.grids.push(grid);
}

#[test]
fn one_cross_folder_step_preserves_live_edits_pins_links_and_neighbours() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let (a, b) = ("demo-1-0", "demo-0-0");
    grid(&mut maps[2], 4, a, 3);
    grid(&mut maps[1], 6, b, 0);
    maps[1].grids[0].stages = vec!["A".into(), "B".into(), "C".into()];
    maps[2].scene.select_all(true);
    let links = maps[2].outgoing.clone();
    let markers = maps[0].markers.clone();
    let original = maps[2].grids.clone();
    let destination = maps[1].grids.clone();
    let result = board.run(&mut maps, 2, place(a, 1, Some((6, 5)))).unwrap();
    assert_eq!((result.page, result.grid), (1, None));
    let token = board.history_placement(false).unwrap().1;
    assert_eq!(board.history_placement(false), Some((a, token)));
    assert!(maps[2].grids[0].slots[3].is_none());
    assert_eq!(maps[1].grids[0].slots[0].as_deref(), Some(b));
    assert_eq!(maps[1].grids[0].slots[5].as_deref(), Some(a));
    assert_eq!(note(&maps[1], a).pos, destination[0].position(5));
    assert_eq!(
        note(&maps[1], a).group.as_deref(),
        Some(maps[1].id.as_str())
    );
    assert!(note(&maps[1], a).pinned);
    assert_eq!(maps[0].markers[0].count, markers[0].count + 1);
    assert_eq!(maps[0].markers[1].count, markers[1].count - 1);
    assert!(maps[1].scene.links.iter().any(|e| {
        let ids = [
            maps[1].scene.nodes[e.a].id.as_str(),
            maps[1].scene.nodes[e.b].id.as_str(),
        ];
        e.manual && ids.contains(&a) && ids.contains(&b)
    }));
    let edited = maps[1].scene.nodes.iter_mut().find(|n| n.id == a).unwrap();
    edited.title = "Renamed".into();
    edited.plain = "Typed after moving".into();
    assert_eq!(board.history(&mut maps, false).unwrap().page, 2);
    assert_eq!(board.history_placement(true), Some((a, token)));
    assert!(!board.can_undo());
    assert_eq!(maps[2].grids, original);
    assert_eq!(maps[1].grids, destination);
    assert_eq!(maps[2].outgoing, links);
    assert_eq!(maps[0].markers, markers);
    assert_eq!(note(&maps[2], a).title, "Renamed");
    assert_eq!(note(&maps[2], a).plain, "Typed after moving");
    assert_eq!(board.history(&mut maps, true).unwrap().page, 1);
    assert_eq!(board.history_placement(false), Some((a, token)));
    assert_eq!(note(&maps[1], a).plain, "Typed after moving");
    assert_eq!(maps[1].grids[0].slots[5].as_deref(), Some(a));
}

#[test]
fn release_on_own_map_noops_and_new_branches_have_distinct_history() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let a = "demo-loose-0";
    grid(&mut maps[0], 4, a, 0);
    let original = maps[0].grids.clone();
    board.run(&mut maps, 0, place(a, 0, Some((4, 3)))).unwrap();
    let token = board.history_placement(false).unwrap().1;
    let revision = board.revision();
    board.run(&mut maps, 0, place(a, 0, Some((4, 3)))).unwrap();
    assert_eq!(board.revision(), revision);
    assert_eq!(board.history_placement(false), Some((a, token)));
    board.run(&mut maps, 0, place(a, 0, None)).unwrap();
    let release = board.history_placement(false).unwrap().1;
    assert_ne!(token, release);
    let g = &maps[0].grids[0];
    assert!(g.slots.iter().all(Option::is_none));
    assert!(g.nearest(note(&maps[0], a).pos).is_none());
    assert_eq!(board.history(&mut maps, false).unwrap().page, 0);
    assert_eq!(board.history_placement(false), Some((a, token)));
    assert_eq!(board.history_placement(true), Some((a, release)));
    assert_eq!(maps[0].grids[0].slots[3].as_deref(), Some(a));
    board.run(&mut maps, 0, place(a, 0, Some((4, 3)))).unwrap();
    assert_eq!(board.history_placement(true), Some((a, release)));
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids, original);
    board.run(&mut maps, 0, place(a, 1, None)).unwrap();
    assert!(!board.can_redo());
    let serial = board.history_placement(false).unwrap().1;
    assert_ne!(serial, token);
    assert_ne!(serial, release);
    assert!(maps[0].grids[0].slots[0].is_none());
    board.run(&mut maps, 1, place(a, 1, None)).unwrap();
    assert_eq!(board.history_placement(false), Some((a, serial)));
    board
        .run(
            &mut maps,
            1,
            Command::Grid {
                center: p(80., 300.),
                cols: 1,
                rows: 1,
            },
        )
        .unwrap();
    assert!(board.history_placement(false).is_none());
    board.history(&mut maps, false).unwrap();
    assert_eq!(board.history_placement(false), Some((a, serial)));
    assert!(board.history_placement(true).is_none());
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].grids, original);
}

#[test]
fn stale_or_occupied_target_cannot_displace_a_note_or_consume_history() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let (a, b) = ("demo-1-0", "demo-0-0");
    grid(&mut maps[2], 4, a, 3);
    grid(&mut maps[1], 6, b, 0);
    let original = maps[2].grids.clone();
    let target = maps[1].grids.clone();
    for cmd in [
        place(a, 1, Some((6, 0))),
        place(a, 1, Some((6, usize::MAX))),
        place(a, 1, Some((99, 0))),
        place(a, usize::MAX, None),
        place("missing", 1, None),
    ] {
        assert!(board.run(&mut maps, 2, cmd).is_err());
    }
    maps[1].grids[0].slots[1] = Some(a.into());
    assert!(board.run(&mut maps, 2, place(a, 1, Some((6, 4)))).is_err());
    maps[1].grids[0].slots[1] = None;
    maps[2].grids[0].slots[2] = Some(a.into());
    assert!(board.run(&mut maps, 2, place(a, 1, None)).is_err());
    maps[2].grids[0].slots[2] = None;
    assert!(!board.can_undo());
    assert_eq!(maps[2].grids, original);
    assert_eq!(maps[1].grids, target);
    board.run(&mut maps, 2, place(a, 1, Some((6, 4)))).unwrap();
    let token = board.history_placement(false).unwrap().1;
    maps[2].grids[0].slots[3] = Some("demo-1-1".into());
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(board.history_placement(false), Some((a, token)));
    assert_eq!(maps[1].grids[0].slots[4].as_deref(), Some(a));
    assert_eq!(maps[2].grids[0].slots[3].as_deref(), Some("demo-1-1"));
}

#[test]
fn only_the_open_notes_frame_moves_and_the_grid_cannot_split_it() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let (a, b, c) = ("demo-loose-0", "demo-loose-1", "demo-loose-2");
    grid(&mut maps[1], 6, "demo-0-0", 0);
    maps[0].scene.select_all(true);
    maps[0].ink.push(Ink {
        id: 33,
        origin: p(22., 97.),
        shape: InkShape::Text {
            text: "Frame".into(),
            size: 15.,
        },
        style: Default::default(),
    });
    maps[0].frames.push(FrameGroup {
        id: 32,
        members: vec![a.into(), b.into()],
        ink: vec![33],
    });
    let old = maps[0].ink.clone();
    assert_eq!(
        board
            .run(&mut maps, 0, place(a, 1, Some((6, 2))))
            .unwrap_err(),
        GROUP_GRID
    );
    assert!(!board.can_undo());
    board.run(&mut maps, 0, place(a, 1, None)).unwrap();
    assert_eq!(maps[1].frames[0].members, [a, b]);
    assert_eq!(maps[1].ink[0].id, 33);
    assert_eq!(note(&maps[0], c).id, c);
    assert!(maps[0].frames.is_empty());
    assert!(maps[0].ink.is_empty());
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].frames[0].members, [a, b]);
    assert_eq!(maps[0].ink, old);
    assert!(!board.can_undo());
}

#[test]
fn pin_from_open_note_has_a_unique_timeline_entry_and_never_steals_a_grid_seat() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let id = String::from("demo-1-0");
    let before = note(&maps[2], &id).pinned;
    assert!(board.set_editor_pin(&mut maps, 2, &id, !before).unwrap());
    assert_eq!(note(&maps[2], &id).pinned, !before);
    let serial = board.history_placement(false).unwrap().1;
    assert_eq!(board.history_placement(false), Some((id.as_str(), serial)));
    board.history(&mut maps, false).unwrap();
    assert_eq!(note(&maps[2], &id).pinned, before);
    assert_eq!(board.history_placement(true), Some((id.as_str(), serial)));
    board.history(&mut maps, true).unwrap();
    assert_eq!(note(&maps[2], &id).pinned, !before);
    // Seat the note through the real placement command, which updates
    // both the grid slots and the scene's occupancy index.
    grid(&mut maps[2], 4, "demo-1-1", 0);
    board
        .run(&mut maps, 2, place(&id, 2, Some((4, 3))))
        .unwrap();
    let seat_serial = board.history_placement(false).unwrap().1;
    assert_ne!(serial, seat_serial);
    assert!(maps[2].scene.seated(note(&maps[2], &id)));
    // Grid occupancy is independent of the stored manual-pin preference.
    assert!(!board.set_editor_pin(&mut maps, 2, &id, before).unwrap());
    assert_eq!(note(&maps[2], &id).pinned, !before);
    assert_eq!(maps[2].grids[0].slots[3].as_ref(), Some(&id));
    assert_eq!(
        board.history_placement(false),
        Some((id.as_str(), seat_serial))
    );
    board.history(&mut maps, false).unwrap();
    assert_eq!(note(&maps[2], &id).pinned, !before);
    assert_eq!(board.history_placement(false), Some((id.as_str(), serial)));
}
