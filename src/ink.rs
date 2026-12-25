//! World-space drawing primitives. Geometry is relative to the origin, so
//! moving a long stroke or a text block doesn't copy its payload.
use crate::{
    Pos, p,
    stroke::{Profile, Trace},
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InkColor {
    Theme(usize),
    Rgb(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InkStyle {
    pub color: InkColor,
    pub width: f32,
    pub glow: bool,
}
impl Default for InkStyle {
    fn default() -> Self {
        Self {
            color: InkColor::Theme(0),
            width: 2.,
            glow: false,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum InkShape {
    Pen(PenStroke),
    Rect(Pos),
    Ellipse(Pos),
    Text { text: Arc<str>, size: f32 },
}
#[derive(Clone, Debug, PartialEq)]
pub struct Ink {
    pub id: u64,
    pub origin: Pos,
    pub shape: InkShape,
    pub style: InkStyle,
}

// A block covers this many segments, including the point shared with its
// neighbour. Crossing a block boundary must not break a line or its hit area.
const SEGMENTS: usize = 128;

#[derive(Clone, Debug, Default)]
struct StrokeData {
    points: Vec<Pos>,
    bounds: (Pos, Pos),
    blocks: Vec<(Pos, Pos)>,
}

impl StrokeData {
    fn index_point(&mut self, i: usize) {
        let q = self.points[i];
        if i == 0 {
            self.bounds = (q, q);
            self.blocks.push((q, q));
            return;
        }
        self.bounds = (self.bounds.0.min(q), self.bounds.1.max(q));
        if i > 1 && (i - 1).is_multiple_of(SEGMENTS) {
            let prev = self.points[i - 1];
            self.blocks.push((prev, prev));
        }
        let b = self.blocks.last_mut().unwrap();
        *b = (b.0.min(q), b.1.max(q));
    }
}

/// Relative, full-resolution samples. Previews and undo entries can share
/// the same allocation. Only appending to a still-shared stroke copies it.
#[derive(Clone, Debug, Default)]
pub struct PenStroke {
    geometry: Arc<StrokeData>,
    // A pressure preview can share its vertex array and spatial index with
    // the in-progress gesture, even when the profile changes every frame.
    profile: Profile,
}

impl PartialEq for PenStroke {
    fn eq(&self, other: &Self) -> bool {
        (Arc::ptr_eq(&self.geometry, &other.geometry)
            || self.geometry.points == other.geometry.points)
            && (matches!((&self.profile, &other.profile),
                (Profile::Recorded(a),Profile::Recorded(b)) if Arc::ptr_eq(a,b))
                || self.profile == other.profile)
    }
}

impl std::ops::Deref for PenStroke {
    type Target = [Pos];
    fn deref(&self) -> &[Pos] {
        &self.geometry.points
    }
}

impl From<Vec<Pos>> for PenStroke {
    fn from(points: Vec<Pos>) -> Self {
        let mut data = StrokeData {
            points,
            ..Default::default()
        };
        for i in 0..data.points.len() {
            data.index_point(i);
        }
        Self {
            geometry: Arc::new(data),
            profile: Profile::default(),
        }
    }
}

impl<const N: usize> From<[Pos; N]> for PenStroke {
    fn from(points: [Pos; N]) -> Self {
        Vec::from(points).into()
    }
}

impl FromIterator<Pos> for PenStroke {
    fn from_iter<I: IntoIterator<Item = Pos>>(iter: I) -> Self {
        iter.into_iter().collect::<Vec<_>>().into()
    }
}

impl PenStroke {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn with_profile(mut self, profile: Profile) -> Self {
        self.profile = profile;
        self
    }
    pub fn push(&mut self, point: Pos) {
        let data = Arc::make_mut(&mut self.geometry);
        data.points.push(point);
        data.index_point(data.points.len() - 1);
    }

    /// Return contiguous runs of candidate segments in stroke-local space.
    /// Joining adjacent blocks before drawing preserves the original curves
    /// and prevents a glowing seam where two round caps would overlap.
    pub fn runs(&self, lo: Pos, hi: Pos) -> impl Iterator<Item = &[Pos]> {
        self.ranges(lo, hi, false).map(|range| &self[range])
    }

    /// Keep adjacent samples for the corner tangent and pressure on both
    /// sides of each visible run. Do not join disjoint runs across the map.
    pub fn traces(&self, lo: Pos, hi: Pos, width: f32, zoom: f32) -> impl Iterator<Item = Trace> {
        // A uniform legacy arc can cross the viewport even when both
        // segments miss it. Include the two adjoining control points.
        // Keep the entire pressure taper outside the visible region even
        // if a block starts with many nearly identical samples.
        let pad = p(width, width) * 2.;
        self.ranges(lo - pad, hi + pad, true).map(move |run| {
            let start = run.start.saturating_sub(2);
            let end = (run.end + 2).min(self.len());
            Trace::new(&self[start..end], self.profile(), start, width, zoom)
        })
    }

    fn ranges(
        &self,
        lo: Pos,
        hi: Pos,
        corners: bool,
    ) -> impl Iterator<Item = std::ops::Range<usize>> {
        let blocks = &self.geometry.blocks;
        let overlaps = move |index: usize| {
            let (mut a, mut b) = blocks[index];
            if corners {
                let left = self[(index * SEGMENTS).saturating_sub(1)];
                let right = self[((index + 1) * SEGMENTS + 1).min(self.len() - 1)];
                a = a.min(left).min(right);
                b = b.max(left).max(right);
            }
            b.x >= lo.x && a.x <= hi.x && b.y >= lo.y && a.y <= hi.y
        };
        let mut i = 0;
        std::iter::from_fn(move || {
            while i < blocks.len() && !overlaps(i) {
                i += 1;
            }
            if i == blocks.len() {
                return None;
            }
            let start = i * SEGMENTS;
            i += 1;
            while i < blocks.len() && overlaps(i) {
                i += 1;
            }
            Some(start..(i * SEGMENTS + 1).min(self.len()))
        })
    }
}

fn text_em(c: char) -> f32 {
    match c {
        'i' | 'j' | 'l' | '!' | '.' | ',' | ' ' | ':' | ';' | 'і' | 'ї' | '|' | '\'' => 0.29,
        'm' | 'w' | 'M' | 'W' | 'Ж' | 'Ш' | 'Щ' | 'Ю' | 'ш' | 'щ' | 'ю' | 'ж' | 'ы' | '@' => {
            0.85
        }
        '\t' => 1.2,
        _ if c as u32 >= 0x2e80 => 1.,
        _ if c.is_uppercase() => 0.67,
        _ => 0.55,
    }
}
impl Ink {
    pub fn bounds(&self) -> (Pos, Pos) {
        let size = match &self.shape {
            InkShape::Pen(points) => {
                let (lo, hi) = points.geometry.bounds;
                return (self.origin + lo, self.origin + hi);
            }
            InkShape::Text { text, size } => {
                let mut max = 0.5f32;
                let mut rows = 0;
                for line in text.split('\n') {
                    max = max.max(line.chars().map(text_em).sum());
                    rows += 1;
                }
                p((max + 0.12) * size, rows as f32 * 1.3 * size)
            }
            InkShape::Rect(size) | InkShape::Ellipse(size) => *size,
        };
        (self.origin, self.origin + size)
    }
    pub fn handles(&self) -> [Pos; 8] {
        let (a, b) = self.bounds();
        let m = (a + b) * 0.5;
        [
            a,
            p(m.x, a.y),
            p(b.x, a.y),
            p(b.x, m.y),
            b,
            p(m.x, b.y),
            p(a.x, b.y),
            p(a.x, m.y),
        ]
    }
    pub fn visible_handles(&self, zoom: f32) -> impl Iterator<Item = (usize, Pos)> {
        let h = self.handles();
        let text = matches!(self.shape, InkShape::Text { .. });
        let size = (h[4] - h[0]) * zoom;
        h.into_iter().enumerate().filter(move |&(i, _)| {
            // A dot must be draggable, and two overlapping side grips
            // must not steal the middle of a thin horizontal/vertical line.
            if size.x.max(size.y) < 18. {
                return false;
            }
            if size.x.min(size.y) < 15. {
                return matches!(i, 0 | 4);
            }
            i % 2 == 0 || (!text && (if i % 4 == 1 { size.x } else { size.y }) >= 36.)
        })
    }
    pub fn grip(&self, at: Pos, zoom: f32) -> Option<usize> {
        self.visible_handles(zoom)
            .map(|(i, v)| (i, (at - v).norm2() * zoom * zoom))
            .filter(|&(_, dist)| dist <= 49.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
    pub fn hit(&self, q: Pos, zoom: f32) -> bool {
        let radius = match &self.shape {
            InkShape::Pen(points) => points
                .profile()
                .max_radius(self.style.width)
                .max(0.325 / zoom),
            _ => self.style.width * 0.5,
        };
        let t = radius + 5. / zoom;
        let (lo, hi) = self.bounds();
        if q.x < lo.x - t || q.x > hi.x + t || q.y < lo.y - t || q.y > hi.y + t {
            return false;
        }
        match &self.shape {
            InkShape::Text { .. } => true,
            InkShape::Pen(points) => {
                let v = q - self.origin;
                let pad = p(t, t);
                points
                    .traces(v - pad, v + pad, self.style.width, zoom)
                    .any(|trace| trace.hit(v, 5. / zoom))
            }
            InkShape::Rect(_) => {
                (q.x - lo.x)
                    .abs()
                    .min((q.x - hi.x).abs())
                    .min((q.y - lo.y).abs())
                    .min((q.y - hi.y).abs())
                    <= t
            }
            InkShape::Ellipse(size) => {
                let r = *size * 0.5;
                let v = q - self.origin - r;
                let normalized = |r: Pos| p(v.x / r.x, v.y / r.y).norm2();
                normalized(r + p(t, t)) <= 1.
                    && (r.x <= t || r.y <= t || normalized(r - p(t, t)) >= 1.)
            }
        }
    }
    pub fn enclosed(&self, lo: Pos, hi: Pos) -> bool {
        let (a, b) = self.bounds();
        a.x >= lo.x && a.y >= lo.y && b.x <= hi.x && b.y <= hi.y
    }
    /// Scale around the opposite grip. Negative axes are clamped to
    /// avoid flipping the gesture or producing invalid radii.
    pub fn resized(&self, grip: usize, at: Pos, aspect: bool) -> Self {
        let h = self.handles();
        let fixed = h[(grip + 4) % 8];
        let axis = h[grip] - fixed;
        let to = at - fixed;
        let zoom = |d: f32, x: f32| {
            if d.abs() < 0.001 {
                1.
            } else {
                (x / d).clamp((2. / d.abs()).min(1.), 1000.)
            }
        };
        let (mut sx, mut sy) = (zoom(axis.x, to.x), zoom(axis.y, to.y));
        let mut next = self.clone();
        if aspect || matches!(self.shape, InkShape::Text { .. }) {
            let factor = if axis.x == 0. {
                sy
            } else if axis.y == 0. {
                sx
            } else {
                sx.max(sy)
            };
            sx = factor;
            sy = factor;
        }
        let scale = |v: Pos| p(v.x * sx, v.y * sy);
        next.shape = match &self.shape {
            InkShape::Text { text, size } => {
                let font = (*size * sx).clamp(8., 180.);
                next.origin = fixed + (self.origin - fixed) * (font / *size);
                next.shape = InkShape::Text {
                    text: text.clone(),
                    size: font,
                };
                return next;
            }
            InkShape::Rect(s) => InkShape::Rect(scale(*s)),
            InkShape::Ellipse(s) => InkShape::Ellipse(scale(*s)),
            InkShape::Pen(points) => InkShape::Pen(
                points
                    .iter()
                    .copied()
                    .map(scale)
                    .collect::<PenStroke>()
                    .with_profile(points.profile().clone()),
            ),
        };
        next.origin = fixed + scale(self.origin - fixed);
        next
    }
}
