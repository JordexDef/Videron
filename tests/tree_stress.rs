//! Exercise the real board and directory on opposite ends of a large tree.
//! The two linked demo folders sit below separate 1,024-level branches.
use std::collections::HashSet;
use videron_map::{
    Edge,
    board::{Board, Command, DropAt},
    directory::Directory,
    folders::{self, CrossLink, FolderMap, Marker, Projection},
    p,
};

const WIDTH: usize = 2048;
const DEPTH: usize = 1024;
const FIRST: usize = 4;
const LAST: usize = FIRST + WIDTH - 1;

fn tree() -> Vec<FolderMap> {
    let mut maps = folders::demo();
    let node = maps[0].scene.nodes[0].clone();
    let mut append = |parent: usize| {
        let page = maps.len();
        let id = format!("page-{page}");
        let title = format!("Папка {page}");
        maps[parent].markers.push(Marker {
            pinned: false,
            target: page,
            pos: p(page as f32, 0.),
            title: title.clone(),
            count: 0,
        });
        let mut map = FolderMap {
            id,
            title,
            ..Default::default()
        };
        for i in 0..3 {
            let mut item = node.clone();
            item.id = format!("{page}-{i}");
            item.title = format!("Заметка {i}");
            item.plain = format!("Содержимое {page}-{i}");
            map.scene.nodes.push(item);
        }
        maps.push(map);
        page
    };
    for _ in 0..WIDTH {
        append(0);
    }
    let left = (0..DEPTH).fold(FIRST, |page, _| append(page));
    let right = (0..DEPTH).fold(LAST, |page, _| append(page));
    let mut linked = maps[0].markers.drain(..2);
    let visual = linked.next().unwrap();
    let research = linked.next().unwrap();
    drop(linked);
    maps[left].markers.push(visual);
    maps[right].markers.push(research);
    Projection::demo().rebuild(&mut maps);
    maps
}

fn verify(maps: &[FolderMap]) {
    let directory = Directory::new(maps);
    let rows = directory.rows(maps, &HashSet::new());
    let pages = WIDTH + DEPTH * 2 + FIRST;
    let notes = 27 + (pages - FIRST) * 3;
    assert_eq!(maps.len(), pages);
    assert_eq!(rows.len(), pages + notes);
    let mut ids = HashSet::new();
    for row in rows {
        if let Some(slot) = row.note {
            let map = &maps[row.page];
            let node = &map.scene.nodes[slot];
            assert!(ids.insert(&node.id));
            assert_eq!(node.group.as_ref(), (row.page != 0).then_some(&map.id));
            if row.page >= FIRST {
                assert_eq!(node.plain, format!("Содержимое {}-{slot}", row.page));
            }
        }
    }
    assert_eq!(ids.len(), notes);
    for marker in maps.iter().flat_map(|m| &m.markers) {
        let child = &maps[marker.target];
        assert_eq!(marker.count, child.markers.len() + child.scene.nodes.len());
    }
}

#[test]
fn moving_one_frame_across_deep_branches_preserves_links_and_live_edits() {
    let mut maps = tree();
    let mut board = Board::demo();
    let dir = Directory::new(&maps);
    assert_eq!(dir.path(1).len(), DEPTH + 3);
    assert_eq!(dir.path(2).len(), DEPTH + 3);
    let original = maps[2].outgoing.clone();
    let source = maps[2].scene.links.clone();
    let dest = maps[1].scene.links.clone();
    maps[2].scene.nodes[0].selected = true;
    maps[2].scene.nodes[1].selected = true;
    board.run(&mut maps, 2, Command::Group).unwrap();
    let group = maps[2].frames[0].clone();
    maps[2].scene.nodes[1].selected = false;
    let drop = Command::Move {
        target: DropAt::Folder(1),
        leader: Some("demo-1-0".into()),
    };
    assert_eq!(board.run(&mut maps, 2, drop).unwrap().page, 1);
    verify(&maps);
    assert!(maps[2].frames.is_empty());
    assert_eq!(maps[1].frames[0], group);
    let target = &mut maps[1].scene;
    assert!(target.links.contains(&Edge {
        a: 0,
        b: 11,
        manual: true
    }));
    assert!(target.nodes[11].pinned);
    assert_eq!(target.count(), 2);
    target.nodes[11].plain = "Правка со второго устройства".into();
    let moved = target.links.clone();
    assert_eq!(board.history(&mut maps, false).unwrap().page, 2);
    verify(&maps);
    assert_eq!(maps[2].frames[0], group);
    assert_eq!(maps[2].outgoing, original);
    assert_eq!(maps[2].scene.links, source);
    assert_eq!(maps[1].scene.links, dest);
    assert_eq!(maps[2].scene.nodes[0].plain, "Правка со второго устройства");
    assert_eq!(board.history(&mut maps, true).unwrap().page, 1);
    verify(&maps);
    assert_eq!(maps[1].scene.links, moved);
    assert_eq!(
        maps[1].scene.nodes[11].plain,
        "Правка со второго устройства"
    );
}

#[test]
fn reparenting_a_branch_keeps_unrelated_live_links_and_rejects_cycles() {
    let mut maps = tree();
    let mut board = Board::demo();
    // A link created since the initial projection must not be reset by a change
    // to the folder tree. Both source and destination retain their note slots.
    let link = CrossLink {
        from: format!("{FIRST}-0"),
        to: format!("{LAST}-0"),
        target: LAST,
    };
    maps[FIRST].outgoing.push(link.clone());
    let previous = Directory::new(&maps).path(2);
    let transfer = Command::MoveFolder(LAST, DropAt::Folder(1));
    board.run(&mut maps, 0, transfer).unwrap();
    let dir = Directory::new(&maps);
    let moved = dir.path(2);
    assert_eq!(moved, [dir.path(1).as_slice(), &previous[1..]].concat());
    assert!(!dir.can_move_folder(FIRST, 2));
    assert!(
        board
            .run(&mut maps, 0, Command::MoveFolder(FIRST, DropAt::Folder(2)))
            .is_err()
    );
    verify(&maps);
    assert_eq!(maps[FIRST].outgoing, [link.clone()]);
    assert_eq!(board.history(&mut maps, false).unwrap().page, 0);
    assert_eq!(Directory::new(&maps).path(2), previous);
    verify(&maps);
    assert!(!board.can_undo());
    assert_eq!(board.history(&mut maps, true).unwrap().page, 1);
    assert_eq!(Directory::new(&maps).path(2), moved);
    assert_eq!(maps[FIRST].outgoing, [link]);
    verify(&maps);
}

#[test]
fn one_batch_across_thousands_of_branches_restores_every_row_and_its_order() {
    let mut maps = tree();
    let mut board = Board::demo();
    let dir = Directory::new(&maps);
    let left = dir.path(1);
    let folders = &left[1..];
    // Include a note from every sibling except the destination. The first
    // sibling is also selected as a folder, with all its nested subfolders.
    let notes: Vec<_> = (FIRST..LAST).map(|p| format!("{p}-0")).collect();
    let original = dir.rows(&maps, &HashSet::new());
    let saved = maps[FIRST].scene.nodes[0].id.clone();
    board
        .move_batch(&mut maps, 0, &notes, folders, LAST)
        .unwrap();
    let moved = Directory::new(&maps);
    assert_eq!(moved.path(1), [vec![0, LAST], folders.to_vec()].concat());
    assert_eq!(maps[FIRST].scene.nodes[0].id, saved);
    assert_eq!(maps[LAST].scene.nodes.len(), 3 + notes.len() - 1);
    let moved_ids: HashSet<_> = maps[LAST].scene.nodes.iter().map(|n| &n.id).collect();
    assert!(notes.iter().skip(1).all(|n| moved_ids.contains(n)));
    assert_eq!(moved.rows(&maps, &HashSet::new()).len(), original.len());
    assert_eq!(board.history(&mut maps, false).unwrap().page, 0);
    assert!(!board.can_undo());
    assert_eq!(Directory::new(&maps).rows(&maps, &HashSet::new()), original);
    verify(&maps);
}
