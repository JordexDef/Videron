//! Search is a temporary projection. Keep a useful overview exactly as it is,
//! and never zoom in on a group just because it would fill more of the map.
use super::*;
use crate::navigation;

#[cfg(test)]
mod tests;

impl Marks {
    pub(super) fn frame(
        &self,
        page: usize,
        map: &FolderMap,
        focused: Option<usize>,
        extent: Pos,
    ) -> Option<Camera> {
        let scene = &map.scene;
        let current = scene.camera;
        if let Some(i) = focused {
            let note = scene.nodes.get(i)?;
            return Some(Camera {
                center: note.pos,
                zoom: current.zoom.max(1.),
            });
        }

        let infinity = p(f32::INFINITY, f32::INFINITY);
        let (mut lo, mut hi) = (infinity, infinity * -1.);
        for &(owner, i) in self.nodes.keys() {
            if owner == page
                && let Some(n) = scene.nodes.get(i)
            {
                let r = scene.radius(n);
                lo = lo.min(n.pos - p(r, r));
                hi = hi.max(n.pos + p(r, r));
            }
        }
        let (mut first, mut last) = (infinity, infinity * -1.);
        for marker in &map.markers {
            if self.folders.contains_key(&(marker.target + FOLDERS)) {
                first = first.min(marker.pos);
                last = last.max(marker.pos);
            }
        }
        if !lo.x.is_finite() && !first.x.is_finite() {
            return None;
        }

        // Notes scale in world space. Folder icons switch to a compact
        // representation and have a fixed-size caption above that threshold.
        // Project just the four extrema, without rescanning the result set.
        let bounds = |zoom: f32| {
            let (mut a, mut b) = (lo * zoom, hi * zoom);
            if first.x.is_finite() {
                let zero = Pos::default();
                let camera = Camera { zoom, center: zero };
                let (offset, size, _) = navigation::tile_rect(camera, zero, zero);
                let ring = p(navigation::RING, navigation::RING);
                a = a.min(first * zoom + offset - ring);
                b = b.max(last * zoom + offset + size + ring);
            }
            (a, b)
        };
        let (a, b) = bounds(current.zoom);
        let half = p(extent.x * 0.43, extent.y * 0.36);
        let center = current.center * current.zoom;
        let left = center - half;
        let right = center + half;
        if a.x >= left.x && a.y >= left.y && b.x <= right.x && b.y <= right.y {
            return Some(current);
        }

        // Leave room for controls on a small pane as well as a large map.
        let available = (half * 2.).min((extent - p(64., 108.)).max(p(40., 40.)));
        let fits = |(a, b): (Pos, Pos)| {
            let span = b - a;
            span.x <= available.x && span.y <= available.y
        };
        let mut zoom = current.zoom;
        if !fits((a, b)) {
            // The projected span is monotone, including the jump in tile size.
            let mut upper = zoom;
            zoom = 0.04_f32.min(upper);
            for _ in 0..18 {
                let next = (zoom + upper) * 0.5;
                if fits(bounds(next)) {
                    zoom = next;
                } else {
                    upper = next;
                }
            }
        }
        let (a, b) = bounds(zoom);
        Some(Camera {
            center: (a + b) * (0.5 / zoom),
            zoom,
        })
    }
}
