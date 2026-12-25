use std::collections::HashSet;
use videron_map::{
    Node, Shape,
    board::{Board, Command, DropAt},
    directory::{Directory, Row},
    folders::{self, FolderMap, Marker},
    p,
};

fn map(title: &str, children: &[usize], notes: &[&str]) -> FolderMap {
    let mut m = FolderMap {
        title: title.into(),
        markers: children
            .iter()
            .map(|&target| Marker {
                pinned: false,
                target,
                title: format!("marker-{target}"),
                pos: p(0., 0.),
                count: 0,
            })
            .collect(),
        ..Default::default()
    };
    for &title in notes {
        m.scene.nodes.push(Node {
            id: m.scene.nodes.len().to_string(),
            title: title.into(),
            group: None,
            plain: String::new(),
            pos: p(0., 0.),
            auto_radius: 12.,
            r: 12.,
            shape: Shape::Circle,
            appearance: Default::default(),
            inherited_tint: None,
            color: 0,
            selected: false,
            pinned: false,
            locked: false,
        });
    }
    m
}
fn folder(page: usize, depth: usize) -> Row {
    Row {
        page,
        depth,
        note: None,
    }
}
fn note(page: usize, depth: usize, slot: usize) -> Row {
    Row {
        page,
        depth,
        note: Some(slot),
    }
}

#[test]
fn tree_and_list_keep_live_indices_and_sort_within_siblings() {
    let mut maps = vec![
        map("Дом", &[1, 2], &["Zed", "apple", "Apple"]),
        map("Ящик", &[], &["Черновик"]),
        map("идея", &[3], &["Журнал", "ёлка", "Атлас", "еда"]),
        map("Планы", &[], &[]),
    ];
    let d = Directory::new(&maps);
    assert_eq!(d.path(0), [0]);
    assert_eq!(d.path(3), [0, 2, 3]);
    assert_eq!(
        d.list(&maps, 0),
        [
            folder(2, 0),
            folder(1, 0),
            note(0, 0, 1),
            note(0, 0, 2),
            note(0, 0, 0),
        ]
    );
    assert_eq!(
        d.list(&maps, 2),
        [
            folder(3, 0),
            note(2, 0, 2),
            note(2, 0, 3),
            note(2, 0, 1),
            note(2, 0, 0),
        ]
    );
    assert!(d.list(&maps, 3).is_empty());
    assert_eq!(
        d.rows(&maps, &HashSet::new()),
        [
            folder(0, 0),
            folder(2, 1),
            folder(3, 2),
            note(2, 2, 2),
            note(2, 2, 3),
            note(2, 2, 1),
            note(2, 2, 0),
            folder(1, 1),
            note(1, 2, 0),
            note(0, 1, 1),
            note(0, 1, 2),
            note(0, 1, 0),
        ]
    );
    assert_eq!(maps[0].scene.nodes[0].title, "Zed");
    maps[0].scene.nodes[0].title = "aardvark".into();
    maps[1].title = "Архив".into();
    assert_eq!(d.list(&maps, 0)[0], folder(1, 0));
    assert_eq!(d.list(&maps, 0)[2], note(0, 0, 0));
}

#[test]
fn collapsed_branch_hides_contents_only_from_tree() {
    let maps = vec![
        map("Корень", &[1, 2], &[]),
        map("A", &[3], &["1"]),
        map("B", &[], &["2"]),
        map("C", &[], &["3"]),
    ];
    let d = Directory::new(&maps);
    assert_eq!(
        d.rows(&maps, &HashSet::from([1])),
        [folder(0, 0), folder(1, 1), folder(2, 1), note(2, 2, 0),]
    );
    assert_eq!(d.rows(&maps, &HashSet::from([0])), [folder(0, 0)]);
    assert_eq!(d.list(&maps, 1), [folder(3, 0), note(1, 0, 0)]);
    assert!(d.contains(3));
    assert!(!d.can_move_folder(1, 3));
    assert!(d.can_move_folder(3, 2));
    assert!(d.can_move_folder(3, 0));
    assert!(!d.can_move_folder(3, 1));
    assert!(!d.can_move_folder(3, 3));
    assert!(!d.can_move_folder(0, 1));
}

#[test]
fn corrupt_edges_and_detached_pages_never_duplicate_a_branch() {
    let maps = vec![
        map("Root", &[0, 1, 1, usize::MAX], &[]),
        map("Loop", &[0, 2, 2], &[]),
        map("Child", &[1, 2], &[]),
        map("Detached", &[3, 4], &["Hidden"]),
        map("Detached child", &[], &[]),
    ];
    let d = Directory::new(&maps);
    assert_eq!(
        d.rows(&maps, &HashSet::new()),
        [folder(0, 0), folder(1, 1), folder(2, 2)]
    );
    assert_eq!(d.path(2), [0, 1, 2]);
    for page in [3, 4, usize::MAX] {
        assert!(!d.contains(page));
        assert!(d.path(page).is_empty());
        assert!(d.list(&maps, page).is_empty());
        assert!(!d.can_move_folder(1, page));
        assert!(!d.can_move_folder(page, 1));
    }
    let empty = Directory::new(&[]);
    assert!(!empty.contains(0));
    assert!(empty.rows(&[], &HashSet::new()).is_empty());
    assert!(empty.list(&[], 0).is_empty());
}

#[test]
fn structural_undo_detaches_pages_until_their_markers_return() {
    let mut maps = folders::demo();
    let mut board = Board::demo();
    let child = maps.len();
    maps.push(FolderMap {
        id: "new".into(),
        title: "Subfolder".into(),
        ..Default::default()
    });
    board
        .run(&mut maps, 1, Command::Folder(child, p(20., 40.)))
        .unwrap();
    assert_eq!(Directory::new(&maps).path(child), [0, 1, child]);
    board
        .run(&mut maps, 1, Command::MoveFolder(child, DropAt::Folder(2)))
        .unwrap();
    assert_eq!(Directory::new(&maps).path(child), [0, 2, child]);
    board.history(&mut maps, false).unwrap();
    assert_eq!(Directory::new(&maps).path(child), [0, 1, child]);
    board.history(&mut maps, false).unwrap();
    assert!(!Directory::new(&maps).contains(child));
    assert_eq!(maps[child].title, "Subfolder");
    board.history(&mut maps, true).unwrap();
    assert_eq!(Directory::new(&maps).path(child), [0, 1, child]);
}

#[test]
fn very_deep_tree_has_no_call_stack_dependency() {
    const N: usize = 12000;
    let maps: Vec<_> = (0..N).map(|i| map("x", &[i + 1], &[])).collect();
    let d = Directory::new(&maps);
    let rows = d.rows(&maps, &HashSet::new());
    assert_eq!(rows.len(), N);
    assert_eq!(rows[N - 1], folder(N - 1, N - 1));
    assert_eq!(d.path(N - 1).len(), N);
    assert!(!d.can_move_folder(1, N - 1));
}
