use serde_json::json;
use std::collections::HashSet;
use videron_map::{
    Node, Pos,
    board::FrameGroup,
    folder_layout::{
        Mode::{Arrange, Separate},
        Plan, has_stacks, plan,
    },
    folders::{FolderMap, Marker},
    grid::Grid,
    ink::{Ink, InkShape},
    legacy_note, p,
};

fn note(name: &str, x: f32, y: f32) -> Node {
    let mut node = legacy_note::parse(&json!({"id":name,"title":name,"x":x,"y":y}), 0).unwrap();
    // Node.group tracks its owning folder. This is not a mapGroupId.
    node.group = Some("root".into());
    node
}

fn folder(name: &str, index: usize, pos: Pos) -> Marker {
    Marker {
        title: name.into(),
        target: index,
        pos,
        count: 0,
        pinned: false,
    }
}

fn apply(map: &mut FolderMap, plan: &Plan) {
    for &(i, pos) in &plan.notes {
        map.scene.nodes[i].pos = pos;
    }
    for &(i, pos) in &plan.markers {
        map.markers[i].pos = pos;
    }
}

#[test]
fn migrated_import_matches_original_js_plan_and_is_idempotent() {
    // Measured with planFolderContentsLayout in frontend/folder-layout.js,
    // from the original folder-arrange.test.mjs fixture.
    let mut map = FolderMap::default();
    map.scene.nodes = vec![
        note("Entry 12", -7000., 1100.),
        note("Entry 3", 7000., 1100.),
    ];
    map.markers = vec![
        folder("Folder 10", 1, p(4200., 5000.)),
        folder("Folder 2", 2, p(-4200., -5000.)),
    ];
    let layout = plan(&map, Arrange);
    assert_eq!(map.scene.nodes[0].pos, p(-7000., 1100.));
    assert_eq!(map.markers[0].pos, p(4200., 5000.));
    assert_eq!(layout.markers, vec![(1, p(-74., -43.)), (0, p(74., -43.))]);
    assert_eq!(layout.notes, vec![(1, p(-74., 43.)), (0, p(74., 43.))]);
    apply(&mut map, &layout);
    assert!(plan(&map, Arrange).is_empty());

    for n in &mut map.scene.nodes {
        n.r = 78.;
    }
    map.ink.push(Ink {
        id: 1,
        origin: p(-350., -180.),
        shape: InkShape::Rect(p(700., 360.)),
        style: Default::default(),
    });
    let large = plan(&map, Arrange);
    assert_eq!(large.markers, vec![(1, p(-172., 274.)), (0, p(0., 274.))]);
    assert_eq!(large.notes, vec![(1, p(172., 274.)), (0, p(-172., 472.))]);
    apply(&mut map, &large);
    assert!(plan(&map, Arrange).is_empty());
}

#[test]
fn only_icons_on_this_page_are_arranged_and_pins_stay_put() {
    let mut map = FolderMap::default();
    map.markers = vec![
        folder("Я", 1, p(100., 40.)),
        folder("я 2", 2, p(-100., -40.)),
        folder("A", 3, p(500., 500.)),
    ];
    map.markers[0].pinned = true;
    let layout = plan(&map, Arrange);
    assert!(layout.notes.is_empty());
    assert_eq!(
        layout.markers.iter().map(|m| m.0).collect::<Vec<_>>(),
        [1, 2]
    );
    apply(&mut map, &layout);
    assert!(plan(&map, Arrange).is_empty());
    assert_eq!(map.markers[0].pos, p(100., 40.));
}

#[test]
fn locked_labels_are_not_sort_keys_and_natural_order_is_stable() {
    let mut map = FolderMap::default();
    let names = [
        "Я",
        "A",
        "Ёлка 10",
        "елка 2",
        "ёлКА 002",
        "Елка 1234567890123456789012345",
        "елка 999999999999999999999999",
        "Entry 0",
    ];
    map.scene.nodes = names.iter().map(|name| note(name, 5., 7.)).collect();
    map.scene.nodes[0].pos.x = -5.;
    map.scene.nodes[0].locked = true;
    map.scene.nodes[1].locked = true;
    let layout = plan(&map, Arrange);
    assert_eq!(
        layout.notes.iter().map(|m| m.0).collect::<Vec<_>>(),
        [0, 1, 3, 4, 2, 6, 5, 7]
    );
    map.scene.nodes[0].title = "Last".into();
    map.scene.nodes[1].title = "First".into();
    assert_eq!(plan(&map, Arrange), layout);
}

#[test]
fn preserve_full_grid_frame_and_labels_not_just_their_centres() {
    let mut map = FolderMap::default();
    let mut grid = Grid::new(1, p(0., 0.), 12, 6);
    grid.stages = vec!["Stage".into(); 12];
    grid.slots[0] = Some("seat".into());
    let mut seat = note("seat", 0., 0.);
    seat.pos = grid.position(0);
    map.grids.push(grid);
    map.frames.push(FrameGroup {
        id: 1,
        members: vec!["a".into(), "b".into()],
        ink: vec![],
    });
    map.scene.nodes = vec![
        seat,
        note("a", -900., -250.),
        note("b", -660., 270.),
        note("pin", 870., 300.),
    ];
    map.scene.nodes[3].pinned = true;
    for i in 0..31 {
        map.scene.nodes.push(note(&format!("Note {i}"), 10., 20.));
    }
    let (a, b) = map.frames[0].bounds(&map.scene.nodes).unwrap();
    let layout = plan(&map, Arrange);
    assert_eq!(layout.notes.len(), 31);
    for &(index, at) in &layout.notes {
        assert!(index >= 4);
        let x = at.x;
        let y = at.y;
        assert!(x.abs() >= 576. + 66. || y + 16. + 26. <= -288. - 64. || y - 16. >= 288.);
        assert!(x + 66. <= a.x || x - 66. >= b.x || y + 42. <= a.y || y - 16. >= b.y);
    }
    apply(&mut map, &layout);
    assert!(plan(&map, Arrange).is_empty());
}

#[test]
fn repair_only_exact_stacks_reserving_pins_and_groups_before_free_entries() {
    // The positions follow planFolderStackLayout with the contiguous east
    // cell already occupied and the pinned entry last in paint order.
    let mut map = FolderMap::default();
    map.scene.nodes = vec![
        note("a", 5., 7.),
        note("b", 5., 7.),
        note("aside", 110., 7.),
        note("grouped", 5., 7.),
        note("pin", 5., 7.),
        note("near", 5., 7.001),
    ];
    map.scene.nodes[4].pinned = true;
    map.frames.push(FrameGroup {
        id: 1,
        members: vec!["grouped".into()],
        ink: vec![1],
    });
    map.ink.push(Ink {
        id: 1,
        origin: p(-500., -500.),
        shape: InkShape::Rect(p(20., 20.)),
        style: Default::default(),
    });
    assert!(has_stacks(&map));
    let layout = plan(&map, Separate);
    assert_eq!(layout.notes, [(0, p(115., -103.)), (1, p(115., 117.))]);
    assert!(layout.markers.is_empty());
    apply(&mut map, &layout);
    assert!(!has_stacks(&map));
    assert!(plan(&map, Separate).is_empty());
}

#[test]
fn ten_thousand_coincident_notes_use_distinct_spots_and_skip_folder_markers() {
    let mut map = FolderMap::default();
    map.markers.push(folder("A", 1, p(110., -110.)));
    let mut node = note("a", 0., 0.);
    for i in 0..10_000 {
        node.id = i.to_string();
        node.pos.x = if i % 2 == 0 { -0. } else { 0. };
        map.scene.nodes.push(node.clone());
    }
    let layout = plan(&map, Separate);
    assert_eq!(layout.notes.len(), 9999);
    assert_eq!(layout.notes[0], (1, p(110., 0.)));
    let mut seen = HashSet::from([(0, 0), (110, -110)]);
    for (_, pos) in &layout.notes {
        assert!(seen.insert((pos.x as i32, pos.y as i32)));
    }
    apply(&mut map, &layout);
    assert!(!has_stacks(&map));
}

#[test]
fn map_boundaries_do_not_create_unsavable_coordinates() {
    let mut map = FolderMap::default();
    let edge = 16_777_216.;
    map.scene.nodes = (1..=16).map(|i| note(&i.to_string(), edge, edge)).collect();
    for mode in [Arrange, Separate] {
        let layout = plan(&map, mode);
        assert!(layout.notes.len() >= 15);
        for (_, pos) in &layout.notes {
            assert!(pos.x.abs() <= edge && pos.y.abs() <= edge);
        }
    }
}

#[test]
fn repair_reserves_icons_and_captions_across_cell_boundaries() {
    let mut map = FolderMap::default();
    map.scene.nodes = vec![
        note("base", 0., 0.),
        note("copy", 0., 0.),
        note("aside", 166., -110.),
    ];
    for n in &mut map.scene.nodes {
        n.r = 32.;
    }
    // Nearest cells to the two candidate positions (110,-110) and
    // (110,0) are vacant, but both have a neighbour just 56 units away.
    map.markers.push(folder("Neighbour", 1, p(166., 0.)));
    assert_eq!(plan(&map, Separate).notes, [(1, p(110., 110.))]);
    map.markers.clear();
    // The title below this note needs room even when its body ends
    // 12 units above the next note's top.
    map.scene.nodes[2].pos = p(110., -186.);
    assert_eq!(plan(&map, Separate).notes, [(1, p(110., 0.))]);
}

#[test]
fn fractional_coordinates_do_not_drift_on_repeated_arrangement() {
    // At this centre the left and right columns lie on different sides
    // of the 4096 boundary, with different f32 precision.
    let mut map = FolderMap::default();
    map.scene.nodes = vec![note("a", -104.149, 0.5), note("b", 8192.531, 0.5)];
    let layout = plan(&map, Arrange);
    assert_eq!(layout.notes.len(), 2);
    apply(&mut map, &layout);
    assert!(plan(&map, Arrange).is_empty());
}

#[test]
fn shared_frame_geometry_matches_individual_frames_in_both_paint_orders() {
    let mut map = FolderMap::default();
    let mut base = note("base", 0., 0.);
    for i in 0..400 {
        base.id = i.to_string();
        base.pos = p((i % 20) as f32 * 94., (i / 20) as f32 * 95.);
        base.r = 16. + (i % 58) as f32;
        map.scene.nodes.push(base.clone());
        if i % 2 == 1 {
            map.frames.push(FrameGroup {
                id: i as u64,
                members: vec![(i - 1).to_string(), i.to_string()],
                ink: if i % 7 == 0 { vec![1] } else { Vec::new() },
            });
        }
    }
    let old: Vec<_> = map
        .frames
        .iter()
        .filter_map(|f| f.bounds(&map.scene.nodes).map(|(a, b)| (f.id, a, b)))
        .collect();
    let current = || map.frame_bounds().map(|(f, a, b)| (f.id, a, b));
    assert_eq!(current().collect::<Vec<_>>(), old);
    assert!(current().rev().eq(old.iter().rev().copied()));
    let first = old[0];
    map.frames.truncate(1);
    assert_eq!(
        map.frame_bounds().map(|(f, a, b)| (f.id, a, b)).next(),
        Some(first)
    );
}
