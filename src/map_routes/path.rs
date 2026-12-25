//! Paint one clipped, dashed path and compact station numbers on the map.
//! The canvas has no hitbox, so a badge never steals a note click.
use crate::{DARK, Palette, Pos, document_paint, p, pos};
use gpui::{
    AnyElement, BorderStyle, Bounds, ContentMask, IntoElement, PathBuilder, Styled, TextAlign,
    canvas, point, px, quad, rgb, size,
};
use std::collections::HashSet;

// Projected identity, centre relative to the viewport, radius and one-based label.
type Stop = (usize, Pos, f32, usize);
const DASH: f32 = 4.;
const GAP: f32 = 5.;

fn segment((_, a, ra, _): Stop, (_, b, rb, _): Stop, half: Pos) -> Option<(Pos, Pos)> {
    // Clip in distance along the segment, using doubles so long links
    // retain single-pixel precision even when both ends are off-screen.
    let x = f64::from(a.x);
    let y = f64::from(a.y);
    let dx = f64::from(b.x) - x;
    let dy = f64::from(b.y) - y;
    let length = dx.hypot(dy);
    let start = f64::from(ra) + 3.;
    let mut end = length - f64::from(rb) - 3.;
    if !length.is_finite() || !ra.is_finite() || !rb.is_finite() || start >= end {
        return None;
    }
    let mut begin = start;
    let ux = dx / length;
    let uy = dy / length;
    for (offset, direction, radius) in [(x, ux, half.x), (y, uy, half.y)] {
        let extent = f64::from(radius) + 1.;
        if direction == 0. {
            if offset.abs() > extent {
                return None;
            }
        } else {
            let from = (-extent - offset) / direction;
            let to = (extent - offset) / direction;
            begin = begin.max(from.min(to));
            end = end.min(from.max(to));
            if begin >= end {
                return None;
            }
        }
    }
    // Preserve dash phase on pan. Start at most one period outside the mask.
    begin -= (begin - start).rem_euclid(f64::from(DASH + GAP));
    let at = |t| p((x + t * ux) as f32, (y + t * uy) as f32);
    let (a, b) = (at(begin), at(end));
    let limit = half + p(12., 12.);
    let valid = |v: Pos| v.x.abs() <= limit.x && v.y.abs() <= limit.y;
    (valid(a) && valid(b) && a != b).then_some((a, b))
}

fn badges(stops: &[Stop], active: Option<usize>, half: Pos) -> Vec<(Pos, usize)> {
    let mut seen = HashSet::new();
    let mut badges = Vec::new();
    // A collapsed folder may represent several stops as well. Reserve
    // its active visit and paint it last, above neighbouring badges.
    let current = active
        .and_then(|n| stops.iter().find(|s| s.3 == n))
        .map(|s| s.0);
    let mut selected = None;
    for &(id, center, r, label) in stops {
        let d = r * std::f32::consts::FRAC_1_SQRT_2;
        let at = center - p(d, d);
        if !(at.x.abs() < half.x + 30. && at.y.abs() < half.y + 11.) {
            continue;
        }
        if Some(label) == active {
            selected = Some((at, label));
        } else if Some(id) != current && seen.insert(id) {
            badges.push((at, label));
        }
    }
    badges.extend(selected);
    badges
}

pub(super) fn overlay(
    points: Vec<Stop>,
    active: Option<usize>,
    view: Pos,
    pal: Palette,
) -> AnyElement {
    let half = view * 0.5;
    let (stroke, edge, badge, ink, selected, contrast) = if pal.bg == DARK.bg {
        (0xc1b7d6, 0x938c9c, 0x302d36, 0xe6e1eb, 0xdfd9eb, 0x29262d)
    } else {
        (0x726087, 0x897799, 0xf3eef7, 0x4f405d, 0x61506f, 0xffffff)
    };
    canvas(
        |_, _, _| (),
        move |bounds, _, w, cx| {
            let origin = pos(bounds.center());
            let project = |at: Pos| point(px(origin.x + at.x), px(origin.y + at.y));
            w.with_content_mask(Some(ContentMask { bounds }), |w| {
                let mut path = PathBuilder::stroke(px(1.5)).dash_array(&[px(DASH), px(GAP)]);
                let mut edges = HashSet::new();
                for pair in points.windows(2) {
                    let (u, v) = (pair[0].0, pair[1].0);
                    if u != v
                        && let Some((a, b)) = segment(pair[0], pair[1], half)
                        && edges.insert((u.min(v), u.max(v)))
                    {
                        path.move_to(project(a));
                        path.line_to(project(b));
                    }
                }
                if !edges.is_empty()
                    && let Ok(path) = path.build()
                {
                    w.paint_path(path, rgb(stroke));
                }
                for (at, label) in badges(&points, active, half) {
                    let (bg, fg) = if Some(label) == active {
                        (selected, contrast)
                    } else {
                        (badge, ink)
                    };
                    let number = label.to_string();
                    let width = (number.len() as f32 * 6.5 + 7.).max(20.);
                    let rect =
                        Bounds::new(project(at - p(width * 0.5, 10.)), size(px(width), px(20.)));
                    w.paint_quad(quad(
                        rect,
                        px(10.),
                        rgb(bg),
                        px(1.),
                        rgb(edge),
                        BorderStyle::Solid,
                    ));
                    document_paint::text(&number, rect, 10.5, fg, true, TextAlign::Center, w, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Stop, badges, p, segment};
    fn stop(id: usize, x: f32, y: f32, ordinal: usize) -> Stop {
        (id, p(x, y), 10., ordinal)
    }

    #[test]
    fn clips_both_visible_ends_and_skips_overlapping_stops() {
        let start = stop(1, 0., 0., 1);
        let half = p(100., 100.);
        assert_eq!(
            segment(start, stop(2, 70., 0., 2), half),
            Some((p(13., 0.), p(57., 0.)))
        );
        assert_eq!(segment(start, start, half), None);
        assert_eq!(segment(start, stop(2, 16., 8., 2), half), None);
        assert_eq!(segment(start, stop(2, f32::NAN, 0., 2), half), None);
    }

    #[test]
    fn distant_routes_bound_path_work_by_viewport_and_preserve_dashes() {
        let half = p(100., 80.);
        let cross = |shift: f32| {
            segment(
                stop(1, -1_000_000. + shift, 0., 1),
                stop(2, 1_000_000. + shift, 0., 2),
                half,
            )
            .unwrap()
        };
        let (a, b) = cross(0.);
        assert!((-110.0..=-101.0).contains(&a.x));
        assert_eq!(b, p(101., 0.));
        assert_eq!((a.x + 1_000_000. - 13.) % 9., 0.);
        assert_eq!(a, cross(9.).0);
        assert_eq!(
            segment(stop(1, 1010., -50., 1), stop(2, 1010., 120., 2), half),
            None
        );
        assert_eq!(
            segment(stop(1, 110., -70., 1), stop(2, 190., 60., 2), half),
            None
        );
    }

    #[test]
    fn active_visit_supersedes_the_first_number_at_a_shared_marker() {
        let stops = [
            stop(7, -20., 0., 1),
            stop(2, 30., 0., 2),
            stop(7, -20., 0., 3),
            stop(9, 240., 0., 4),
        ];
        let labels = |active| {
            badges(&stops, active, p(100., 70.))
                .into_iter()
                .map(|(_, n)| n)
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(None), vec![1, 2]);
        assert_eq!(labels(Some(3)), vec![2, 3]);
        assert_eq!(labels(Some(4)), vec![1, 2]);
    }
}
