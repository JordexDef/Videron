//! Native counterparts of the board's SVG layers. Coordinates are already
//! projected. Derive line spacing and all irregularities from the document,
//! never the screen position, so strokes are stable while panning or dragging.
use super::*;

#[derive(Clone, Copy)]
struct Pen {
    seed: u32,
    amount: f32,
}

impl Pen {
    fn new(item: &Item, zoom: f32) -> Self {
        let large = item.size.x.max(item.size.y);
        let small = item.size.x.min(item.size.y);
        let detail = if large < 10. {
            1. / 3.
        } else if large < 50. || (small < 20. && !matches!(item.kind, Kind::Path { .. })) {
            0.5
        } else {
            1.
        };
        Self {
            seed: item.seed,
            amount: item.roughness * detail * zoom,
        }
    }

    fn retrace(self) -> Self {
        Self {
            seed: self.seed ^ 0x5bd1e995,
            ..self
        }
    }

    fn noise(self, i: usize) -> u32 {
        (self.seed ^ (i as u32).wrapping_mul(0x9e3779b1)).wrapping_mul(0x85ebca6b)
    }

    // Add a small bow to longer straight segments. Short arcs forming the
    // corners of a rounded shape stay smooth. Endpoints remain attached.
    fn segment(self, path: &mut PathBuilder, a: Pos, b: Pos, i: usize) {
        let d = b - a;
        let length = d.norm2().sqrt();
        if self.amount == 0. || length < self.amount * 4. {
            path.line_to(pt(b));
            return;
        }
        let noise = self.noise(i);
        let drift = (noise >> 16) as f32 / 32768. - 1.;
        let bow = (self.amount * 4. / length).min(0.055) * drift;
        path.curve_to(pt(b), pt((a + b) * 0.5 + p(-d.y, d.x) * bow));
    }

    // Offset only the smooth knots of a retraced connector. Sharp corners,
    // the arrow tip and the first pass remain at their edited coordinates.
    fn retrace_knots(self, pts: &mut [Pos], smooth: &[usize]) {
        if pts.len() < 3 || smooth.is_empty() {
            return;
        }
        let source = pts.to_vec();
        for &i in smooth {
            if i == 0 || i >= pts.len() - 1 {
                continue;
            }
            let (a, b, c) = (source[i - 1], source[i], source[i + 1]);
            let axis = c - a;
            let length = axis.norm2().sqrt();
            if length == 0. {
                continue;
            }
            let noise = self.noise(i);
            let width = (1.5 + (noise & 255) as f32 / 255.) * self.amount;
            let limit = (b - a).norm2().min((c - b).norm2()).sqrt() * 0.05;
            let drift = width.min(limit) * if noise & 256 == 0 { -1. } else { 1. };
            pts[i] = b + p(-axis.y, axis.x) * (drift / length);
        }
    }
}

fn line_builder(width: f32) -> PathBuilder {
    PathBuilder::stroke(px(width.max(0.65))).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width.max(0.65),
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}
fn paint(path: PathBuilder, color: u32, w: &mut Window) {
    if let Ok(path) = path.build() {
        w.paint_path(path, rgb(color))
    }
}

// These tangents are in drawing coordinates. A smooth connector passes
// through the dragged knot, whereas a pen stroke approaches the midpoint.
fn connector(
    path: &mut PathBuilder,
    pts: &[Pos],
    smooth: &[usize],
    arrow: bool,
    width: f32,
    z: f32,
    pen: Pen,
) {
    let mut end_segment = None;
    let segments = videron_map::canvas_model::connector_segments(pts, smooth.iter().copied());
    for (i, (a, controls, b)) in segments.enumerate() {
        let mut tail = a;
        if let Some((c1, c2)) = controls {
            path.cubic_bezier_to(pt(b), pt(c1), pt(c2));
            if c2 != b {
                tail = c2;
            }
        } else {
            pen.segment(path, a, b, i + 1);
        }
        if arrow && a != b {
            end_segment = Some((a, b, tail))
        }
    }
    if let Some((a, b, tail)) = end_segment {
        let d = b - tail;
        let length = ((b - a).norm2().sqrt() * 0.43).min((width * 4.).max(12.) * z);
        for da in [-0.48, 0.48] {
            let (s, c) = (d.y.atan2(d.x) + da).sin_cos();
            path.move_to(pt(b));
            path.line_to(pt(b - p(c, s) * length));
        }
    }
}

fn dash(item: &Item, zoom: f32) -> Option<[Pixels; 2]> {
    let (a, b) = match item.style.as_str() {
        "dashed" => (8., 8.),
        "dotted" => (1.5, 6.),
        _ => return None,
    };
    let gap = (b + item.width) * zoom;
    // At thumbnail scale individual gaps are sub-pixel. Avoid tens of
    // thousands of identical dash segments for a zoomed-out legacy board.
    (gap >= 1.).then_some([px(a * zoom), px(gap)])
}

fn trace(
    item: &Item,
    z: f32,
    pen: Pen,
    mut draw: impl FnMut(&mut PathBuilder, Pen, bool),
    color: u32,
    w: &mut Window,
) {
    let dash = dash(item, z);
    let mut path = line_builder(item.width * z);
    if let Some(array) = dash {
        path = path.dash_array(&array);
    }
    draw(&mut path, pen, false);
    paint(path, color, w);
    if pen.amount > 0. && dash.is_none() {
        let mut path = line_builder(item.width * z * 0.8);
        draw(&mut path, pen.retrace(), true);
        paint(path, color, w);
    }
}

pub(super) fn line(
    item: &Item,
    mut pts: Vec<Pos>,
    smooth: &[usize],
    freehand: bool,
    arrow: bool,
    z: f32,
    color: u32,
    w: &mut Window,
) {
    if pts.is_empty() {
        return;
    }
    let mut pen = Pen::new(item, z);
    if freehand {
        pen.amount = 0.
    }
    trace(
        item,
        z,
        pen,
        |path, ink, second| {
            path.move_to(pt(pts[0]));
            if pts.len() == 1 {
                path.line_to(pt(pts[0] + p(0.1, 0.)));
            } else if freehand {
                for i in 1..pts.len() - 1 {
                    path.curve_to(pt((pts[i] + pts[i + 1]) * 0.5), pt(pts[i]));
                }
                path.line_to(pt(*pts.last().unwrap()));
            } else {
                if second {
                    pen.retrace_knots(&mut pts, smooth);
                }
                connector(path, &pts, smooth, arrow, item.width, z, ink);
            }
        },
        color,
        w,
    )
}

// The board's shapes are convex. Intersect each hatch with the two edges
// straddling its offset, using the same projected outline as the stroke.
fn hatch(outline: &[Pos], angle: f32, gap: f32, mut line: impl FnMut(Pos, Pos)) {
    let (sin, cos) = angle.sin_cos();
    let normal = p(-sin, cos);
    let origin = outline[0];
    let distance = |v: Pos| (v - origin).dot(normal);
    let (lo, hi) = outline.iter().fold((0f32, 0f32), |(lo, hi), &v| {
        let d = distance(v);
        (lo.min(d), hi.max(d))
    });
    let count = (((hi - lo) / gap).ceil() as usize).clamp(1, 850);
    for i in 0..count {
        let at = lo + (hi - lo) * ((i as f32 + 0.5) / count as f32);
        let mut prev = *outline.last().unwrap();
        let mut a = distance(prev);
        let mut start = None;
        for &next in outline {
            let b = distance(next);
            if (a <= at) != (b <= at) {
                let q = prev + (next - prev) * ((at - a) / (b - a));
                if let Some(first) = start {
                    line(first, q);
                    break;
                }
                start = Some(q);
            }
            prev = next;
            a = b;
        }
    }
}

pub(super) fn shape(item: &Item, outline: Vec<Pos>, z: f32, color: u32, w: &mut Window) {
    let (lo, hi) = outline
        .iter()
        .fold((outline[0], outline[0]), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
    let pad = p(1., 1.) * ((item.width + item.roughness * 4.) * z + 1.);
    if !visible(w, rect(lo - pad, hi - lo + pad * 2.)) {
        return;
    }
    if let Some(fill) = item.fill {
        if matches!(item.fill_style.as_str(), "hachure" | "cross-hatch") {
            let angle = (item.angle - 41.).to_radians();
            let gap = (3f32
                .max(item.width * 4.)
                .max(item.size.x.max(item.size.y) / 600.)
                * z)
                .max(2.);
            let mut path = line_builder((item.width * 0.5).max(0.5) * z);
            let mut stripe = |a, b| {
                path.move_to(pt(a));
                path.line_to(pt(b));
            };
            hatch(&outline, angle, gap, &mut stripe);
            if item.fill_style == "cross-hatch" {
                hatch(&outline, angle + TAU * 0.25, gap, stripe);
            }
            paint(path, fill, w);
        } else {
            let mut path = PathBuilder::fill();
            path.move_to(pt(outline[0]));
            for &v in &outline[1..] {
                path.line_to(pt(v))
            }
            path.close();
            paint(path, fill, w)
        }
    }
    trace(
        item,
        z,
        Pen::new(item, z),
        |path, pen, _| {
            if pen.amount > 0. && matches!(item.kind, Kind::Ellipse) {
                // Vary the radius smoothly around the contour, not independently
                // at every sample (which would turn curves into noisy polygons).
                let center = (hi + lo) * 0.5;
                let phase = (pen.noise(0) & 255) as f32 * (TAU / 256.);
                let angle = item.angle.to_radians();
                for (i, &v) in outline.iter().enumerate() {
                    let t = TAU * (i as f32 / outline.len() as f32);
                    let d = v - center;
                    let drift = pen.amount
                        * (1.15 * (t * 2. + phase).sin() + 0.65 * (t * 3. + phase * 0.4).cos());
                    let (s, c) = (angle + t).sin_cos();
                    let q =
                        v + p(c, s) * drift.clamp(-0.2 * d.norm2().sqrt(), 0.2 * d.norm2().sqrt());
                    if i == 0 {
                        path.move_to(pt(q))
                    } else {
                        path.line_to(pt(q))
                    }
                }
            } else {
                let mut prev = outline[0];
                path.move_to(pt(prev));
                for i in 1..=outline.len() {
                    let v = outline[i % outline.len()];
                    pen.segment(path, prev, v, i);
                    prev = v;
                }
            }
            path.close();
        },
        color,
        w,
    )
}

#[cfg(test)]
mod tests {
    use super::{Pen, TAU, hatch, p};
    use videron_map::canvas_model::rounded_outline as rounded;

    #[test]
    fn hatch_follows_rotation_and_fits_the_polygon() {
        let diamond = [p(50., 0.), p(100., 50.), p(50., 100.), p(0., 50.)];
        for angle in [0., TAU * 0.25, 1.31] {
            let mut count = 0;
            hatch(&diamond, angle, 9., |a, b| {
                for v in [a, b] {
                    let distance = (v.x - 50.).abs() + (v.y - 50.).abs();
                    assert!((distance - 50.).abs() < 1e-4);
                }
                assert!((b - a).dot(p(-angle.sin(), angle.cos())).abs() < 1e-4);
                count += 1;
            });
            assert!((8..=12).contains(&count));
        }
    }

    #[test]
    fn retracing_is_repeatable_and_keeps_corners_and_arrow_tips() {
        let pen = Pen {
            seed: 42,
            amount: 2.,
        };
        let source = [p(0., 0.), p(100., 50.), p(200., 40.), p(300., 0.)];
        let mut points = source;
        pen.retrace_knots(&mut points, &[0, 1, 3, 200]);
        assert_eq!(points[0], source[0]);
        assert_eq!(points[2..], source[2..]);
        assert_ne!(points[1], source[1]);
        let mut again = source;
        pen.retrace_knots(&mut again, &[1]);
        assert_eq!(points, again);
    }

    #[test]
    fn small_corner_insets_scale_with_the_projected_outline() {
        let source = [p(0., 0.), p(120., 0.), p(120., 10.), p(0., 10.)];
        let first = rounded(source, 1.);
        let scaled = rounded(source.map(|v| v * 3.), 3.);
        for (&a, b) in first.iter().zip(scaled) {
            assert!((a * 3. - b).norm2() < 1e-8);
        }
        assert!((first[0].y - 2.4).abs() < 1e-5);
        assert_eq!(first[12], p(12., 0.));
    }
}
