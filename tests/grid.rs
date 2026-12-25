use videron_map::{Scene, grid::Grid, p};

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn hit_testing_uses_half_pitch_per_axis_and_open_right_and_bottom_edges() {
    let mut grid = Grid::new(1, p(100., 100.), 2, 3);
    assert_eq!(grid.step, p(96., 96.));
    assert!(grid.set_step(p(120., 110.)));
    grid.center = p(100., 100.);
    assert_eq!(grid.position(0), p(40., -10.));
    assert_eq!(grid.position(5), p(160., 210.));
    for i in 0..6 {
        assert_eq!(grid.nearest(grid.position(i)), Some(i));
    }
    assert_eq!(grid.nearest(p(-20., -65.)), Some(0));
    assert_eq!(grid.nearest(p(100., 45.)), Some(3));
    assert_eq!(grid.nearest(p(219.99, 264.99)), Some(5));
    assert_eq!(grid.nearest(p(-20.1, -65.)), None);
    assert_eq!(grid.nearest(p(220., 0.)), None);
    assert_eq!(grid.nearest(p(0., 265.)), None);
    assert_eq!(grid.nearest(p(f32::NAN, 0.)), None);
}

#[test]
fn resizing_reserves_surviving_cells_then_reseats_overflow_and_keeps_origin() {
    let mut grid = Grid::new(2, p(5., -20.), 3, 2);
    for (name, i) in [("spill", 2), ("keep", 3), ("another", 5)] {
        assert!(grid.place(&ids(&[name]), i));
    }
    let origin = grid.position(0);
    assert!(grid.resize(2, 2));
    assert_eq!(
        grid.slots,
        vec![
            Some("spill".into()),
            Some("another".into()),
            Some("keep".into()),
            None
        ]
    );
    assert!(grid.resize(5, 3));
    assert_eq!(grid.slots[5].as_deref(), Some("keep"));
    assert_eq!(grid.position(0), origin);
    let unchanged = grid.clone();
    for (w, h) in [(0, 1), (1, 2), (1, 101), (usize::MAX, usize::MAX)] {
        assert!(!grid.resize(w, h));
        assert_eq!(grid, unchanged);
    }
    for pitch in [p(24., 321.), p(23., 320.), p(24.5, 50.), p(f32::NAN, 44.)] {
        assert!(!grid.set_step(pitch));
        assert_eq!(grid, unchanged);
    }
    assert!(grid.set_step(p(24., 320.)));
    assert_eq!(grid.position(0), origin);
    assert_eq!(grid.position(6), origin + p(24., 320.));
}

#[test]
fn incoming_batch_is_atomic_and_never_displaces_another_occupant() {
    let mut grid = Grid::new(3, p(0., 0.), 2, 2);
    assert!(grid.place(&ids(&["c"]), 3));
    assert!(grid.place(&ids(&["b", "a", "d"]), 2));
    assert_eq!(
        grid.slots.iter().flatten().cloned().collect::<Vec<_>>(),
        ids(&["a", "d", "b", "c"])
    );
    let before = grid.clone();
    assert!(!grid.place(&ids(&["b", "z"]), 2));
    assert!(!grid.place(&ids(&["z"]), 0));
    assert!(!grid.place(&ids(&["b"]), 4));
    assert_eq!(grid, before);
    grid.remove(&ids(&["a", "a", "missing"]));
    assert!(grid.place(&ids(&["z", "z"]), 1));
    assert_eq!(
        grid.slots.iter().flatten().cloned().collect::<Vec<_>>(),
        ids(&["z", "d", "b", "c"])
    );
}

#[test]
fn full_grid_swap_preview_and_commit_match() {
    let mut grid = Grid::new(1, p(0., 0.), 2, 1);
    assert!(grid.place(&ids(&["left", "right"]), 0));
    let before = grid.clone();
    let preview = grid.plan(&ids(&["right"]), 0).unwrap();
    assert_eq!(preview, vec![(0, "right".into()), (1, "left".into())]);
    assert_eq!(grid, before);
    assert!(grid.place(&ids(&["right"]), 0));
    for (seat, name) in preview {
        assert_eq!(grid.slots[seat], Some(name));
    }
}

#[test]
fn moving_an_existing_selection_preserves_offsets_around_the_dragged_note() {
    // Fixture from Videron's area-grid.test.mjs. The note at 14 occupies
    // the future seat of "below" until the whole batch moves.
    let mut grid = Grid::new(1, p(0., 0.), 6, 4);
    for (name, slot) in [("below", 18), ("diagonal", 14), ("lead", 12)] {
        assert!(grid.place(&ids(&[name]), slot));
    }
    let selection = ids(&["lead", "diagonal", "below"]);
    assert_eq!(
        grid.plan(&selection, 8),
        Some(vec![
            (8, "lead".into()),
            (10, "diagonal".into()),
            (14, "below".into())
        ])
    );
    assert!(grid.place(&selection, 8));
    assert_eq!(grid.slots.iter().flatten().count(), 3);
    assert_eq!(grid.slots[14].as_deref(), Some("below"));
    // A translated column falling off the left edge must not wrap.
    assert!(grid.place(&ids(&["diagonal", "lead"]), 6));
    assert_eq!(grid.slots[6].as_deref(), Some("diagonal"));
    assert!(grid.slots[4].is_none());
}

#[test]
fn nearest_free_seats_follow_both_pitches_at_every_edge_and_around_holes() {
    // Compare the planner with the physical-distance rule from the original
    // JS grid tests for all 56 targets, including equal horizontal/vertical pitch.
    let mut grid = Grid::new(1, p(0., 0.), 7, 8);
    for slot in [0, 3, 8, 19, 20, 34, 41] {
        grid.slots[slot] = Some(format!("stationary{slot}"));
    }
    let selection = ids(&["a", "b", "c", "d", "e"]);
    for step in [p(64., 24.), p(24., 64.), p(64., 64.)] {
        assert!(grid.set_step(step));
        for start in 0..grid.slots.len() {
            let mut possible: Vec<_> = (0..grid.slots.len())
                .filter(|&i| grid.slots[i].is_none())
                .collect();
            possible.sort_by(|&a, &b| {
                let da = grid.position(a) - grid.position(start);
                let db = grid.position(b) - grid.position(start);
                da.norm2()
                    .total_cmp(&db.norm2())
                    .then(da.y.abs().total_cmp(&db.y.abs()))
                    .then(b.cmp(&a))
            });
            let seats: Vec<_> = grid
                .plan(&selection, start)
                .unwrap()
                .into_iter()
                .map(|(seat, _)| seat)
                .collect();
            assert_eq!(seats, possible[..selection.len()]);
        }
    }
}

#[test]
fn largest_grid_keeps_the_lead_on_the_last_cell_and_uses_the_nearest_neighbour() {
    let mut grid = Grid::new(5, p(111., -85.), 100, 100);
    assert!(grid.set_step(p(96., 96.)));
    assert!(grid.place(&ids(&["last", "first"]), 9999));
    assert_eq!(grid.slots[9999].as_deref(), Some("last"));
    assert_eq!(grid.slots[9998].as_deref(), Some("first"));
    assert_eq!(grid.nearest(grid.position(9999)), Some(9999));
}

#[test]
fn aligning_after_reordering_or_detaching_keeps_manual_pins_and_note_content() {
    let mut scene = Scene::stress(3);
    scene.nodes[0].pinned = true;
    let original = scene.nodes.clone();
    let mut grid = Grid::new(8, p(90., 35.), 2, 1);
    assert!(grid.place(&[original[0].id.clone(), original[2].id.clone()], 0));
    scene.nodes.reverse();
    grid.align(&mut scene.nodes);
    assert_eq!(scene.nodes[0].pos, grid.position(1));
    assert_eq!(scene.nodes[2].pos, grid.position(0));
    assert_eq!(scene.nodes[1].pos, original[1].pos);
    let released = scene.nodes[0].pos;
    grid.remove(std::slice::from_ref(&original[2].id));
    grid.center = p(500., -350.);
    grid.align(&mut scene.nodes);
    assert_eq!(scene.nodes[0].pos, released);
    assert_eq!(scene.nodes[2].pos, grid.position(0));
    for (node, old) in scene.nodes.iter().zip(original.iter().rev()) {
        assert_eq!(
            (node.pinned, &node.title, &node.plain),
            (old.pinned, &old.title, &old.plain)
        );
    }
}

#[test]
fn unchanged_dimensions_do_not_round_the_center_or_create_a_spurious_edit() {
    let mut grid = Grid::new(1, p(0.1, 0.3), 100, 100);
    let before = grid.clone();
    assert!(grid.resize(100, 100));
    assert!(grid.set_step(grid.step));
    assert_eq!(grid, before);
}
