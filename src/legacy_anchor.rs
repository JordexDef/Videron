//! Marker placement for legacy contours, following frontend/folder-migration.js.
//! All positions stay in the original coordinate system until the caller
//! projects each folder onto its own map.
use crate::{
    Pos,
    legacy_grid::{Area, Layout, coordinate},
    p,
};
use std::collections::HashMap;

const CELL: f32 = 96.;
type Parent = Option<usize>;
type Bounds = Option<(Pos, Pos)>;

fn include(bounds: &mut Bounds, point: Pos) {
    let (lo, hi) = bounds.get_or_insert((point, point));
    *lo = lo.min(point);
    *hi = hi.max(point);
}

fn cell(n: f32) -> i32 {
    // JS Math.round ties toward +infinity, including at -0.5.
    (f64::from(n) / f64::from(CELL) + 0.5).floor() as i32
}

// Each occupied cell points down to the next candidate in its column.
// Compress repeated lookups even for overlapping five-column searches.
#[derive(Default)]
struct Seats(HashMap<(Parent, i32, i32), i32>);

impl Seats {
    fn reserve(&mut self, parent: Parent, at: Pos) {
        let row = cell(at.y);
        self.0.insert((parent, cell(at.x), row), row + 1);
    }

    fn next_row(&mut self, parent: Parent, col: i32, mut row: i32) -> i32 {
        let mut free = row;
        while let Some(&next) = self.0.get(&(parent, col, free)) {
            free = next;
        }
        while let Some(next) = self.0.get_mut(&(parent, col, row)) {
            row = std::mem::replace(next, free);
        }
        free
    }

    fn place(&mut self, parent: Parent, bounds: Bounds) -> Pos {
        let center = bounds.map(|(lo, hi)| (lo + hi) * 0.5).unwrap_or_default();
        let (col, row) = (cell(center.x), cell(center.y));
        if bounds.is_some() && !self.0.contains_key(&(parent, col, row)) {
            self.reserve(parent, center);
            return center;
        }
        // Empty folders also start two cells to the left, in file order.
        let (y, x) = (col - 2..=col + 2)
            .map(|x| (self.next_row(parent, x, row), x))
            .min()
            .unwrap();
        self.0.insert((parent, x, y), y + 1);
        p(x as f32 * CELL, y as f32 * CELL)
    }
}

pub(crate) fn anchors(
    areas: &[Area],
    layout: &Layout,
    points: &[(Parent, Pos, bool)],
) -> Result<Vec<Pos>, &'static str> {
    let mut seats = Seats::default();
    let mut bounds = vec![None; areas.len()];
    let mut children = vec![0usize; areas.len()];
    let mut saved = Vec::with_capacity(areas.len());
    for (i, area) in areas.iter().enumerate() {
        let parent = layout.parent[i];
        let raw = &area.anchor;
        let point = if layout.by_area[i].is_some() {
            Some(p(
                coordinate(&area.grid["x"])?,
                coordinate(&area.grid["y"])?,
            ))
        } else if raw["x"].is_number() && raw["y"].is_number() {
            Some(p(coordinate(&raw["x"])?, coordinate(&raw["y"])?))
        } else {
            None
        };
        saved.push(point);
        if let Some(at) = point {
            seats.reserve(parent, at);
        }
        if let Some(j) = parent {
            children[j] += 1;
            if let Some(at) = point {
                include(&mut bounds[j], at);
            }
        }
    }
    for &(area, at, is_note) in points {
        if let Some(i) = area {
            include(&mut bounds[i], at);
        }
        // Ink contributes to the extent but does not occupy a marker cell.
        if is_note {
            seats.reserve(area, at);
        }
    }

    // layout.parent is acyclic. Propagate each subtree once, without walking
    // every ancestor per point or letting generated anchors bias the centres.
    let mut pending: Vec<_> = (0..areas.len()).filter(|&i| children[i] == 0).collect();
    while let Some(i) = pending.pop() {
        if let Some(j) = layout.parent[i] {
            if let Some((lo, hi)) = bounds[i] {
                include(&mut bounds[j], lo);
                include(&mut bounds[j], hi);
            }
            children[j] -= 1;
            if children[j] == 0 {
                pending.push(j);
            }
        }
    }
    Ok(saved
        .into_iter()
        .enumerate()
        .map(|(i, anchor)| anchor.unwrap_or_else(|| seats.place(layout.parent[i], bounds[i])))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_grid::layout;
    use serde_json::json;

    #[test]
    fn child_markers_ink_and_notes_determine_contour_center() {
        let areas: Vec<Area> = serde_json::from_value(json!([
            {"id":"child","parentId":"root","anchor":{"x":120,"y":20}},
            {"id":"root"},
            {"id":"empty"},
            {"id":"grid","grid":{"rows":2,"cols":3,"x":30,"y":0}}
        ]))
        .unwrap();
        let points = [
            (Some(0), p(200., 40.), true),
            (Some(0), p(200., 100.), false),
            (None, p(0., 0.), true),
            (Some(3), p(30., 0.), true),
        ];
        let result = anchors(&areas, &layout(&areas, &[]).unwrap(), &points).unwrap();
        assert_eq!(
            result,
            [p(120., 20.), p(160., 60.), p(-192., 0.), p(30., 0.)]
        );
    }

    #[test]
    fn reserve_saved_siblings_first_and_skip_occupied_cells_like_javascript() {
        let areas: Vec<Area> = serde_json::from_value(json!([
            {"id":"first"}, {"id":"second"}, {"id":"third"},
            {"id":"saved","anchor":{"x":97.5,"y":0}},
            {"id":"grid","grid":{"rows":1,"cols":1,"x":-192,"y":0}},
            {"id":"nested","parentId":"first"}
        ]))
        .unwrap();
        let points = [
            (Some(0), p(0., 0.), true),
            (None, p(-48., -48.), true),
            (None, p(-96., 0.), false),
        ];
        let result = anchors(&areas, &layout(&areas, &[]).unwrap(), &points).unwrap();
        assert_eq!(
            result,
            [
                p(-96., 0.),
                p(192., 0.),
                p(-192., 96.),
                p(97.5, 0.),
                p(-192., 0.),
                p(-192., 0.)
            ]
        );
    }

    #[test]
    fn deeply_nested_unmarked_folders_inherit_descendant_bounds_without_recursion() {
        let areas: Vec<_> = (0..20_000)
            .map(|i| Area {
                id: i.to_string(),
                parent_id: Some((i + 1).to_string()),
                name: String::new(),
                layout_prepared: false,
                pinned: false,
                grid: Default::default(),
                anchor: Default::default(),
                color: None,
            })
            .collect();
        let points = [(Some(0), p(45., 10.), true), (Some(0), p(120., 33.), false)];
        let result = anchors(&areas, &layout(&areas, &[]).unwrap(), &points).unwrap();
        assert_eq!(result, vec![p(82.5, 21.5); areas.len()]);
    }

    #[test]
    fn invalid_saved_coordinates_fail_before_projection() {
        let areas: Vec<Area> = serde_json::from_value(json!([
            {"id":"out-of-range","anchor":{"x":1e30,"y":0}}
        ]))
        .unwrap();
        assert!(anchors(&areas, &layout(&areas, &[]).unwrap(), &[]).is_err());
    }
}
