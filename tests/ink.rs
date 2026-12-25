use videron_map::{
    ink::{Ink, InkShape},
    p,
};
fn ink(shape: InkShape) -> Ink {
    Ink {
        id: 1,
        origin: p(10., 20.),
        shape,
        style: Default::default(),
    }
}
#[test]
fn empty_frame_interior_is_transparent_to_hits_at_any_zoom() {
    for o in [
        ink(InkShape::Rect(p(240., 120.))),
        ink(InkShape::Ellipse(p(240., 120.))),
    ] {
        for z in [0.25, 1., 4.] {
            assert!(!o.hit(p(130., 80.), z));
            assert!(o.hit(p(130., 20. - 4. / z), z));
            assert!(!o.hit(p(130., 20. - 12. / z), z));
        }
    }
    assert!(!ink(InkShape::Ellipse(p(200., 120.))).hit(p(10., 20.), 1.));
}
#[test]
fn dot_and_reversed_stroke_keep_world_bounds() {
    let dot = ink(InkShape::Pen(vec![p(0., 0.)].into()));
    assert!(dot.hit(dot.origin, 1.));
    assert!(!dot.hit(dot.origin + p(60., 0.), 1.));
    let line = ink(InkShape::Pen(
        vec![p(0., 0.), p(-20., -40.), p(-20., -40.)].into(),
    ));
    assert!(line.hit(p(0., 0.), 2.));
    assert!(!line.hit(p(0., -13.), 2.));
    assert_eq!(line.bounds(), (p(-10., -20.), p(10., 20.)));
    assert!(line.enclosed(p(-10., -20.), p(10., 20.)));
    assert!(!line.enclosed(p(0., 0.), p(10., 20.)));
    let twice = line.resized(0, p(-30., -60.), false);
    assert_eq!(twice.bounds(), (p(-30., -60.), p(10., 20.)));
}
#[test]
fn resize_preserves_fixed_corner_and_optional_aspect() {
    let o = ink(InkShape::Rect(p(200., 100.)));
    for i in 0..8 {
        let at = o.handles()[i];
        let anchor = (i + 4) % 8;
        assert_eq!(o.grip(at + p(2., 2.), 1.), Some(i));
        let next = o.resized(i, at + p(30., 40.), false);
        assert_eq!(next.handles()[anchor], o.handles()[anchor]);
    }
    assert_eq!(
        o.resized(4, p(410., 130.), true).bounds(),
        (p(10., 20.), p(410., 220.))
    );
    assert_eq!(
        o.resized(4, p(-200., -200.), false).bounds(),
        (p(10., 20.), p(12., 22.))
    );
}
#[test]
fn multiline_label_resizes_proportionally_with_font_limits() {
    let o = ink(InkShape::Text {
        text: "Глава\n\n二".into(),
        size: 22.,
    });
    assert!(o.bounds().1.y > 100.);
    assert_eq!(o.visible_handles(5.).count(), 4);
    for (factor, expected) in [(0.01, 8.), (2., 44.), (100., 180.)] {
        let next = o.resized(4, o.origin + (o.bounds().1 - o.origin) * factor, false);
        let InkShape::Text { size, .. } = next.shape else {
            panic!()
        };
        assert!((size - expected).abs() < 0.001);
        assert_eq!(next.origin, o.origin);
    }
}
#[test]
fn thin_strokes_can_be_moved_by_their_middle() {
    for tip in [p(0., 0.), p(0., 60.), p(90., 2.), p(5., 3.)] {
        let obj = ink(InkShape::Pen(vec![p(0., 0.), tip].into()));
        let mid = obj.origin + tip * 0.5;
        assert!(obj.hit(mid, 1.));
        assert_eq!(obj.grip(mid, 1.), None);
    }
}
