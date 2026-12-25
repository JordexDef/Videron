//! Rotate the projected content about the same center as the canvas handles.
//! Axis-aligned items keep GPUI's normal text, image and quad paths.
use crate::draw::pos;
use gpui::*;
use videron_map::{Pos, p};

mod letters;
mod picture;
pub(crate) use letters::install;
pub(crate) use picture::{paint_image, release};

#[derive(Clone, Copy)]
pub(crate) struct Turn {
    center: Pos,
    sin: f32,
    cos: f32,
}

fn pt(a: Pos) -> Point<Pixels> {
    point(px(a.x), px(a.y))
}

impl Turn {
    pub fn new(center: Pos, angle: f32) -> Self {
        let (sin, cos) = match angle.rem_euclid(360.) {
            0. | 360. => (0., 1.),
            90. => (1., 0.),
            180. => (0., -1.),
            270. => (-1., 0.),
            a => a.to_radians().sin_cos(),
        };
        Self { center, sin, cos }
    }
    pub fn active(self) -> bool {
        self.sin != 0. || self.cos != 1.
    }
    fn vector(self, v: Pos) -> Pos {
        p(
            self.cos * v.x - self.sin * v.y,
            self.sin * v.x + self.cos * v.y,
        )
    }
    pub fn map(self, v: Pos) -> Pos {
        if self.active() {
            self.center + self.vector(v - self.center)
        } else {
            v
        }
    }
    pub fn point(self, v: Point<Pixels>) -> Point<Pixels> {
        pt(self.map(pos(v)))
    }
    pub fn inverse(self) -> Self {
        Self {
            sin: -self.sin,
            ..self
        }
    }
    fn span(self, v: Pos) -> Pos {
        let (s, c) = (self.sin.abs(), self.cos.abs());
        p(c * v.x + s * v.y, s * v.x + c * v.y)
    }
    pub fn bounds(self, b: Bounds<Pixels>) -> Bounds<Pixels> {
        if !self.active() {
            return b;
        }
        let span = self.span(p(b.size.width.into(), b.size.height.into()));
        Bounds::new(
            pt(self.map(pos(b.center())) - span * 0.5),
            size(px(span.x), px(span.y)),
        )
    }
    pub fn fill(self, b: Bounds<Pixels>, color: impl Into<Hsla>, w: &mut Window) {
        self.quad(b, 0., color, 0., rgba(0), w);
    }
    pub fn quad(
        self,
        b: Bounds<Pixels>,
        radius: f32,
        bg: impl Into<Hsla>,
        border: f32,
        edge: impl Into<Hsla>,
        w: &mut Window,
    ) {
        let (bg, edge) = (bg.into(), edge.into());
        if !self.active() {
            w.paint_quad(quad(
                b,
                px(radius),
                bg,
                px(border),
                edge,
                BorderStyle::Solid,
            ));
            return;
        }
        let a = pos(b.origin);
        let d = pos(b.bottom_right());
        if a.x >= d.x || a.y >= d.y {
            return;
        }
        let r = radius.min((d.x - a.x) * 0.5).min((d.y - a.y) * 0.5);
        let corners = [a, p(d.x, a.y), d, p(a.x, d.y)];
        let paint = |mut path: PathBuilder, color: Hsla, w: &mut Window| {
            if r <= 0. {
                path.add_polygon(&corners.map(|q| pt(self.map(q))), true);
            } else {
                let x = p(r, 0.);
                let y = p(0., r);
                path.move_to(pt(self.map(a + x)));
                for (i, u, v) in [
                    (1, x, y),
                    (2, y, x * -1.),
                    (3, x * -1., y * -1.),
                    (0, y * -1., x),
                ] {
                    path.line_to(pt(self.map(corners[i] - u)));
                    path.curve_to(pt(self.map(corners[i] + v)), pt(self.map(corners[i])));
                }
                path.close();
            }
            if let Ok(path) = path.build() {
                w.paint_path(path, color);
            }
        };
        if bg.a > 0. {
            paint(PathBuilder::fill(), bg, w);
        }
        if border > 0. && edge.a > 0. {
            paint(PathBuilder::stroke(px(border)), edge, w);
        }
    }
}
