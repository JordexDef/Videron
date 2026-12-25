//! Label placement and pointer targets use the same logical window coordinates.
use gpui::{Bounds, Pixels};
use std::ops::RangeInclusive;
use videron_map::{Pos, p};

pub const HEIGHT: f32 = 18.;
pub const PAD: f32 = 4.;
const ROW_HEIGHT: f32 = 32.;

#[derive(Clone, Copy)]
struct Box2 {
    lo: Pos,
    hi: Pos,
}

impl Box2 {
    fn contains(self, at: Pos) -> bool {
        at.x >= self.lo.x && at.y >= self.lo.y && at.x < self.hi.x && at.y < self.hi.y
    }

    fn touches(self, other: Self) -> bool {
        self.lo.x < other.hi.x
            && self.hi.x > other.lo.x
            && self.lo.y < other.hi.y
            && self.hi.y > other.lo.y
    }
}

#[derive(Default)]
pub struct LabelHits {
    pub hover: Option<usize>,
    pub(super) spare: crate::draw::Symbols,
    pub reserved: Vec<Bounds<Pixels>>,
    drawn: Vec<Caption>,
}

struct Caption {
    index: usize,
    area: Box2,
    above: bool,
}

impl LabelHits {
    #[cfg(feature = "screenshots")]
    pub(crate) fn caption_bounds(&self) -> impl Iterator<Item = (usize, Pos, Pos)> + '_ {
        self.drawn.iter().map(|c| (c.index, c.area.lo, c.area.hi))
    }

    pub fn hit(&self, at: Pos) -> Option<usize> {
        self.drawn
            .iter()
            .find(|entry| entry.area.contains(at))
            .map(|entry| entry.index)
    }

    pub fn center(&self, index: usize) -> Option<Pos> {
        self.drawn
            .iter()
            .find(|entry| entry.index == index)
            .map(|entry| (entry.area.lo + entry.area.hi) * 0.5)
    }

    pub fn clear(&mut self) {
        self.drawn.clear();
    }
}

#[derive(Clone, Copy)]
enum Obstacle {
    Symbol(Pos, f32),
    Rect(Box2),
}

impl Obstacle {
    fn blocks(&self, area: Box2) -> bool {
        match *self {
            Self::Symbol(center, radius) => {
                let nearest = center.max(area.lo).min(area.hi);
                (center - nearest).norm2() < radius * radius
            }
            Self::Rect(rect) => rect.touches(area),
        }
    }
}

// Only symbols in the same horizontal bands need to be tested. The enclosing
// circle also keeps the selection rim and the hit padding of polygons clear.
pub struct LabelLayout<'a> {
    viewport: Box2,
    rows: Vec<Vec<Obstacle>>,
    drawn: &'a mut Vec<Caption>,
    prefer_above: Option<usize>,
}

impl<'a> LabelLayout<'a> {
    pub fn new(lo: Pos, hi: Pos, hits: &'a mut LabelHits) -> Self {
        // Raising the hover priority can free the bottom slot. Keep an upper
        // caption under the pointer instead of making it jump on mouseover.
        let prefer_above = hits.hover.filter(|index| {
            hits.drawn
                .iter()
                .any(|entry| entry.index == *index && entry.above)
        });
        hits.clear();
        let rows = ((hi.y - lo.y) / ROW_HEIGHT).ceil() as usize;
        let mut layout = Self {
            viewport: Box2 { lo, hi },
            rows: vec![Vec::new(); rows.max(1)],
            drawn: &mut hits.drawn,
            prefer_above,
        };
        for bounds in &hits.reserved {
            let a = bounds.origin;
            let b = bounds.bottom_right();
            layout.reserve(Box2 {
                lo: p(a.x.into(), a.y.into()),
                hi: p(b.x.into(), b.y.into()),
            });
        }
        layout
    }

    fn bands(&self, top: f32, bottom: f32) -> RangeInclusive<usize> {
        let row =
            |y: f32| (((y - self.viewport.lo.y) / ROW_HEIGHT) as usize).min(self.rows.len() - 1);
        row(top)..=row(bottom)
    }

    fn reserve(&mut self, area: Box2) {
        for row in self.bands(area.lo.y, area.hi.y) {
            self.rows[row].push(Obstacle::Rect(area));
        }
    }

    pub fn add_symbol(&mut self, center: Pos, radius: f32) {
        let r = radius + 4.;
        for row in self.bands(center.y - r, center.y + r) {
            self.rows[row].push(Obstacle::Symbol(center, r));
        }
    }

    pub fn full(&self) -> bool {
        self.drawn.len() >= 250
    }

    // Keep a caption at the same offset after a click so a second click lands
    // on it. If there is no room below, try directly above its own symbol.
    pub fn place(
        &mut self,
        index: usize,
        center: Pos,
        radius: f32,
        width: f32,
        paint: impl FnOnce(Pos) -> bool,
    ) {
        let canvas = self.viewport;
        if width <= 0. || width > canvas.hi.x - canvas.lo.x || !canvas.contains(center) {
            return;
        }
        let x = (center.x - width * 0.5)
            .min(canvas.hi.x - width)
            .max(canvas.lo.x);
        let gap = radius + 6.;
        let first = self.prefer_above == Some(index);
        for above in [first, !first] {
            let y = if above {
                center.y - gap - HEIGHT
            } else {
                center.y + gap
            };
            let area = Box2 {
                lo: p(x, y),
                hi: p(x + width, y + HEIGHT),
            };
            if y < canvas.lo.y || area.hi.y > canvas.hi.y {
                continue;
            }
            if self.rows[self.bands(y, area.hi.y)]
                .iter()
                .flatten()
                .any(|o| o.blocks(area))
            {
                continue;
            }
            // A failed text paint must not leave a clickable, invisible target.
            if paint(area.lo) {
                self.reserve(area);
                self.drawn.push(Caption { index, area, above });
            }
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    fn layout(hits: &mut LabelHits) -> LabelLayout<'_> {
        LabelLayout::new(p(20., 56.), p(600., 450.), hits)
    }

    #[test]
    fn symbol_below_moves_caption_above_and_blocks_stale_hit() {
        let mut hits = LabelHits::default();
        let node = p(140., 180.);
        let mut view = layout(&mut hits);
        view.add_symbol(node, 20.);
        view.place(7, node, 20., 80., |_| true);
        let old = hits.center(7).unwrap();
        assert!(old.y > node.y);
        assert_eq!(hits.hit(old), Some(7));
        let mut view = layout(&mut hits);
        view.add_symbol(node, 20.);
        view.add_symbol(p(165., 235.), 15.);
        view.place(7, node, 20., 80., |_| true);
        let new = hits.center(7).unwrap();
        assert!(new.y < node.y);
        assert_eq!(hits.hit(new), Some(7));
        assert_eq!(hits.hit(old), None);
    }

    #[test]
    fn first_caption_wins_and_hidden_ones_have_no_target() {
        let mut hits = LabelHits::default();
        let mut view = layout(&mut hits);
        let a = p(260., 72.);
        let b = p(322., 72.);
        view.add_symbol(a, 10.);
        view.add_symbol(b, 10.);
        view.place(1, a, 10., 94., |_| true);
        view.place(0, b, 10., 94., |_| panic!("overlap should not be painted"));
        assert_eq!(hits.hit(p(302., 96.)), Some(1));
        assert_eq!(hits.hit(p(325., 96.)), None);
        assert_eq!(hits.center(0), None);
        hits.clear();
        assert_eq!(hits.hit(p(302., 96.)), None);
    }

    #[test]
    fn hover_priority_does_not_move_a_visible_caption_out_from_under_pointer() {
        let mut hits = LabelHits::default();
        let mut view = layout(&mut hits);
        let a = p(260., 200.);
        let b = p(322., 200.);
        view.place(1, a, 10., 94., |_| true);
        view.place(0, b, 10., 94., |_| true);
        let cursor = hits.center(0).unwrap();
        assert!(cursor.y < b.y);
        hits.hover = hits.hit(cursor);
        let mut view = layout(&mut hits);
        view.place(0, b, 10., 94., |_| true);
        view.place(1, a, 10., 94., |_| true);
        assert_eq!(hits.hit(cursor), Some(0));
    }

    #[test]
    fn folder_reservation_and_unpainted_text_do_not_leave_targets() {
        let mut hits = LabelHits::default();
        hits.reserved.push(Bounds::new(
            point(px(140.), px(108.)),
            size(px(35.), px(28.)),
        ));
        let mut view = layout(&mut hits);
        view.place(0, p(160., 90.), 14., 95., |_| {
            panic!("folder is in the way")
        });
        view.place(1, p(320., 200.), 22., 100., |_| false);
        assert!(hits.drawn.is_empty());
    }

    #[test]
    fn viewport_edge_keeps_text_inside_and_does_not_detach_from_missing_nodes() {
        let mut hits = LabelHits::default();
        let mut view = layout(&mut hits);
        view.place(9, p(588., 424.), 14., 80., |_| true);
        view.place(3, p(10., 157.), 10., 80., |_| panic!("offscreen node"));
        assert_eq!(hits.center(9), Some(p(560., 395.)));
        assert_eq!(hits.hit(p(599., 400.)), Some(9));
        assert_eq!(hits.hit(p(600., 400.)), None);
    }
}
