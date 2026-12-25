use super::*;
use crate::{
    canvas_model::{connector_segments, rounded_outline},
    stroke::{Profile, Trace},
};
use std::f32::consts::TAU;

fn segment(path: &mut PathBuilder, a: Pos, b: Pos, rough: f32, seed: u32) {
    let d = b - a;
    let length = d.norm2().sqrt();
    if rough <= 0. || length < rough * 4. {
        path.line_to(b.x, b.y);
    } else {
        let drift = (seed.wrapping_mul(0x85ebca6b) >> 16) as f32 / 32768. - 1.;
        let c = (a + b) * 0.5 + p(-d.y, d.x) * ((rough * 4. / length).min(0.055) * drift);
        path.quad_to(c.x, c.y, b.x, b.y);
    }
}

fn dash(item: &Item, zoom: f32) -> Option<tiny_skia::StrokeDash> {
    let (a, b) = match item.style.as_str() {
        "dashed" => (8., 8.),
        "dotted" => (1.5, 6.),
        _ => return None,
    };
    let gap = (b + item.width) * zoom;
    if gap < 1. {
        return None;
    }
    tiny_skia::StrokeDash::new(vec![a * zoom, gap], 0.)
}

fn outline(item: &Item, size: Pos, zoom: f32) -> Vec<Pos> {
    let (w, h) = (size.x, size.y);
    let (points, rounded) = match item.kind {
        Kind::Ellipse => {
            return (0..80)
                .map(|i| {
                    let (s, c) = (TAU * i as f32 / 80.).sin_cos();
                    p(w * (0.5 + c * 0.5), h * (0.5 + s * 0.5))
                })
                .collect();
        }
        Kind::Diamond(r) => (
            [p(w * 0.5, 0.), p(w, h * 0.5), p(w * 0.5, h), p(0., h * 0.5)],
            r,
        ),
        Kind::Rect(r) => ([p(0., 0.), p(w, 0.), size, p(0., h)], r),
        _ => unreachable!(),
    };
    if rounded {
        rounded_outline(points, zoom)
    } else {
        points.to_vec()
    }
}

// Intersections with a convex outline bound the stripe count by the thumbnail
// dimensions, even when the drawing itself spans millions of canvas units.
fn hatch(path: &mut PathBuilder, points: &[Pos], angle: f32, gap: f32) {
    let (s, c) = angle.sin_cos();
    let normal = p(-s, c);
    let (lo, hi) = points
        .iter()
        .map(|q| q.dot(normal))
        .fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    let count = ((hi - lo) / gap).ceil().clamp(1., 850.) as usize;
    for i in 0..count {
        let at = lo + (hi - lo) * ((i as f32 + 0.5) / count as f32);
        let mut a = points[points.len() - 1];
        let mut started = false;
        for &b in points {
            let (x, y) = (a.dot(normal), b.dot(normal));
            if (x <= at) != (y <= at) {
                let v = a + (b - a) * ((at - x) / (y - x));
                if started {
                    path.line_to(v.x, v.y);
                    break;
                }
                path.move_to(v.x, v.y);
                started = true;
            }
            a = b;
        }
    }
}

impl Canvas<'_> {
    fn charge_path(&mut self, pts: &[Pos], width: f32) -> Option<()> {
        // Limit projected length as well as sample count. Thousands of
        // alternating endpoints could otherwise produce millions of dashes.
        let mut length = 0.;
        for pair in pts.windows(2) {
            length += (pair[1] - pair[0]).norm2().sqrt();
            if !length.is_finite() || length > 32_768. {
                return None;
            }
        }
        let cost = length * (width / 8.).max(1.);
        self.length_left = self.length_left.checked_sub(cost.ceil() as usize)?;
        Some(())
    }

    pub(super) fn shape(&mut self, item: &Item, ink: u32, size: Pos) -> Option<()> {
        let z = self.zoom;
        let pts = outline(item, size, z);
        self.charge_path(&pts, item.width * z)?;
        let mut path = PathBuilder::new();
        path.move_to(pts[0].x, pts[0].y);
        for i in 1..=pts.len() {
            segment(
                &mut path,
                pts[i - 1],
                pts[i % pts.len()],
                item.roughness * z,
                item.seed ^ (i as u32).wrapping_mul(0x9e3779b1),
            );
        }
        path.close();
        let Some(path) = path.finish() else {
            return Some(());
        };
        if let Some(fill) = item.fill {
            if matches!(item.fill_style.as_str(), "hachure" | "cross-hatch") {
                let mut lines = PathBuilder::new();
                let gap = (item.width * 4. * z).max(3. * z).max(2.);
                let angle = -41f32.to_radians();
                hatch(&mut lines, &pts, angle, gap);
                if item.fill_style == "cross-hatch" {
                    hatch(&mut lines, &pts, angle + TAU * 0.25, gap);
                }
                if let Some(lines) = lines.finish() {
                    self.stroke(&lines, item.width * z * 0.5, fill, None);
                }
            } else {
                self.fill(&path, fill);
            }
        }
        self.stroke(&path, item.width * z, ink, dash(item, z));
        Some(())
    }

    fn brush(&mut self, points: &[Pos], profile: &Profile, width: f32, ink: u32) -> Option<()> {
        let trace = Trace::new(points, profile, 0, width, self.zoom);
        let mut last: Option<(Pos, f32)> = None;
        let mut path = PathBuilder::new();
        for (i, (point, radius)) in trace.samples().enumerate() {
            // Flush short runs so a dense, self-crossing scribble cannot
            // accumulate an unbounded number of overlapping polygon edges.
            if i % 64 == 0 {
                if (self.cancel)() {
                    return None;
                }
                if let Some(run) = std::mem::take(&mut path).finish() {
                    self.fill(&run, ink)
                }
            }
            let at = point * self.zoom;
            let r = radius * self.zoom;
            self.length_left = self.length_left.checked_sub((1. + r * r / 8.) as usize)?;
            if let Some((prev, old)) = last {
                let d = at - prev;
                let n = p(-d.y, d.x) * (1. / d.norm2().sqrt().max(1e-6));
                let a = prev - n * old;
                path.move_to(a.x, a.y);
                for q in [at - n * r, at + n * r, prev + n * old] {
                    path.line_to(q.x, q.y)
                }
                path.close();
            }
            path.push_circle(at.x, at.y, r);
            last = Some((at, r));
        }
        if let Some(run) = path.finish() {
            self.fill(&run, ink)
        }
        Some(())
    }

    pub(super) fn line(&mut self, item: &Item, ink: u32) -> Option<()> {
        let Kind::Path {
            points,
            arrow,
            pen,
            profile,
            smooth,
        } = &item.kind
        else {
            return None;
        };
        let z = self.zoom;
        let mut pts: Vec<_> = points
            .iter()
            .map(|v| p(v.x * item.size.x, v.y * item.size.y))
            .collect();
        let width = item.width * z;
        if *pen && !matches!(profile, Profile::Uniform) {
            let projected: Vec<_> = pts.iter().map(|v| *v * z).collect();
            self.charge_path(&projected, width)?;
            return self.brush(&pts, profile, item.width, ink);
        }
        for pos in &mut pts {
            *pos = *pos * z
        }
        self.charge_path(&pts, width)?;
        let mut path = PathBuilder::new();
        let first = *pts.first()?;
        path.move_to(first.x, first.y);
        if pts.iter().all(|q| *q == first) {
            path.line_to(first.x + 0.1, first.y);
        } else if *pen {
            for pair in pts[1..].windows(2) {
                let mid = (pair[0] + pair[1]) * 0.5;
                path.quad_to(pair[0].x, pair[0].y, mid.x, mid.y);
            }
            let end = pts.last()?;
            path.line_to(end.x, end.y);
        } else {
            let mut end = None;
            for (i, (a, controls, b)) in
                connector_segments(&pts, smooth.iter().copied()).enumerate()
            {
                let mut tail = a;
                if let Some((c, d)) = controls {
                    path.cubic_to(c.x, c.y, d.x, d.y, b.x, b.y);
                    if d != b {
                        tail = d
                    }
                } else {
                    segment(
                        &mut path,
                        a,
                        b,
                        item.roughness * z,
                        item.seed ^ (i as u32).wrapping_mul(0x9e3779b1),
                    );
                }
                if *arrow && a != b {
                    end = Some((a, b, tail))
                }
            }
            if let Some((a, b, tail)) = end {
                let len = ((b - a).norm2().sqrt() * 0.43).min((width * 4.).max(12. * z));
                let d = b - tail;
                for angle in [-0.48, 0.48] {
                    let (s, c) = (d.y.atan2(d.x) + angle).sin_cos();
                    path.move_to(b.x, b.y);
                    path.line_to(b.x - c * len, b.y - s * len);
                }
            }
        }
        if let Some(path) = path.finish() {
            self.stroke(&path, width, ink, dash(item, z))
        }
        Some(())
    }
}
