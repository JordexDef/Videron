//! Build a single non-zero winding outline, even at a crossing. Overlapping
//! ends at sharp reversals are filled once, including for translucent halos.
use super::{Pos, Profile, Trace};
use crate::p;
use gpui::{FillOptions, FillRule, Path, PathBuilder, PathStyle, Pixels, Point, point, px};

fn pt(q: Pos) -> Point<Pixels> {
    point(px(q.x), px(q.y))
}
fn normal(d: Pos) -> Pos {
    p(-d.y, d.x) * (1. / d.norm2().sqrt())
}

// Two quarter circles, starting at centre + radius and ending at centre - radius.
fn cap(path: &mut PathBuilder, centre: Pos, radius: Pos) {
    let v = p(radius.y, -radius.x);
    const K: f32 = 0.5522848;
    path.cubic_bezier_to(
        pt(centre + v),
        pt(centre + radius + v * K),
        pt(centre + v + radius * K),
    );
    path.cubic_bezier_to(
        pt(centre - radius),
        pt(centre + v - radius * K),
        pt(centre - radius + v * K),
    );
}

impl Trace {
    /// Halo is an additional screen-space radius. The map reuses the
    /// centreline and pressure samples for all glow passes.
    pub fn path(&self, origin: Pos, zoom: f32, halo: f32) -> Option<Path> {
        let first = *self.samples.first()?;
        let mut path = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
            fill_rule: FillRule::NonZero,
        }));
        let mut at = origin + first.at * zoom;
        let mut radius = first.radius * zoom + halo;
        if self.samples.len() == 1 {
            let r = p(radius, 0.);
            path.move_to(pt(at + r));
            cap(&mut path, at, r);
            cap(&mut path, at, r * -1.);
            path.close();
            return path.build().ok();
        }
        let mut left = normal(self.samples[1].at - first.at);
        let mut back = Vec::with_capacity(self.samples.len());
        let mut start = (at, left * radius);
        path.move_to(pt(at + start.1));
        back.push(at - start.1);
        for i in 1..self.samples.len() {
            let point = self.samples[i];
            at = origin + point.at * zoom;
            radius = point.radius * zoom + halo;
            if let Some(next) = self.samples.get(i + 1) {
                let right = normal(next.at - point.at);
                let dot = left.dot(right);
                if dot > 0.3 {
                    // Intersection of the two parallel offsets. Limit the
                    // miter, rounding larger turns with matching caps below.
                    let v = (left + right) * (radius / (1. + dot));
                    path.line_to(pt(at + v));
                    back.push(at - v);
                    left = right;
                    continue;
                }
            }
            let v = left * radius;
            path.line_to(pt(at + v));
            cap(&mut path, at, v);
            for &q in back.iter().rev() {
                path.line_to(pt(q));
            }
            cap(&mut path, start.0, start.1 * -1.);
            path.close();
            if let Some(next) = self.samples.get(i + 1) {
                left = normal(next.at - point.at);
                start = (at, left * radius);
                path.move_to(pt(at + start.1));
                back.clear();
                back.push(at - start.1);
            }
        }
        path.build().ok()
    }
}

pub fn brush_path(
    points: &[Pos],
    profile: &Profile,
    width: f32,
    origin: Pos,
    zoom: f32,
) -> Option<Path> {
    Trace::new(points, profile, 0, width, zoom).path(origin, zoom, 0.)
}
