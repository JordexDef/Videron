//! Place incoming branches with one translation per branch. Notes, art,
//! frames and child folders retain their relative positions.
use super::{FolderMap, Grid, Page, Pos, p};

impl Page {
    pub(super) fn berth(&self, maps: &[FolderMap], lo: Pos, hi: Pos) -> Pos {
        self.occupied(maps).reserve(lo, hi)
    }
    pub(super) fn transfer_notes(&mut self, dest: &mut Page, delta: Pos) {
        let mut remaining =
            Vec::with_capacity(self.nodes.len().saturating_sub(self.selected.len()));
        dest.nodes.reserve(self.selected.len());
        for mut n in self.nodes.drain(..) {
            if self.selected.contains(&n.id) {
                n.pos = n.pos + delta;
                dest.nodes.push(n);
            } else {
                remaining.push(n);
            }
        }
        self.nodes = remaining;
    }

    // Full extent of a destination, or just the incoming items from one
    // branch. Read live strokes once without copying point buffers.
    pub(super) fn occupied(&self, maps: &[FolderMap]) -> Placement {
        self.extent(maps, true, &[], 20.)
    }
    fn extent(&self, maps: &[FolderMap], whole: bool, tiles: &[bool], margin: f32) -> Placement {
        let mut lo = p(f32::INFINITY, f32::INFINITY);
        let mut hi = lo * (-1.);
        let mut add = |at: Pos, r: Pos| {
            lo = lo.min(at - r);
            hi = hi.max(at + r);
        };
        for n in &self.nodes {
            if whole || self.selected.contains(&n.id) {
                add(n.pos, p(n.r + margin, n.r + 40.));
            }
        }
        for item in &maps[self.index].ink {
            if whole || self.selected_ink.contains(&item.id) {
                let (a, b) = item.bounds();
                add(a, Pos::default());
                add(b, Pos::default());
            }
        }
        if whole {
            for grid in &self.grids {
                add(grid.center, half_grid(grid));
            }
        }
        for m in &self.markers {
            if whole || tiles.get(m.target) == Some(&true) {
                add(m.pos, p(64., 60.));
            }
        }
        Placement { lo, hi }
    }
    pub(super) fn transfer(&mut self, maps: &[FolderMap], dest: &mut Page, whole: bool) {
        let mut placement = dest.occupied(maps);
        dest.selected.clear();
        dest.selected_ink.clear();
        self.append(maps, dest, whole, &[], &mut placement);
        dest.snap();
    }
    pub(super) fn append(
        &mut self,
        maps: &[FolderMap],
        dest: &mut Page,
        whole: bool,
        tiles: &[bool],
        placement: &mut Placement,
    ) {
        let Placement { lo, hi } = self.extent(maps, whole, tiles, 34.);
        let delta = placement.reserve(lo, hi);
        if whole {
            self.selected = self.nodes.iter().map(|n| n.id.clone()).collect();
            self.selected_ink = self.ink.iter().map(|i| i.id).collect();
            for mut g in self.grids.drain(..) {
                g.center = g.center + delta;
                dest.grids.push(g);
            }
        }
        if whole || !tiles.is_empty() {
            let mut kept = Vec::new();
            for mut m in self.markers.drain(..) {
                if whole || tiles.get(m.target) == Some(&true) {
                    m.pos = m.pos + delta;
                    dest.markers.push(m);
                } else {
                    kept.push(m);
                }
            }
            self.markers = kept;
        }
        self.transfer_notes(dest, delta);
        let mut unmoved = Vec::new();
        for mut item in self.ink.drain(..) {
            if whole || self.selected_ink.contains(&item.id) {
                item.origin = item.origin + delta;
                dest.ink.push(item);
            } else {
                unmoved.push(item);
            }
        }
        self.ink = unmoved;
        let mut kept = vec![];
        for frame in self.frames.drain(..) {
            if frame.members.iter().all(|id| self.selected.contains(id))
                && frame.ink.iter().all(|id| self.selected_ink.contains(id))
            {
                dest.frames.push(frame);
            } else {
                kept.push(frame);
            }
        }
        self.frames = kept;
        dest.selected.extend(self.selected.drain());
        dest.selected_ink.extend(self.selected_ink.drain());
    }
}

// Incrementally grow the occupied bounds. Moving N branches into one folder
// never rescans the preceding N-1 batches or loses sight of incoming ink.
pub(super) struct Placement {
    lo: Pos,
    hi: Pos,
}
impl Placement {
    fn reserve(&mut self, lo: Pos, hi: Pos) -> Pos {
        if !lo.x.is_finite() {
            return Pos::default();
        }
        let mid = (lo + hi) * 0.5;
        let delta = if !self.lo.x.is_finite() {
            mid * -1.
        } else {
            let center = (self.hi + self.lo) * 0.5;
            if self.hi.x - self.lo.x < self.hi.y - self.lo.y {
                p(self.hi.x + 64. - lo.x, center.y - mid.y)
            } else {
                p(center.x - mid.x, self.hi.y + 64. - lo.y)
            }
        };
        self.lo = self.lo.min(lo + delta);
        self.hi = self.hi.max(hi + delta);
        delta
    }
}
pub(super) fn half_grid(g: &Grid) -> Pos {
    p(g.step.x * g.cols as f32, g.step.y * g.rows as f32) * 0.5
}
