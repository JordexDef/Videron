//! Placement from the map and from multiple tree branches shares the same
//! reversible change. In particular, creating the parent tile is not a
//! separate undo step and moving to the same folder preserves redo.
use videron_map::{board::parent, folders::FolderMap, legacy_workspace, save_layout::Layout};

fn fixture() -> legacy_workspace::Loaded {
    legacy_workspace::read(r#"{
        "areas":[
            {"id":"origin","name":"Origin"},
            {"id":"other","name":"Other"},
            {"id":"small","parentId":"origin","grid":{"cols":2,"rows":1,"spacing":103,"x":35,"y":50}},
            {"id":"full","parentId":"other","grid":{"cols":1,"rows":1,"spacing":91,"x":62,"y":120}}
        ],
        "notes":[
            {"id":"root","title":"Do not move"},
            {"id":"a","areaId":"small","slot":1,"title":"First"},
            {"id":"b","areaId":"origin","x":190,"y":41,"title":"Second"},
            {"id":"c","areaId":"full","slot":0,"title":"Other"}
        ]
    }"#).unwrap()
}

fn append_empty(maps: &mut Vec<FolderMap>) -> usize {
    let child = maps.len();
    maps.push(FolderMap {
        layout_prepared: true,
        id: "created".into(),
        title: "New folder".into(),
        ..Default::default()
    });
    child
}

#[test]
fn map_picker_fills_only_empty_seats_and_skips_repeated_targets() {
    let mut file = fixture();
    let (maps, board) = (&mut file.maps, &mut file.board);
    let ids = ["a".to_owned(), "b".to_owned()];
    maps[1].scene.select_all(true);
    let initial = Layout::capture(maps);
    let grid = maps[1].grids[0].id;
    let full = maps[2].grids[0].id;
    for target in [(1, None), (2, Some(full))] {
        assert!(board.move_map_notes(maps, 1, &ids, Some(target)).is_err());
        assert_eq!(board.revision(), 0);
        assert!(Layout::capture(maps) == initial);
    }
    board
        .move_map_notes(maps, 1, &ids, Some((1, Some(grid))))
        .unwrap();
    assert_eq!(maps[1].grids[0].slots, [Some("b".into()), Some("a".into())]);
    assert!(
        board
            .move_map_notes(maps, 1, &ids, Some((1, Some(grid))))
            .is_err()
    );
    assert_eq!(board.revision(), 1);
    board.history(maps, false).unwrap();
    assert!(Layout::capture(maps) == initial);
    assert!(!board.can_undo() && board.can_redo());
    assert!(
        board
            .move_map_notes(maps, 1, &ids, Some((1, None)))
            .is_err()
    );
    assert!(!board.can_undo() && board.can_redo());
}

#[test]
fn map_picker_creates_one_atomic_nested_folder_and_validates_the_selection() {
    let mut file = fixture();
    let (maps, board) = (&mut file.maps, &mut file.board);
    let ids = ["a".to_owned(), "b".to_owned()];
    let initial = Layout::capture(maps);
    let child = append_empty(maps);
    assert!(board.move_map_notes(maps, 1, &ids, None).is_err());
    assert_eq!(parent(maps, child), None);
    assert!(!board.can_undo());
    maps[1].scene.select_all(true);
    assert_eq!(
        board.move_map_notes(maps, 1, &ids, None).unwrap().page,
        child
    );
    assert_eq!(parent(maps, child), Some(1));
    assert_eq!(maps[child].scene.count(), 2);
    assert!(maps[1].grids[0].slots.iter().all(Option::is_none));
    let moved = Layout::capture(maps);
    assert_eq!(board.history(maps, false).unwrap().page, 1);
    assert!(!board.can_undo());
    assert_eq!(maps[1].scene.count(), 2);
    assert_eq!(parent(maps, child), None);
    assert!(Layout::capture(maps) == initial);
    board.history(maps, true).unwrap();
    assert!(Layout::capture(maps) == moved);
}

#[test]
fn map_picker_creates_a_root_child_for_branches_without_absorbing_an_old_root_selection() {
    let mut file = fixture();
    let (maps, board) = (&mut file.maps, &mut file.board);
    let initial = Layout::capture(maps);
    let child = append_empty(maps);
    maps[0].scene.select_all(true);
    let ids = ["a".to_owned(), "c".to_owned()];
    board.new_folder_batch(maps, 1, &ids, false).unwrap();
    assert_eq!(parent(maps, child), Some(0));
    assert_eq!(maps[0].scene.nodes[0].id, "root");
    assert_eq!(maps[child].scene.count(), 2);
    assert_eq!(
        board.history_batch(false),
        Some((ids.as_slice(), &[][..], false))
    );
    board.history(maps, false).unwrap();
    assert_eq!(parent(maps, child), None);
    assert!(!board.can_undo());
    assert!(Layout::capture(maps) == initial);
}
