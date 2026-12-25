//! A drawing can move as a unit with notes, including across page boundaries.
use std::collections::HashSet;
use videron_map::{
    Pos,
    board::{Board, Command, DropAt, FrameGroup, GROUP_GRID, expand_selection, parent},
    folders::{self, FolderMap},
    ink::{Ink, InkShape},
    p,
};

#[derive(Debug, PartialEq)]
struct Layout {
    notes: Vec<(String, Pos, bool)>,
    ink: Vec<Ink>,
    frames: Vec<FrameGroup>,
}

fn read(maps: &[FolderMap]) -> Vec<Layout> {
    maps.iter()
        .map(|map| Layout {
            notes: map
                .scene
                .nodes
                .iter()
                .map(|n| (n.id.clone(), n.pos, n.pinned))
                .collect(),
            ink: map.ink.clone(),
            frames: map.frames.clone(),
        })
        .collect()
}

fn movement(target: DropAt) -> Command {
    Command::Move {
        target,
        leader: None,
    }
}

fn draw(
    board: &mut Board,
    maps: &mut [FolderMap],
    page: usize,
    origin: Pos,
    shape: InkShape,
) -> u64 {
    let item = Ink {
        id: 0,
        origin,
        shape,
        style: Default::default(),
    };
    board.run(maps, page, Command::Draw(item)).unwrap();
    let map = &maps[page];
    let id = map.ink.last().unwrap().id;
    assert_ne!(id, 0);
    assert_eq!(map.scene.count(), 0);
    assert_eq!(map.selected_ink, HashSet::from([id]));
    id
}

fn text(label: &str) -> InkShape {
    InkShape::Text {
        text: label.into(),
        size: 19.,
    }
}

fn mixed() -> (Board, Vec<FolderMap>) {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let frame = draw(
        &mut board,
        &mut maps,
        0,
        p(-400., -380.),
        InkShape::Pen(
            [
                p(0., 0.),
                p(800., 10.),
                p(750., 800.),
                p(-20., 700.),
                p(0., 0.),
            ]
            .into(),
        ),
    );
    let label = draw(&mut board, &mut maps, 0, p(-300., -320.), text("План"));
    assert_ne!(frame, label);
    let root = &mut maps[0];
    root.selected_ink.insert(frame);
    root.scene.nodes[0].selected = true;
    root.scene.nodes[1].selected = true;
    root.scene.nodes[0].pinned = true;
    board.run(&mut maps, 0, Command::Group).unwrap();
    let root = &maps[0];
    assert_eq!(root.frames[0].ink, [frame, label]);
    assert!(root.frames[0].bounds(&root.scene.nodes).is_none());
    (board, maps)
}

#[test]
fn freehand_caption_and_notes_transfer_back_in_one_step_each() {
    let (mut board, mut maps) = mixed();
    let grouped = read(&maps);
    let frame = maps[0].frames[0].clone();
    let label = frame.ink[1];
    let root = &mut maps[0];
    root.scene.select_all(false);
    root.selected_ink = HashSet::from([label]);
    expand_selection(root);
    assert_eq!(root.scene.count(), 2);
    assert_eq!(root.selected_ink.len(), 2);

    // The model must also expand the selection if a caller only picked the stroke.
    root.scene.select_all(false);
    root.selected_ink.remove(&label);
    let drop = board
        .run(&mut maps, 0, movement(DropAt::Folder(2)))
        .unwrap();
    assert_eq!(drop.page, 2);
    assert!(maps[0].frames.is_empty() && maps[0].ink.is_empty() && maps[0].selected_ink.is_empty());
    let child = &mut maps[2];
    assert_eq!(child.frames, std::slice::from_ref(&frame));
    assert_eq!(child.scene.count(), 2);
    assert_eq!(child.selected_ink, HashSet::from([frame.ink[0], label]));
    let delta = child.ink[0].origin - grouped[0].ink[0].origin;
    for (before, after) in grouped[0].ink.iter().zip(&child.ink) {
        assert_eq!(before.shape, after.shape);
        assert!((before.origin + delta - after.origin).norm2() < 1e-6);
    }
    for (id, pos, pin) in grouped[0].notes.iter().take(2) {
        let after = child.scene.nodes.iter().find(|n| &n.id == id).unwrap();
        assert_eq!(after.pinned, *pin);
        assert!((*pos + delta - after.pos).norm2() < 1e-6);
    }
    let inside = read(&maps);
    let child = &mut maps[2];
    child.selected_ink.clear();
    child.scene.select_all(false);
    child.scene.nodes.last_mut().unwrap().selected = true;
    assert_eq!(
        board
            .run(&mut maps, 2, movement(DropAt::Folder(0)))
            .unwrap()
            .page,
        0
    );
    assert!(maps[2].ink.is_empty() && maps[2].frames.is_empty());
    assert_eq!(maps[0].frames, [frame]);
    let returned = read(&maps);
    for (redo, page, want) in [
        (false, 2, &inside),
        (false, 0, &grouped),
        (true, 2, &inside),
        (true, 0, &returned),
    ] {
        assert_eq!(board.history(&mut maps, redo).unwrap().page, page);
        assert_eq!(&read(&maps), want);
    }
}

#[test]
fn move_undo_preserves_later_caption_and_style_but_rejects_stale_positions() {
    let (mut board, mut maps) = mixed();
    board
        .run(&mut maps, 0, movement(DropAt::Folder(1)))
        .unwrap();
    maps[1].ink[1].shape = text("Новая подпись");
    maps[1].ink[0].style.glow = true;
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].ink[1].shape, text("Новая подпись"));
    assert!(maps[0].ink[0].style.glow);
    board.history(&mut maps, true).unwrap();
    assert_eq!(maps[1].ink[1].shape, text("Новая подпись"));
    maps[1].ink[0].origin.x += 1.;
    let edited = read(&maps);
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(read(&maps), edited);
}

#[test]
fn free_move_expands_a_group_and_delete_leaves_no_automatic_frame() {
    let (mut board, mut maps) = mixed();
    let before = read(&maps);
    let delta = p(50., -77.);
    maps[0].scene.select_all(false);
    maps[0].selected_ink.remove(&before[0].ink[0].id);
    board
        .run(&mut maps, 0, movement(DropAt::Free(delta)))
        .unwrap();
    let moved = read(&maps);
    for (old, new) in before[0].ink.iter().zip(&moved[0].ink) {
        assert_eq!(old.origin + delta, new.origin);
    }
    for (i, node) in maps[0].scene.nodes.iter().enumerate() {
        let old = before[0].notes[i].1;
        assert_eq!(node.pos, if i < 2 { old + delta } else { old });
    }
    board.run(&mut maps, 0, Command::DeleteInk).unwrap();
    assert!(maps[0].ink.is_empty() && maps[0].frames.is_empty());
    assert_eq!(read(&maps)[0].notes, moved[0].notes);
    assert!(maps[0].selected_ink.is_empty());
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), moved);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), before);
}

#[test]
fn edit_keeps_order_selection_and_undo_checks_entire_batch() {
    let (mut board, mut maps) = mixed();
    let before = read(&maps);
    let mut changes = maps[0].ink.clone();
    changes[0].style.color = videron_map::ink::InkColor::Theme(2);
    changes[1].shape = text("Новый заголовок");
    changes.reverse();
    let selection = maps[0].selected_ink.clone();
    board
        .run(&mut maps, 0, Command::ReplaceInk(changes.clone()))
        .unwrap();
    let after = read(&maps);
    assert_eq!(maps[0].selected_ink, selection);
    assert_eq!(after[0].ink, [changes[1].clone(), changes[0].clone()]);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), before);
    board.history(&mut maps, true).unwrap();
    assert_eq!(read(&maps), after);
    maps[0].ink[0].style.color = videron_map::ink::InkColor::Theme(3);
    let edited = read(&maps);
    assert!(board.history(&mut maps, false).is_err());
    changes[1].id = 0;
    assert!(
        board
            .run(&mut maps, 0, Command::ReplaceInk(changes))
            .is_err()
    );
    assert_eq!(read(&maps), edited);
}

#[test]
fn drawing_only_group_can_move_into_a_blank_folder_and_survive_unpack() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let child = maps.len();
    maps.push(FolderMap {
        id: "blank".into(),
        ..Default::default()
    });
    board
        .run(&mut maps, 0, Command::Folder(child, p(20., 50.)))
        .unwrap();
    let a = draw(
        &mut board,
        &mut maps,
        0,
        p(300., 400.),
        InkShape::Rect(p(400., 200.)),
    );
    draw(&mut board, &mut maps, 0, p(390., 490.), text("Встреча"));
    maps[0].selected_ink.insert(a);
    board.run(&mut maps, 0, Command::Group).unwrap();
    board
        .run(&mut maps, 0, movement(DropAt::Folder(child)))
        .unwrap();
    assert_eq!(maps[child].ink[0].origin, p(-200., -100.));
    assert!(maps[child].frames[0].members.is_empty());
    assert_eq!(maps[child].frames[0].ink.len(), 2);
    maps[child].fit(p(640., 500.));
    assert_eq!(maps[child].scene.camera.center, p(0., 0.));
    let inside = read(&maps);

    let grid = board
        .run(
            &mut maps,
            child,
            Command::Grid {
                center: p(0., 0.),
                cols: 2,
                rows: 2,
            },
        )
        .unwrap()
        .grid
        .unwrap();
    let g = &maps[child].grids[0];
    assert!(g.center.y - g.step.y >= 164.);
    maps[child].selected_ink.insert(a);
    assert_eq!(
        board.run(&mut maps, child, movement(DropAt::Slot(grid, 0))),
        Err(GROUP_GRID)
    );
    board.history(&mut maps, false).unwrap();
    assert!(maps[child].grids.is_empty());

    board.run(&mut maps, 0, Command::Unpack(child)).unwrap();
    assert_eq!(parent(&maps, child), None);
    assert!(maps[child].ink.is_empty() && maps[child].frames.is_empty());
    assert_eq!(maps[0].ink.len(), 2);
    assert_eq!(maps[0].frames, inside[child].frames);
    board.history(&mut maps, false).unwrap();
    assert_eq!(parent(&maps, child), Some(0));
    assert_eq!(read(&maps), inside);
    board.run(&mut maps, child, Command::Ungroup).unwrap();
    assert!(maps[child].frames.is_empty());
    assert_eq!(maps[child].ink, inside[child].ink);
}

#[test]
fn deleting_a_subset_preserves_other_objects_and_draw_undo_protects_external_edits() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let first = draw(
        &mut board,
        &mut maps,
        0,
        p(0., 0.),
        InkShape::Ellipse(p(90., 48.)),
    );
    let second = draw(&mut board, &mut maps, 0, p(80., 23.), text("Label"));
    let prior = read(&maps);
    board.run(&mut maps, 0, Command::DeleteInk).unwrap();
    assert_eq!(maps[0].ink.len(), 1);
    assert_eq!(maps[0].ink[0].id, first);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), prior);
    assert_eq!(maps[0].selected_ink, HashSet::from([second]));
    board.history(&mut maps, false).unwrap();
    assert_eq!(maps[0].selected_ink, HashSet::from([first]));
    maps[0].ink[0].style.width = 7.;
    assert!(board.history(&mut maps, false).is_err());
    assert_eq!(maps[0].ink[0].style.width, 7.);
}
#[test]
fn mixed_group_stays_together_during_auto_layout_and_neighbours_undo_with_it() {
    let (mut board, mut maps) = mixed();
    board
        .run(&mut maps, 0, movement(DropAt::Folder(2)))
        .unwrap();
    board.auto_or_pin(&mut maps, 2, false);
    for _ in 0..800 {
        if !maps[2].scene.tick(1. / 60.) {
            break;
        }
    }
    board.finish(&mut maps);
    let before = read(&maps);
    let member = maps[2].scene.nodes.last().unwrap().pos;
    let delta = maps[2].scene.nodes[3].pos - member;
    board
        .run(&mut maps, 2, movement(DropAt::Free(delta)))
        .unwrap();
    for _ in 0..8 {
        maps[2].scene.tick(1. / 60.);
    }
    let child = &maps[2];
    assert_eq!(child.ink[0].origin, before[2].ink[0].origin + delta);
    assert_eq!(child.scene.nodes.last().unwrap().pos, member + delta);
    assert_ne!(child.scene.nodes[3].pos, before[2].notes[3].1);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), before);
}

#[test]
fn a_drop_into_existing_artwork_respects_paint_order_and_does_not_cover_it() {
    let mut board = Board::demo();
    let mut maps = folders::demo();
    let a = draw(&mut board, &mut maps, 0, p(30., 30.), text("A"));
    let b = draw(&mut board, &mut maps, 0, p(60., 60.), text("B"));
    let c = draw(&mut board, &mut maps, 0, p(90., 90.), text("C"));
    let background = draw(
        &mut board,
        &mut maps,
        1,
        p(-1000., -1000.),
        InkShape::Rect(p(4000., 3000.)),
    );
    maps[0].selected_ink.insert(a);
    board.run(&mut maps, 0, Command::Group).unwrap();
    let prior = read(&maps);
    board
        .run(&mut maps, 0, movement(DropAt::Folder(1)))
        .unwrap();
    assert_eq!(maps[0].ink[0].id, b);
    let child = &maps[1];
    assert_eq!(
        child.ink.iter().map(|i| i.id).collect::<Vec<_>>(),
        [background, a, c]
    );
    let (_, hi) = child.ink[0].bounds();
    assert!(child.ink[1].origin.y >= hi.y + 64.);
    board.history(&mut maps, false).unwrap();
    assert_eq!(read(&maps), prior);
}
