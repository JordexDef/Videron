use serde::Deserialize;
use std::f32::consts::{PI, TAU};
use std::ops::{Add, Mul, Sub};

#[derive(Debug, Default, PartialEq, Copy, Clone)]
pub struct Pos {
    pub x: f32,
    pub y: f32,
}
pub const fn p(x: f32, y: f32) -> Pos {
    Pos { x, y }
}
impl Add for Pos {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        p(self.x + r.x, self.y + r.y)
    }
}
impl Sub for Pos {
    type Output = Self;
    fn sub(self, r: Self) -> Self {
        p(self.x - r.x, self.y - r.y)
    }
}
impl Mul<f32> for Pos {
    type Output = Self;
    fn mul(self, n: f32) -> Self {
        p(self.x * n, self.y * n)
    }
}
impl Pos {
    pub fn dot(self, r: Self) -> f32 {
        self.x * r.x + self.y * r.y
    }
    pub fn norm2(self) -> f32 {
        self.dot(self)
    }
    pub fn min(self, r: Self) -> Self {
        p(self.x.min(r.x), self.y.min(r.y))
    }
    pub fn max(self, r: Self) -> Self {
        p(self.x.max(r.x), self.y.max(r.y))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: Pos,
    pub zoom: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            center: Pos::default(),
            zoom: 1.,
        }
    }
}
impl Camera {
    // Screen coordinates are relative to the centre of the drawable viewport.
    pub fn screen(&self, w: Pos) -> Pos {
        (w - self.center) * self.zoom
    }
    pub fn world(&self, s: Pos) -> Pos {
        self.center + s * (1. / self.zoom)
    }
    pub fn zoom_at(&mut self, s: Pos, factor: f32) {
        self.pinch(s, s, factor, 0.04..=5.);
    }
    /// Project the world point below the old midpoint onto the new one.
    /// Clamp before computing the translation, so both contacts can keep
    /// panning at the zoom limit. A stationary first sample is a true no-op.
    pub fn pinch(&mut self, from: Pos, to: Pos, factor: f32, range: std::ops::RangeInclusive<f32>) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let zoom = if factor == 1. {
            self.zoom
        } else {
            (self.zoom * factor).clamp(*range.start(), *range.end())
        };
        let center = if zoom == self.zoom {
            self.center + (from - to) * (1. / zoom)
        } else {
            self.world(from) - to * (1. / zoom)
        };
        if center.x.is_finite() && center.y.is_finite() {
            *self = Self { zoom, center };
        }
    }
    pub fn wheel(&mut self, s: Pos, delta: Pos, shift: bool) {
        if shift {
            self.center.x += if delta.x != 0. { delta.x } else { delta.y } / self.zoom
        } else {
            self.zoom_at(s, (-delta.y.clamp(-480., 480.) * 0.00165).exp())
        }
    }
    pub fn fit(&mut self, lo: Pos, hi: Pos, viewport: Pos) {
        let span = hi - lo;
        self.center = (lo + hi) * 0.5;
        self.zoom = (viewport.x * 0.78 / span.x.max(1.))
            .min(viewport.y * 0.72 / span.y.max(1.))
            .clamp(0.04, 1.45);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    #[default]
    Circle,
    Square,
    Diamond,
    Triangle,
    Pentagon,
    Hexagon,
}
impl Shape {
    fn polygon(self) -> (usize, f32) {
        match self {
            Self::Circle => (0, 0.),
            Self::Square => (4, -PI * 0.75),
            Self::Diamond => (4, -PI * 0.5),
            Self::Triangle => (3, -PI * 0.5),
            Self::Pentagon => (5, -PI * 0.5),
            Self::Hexagon => (6, 0.),
        }
    }
    fn directions(self, normal: bool) -> impl Iterator<Item = Pos> {
        let (n, start) = self.polygon();
        (0..n).map(move |i| {
            let a = start + (i as f32 + if normal { 0.5 } else { 0. }) * TAU / n as f32;
            p(a.cos(), a.sin())
        })
    }
    pub fn vertices(self) -> impl Iterator<Item = Pos> {
        self.directions(false)
    }
    pub fn hit(self, d: Pos, r: f32, pad: f32) -> bool {
        let n = self.polygon().0;
        if n == 0 {
            return d.norm2() <= (r + pad).powi(2);
        }
        let limit = r * (PI / n as f32).cos() + pad;
        self.directions(true).all(|normal| d.dot(normal) <= limit)
    }
    // Axis-aligned box vs circle or convex polygon, including a grazing contact.
    pub fn intersects(self, center: Pos, r: f32, lo: Pos, hi: Pos) -> bool {
        let lo = lo - center;
        let hi = hi - center;
        let nearest = Pos::default().max(lo).min(hi);
        if nearest.norm2() > r * r {
            return false;
        }
        if self == Shape::Circle {
            return true;
        }
        self.directions(true)
            .chain([p(1., 0.), p(0., 1.)])
            .all(|normal| {
                let (a, b) = self
                    .vertices()
                    .map(|v| v.dot(normal) * r)
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), t| {
                        (a.min(t), b.max(t))
                    });
                let mid = (lo + hi).dot(normal) * 0.5;
                let span = (hi - lo).dot(p(normal.x.abs(), normal.y.abs())) * 0.5;
                a <= mid + span && b >= mid - span
            })
    }
}

pub fn content_radius(length: usize) -> f32 {
    16. + 62. * (1. - (-(length as f32 / 4200.).sqrt()).exp())
}
