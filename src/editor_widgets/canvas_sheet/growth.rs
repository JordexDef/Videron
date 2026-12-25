//! Drag the plus outside a sheet to append cells. The preview needs no
//! document snapshot, and the final edit uses the same path as the menu.
use super::*;
use crate::{draw::pos, rotation::Turn};

#[derive(Clone, Copy)]
pub(crate) struct Growth {
    axis: Axis,
    grid: Grid,
    anchor: Cell,
    remaining: usize,
    step: f32,
    center: Pos,
    count: usize,
}
fn box_at(at: Pos, size: Pos) -> Bounds<Pixels> {
    Bounds::new(
        point(px(at.x), px(at.y)),
        gpui::size(px(size.x), px(size.y)),
    )
}

impl Grid {
    fn remaining(self, axis: Axis) -> usize {
        let extent = self.corner(self.last());
        let (step, max, space) = match axis {
            Rows => (self.dy, MAX_ROWS, cm::TABLE_MAX.y - extent.y),
            Cols => (self.dx, MAX_COLS, cm::TABLE_MAX.x - extent.x),
        };
        (max - axis.length(self)).min((space / step).floor() as usize)
    }
    pub(super) fn fill_limit(self) -> Cell {
        Cell(
            self.rows - 1 + self.remaining(Rows),
            self.cols - 1 + self.remaining(Cols),
        )
    }
    pub(super) fn fill_target(self, local: Pos) -> Cell {
        let extent = self.corner(self.last());
        let mut cell = self.cell(local);
        // Keep a small dead zone at the corner so a click on the last
        // fill handle never creates a row or column by itself.
        if local.x > extent.x {
            cell.1 += (((local.x - extent.x) / self.dx).round() as usize).min(self.remaining(Cols));
        }
        if local.y > extent.y {
            cell.0 += (((local.y - extent.y) / self.dy).round() as usize).min(self.remaining(Rows));
        }
        cell
    }
}
impl Growth {
    pub(super) fn for_fill(g: Grid, last: Cell, zoom: f32) -> Option<Self> {
        let axis = if last.0 >= g.rows {
            Rows
        } else if last.1 >= g.cols {
            Cols
        } else {
            return None;
        };
        let mut h = Self::new(g, axis, zoom)?;
        h.count = axis.coordinate(last) + 1 - axis.length(g);
        Some(h)
    }
    fn new(g: Grid, axis: Axis, zoom: f32) -> Option<Self> {
        let extent = g.corner(g.last());
        let gap = 16. / zoom;
        let (step, center) = match axis {
            Rows => (g.dy, p(extent.x * 0.5, extent.y + gap)),
            Cols => (g.dx, p(extent.x + gap, extent.y * 0.5)),
        };
        let remaining = g.remaining(axis);
        (remaining > 0).then_some(Self {
            axis,
            grid: g,
            anchor: Cell(0, 0),
            remaining,
            step,
            center,
            count: 1,
        })
    }
    fn contains(self, local: Pos, zoom: f32) -> bool {
        (local - self.center).norm2() * zoom * zoom <= 12. * 12.
    }
    pub(crate) fn track(&mut self, local_delta: Pos) {
        let distance = match self.axis {
            Rows => local_delta.y,
            Cols => local_delta.x,
        };
        self.count = if distance <= 0. {
            0
        } else {
            ((distance / self.step).round() as usize).clamp(1, self.remaining)
        };
    }
    fn delta(self) -> Pos {
        let d = self.count as f32 * self.step;
        if self.axis == Rows {
            p(0., d)
        } else {
            p(d, 0.)
        }
    }
    fn label(self, amount: bool) -> String {
        if !amount {
            return crate::tr_owned(if self.axis == Rows {
                "Добавить строку"
            } else {
                "Добавить столбец"
            });
        }
        let g = self.grid;
        let rows = g.rows + if self.axis == Rows { self.count } else { 0 };
        let cols = g.cols + if self.axis == Cols { self.count } else { 0 };
        format!("+{}    ·    {} × {}", self.count, rows, cols)
    }
    pub(super) fn preview(self, base: Pos, turn: Turn, zoom: f32, color: u32, w: &mut Window) {
        let g = self.grid;
        let extent = g.corner(g.last());
        let along_rows = self.axis == Rows;
        let (start, size) = if along_rows {
            (p(0., extent.y), p(extent.x, self.delta().y))
        } else {
            (p(extent.x, 0.), p(self.delta().x, extent.y))
        };
        let area = box_at(base + start * zoom, size * zoom);
        turn.quad(area, 0., rgba((color << 8) | 23), 1., rgb(color), w);
        // Keep the grid legible when zoomed out. Skip dividers outside
        // the viewport, including when a 500-row sheet has been rotated.
        let visible = turn.inverse().bounds(w.content_mask().bounds);
        let lo = (pos(visible.origin) - base) * (1. / zoom);
        let hi = (pos(visible.bottom_right()) - base) * (1. / zoom);
        let line_color = rgba((color << 8) | 90);
        for vertical in [true, false] {
            let (origin, step, n, lower, upper) = match (vertical, along_rows) {
                (true, true) => (g.x, g.dx, g.cols, lo.x, hi.x),
                (false, false) => (g.y, g.dy, g.rows, lo.y, hi.y),
                (true, false) => (extent.x, g.dx, self.count, lo.x, hi.x),
                (false, true) => (extent.y, g.dy, self.count, lo.y, hi.y),
            };
            if step * zoom < 4. {
                continue;
            }
            let first = ((lower - origin) / step).floor() as usize;
            let last = (((upper - origin) / step).ceil() as usize).min(n);
            for k in first..last {
                let v = origin + k as f32 * step;
                let (at, span) = if vertical {
                    (p(v, start.y), p(1., size.y * zoom))
                } else {
                    (p(start.x, v), p(size.x * zoom, 1.))
                };
                turn.fill(box_at(base + at * zoom, span), line_color, w);
            }
        }
    }
}

impl Editor {
    pub(crate) fn growth_at(&self, index: usize, local: Pos, zoom: f32) -> Option<Growth> {
        let grid = self.table_grid(index)?;
        let mut handle = [Rows, Cols]
            .into_iter()
            .filter_map(|a| Growth::new(grid, a, zoom))
            .find(|h| h.contains(local, zoom))?;
        if let Some(s) = self
            .widgets
            .canvas_table
            .as_ref()
            .filter(|s| s.index == index)
        {
            handle.anchor = s.anchor.min(grid.last());
        }
        Some(handle)
    }
    pub(crate) fn commit_growth(
        &mut self,
        index: usize,
        handle: Growth,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(g) = self.table_grid(index) else {
            return;
        };
        if handle.count == 0 || g.cols != handle.grid.cols || g.rows != handle.grid.rows {
            return;
        }
        let anchor = handle.anchor;
        // The insertion selects the first new cell on the original axis.
        self.widgets.canvas_table = Some(Selection::new(index, anchor));
        self.table_action(
            Action::Insert(handle.axis, handle.axis.length(g), handle.count),
            w,
            cx,
        );
    }
    pub(crate) fn paint_growth(
        &self,
        index: usize,
        base: Pos,
        zoom: f32,
        drag: Option<Growth>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let Some(g) = self.table_grid(index) else {
            return;
        };
        let el = &self.doc.body[0]["board"]["elements"][index];
        let turn = Turn::new(
            base + cm::object_size(el) * (zoom * 0.5),
            el["angle"].as_f64().unwrap_or_default() as f32,
        );
        let pal = self.pal;
        let accent = pal.outline[0];
        let mouse = pos(w.mouse_position());
        for axis in [Rows, Cols] {
            if drag.is_some_and(|h| h.axis != axis) {
                continue;
            }
            let Some(mut handle) = Growth::new(g, axis, zoom) else {
                continue;
            };
            let mut center = turn.map(base + handle.center * zoom);
            let mut label = None;
            if let Some(active) = drag {
                handle = active;
                if handle.count > 0 {
                    handle.preview(base, turn, zoom, accent, w);
                    center = turn.map(base + (handle.center + handle.delta()) * zoom);
                    label = Some(handle.label(true));
                }
            } else if (mouse - center).norm2() <= 12. * 12. {
                label = Some(handle.label(false));
            }
            let hot = label.is_some();
            w.paint_quad(quad(
                box_at(center - p(10., 10.), p(20., 20.)),
                px(10.),
                rgb(if hot { pal.active } else { pal.panel }),
                px(1.),
                rgb(if hot { accent } else { pal.line }),
                BorderStyle::Solid,
            ));
            for size in [p(9., 1.5), p(1.5, 9.)] {
                w.paint_quad(fill(
                    box_at(center - size * 0.5, size),
                    rgb(if hot { accent } else { pal.text }),
                ));
            }
            if let Some(label) = label {
                let view = w.content_mask().bounds;
                let min = pos(view.origin) + p(4., 4.);
                let size = p(144., 26.);
                let max = pos(view.bottom_right()) - size - p(4., 4.);
                let at = (mouse + p(16., 12.)).min(max).max(min);
                let b = box_at(at, size);
                w.paint_quad(quad(
                    b,
                    px(6.),
                    rgb(pal.panel),
                    px(1.),
                    rgb(pal.line),
                    BorderStyle::Solid,
                ));
                crate::document_paint::text(
                    &label,
                    b,
                    12.,
                    pal.text,
                    false,
                    TextAlign::Center,
                    w,
                    cx,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cols, Grid, Growth, Rows, cm, p};
    use serde_json::json;
    #[test]
    fn growth_snaps_in_sheet_space_and_stops_before_clipping() {
        let mut el =
            json!({"type":"table","x":80,"y":54,"w":419,"h":205,"angle":-55,"cols":4,"rows":5});
        let grid = Grid::of(&el).unwrap();
        for zoom in [0.25, 1., 2.5] {
            let mut h = Growth::new(grid, Rows, zoom).unwrap();
            assert!(h.contains(h.center + p(11. / zoom, 0.), zoom));
            assert!(!h.contains(h.center + p(13. / zoom, 0.), zoom));
            let at = cm::world_point(&el, h.center);
            let end = cm::world_point(&el, h.center + p(42., 2.7 * grid.dy));
            h.track(cm::local_point(&el, end) - cm::local_point(&el, at));
            assert_eq!(h.count, 3);
            h.track(p(0., -80.));
            assert_eq!(h.count, 0);
            h.track(p(0., 1e6));
            assert_eq!(h.count, 495);
        }
        el["cols"] = 52.into();
        assert!(Growth::new(Grid::of(&el).unwrap(), Cols, 1.).is_none());
        el["h"] = 65000.into();
        assert!(Growth::new(Grid::of(&el).unwrap(), Rows, 1.).is_none());
    }
}
