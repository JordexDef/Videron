//! Portable regression checks. All JS reference values were captured from Videron,
//! so running these tests needs neither a JS runtime nor the original checkout.
use videron_map::{Camera, EXAMPLE, Edge, Pos, Scene, Shape, content_radius, edges, p};

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "expected {b}, got {a}");
}
fn close_pos(a: Pos, b: Pos) {
    close(a.x, b.x);
    close(a.y, b.y);
}
fn positions(scene: &Scene) -> Vec<Pos> {
    scene.nodes.iter().map(|n| n.pos).collect()
}
fn selected(scene: &Scene) -> Vec<usize> {
    scene
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| n.selected.then_some(i))
        .collect()
}
fn translate(scene: &mut Scene, index: usize, by: Pos) {
    let start = scene.camera.screen(scene.nodes[index].pos);
    scene.press(start, false, false);
    scene.release(start + by);
}

#[test]
fn bundled_demo_preserves_js_text_weights_shapes_and_links() {
    let data: Vec<serde_json::Value> = serde_json::from_str(EXAMPLE).unwrap();
    let scene = Scene::demo();
    assert_eq!(scene.nodes.len(), 27);
    assert_eq!(scene.nodes.len(), data.len());
    assert_eq!(scene.count(), 0);
    for (node, record) in scene.nodes.iter().zip(data) {
        assert_eq!(node.title, record["title"].as_str().unwrap());
        assert_eq!(node.plain, record["plain"].as_str().unwrap());
        assert_eq!(
            node.shape,
            serde_json::from_value::<Shape>(record["shape"].clone()).unwrap()
        );
        assert_eq!(node.pinned, record["pinned"].as_bool().unwrap());
        let expected = record["expectedRadius"].as_f64().unwrap();
        assert!(
            (f64::from(node.r) - expected).abs() < 0.00001,
            "{}: {} vs {expected}",
            node.title,
            node.r
        );
    }
    assert_eq!(scene.links.len(), 40);
    let manual: Vec<_> = scene
        .links
        .iter()
        .filter(|e| e.manual)
        .map(|e| (e.a, e.b))
        .collect();
    assert_eq!(manual, [(0, 11), (23, 24)]);
    assert!(
        scene
            .links
            .iter()
            .any(|e| !e.manual && (e.a, e.b) == (2, 9))
    );
}

#[test]
fn radius_is_monotone_and_saturates() {
    let radii = [0, 1, 7, 125, 4200, 10000, usize::MAX].map(content_radius);
    assert_eq!(radii[0], 16.);
    close(radii[4], 55.191475);
    assert_eq!(radii[6], 78.);
    assert!(radii.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn manual_links_dominate_tags_and_are_undirected_without_loops() {
    let got = edges(
        &[(1, 0), (0, 1), (3, 3), (2, 0)],
        &[vec![1, 0, 2], vec![2, 1], vec![0], vec![]],
    );
    assert_eq!(
        got,
        [
            Edge {
                a: 0,
                b: 1,
                manual: true
            },
            Edge {
                a: 0,
                b: 2,
                manual: true
            },
            Edge {
                a: 1,
                b: 2,
                manual: false
            },
        ]
    );
}

#[test]
fn six_members_make_a_clique_but_seven_or_more_make_a_ring() {
    let small = edges(&[], &[(0..6).collect()]);
    assert_eq!(small.len(), 15);
    for n in [7, 10_000] {
        let ring = edges(&[], &[(0..n).collect()]);
        assert_eq!(ring.len(), n);
        assert!(
            ring.iter()
                .all(|e| !e.manual && (e.b == e.a + 1 || (e.a, e.b) == (0, n - 1)))
        );
    }
}

#[test]
fn point_and_rectangle_probes_match_js_for_all_silhouettes() {
    // Columns are the outputs of node-art.js containsPoint with pad 0 and 3,
    // then map-selection.js intersectsNote for a 2.5 by 3.5 rectangle.
    let points = [
        (0., 0.),
        (0., -19.),
        (0., 17.),
        (17., 0.),
        (-13., -13.),
        (12., 12.),
        (-12., 9.),
        (-18., 4.),
        (12., -12.),
        (4., 15.),
        (-16., 11.),
        (3., 21.),
        (14., -7.),
        (17., 7.),
        (20.5, -1.),
        (-19.5, -6.5),
    ];
    let center = p(35., -27.);
    let half = p(1.25, 1.75);
    for (shape, vertices, hit, padded, rect) in [
        (
            Shape::Circle,
            0,
            "1111111111101100",
            "1111111111111111",
            "1111111111111111",
        ),
        (
            Shape::Square,
            4,
            "1000111010001000",
            "1011111011101100",
            "1000111011001000",
        ),
        (
            Shape::Diamond,
            4,
            "1111000001000000",
            "1111011111011110",
            "1111001101001010",
        ),
        (
            Shape::Triangle,
            3,
            "1100001000000000",
            "1100011000100100",
            "1100001000100100",
        ),
        (
            Shape::Pentagon,
            5,
            "1101011001001000",
            "1111111111101101",
            "1111111011001001",
        ),
        (
            Shape::Hexagon,
            6,
            "1011011011001000",
            "1111111111101111",
            "1111111111001110",
        ),
    ] {
        assert_eq!(shape.vertices().count(), vertices);
        for v in shape.vertices() {
            close(v.norm2(), 1.);
        }
        for (i, (x, y)) in points.into_iter().enumerate() {
            let d = p(x, y);
            let actual = [
                shape.hit(d, 20., 0.),
                shape.hit(d, 20., 3.),
                shape.intersects(center, 20., center + d - half, center + d + half),
            ];
            let expected = [hit, padded, rect].map(|column| column.as_bytes()[i] == b'1');
            assert_eq!(actual, expected, "{shape:?} at offset {d:?}");
        }
    }
}

#[test]
fn circle_marquee_counts_tangency_but_not_empty_bounding_box_corners() {
    let c = p(-10., 10.);
    assert!(Shape::Circle.intersects(c, 10., p(0., 9.), p(3., 11.)));
    assert!(!Shape::Circle.intersects(c, 10., p(-2., 18.), p(0., 20.)));
}

#[test]
fn wheel_matches_js_zoom_clamp_and_keeps_pointer_fixed() {
    let cursor = p(13., -75.);
    for (dy, expected) in [
        (120., 0.82036984),
        (-120., 1.2189624),
        (990., 0.45293802),
        (-990., 2.2078075),
    ] {
        let mut cam = Camera {
            center: p(-85., 64.),
            zoom: 1.,
        };
        let anchor = cam.world(cursor);
        cam.wheel(cursor, p(5., dy), false);
        close(cam.zoom, expected);
        close_pos(cam.screen(anchor), cursor);
        close_pos(cam.world(cursor), anchor);
    }
}

#[test]
fn zoom_limits_anchor_and_shift_wheel_prefers_horizontal_delta() {
    let mut cam = Camera::default();
    let cursor = p(5., -12.);
    cam.zoom_at(cursor, 100.);
    assert_eq!(cam.zoom, 5.);
    close_pos(cam.world(cursor), cursor);
    cam.zoom_at(cursor, 0.0001);
    assert_eq!(cam.zoom, 0.04);
    close_pos(cam.world(cursor), cursor);
    cam = Camera {
        center: p(-20., 25.),
        zoom: 2.,
    };
    cam.wheel(cursor, p(14., 90.), true);
    assert_eq!(cam.center, p(-13., 25.));
    cam.wheel(cursor, p(0., -30.), true);
    assert_eq!(cam.center, p(-28., 25.));
    assert_eq!(cam.zoom, 2.);
}

#[test]
fn fit_reserves_margins_and_handles_empty_or_tiny_scenes() {
    let mut cam = Camera::default();
    cam.fit(p(0., 0.), p(1000., 200.), p(800., 700.));
    close(cam.zoom, 0.624);
    assert_eq!(cam.center, p(500., 100.));
    cam.fit(p(-20., -100.), p(30., 400.), p(900., 400.));
    close(cam.zoom, 0.576);
    let mut empty = Scene::stress(0);
    empty.camera = cam;
    empty.fit(p(800., 600.));
    assert_eq!(empty.camera, Camera::default());
    assert_eq!(empty.hit(p(0., 0.)), None);
    let mut one = Scene::stress(1);
    one.fit(p(800., 600.));
    close(one.camera.zoom, 1.45);
}

#[test]
fn hit_uses_nearest_center_and_screen_space_slop() {
    let mut scene = Scene::stress(2);
    scene.nodes[0].pos = p(0., 0.);
    scene.nodes[1].pos = p(8., 0.);
    scene.camera.zoom = 2.;
    assert_eq!(scene.hit(p(10., 0.)), Some(1));
    assert_eq!(scene.hit(p(8., 0.)), Some(0));
    assert_eq!(scene.hit(p(-36., 0.)), Some(0));
    assert_eq!(scene.hit(p(-36.1, 0.)), None);
}

#[test]
fn pan_has_priority_over_a_node_and_cancel_restores_the_camera() {
    let mut scene = Scene::stress(1);
    scene.camera.zoom = 2.;
    let origin = scene.camera;
    scene.press(p(0., 0.), true, false);
    scene.drag(p(60., -30.));
    assert_eq!(scene.camera.center, p(-30., 15.));
    scene.cancel();
    assert_eq!(scene.camera, origin);
    scene.press(p(0., 0.), true, false);
    scene.release(p(-80., 80.));
    assert_eq!(scene.camera.center, p(40., -40.));
    assert_eq!(scene.count(), 0);
    assert!(!scene.can_undo());
}

#[test]
fn reverse_marquee_previews_and_cancels_then_extends_existing_selection() {
    let mut scene = Scene::stress(4);
    scene.nodes[3].selected = true;
    let start = p(95., -3.);
    let end = p(-95., -94.);
    scene.press(start, false, false);
    scene.drag(start + p(3., 0.));
    assert_eq!(scene.marquee(), None);
    scene.drag(end);
    assert_eq!(scene.marquee(), Some((end, start)));
    assert_eq!(selected(&scene), [0, 1]);
    scene.cancel();
    assert_eq!(selected(&scene), [3]);
    scene.press(start, false, true);
    scene.release(end);
    assert_eq!(selected(&scene), [0, 1, 3]);
    assert_eq!(scene.marquee(), None);
    scene.press(scene.nodes[1].pos, false, true);
    assert_eq!(selected(&scene), [0, 3]);
    assert!(!scene.active());
    scene.press(start, false, false);
    scene.release(start);
    assert_eq!(scene.count(), 0);
}

#[test]
fn group_drag_commits_release_coordinates_and_undo_preserves_later_text() {
    let mut scene = Scene::stress(4);
    scene.camera.zoom = 2.;
    scene.nodes[0].selected = true;
    scene.nodes[0].pinned = true;
    scene.nodes[2].selected = true;
    let before = positions(&scene);
    let start = scene.camera.screen(before[0]);
    scene.press(start, false, false);
    scene.drag(start + p(30., 10.));
    assert_eq!(scene.nodes[2].pos, before[2] + p(15., 5.));
    scene.cancel();
    assert_eq!(positions(&scene), before);
    assert!(!scene.can_undo());
    scene.press(start, false, false);
    scene.drag(start + p(16., 32.));
    scene.release(start + p(60., -24.));
    let after = positions(&scene);
    assert_eq!(
        after,
        [
            before[0] + p(30., -12.),
            before[1],
            before[2] + p(30., -12.),
            before[3]
        ]
    );
    scene.nodes[2].plain = "edited".into();
    scene.history(false);
    assert_eq!(positions(&scene), before);
    assert_eq!(scene.nodes[2].plain, "edited");
    assert!(!scene.can_undo());
    scene.history(true);
    assert_eq!(positions(&scene), after);
}

#[test]
fn clicks_and_zero_net_drags_preserve_redo_but_a_new_move_branches() {
    let mut scene = Scene::stress(2);
    let origin = scene.nodes[0].pos;
    translate(&mut scene, 0, p(4., 0.));
    assert!(scene.can_undo());
    scene.history(false);
    scene.select_all(true);
    translate(&mut scene, 0, p(3., 0.));
    assert_eq!(selected(&scene), [0]);
    assert_eq!(scene.nodes[0].pos, origin);
    scene.press(origin, false, false);
    scene.drag(origin + p(15., 0.));
    scene.release(origin);
    assert!(scene.can_redo());
    assert!(!scene.can_undo());
    translate(&mut scene, 0, p(-20., 0.));
    assert!(!scene.can_redo());
}

#[test]
fn undo_during_an_unfinished_drag_cancels_preview_first() {
    let mut scene = Scene::stress(1);
    translate(&mut scene, 0, p(18., -4.));
    scene.press(p(18., -4.), false, false);
    scene.drag(p(-31., 44.));
    scene.history(false);
    assert!(!scene.active());
    assert_eq!(scene.nodes[0].pos, p(0., 0.));
    scene.history(true);
    assert_eq!(scene.nodes[0].pos, p(18., -4.));
}

#[test]
fn large_scene_culls_then_frames_and_moves_a_thousand_nodes_in_one_step() {
    let mut scene = Scene::stress(10_000);
    assert_eq!(scene.links.len(), 19_800);
    let viewport = p(1280., 720.);
    let visible = scene.visible(viewport).count();
    assert!(visible > 0 && visible < 200);
    scene.fit(viewport);
    assert_eq!(scene.visible(viewport).count(), 10_000);
    for (_, pos, r) in scene.visible(viewport) {
        assert!(pos.x.abs() + r <= 0.391 * viewport.x);
        assert!(pos.y.abs() + r <= 0.361 * viewport.y);
    }
    let start = scene.camera.screen(p(-5500., -4700.));
    let end = scene.camera.screen(p(5500., -3680.));
    scene.press(start, false, false);
    scene.release(end);
    assert_eq!(scene.count(), 1000);
    let before = positions(&scene);
    translate(&mut scene, 0, p(90., 120.));
    let after = positions(&scene);
    assert_eq!(
        before.iter().zip(&after).filter(|(a, b)| a != b).count(),
        1000
    );
    scene.history(false);
    assert_eq!(positions(&scene), before);
    scene.history(true);
    assert_eq!(positions(&scene), after);
}

#[test]
fn zoom_during_group_drag_preserves_the_grab_point_and_a_single_undo() {
    let mut scene = Scene::stress(4);
    let before = positions(&scene);
    scene.select_all(true);
    let grab = p(3., 4.);
    let from = scene.camera.screen(before[1] + grab);
    let first = from + p(40., 85.);
    scene.press(from, false, false);
    scene.drag(first);
    let mid = positions(&scene);
    scene.wheel(first, p(0., -180.), false);
    close_pos(scene.camera.screen(scene.nodes[1].pos + grab), first);
    assert_eq!(positions(&scene), mid);
    let second = first + p(15., 10.);
    scene.release(second);
    close_pos(scene.camera.screen(scene.nodes[1].pos + grab), second);
    for (i, n) in scene.nodes.iter().enumerate() {
        close_pos(n.pos - scene.nodes[1].pos, before[i] - before[1])
    }
    scene.history(false);
    assert_eq!(positions(&scene), before);
    assert!(!scene.can_undo());
}

#[test]
fn map_history_retains_twenty_moves() {
    let mut scene = Scene::stress(1);
    for _ in 0..21 {
        translate(&mut scene, 0, p(10., 0.));
    }
    for _ in 0..20 {
        scene.history(false);
    }
    assert!(!scene.can_undo());
    assert_eq!(scene.nodes[0].pos, p(10., 0.));
}
