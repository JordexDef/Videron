use serde_json::json;
use videron_map::{
    Pos, canvas_model as cm,
    ink::{Ink, InkShape, InkStyle, PenStroke},
    p,
    stroke::{Profile, Trace, accept},
};

#[test]
fn slow_events_accumulate_and_a_loop_can_end_at_its_start() {
    for zoom in [0.2, 1., 5.] {
        let start = p(100., 40.);
        let mut points = vec![start];
        for i in 1..=200 {
            let at = start + p(i as f32 * 0.1 / zoom, 0.);
            if accept(&points, at, zoom) {
                points.push(at);
            }
        }
        assert!(points.len() >= 25 && points.len() < 40);
        assert!(accept(&points, start, zoom));
        points.push(start);
        assert!(!accept(&points, start, zoom));
        let raw = cm::new_element("pen", &points);
        let reopened = cm::points(&raw);
        assert_eq!(reopened.first(), reopened.last());
    }
}

#[test]
fn eraser_follows_the_painted_bend_not_the_raw_chords() {
    let line = [p(0., 0.), p(100., 0.), p(100., 100.)];
    let canvas = cm::new_element("pen", &line);
    let mut legacy = canvas.clone();
    legacy.as_object_mut().unwrap().remove("strokeProfile");
    // Uniform: the legacy quadratic starts at (0,0) and ends at (100,50).
    // New pen: the curve comes within 3 units of each side of the corner.
    let board = json!({"elements":[legacy]});
    let bend = p(75., 12.5);
    assert_eq!(cm::hit_at_zoom(&board, bend, 1., 5.), Some(0));
    assert_eq!(cm::hit_at_zoom(&board, line[1], 1., 5.), None);
    let board = json!({"elements":[canvas]});
    let corner = p(97., 3.);
    let map = Ink {
        id: 1,
        origin: p(-20., 10.),
        shape: InkShape::Pen(line.into()),
        style: InkStyle::default(),
    };
    for zoom in [0.5, 1., 2., 5.] {
        assert!(map.hit(corner + map.origin, zoom));
        assert_eq!(cm::hit_at_zoom(&board, corner, 5. / zoom, zoom), Some(0));
        assert!(!map.hit(p(65., 35.) + map.origin, zoom));
    }
    assert_eq!(cm::hit_at_zoom(&board, line[1], 1., 5.), None);
    assert!(!map.hit(line[1] + map.origin, 5.));
    let mut rotated = board;
    assert!(cm::rotate(&mut rotated, &[0], 90.));
    assert_eq!(cm::hit_at_zoom(&rotated, p(97., 97.), 1., 5.), Some(0));
}

#[test]
fn pressure_is_validated_and_indexed_from_the_visible_run() {
    let mut el = json!({"strokeProfile":"freehand","pressures":[0.1, "bad"]});
    assert_eq!(Profile::from_element(&el, 2), Profile::Freehand);
    el["pressures"] = json!([-1., 2.]);
    assert_eq!(Profile::from_element(&el, 1), Profile::Freehand);
    assert_eq!(
        Profile::from_element(&el, 2),
        Profile::Recorded([0., 1.].into())
    );
    el["strokeStyle"] = "dashed".into();
    assert_eq!(Profile::from_element(&el, 2), Profile::Uniform);
    let values = (0..1000).map(|i| if i > 480 { 1. } else { 0. }).collect();
    let points = (0..1000)
        .map(|i| p(i as f32 * 2., 0.))
        .collect::<PenStroke>()
        .with_profile(Profile::Recorded(values));
    let map = Ink {
        id: 1,
        origin: p(0., 0.),
        shape: InkShape::Pen(points),
        style: InkStyle {
            width: 5.,
            ..Default::default()
        },
    };
    assert!(!map.hit(p(100., 7.), 5.));
    assert!(map.hit(p(1550., 7.), 5.));
    assert!(!map.hit(p(1550., 13.), 5.));
    let adjusted = map.resized(4, p(3000., 0.), false);
    assert!(!adjusted.hit(p(100., 7.), 5.));
    assert!(adjusted.hit(p(2500., 7.), 5.));
}

#[test]
fn dots_reversals_and_dense_arcs_survive_translation_and_scale() {
    let dot = p(3., 4.);
    let back = [dot, dot, p(52., 4.), dot, dot];
    for zoom in [0.1, 0.5, 1., 2., 5.] {
        for width in [0.4, 1., 3., 7., 40.] {
            for samples in [&[dot][..], &[dot, dot][..], &back[..]] {
                let t = Trace::new(samples, &Profile::Freehand, 0, width, zoom);
                assert!(t.hit(dot, 0.));
                assert!(!t.hit(dot + p(0., width + 4.), 0.));
                #[cfg(feature = "desktop")]
                assert!(t.path(p(-400., 250.), zoom, 0.).is_some());
            }
        }
        let arc = |offset: Pos| {
            (0..=2000)
                .map(|i| {
                    let (s, c) = (i as f32 * std::f32::consts::PI / 2000.).sin_cos();
                    offset + p(s, c) * 90.
                })
                .collect::<Vec<_>>()
        };
        for offset in [p(0., 0.), p(1800., -2100.)] {
            let pts = arc(offset);
            let trace = Trace::new(&pts, &Profile::Freehand, 0, 1., zoom);
            for &v in pts.iter().step_by(19) {
                assert!(trace.hit(v, 0.));
            }
            assert!(!trace.hit(offset + p(80., 0.), 0.));
        }
    }
}
