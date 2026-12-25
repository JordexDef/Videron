use super::{CLOSE, Entrance, OPEN, Pos, Rect, Shape, closing_extent, easing, p, visible_rect};

#[test]
fn early_escape_collapses_from_the_last_visible_frame() {
    for frame in 0..=18 {
        let last = easing(frame as f32 * 10. / OPEN, p(0.2, 0.65), p(0.25, 1.));
        assert_eq!(closing_extent(last, 0.), last);
        let mut previous = last;
        for ms in 1..=CLOSE as u32 {
            let extent = closing_extent(last, ms as f32);
            assert!(extent >= 0. && extent <= previous);
            previous = extent;
        }
        assert_eq!(previous, 0.);
    }
}

#[test]
fn panel_entrance_runs_once_per_open_and_does_not_restart_on_interaction() {
    let mut entry = Entrance::default();
    entry.track(Some(3));
    let start = entry.since.unwrap();
    entry.track(Some(3));
    assert_eq!(entry.since, Some(start));
    entry.finish();
    entry.track(Some(3));
    assert!(entry.since.is_none());
    assert_eq!(entry.opacity(), 1.);
    entry.track(Some(4));
    assert!(entry.since.is_some());
    entry.track(None);
    assert!(entry.since.is_none());
    entry.track(Some(4));
    assert!(entry.since.is_some());
}

#[test]
fn node_bounds_are_clipped_to_the_active_folder() {
    let size = p(400., 240.);
    let circle = visible_rect(p(5., 230.), 20., Shape::Circle, size).unwrap();
    assert_eq!(circle.lo, p(0., 210.));
    assert_eq!(circle.hi, p(25., 240.));
    let triangle = visible_rect(p(150., 100.), 40., Shape::Triangle, size).unwrap();
    assert!((triangle.lo.y - 60.).abs() < 1e-4);
    assert!((triangle.hi.y - 120.).abs() < 1e-4);
    assert!((triangle.size().x - 40. * 3_f32.sqrt()).abs() < 1e-4);
    assert!(visible_rect(p(-40., 90.), 40., Shape::Circle, size).is_none());
}

#[test]
fn invalid_geometry_cannot_leave_a_mask_on_the_editor() {
    for x in [0., -50., f32::NAN, f32::INFINITY] {
        assert!(visible_rect(p(2., 2.), x, Shape::Circle, p(20., 40.)).is_none());
        assert!(visible_rect(p(2., 2.), 4., Shape::Square, p(x, 20.)).is_none());
    }
    assert!(visible_rect(p(f32::NAN, 0.), 10., Shape::Hexagon, p(400., 250.)).is_none());
}

#[test]
fn paper_only_expands_inside_the_full_view() {
    let start = Rect {
        lo: p(30., 400.),
        hi: p(80., 451.),
    };
    let size = p(980., 729.);
    assert_eq!(start.interpolate(size, 0.), start);
    let mut last = start;
    for ms in 1..=180 {
        let now = start.interpolate(size, easing(ms as f32 / OPEN, p(0.2, 0.65), p(0.25, 1.)));
        assert!(now.lo.x <= last.lo.x && now.lo.y <= last.lo.y);
        assert!(now.hi.x >= last.hi.x && now.hi.y >= last.hi.y);
        last = now;
    }
    assert_eq!(
        last,
        Rect {
            lo: Pos::default(),
            hi: size
        }
    );
}

#[test]
fn css_timing_uses_wall_time_not_the_bezier_parameter() {
    for (a, b) in [
        (p(0.2, 0.65), p(0.25, 1.)),
        (p(0.42, 0.), p(0.38, 1.)),
        (p(0., 0.), p(0.58, 1.)),
    ] {
        assert_eq!(easing(-0.2, a, b), 0.);
        assert_eq!(easing(1.1, a, b), 1.);
        let mid = (a + b) * 0.375 + p(0.125, 0.125);
        assert!((easing(mid.x, a, b) - mid.y).abs() < 1e-4);
    }
}
