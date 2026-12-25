use std::collections::HashSet;
use videron_map::{
    Scene,
    directory::{Directory, Item, StageKey, TrackKey},
    folders::{FolderMap, Marker},
    grid::Grid,
    p,
};

fn tree(maps: &[FolderMap]) -> Vec<Item> {
    Directory::new(maps).tree_items(maps, &HashSet::new(), &HashSet::new(), &HashSet::new())
}

fn folder(title: &str, children: &[usize]) -> FolderMap {
    FolderMap {
        title: title.to_owned(),
        markers: children
            .iter()
            .map(|&target| Marker {
                pinned: false,
                target,
                title: String::new(),
                count: 0,
                pos: p(0., 0.),
            })
            .collect(),
        ..Default::default()
    }
}

fn page() -> FolderMap {
    // Two identically named stages. Their seats deliberately disagree with
    // alphabetical order and the physical order of the scene's nodes.
    let mut scene = Scene::stress(5);
    for (n, title) in scene.nodes.iter_mut().zip(["Я", "Б", "В", "Б", "А"]) {
        n.title = title.into();
    }
    let mut g = Grid::new(4, p(0., 0.), 3, 3);
    g.stages = vec!["Повтор".into(); 3];
    let mut ordinary = Grid::new(9, p(0., 0.), 1, 1);
    for (slot, owner) in [(0, 2), (2, 0), (6, 3)] {
        g.slots[slot] = Some(scene.nodes[owner].id.clone());
    }
    ordinary.slots[0] = Some(scene.nodes[4].id.clone());
    FolderMap {
        scene,
        grids: vec![ordinary, g],
        ..Default::default()
    }
}

#[test]
fn nested_tree_groups_seated_notes_and_lists_other_notes_once() {
    let maps = [
        folder("Root", &[1, 2, 1]),
        folder("Z", &[]),
        FolderMap {
            title: "A".into(),
            markers: folder("", &[3]).markers,
            ..page()
        },
        folder("Child", &[]),
    ];
    let rows = tree(&maps);
    let layout: Vec<_> = rows
        .iter()
        .map(|r| (r.page, r.depth, r.note, r.track.map(|k| k.grid), r.column))
        .collect();
    assert_eq!(
        layout,
        [
            (0, 0, None, None, None),
            (2, 1, None, None, None),
            (3, 2, None, None, None),
            (2, 2, None, Some(4), None),
            (2, 3, None, Some(4), Some(0)),
            (2, 4, Some(2), Some(4), Some(0)),
            (2, 4, Some(3), Some(4), Some(0)),
            (2, 3, None, Some(4), Some(1)),
            (2, 3, None, Some(4), Some(2)),
            (2, 4, Some(0), Some(4), Some(2)),
            (2, 2, Some(4), None, None),
            (2, 2, Some(1), None, None),
            (1, 1, None, None, None),
        ]
    );
    assert_eq!(rows.iter().filter(|row| row.is_folder()).count(), 4);
    assert_eq!(rows[4].stage(), rows[5].stage());
    assert_eq!(
        rows[4].stage(),
        Some(StageKey {
            track: TrackKey { page: 2, grid: 4 },
            column: 0
        })
    );
    assert!(rows[3].stage().is_none());
}

#[test]
fn list_keeps_indices_and_refreshes_stage_membership_after_reorder() {
    let mut maps = [
        FolderMap {
            markers: folder("", &[1]).markers,
            ..page()
        },
        folder("Child", &[]),
        page(),
    ];
    let d = Directory::new(&maps);
    let old = d.list(&maps, 0);
    for col in [0, 2] {
        let flat = d.list_items(&maps, 0);
        assert_eq!(flat.len(), old.len());
        for (row, item) in old.iter().zip(&flat) {
            assert_eq!(
                (row.page, row.depth, row.note),
                (item.page, item.depth, item.note)
            );
        }
        assert!(flat[0].is_folder());
        assert!(flat[1].track.is_none());
        assert_eq!(
            flat.iter().find(|r| r.note == Some(2)).unwrap().column,
            Some(col)
        );
        if col == 0 {
            assert!(maps[0].grids[1].move_stage(0, 2));
        }
    }
    assert!(d.list_items(&maps, 2).is_empty());
    assert!(d.list_items(&maps, usize::MAX).is_empty());
    assert!(tree(&[]).is_empty());
}

#[test]
fn folds_are_local_and_do_not_leak_notes_from_hidden_stages() {
    let maps = [
        FolderMap {
            markers: folder("", &[1]).markers,
            ..page()
        },
        page(),
    ];
    let d = Directory::new(&maps);
    let track = TrackKey { page: 0, grid: 4 };
    let hidden = StageKey {
        track: TrackKey { page: 1, grid: 4 },
        column: 0,
    };
    let rows = d.tree_items(
        &maps,
        &HashSet::new(),
        &HashSet::from([track]),
        &HashSet::from([hidden]),
    );
    assert_eq!(rows.iter().filter(|r| r.track == Some(track)).count(), 1);
    assert_eq!(rows.iter().filter(|r| r.stage() == Some(hidden)).count(), 1);
    assert_eq!(
        rows.iter().filter_map(|r| r.note).collect::<Vec<_>>(),
        [0, 4, 1, 4, 1]
    );
    let collapsed = d.tree_items(&maps, &HashSet::from([1]), &HashSet::new(), &HashSet::new());
    assert_eq!(collapsed.iter().filter(|r| r.page == 1).count(), 1);
    assert_eq!(d.list_items(&maps, 1).len(), 5);
}

#[test]
fn repeated_or_missing_seats_cannot_duplicate_rows() {
    let mut map = page();
    let mut next = map.grids[1].clone();
    next.id = 5;
    next.slots[1] = Some("deleted".into());
    next.slots[4] = Some(map.scene.nodes[1].id.clone());
    map.grids.push(next.clone());
    map.grids.push(next);
    let maps = [map];
    let rows = tree(&maps);
    let ids: Vec<_> = rows.iter().filter_map(|r| r.note).collect();
    assert_eq!(ids, [2, 3, 0, 1, 4]);
    let tracks: Vec<_> = rows
        .iter()
        .filter_map(|r| r.track.filter(|_| r.column.is_none()))
        .map(|t| t.grid)
        .collect();
    assert_eq!(tracks, [4, 5]);
    let flat = Directory::new(&maps).list_items(&maps, 0);
    for item in flat {
        assert_eq!(
            item.stage(),
            rows.iter().find(|r| r.note == item.note).unwrap().stage()
        );
    }
}

#[test]
fn hundred_by_hundred_track_keeps_every_live_index() {
    let mut map = FolderMap {
        scene: Scene::stress(10_000),
        ..Default::default()
    };
    let mut g = Grid::new(5, p(0., 0.), 100, 100);
    g.stages = vec!["Stage".into(); 100];
    for (slot, n) in g.slots.iter_mut().zip(map.scene.nodes.iter().rev()) {
        *slot = Some(n.id.clone());
    }
    map.grids.push(g);
    let maps = [map];
    let rows = tree(&maps);
    assert_eq!(rows.len(), 10102);
    for column in 0..100 {
        let base = 2 + 101 * column;
        assert_eq!(rows[base].column, Some(column));
        for row in 0..100 {
            let note = rows[base + 1 + row];
            assert_eq!(note.stage(), rows[base].stage());
            assert_eq!(note.note, Some(9999 - 100 * row - column));
        }
    }
    let flat = Directory::new(&maps).list_items(&maps, 0);
    assert_eq!(flat.len(), 10_000);
    for note in flat {
        assert_eq!(note.column, Some((9999 - note.note.unwrap()) % 100));
    }
}
