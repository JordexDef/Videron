//! Camera coordinates and history are intentionally outside the integrator.
use videron_map::{Edge, Pos, Scene, Shape, content_radius, layout::Layout, p};

const STEP: f32 = 1. / 60.;
fn positions(scene: &Scene) -> Vec<Pos> {
    scene.nodes.iter().map(|n| n.pos).collect()
}
fn settle(layout: &mut Layout, scene: &mut Scene) -> usize {
    let mut frames = 0;
    while layout.active() {
        let active = layout.step(scene, STEP);
        frames += 1;
        assert_eq!(layout.active(), active);
        assert!(frames <= 720);
    }
    frames
}
fn near(actual: Pos, expected: Pos) {
    assert!(
        (actual - expected).norm2() < 0.01 * 0.01,
        "{actual:?} should be near {expected:?}"
    );
}
fn pair() -> Scene {
    let mut s = Scene::stress(2);
    // The stress grid creates implicit links. The JS fixture is a direct one.
    s.links[0].manual = true;
    s.nodes[0].pos = p(0., 0.);
    s.nodes[1].pos = p(264., 82.);
    s.nodes[0].r = 36.;
    s.nodes[1].r = 28.;
    s
}

#[test]
fn longer_links_keep_a_gradient_and_tags_are_gentler_than_direct_links() {
    let sample = |distance: f32, manual| {
        let mut scene = pair();
        scene.links[0].manual = manual;
        scene.nodes[1].pos = p(distance, 0.);
        let mut sim = Layout::default();
        sim.wake(&scene);
        sim.step(&mut scene, STEP);
        let first = scene.nodes[0].pos.x;
        assert!(settle(&mut sim, &mut scene) < 719);
        (first, scene.nodes[1].pos.x - scene.nodes[0].pos.x)
    };
    let (nearby, direct_gap) = sample(260., true);
    let (indirect, tag_gap) = sample(260., false);
    let (long, _) = sample(520., true);
    let (longer, _) = sample(1200., true);
    assert!(nearby > 2. * indirect && indirect > 0.);
    assert!(tag_gap > direct_gap + 12.);
    assert!(nearby < long && long + 0.3 < longer && longer < 8. * 0.76);
}

#[test]
fn an_unlinked_folder_member_stays_where_it_was_placed() {
    let mut scene = Scene::stress(3);
    scene.links.truncate(1);
    for (i, n) in scene.nodes.iter_mut().enumerate() {
        n.group = Some("folder".into());
        n.pos = p([0., 300., 2000.][i], 0.);
    }
    let mut sim = Layout::default();
    sim.wake(&scene);
    assert!(settle(&mut sim, &mut scene) < 720);
    assert!(scene.nodes[0].pos.x > 0. && scene.nodes[1].pos.x < 300.);
    assert_eq!(scene.nodes[2].pos, p(2000., 0.));
}

#[test]
fn large_notes_move_less_without_drifting_on_contact() {
    for x in [80., 290.] {
        let mut scene = pair();
        scene.nodes[0].r = 72.;
        scene.nodes[1].pos = p(x, 0.);
        let mut sim = Layout::default();
        sim.wake(&scene);
        sim.step(&mut scene, STEP);
        let large = scene.nodes[0].pos.x.abs();
        let small = (scene.nodes[1].pos.x - x).abs();
        assert!(large > 0. && small > 1.9 * large);
        assert!(settle(&mut sim, &mut scene) < 719);
        near(scene.nodes[0].pos * 2. + scene.nodes[1].pos, p(x, 0.));
    }
}

#[test]
fn a_hub_does_not_slow_down_its_leaves() {
    let mut scene = Scene::stress(9);
    scene.nodes[0].pos = Pos::default();
    scene.links.clear();
    for (i, n) in scene.nodes.iter_mut().enumerate().skip(1) {
        // Seven evenly spaced directions cancel, leaving the first edge.
        n.pos = p(220., 0.);
        if i > 1 {
            let angle = std::f32::consts::TAU * (i as f32 - 1.5) / 7.;
            n.pos = p(angle.cos(), angle.sin()) * 220.;
        }
        scene.links.push(Edge {
            a: 0,
            b: i,
            manual: true,
        });
    }
    for n in &mut scene.nodes {
        n.r = 24.;
    }
    let mut sim = Layout::default();
    sim.wake(&scene);
    sim.step(&mut scene, STEP);
    let hub = scene.nodes[0].pos.x;
    let leaf = 220. - scene.nodes[1].pos.x;
    assert!(hub > 0. && leaf > 2. && leaf > 3.9 * hub);
}

#[test]
fn js_reference_frames_for_round_shapes_pins_and_polygon_contacts() {
    use Shape::*;
    // Captured from Videron v0.56.2 frontend/graph.js: Graph.setData
    // with an edge between radii 36 and 28, starting at (0,0) and offset.
    // Compare the second node immediately and at rest. The first is pinned
    // or has equal and opposite displacement.
    let samples = [
        (
            Circle,
            Circle,
            p(264., 82.),
            false,
            p(260.9742, 81.0602),
            p(167.29656, 51.96332),
        ),
        (
            Circle,
            Circle,
            p(264., 82.),
            true,
            p(260.9742, 81.0602),
            p(74.4965, 23.1391),
        ),
        (
            Circle,
            Square,
            p(60., 16.),
            false,
            p(62.8595, 16.),
            p(62.8595, 16.),
        ),
        (
            Square,
            Circle,
            p(44., -44.),
            true,
            p(52.2693, -52.2693),
            p(52.2693, -52.2693),
        ),
        (
            Triangle,
            Square,
            p(60., 18.),
            false,
            p(60.44795, 17.99172),
            p(60.44795, 10.24335),
        ),
        (
            Diamond,
            Pentagon,
            p(-35., 40.),
            false,
            p(-37.57776, 42.57776),
            p(-37.57776, 42.57776),
        ),
        (
            Pentagon,
            Hexagon,
            p(115., -55.),
            false,
            p(114.1921, -54.61361),
            p(88.85867, -42.56721),
        ),
        (
            Hexagon,
            Diamond,
            p(42., -30.),
            false,
            p(46.80148, -34.80148),
            p(46.80148, -34.80148),
        ),
    ];
    for (a, b, offset, pinned, first, last) in samples {
        let mut scene = pair();
        scene.nodes[0].shape = a;
        scene.nodes[0].pinned = pinned;
        scene.nodes[1].shape = b;
        scene.nodes[1].pos = offset;
        let mut sim = Layout::default();
        sim.wake(&scene);
        sim.step(&mut scene, STEP);
        near(scene.nodes[1].pos, first);
        assert!(settle(&mut sim, &mut scene) < 719);
        near(scene.nodes[1].pos, last);
        near(
            scene.nodes[0].pos,
            if pinned {
                Pos::default()
            } else {
                offset - last
            },
        );
    }
}

#[test]
fn unequal_bubbles_stay_centered_and_sleep_after_repeated_wakes() {
    for linked in [false, true] {
        let mut scene = pair();
        if !linked {
            scene.links.clear()
        }
        scene.nodes[0].pos = p(341., 317.);
        scene.nodes[1].pos = p(421., 350.);
        scene.nodes[0].r = content_radius(2000);
        scene.nodes[1].r = content_radius(180);
        for n in &mut scene.nodes {
            n.group = Some("main".into())
        }
        let mut sim = Layout::default();
        for _ in 0..4 {
            sim.wake(&scene);
            assert!(settle(&mut sim, &mut scene) < 720);
            let (a, b) = (&scene.nodes[0], &scene.nodes[1]);
            near((a.pos + b.pos) * 0.5, p(381., 333.5));
            let clearance = (a.pos - b.pos).norm2().sqrt() - a.r - b.r;
            assert!(clearance > 6. && clearance < 30.);
            let frozen = positions(&scene);
            assert!(!sim.step(&mut scene, STEP));
            assert_eq!(frozen, positions(&scene));
        }
    }
}

#[test]
fn pinned_duplicate_centers_separate_with_bounded_travel() {
    let mut scene = pair();
    scene.nodes[1].pos = Pos::default();
    scene.nodes[0].pinned = true;
    scene.nodes[0].r = 78.;
    scene.nodes[1].r = 78.;
    let mut sim = Layout::default();
    sim.wake(&scene);
    let mut last = Pos::default();
    while sim.active() {
        sim.step(&mut scene, STEP);
        assert_eq!(scene.nodes[0].pos, Pos::default());
        let next = scene.nodes[1].pos;
        assert!((next - last).norm2().sqrt() <= 22.001);
        last = next;
    }
    assert!(last.norm2().sqrt() > 162.);
}

#[test]
fn cross_branch_hub_caps_force_independently_of_the_number_of_leaves() {
    let mut scene = Scene::stress(13);
    scene.nodes[0].pos = Pos::default();
    scene.nodes[0].group = Some("main".into());
    scene.links.clear();
    for (i, n) in scene.nodes.iter_mut().enumerate().skip(1) {
        n.pos = p(1500., 80. * (i as f32 - 1.) - 440.);
        n.group = Some("other".into());
        n.pinned = true;
        scene.links.push(Edge {
            a: 0,
            b: i,
            manual: true,
        });
    }
    let before = positions(&scene);
    let mut sim = Layout::default();
    sim.wake(&scene);
    sim.step(&mut scene, STEP);
    let hub = scene.nodes[0].pos;
    assert!(hub.x > 0.38 && hub.x <= 0.55 * 0.76 && hub.y.abs() < 0.001);
    assert_eq!(&positions(&scene)[1..], &before[1..]);
}

#[test]
fn shared_tag_center_is_local_and_never_acts_like_a_global_magnet() {
    let mut scene = Scene::stress(8);
    scene.links.clear();
    for (i, n) in scene.nodes.iter_mut().enumerate() {
        n.r = 16.;
        n.pos = p(i as f32 * 200., 0.);
    }
    // A single note in another branch must not take part in the loose cluster.
    scene.nodes[7].group = Some("other".into());
    scene.tag_sets = vec![(0..8).collect()];
    let mut sim = Layout::default();
    sim.wake(&scene);
    sim.step(&mut scene, STEP);
    assert!(scene.nodes[0].pos.x > 0.);
    assert!(scene.nodes[6].pos.x < 1200.);
    assert_eq!(scene.nodes[7].pos, p(1400., 0.));
    near(
        scene.nodes.iter().fold(Pos::default(), |c, n| c + n.pos) * (1. / 8.),
        p(700., 0.),
    );
}

#[test]
fn unlinked_notes_in_different_hash_cells_still_make_contact() {
    // Two distant islands, each with a contact crossing a cell boundary.
    let mut scene = Scene::stress(4);
    scene.links.clear();
    for (i, n) in scene.nodes.iter_mut().enumerate() {
        n.r = 20.;
        n.pos = p(
            if i % 2 == 0 { -1. } else { 1. },
            if i < 2 { -10_000_000. } else { 10_000_000. },
        );
    }
    let mut sim = Layout::default();
    sim.wake(&scene);
    assert!(settle(&mut sim, &mut scene) < 720);
    for two in scene.nodes.chunks_exact(2) {
        near(two[0].pos, p(-24.4, two[0].pos.y));
        near(two[1].pos, p(24.4, two[1].pos.y));
    }
}

#[test]
fn fixed_rate_rejects_bad_durations_and_drops_suspended_backlog() {
    let mut slow = pair();
    let mut quick = pair();
    let (mut a, mut b) = (Layout::default(), Layout::default());
    a.wake(&slow);
    b.wake(&quick);
    for dt in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(a.step(&mut slow, dt))
    }
    assert_eq!(positions(&slow), positions(&quick));
    a.step(&mut slow, 60.);
    for _ in 0..4 {
        b.step(&mut quick, STEP / 2.);
    }
    assert_eq!(positions(&slow), positions(&quick));
    for _ in 0..6 {
        a.step(&mut slow, STEP * 2.);
        b.step(&mut quick, STEP);
        b.step(&mut quick, STEP);
    }
    assert_eq!(positions(&slow), positions(&quick));
}

#[test]
fn stop_and_gesture_preempt_motion_and_wake_discards_old_velocity() {
    let mut scene = pair();
    let mut sim = Layout::default();
    sim.wake(&scene);
    sim.step(&mut scene, STEP);
    let before = positions(&scene);
    sim.stop();
    assert!(!sim.step(&mut scene, STEP));
    scene.links.clear();
    sim.wake(&scene);
    sim.step(&mut scene, STEP);
    assert_eq!(before, positions(&scene));
    scene.press(scene.nodes[0].pos, false, false);
    assert!(!sim.step(&mut scene, STEP));
    assert_eq!(before, positions(&scene));
    scene.cancel();
    for n in &mut scene.nodes {
        n.pinned = true
    }
    sim.wake(&scene);
    assert!(!sim.active());
}

#[test]
fn demo_reaches_rest_preserving_all_pins() {
    let mut scene = Scene::demo();
    let before = positions(&scene);
    let mut sim = Layout::default();
    sim.wake(&scene);
    let ticks = settle(&mut sim, &mut scene);
    assert!(ticks < 720, "demo must settle before the fail-safe");
    for (i, n) in scene.nodes.iter().enumerate() {
        if n.pinned {
            assert_eq!(before[i], n.pos);
        }
        assert!(n.pos.norm2().is_finite());
    }
}

#[test]
fn large_grid_integrates_with_its_existing_edges() {
    let mut scene = Scene::stress(10_000);
    let mut sim = Layout::default();
    sim.wake(&scene);
    let pos = scene.nodes[0].pos;
    for _ in 0..4 {
        assert!(sim.step(&mut scene, STEP));
    }
    assert!(scene.nodes[0].pos.x > pos.x && scene.nodes[0].pos.y > pos.y);
    assert_eq!(scene.links.len(), 19_800);
    assert!(scene.nodes.iter().all(|n| n.pos.norm2().is_finite()));
    assert!(!scene.can_undo());
}

#[test]
fn grabbing_a_moving_note_before_the_drag_threshold_freezes_the_visible_frame() {
    let mut scene = pair();
    let before = positions(&scene);
    scene.set_automatic(true);
    assert!(scene.tick(STEP));
    let current = positions(&scene);
    assert_ne!(before, current);
    let at = scene.camera.screen(current[0]);
    scene.press(at, false, false);
    for delta in [p(0., 0.), p(1., 1.), p(-2., 1.)] {
        scene.drag(at + delta);
        assert!(!scene.tick(STEP));
        assert_eq!(current, positions(&scene));
    }
    scene.release(at + p(1., 1.));
    assert_eq!(current, positions(&scene));
    assert!(scene.nodes[0].selected);
    scene.history(false);
    assert_eq!(positions(&scene), before);
    assert!(!scene.can_undo());
}
