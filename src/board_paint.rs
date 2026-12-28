//! Painted geometry of the board. The layout and the pointer use logical
//! pixels; only the map geometry scales, the grips stay easy to grab.
use crate::draw::{Palette, pos};
use gpui::{BorderStyle, Bounds, Pixels, Window, point, px, quad, rgb, rgba, size};
use std::collections::HashSet;
use videron_map::{Camera, Pos, folders::FolderMap, grid::Grid, p};

pub const GRIP_HALF: Pos = p(20., 10.);

/// Relative to the viewport centre, as in Camera::screen. Even a very small
/// grid needs room for a handle that doesn't eat the top row's pointer hits.
pub fn grid_handle(grid: &Grid, camera: Camera) -> Pos {
    crate::grid_ui::Geometry::new(grid, camera).title
}

fn rect(center: Pos, half: Pos) -> Bounds<Pixels> {
    let at = center - half;
    Bounds::new(
        point(px(at.x), px(at.y)),
        size(px(half.x * 2.), px(half.y * 2.)),
    )
}

struct Panel {
    center: Pos,
    half: Pos,
    grip: Option<Pos>,
    selected: bool,
}

struct Slots {
    color: Option<u32>,
    panel: Panel,
    pitch: Pos,
    headings: Vec<Bounds<Pixels>>,
    empty: Vec<Pos>,
    target: Vec<Pos>,
}

#[derive(Default)]
pub struct BoardPaint {
    frames: Vec<Panel>,
    grids: Vec<Slots>,
}

/// Sample a large grid at powers of two to keep visible marks on real seats
/// while zooming. Start at the first *visible* multiple of the stride.
fn visible_axis(
    first: f32,
    pitch: f32,
    count: usize,
    lo: f32,
    hi: f32,
) -> impl Iterator<Item = usize> {
    let mut stride = 1;
    while stride < count && pitch * (stride as f32) < 13. {
        stride *= 2;
    }
    let start = ((lo - first) / pitch).ceil() as usize;
    let end = (((hi - first) / pitch).floor() + 1.) as usize;
    let start = start.min(count).next_multiple_of(stride);
    (start..end.min(count)).step_by(stride)
}

impl BoardPaint {
    pub fn prepare(
        map: &FolderMap,
        bounds: Bounds<Pixels>,
        selected_grid: Option<u64>,
        target_slot: Option<(u64, &[usize])>,
        preview: Option<&Grid>,
        style: crate::note_style::Preview<'_>,
    ) -> Self {
        let mut board = Self::default();
        if map.frames.is_empty() && map.grids.is_empty() {
            return board;
        }
        let camera = map.scene.camera;
        let mid = pos(bounds.center());
        let min = pos(bounds.origin) - p(6., 6.);
        let max = pos(bounds.bottom_right()) + p(6., 6.);
        let screen = |v| mid + camera.screen(v);
        let visible = |a: Pos, b: Pos| a.x <= max.x && b.x >= min.x && a.y <= max.y && b.y >= min.y;
        if map.frames.iter().any(|frame| frame.ink.is_empty()) {
            let nodes = &map.scene.nodes;
            let selected: HashSet<_> = nodes
                .iter()
                .filter(|n| n.selected)
                .map(|n| n.id.as_str())
                .collect();
            for (frame, a, b) in map.frame_bounds_with(|n| style.radius(n)) {
                let (lo, hi) = (screen(a), screen(b));
                let gap = p(0., GRIP_HALF.y);
                if !visible(lo - gap, hi + gap) {
                    continue;
                }
                let center = (lo + hi) * 0.5;
                let half = (hi - lo) * 0.5;
                board.frames.push(Panel {
                    center,
                    half,
                    grip: (half.x >= 26. && half.y >= 24.).then_some(p(center.x, lo.y)),
                    selected: frame
                        .members
                        .iter()
                        .all(|id| selected.contains(id.as_str())),
                });
            }
        }

        for stored in &map.grids {
            let grid = preview.filter(|g| g.id == stored.id).unwrap_or(stored);
            let geo = crate::grid_ui::Geometry::new(grid, camera);
            let pitch = grid.step * camera.zoom;
            let center = screen(grid.center);
            let half = p(grid.cols as f32 * pitch.x, grid.rows as f32 * pitch.y) * 0.5;
            let grip = mid + grid_handle(grid, camera);
            let (lo, hi) = (center - half, center + half);
            if !visible(lo, hi) && !visible(grip - GRIP_HALF, grip + GRIP_HALF) {
                continue;
            }
            let seats: HashSet<usize> = target_slot
                .filter(|(id, _)| grid.id == *id)
                .map(|(_, indices)| indices.iter().copied().collect())
                .unwrap_or_default();
            let target = seats.iter().map(|&i| screen(grid.position(i))).collect();
            let panel = Panel {
                center,
                half,
                grip: (!geo.named()).then_some(grip),
                selected: selected_grid == Some(grid.id),
            };
            let first = lo + pitch * 0.5;
            let mut empty = Vec::new();
            for row in visible_axis(first.y, pitch.y, grid.rows, min.y, max.y) {
                for col in visible_axis(first.x, pitch.x, grid.cols, min.x, max.x) {
                    let i = row * grid.cols + col;
                    if grid.slots[i].is_none() && !seats.contains(&i) {
                        empty.push(screen(grid.position(i)));
                    }
                }
            }
            let mut headings = vec![];
            if geo.named() {
                headings.push(rect(grip, p(geo.half_title, 13.)));
            }
            if geo.stages() {
                let (a, b) = geo.header_bounds();
                headings.push(rect(mid + (a + b) * 0.5, (b - a) * 0.5));
            }
            board.grids.push(Slots {
                color: grid.color,
                headings,
                panel,
                pitch,
                empty,
                target,
            });
        }
        board
    }

    /// Keep a note caption from hiding a handle or intercepting its drag.
    pub fn reserve(&self, reserved: &mut Vec<Bounds<Pixels>>) {
        reserved.extend(self.grids.iter().flat_map(|g| g.headings.iter().copied()));
        reserved.extend(
            self.panels()
                .filter_map(|panel| panel.grip.map(|at| rect(at, GRIP_HALF + p(2., 2.)))),
        );
    }

    fn panels(&self) -> impl Iterator<Item = &Panel> {
        self.frames
            .iter()
            .chain(self.grids.iter().map(|g| &g.panel))
    }

    pub fn paint(&self, pal: Palette, window: &mut Window) {
        if self.grids.is_empty() && self.frames.is_empty() {
            return;
        }
        let accent = |alpha: u32| rgba((pal.highlight << 8) | alpha);
        for f in &self.frames {
            let radius = f.half.x.min(f.half.y).min(16.);
            if f.selected {
                window.paint_quad(quad(
                    rect(f.center, f.half + p(4., 4.)),
                    px(radius + 4.),
                    rgba(0),
                    px(4.),
                    accent(40),
                    BorderStyle::Solid,
                ));
            }
            window.paint_quad(quad(
                rect(f.center, f.half),
                px(radius),
                accent(if f.selected { 18 } else { 10 }),
                px(if f.selected { 2. } else { 1.5 }),
                accent(if f.selected { 255 } else { 168 }),
                BorderStyle::Solid,
            ));
        }
        for g in &self.grids {
            let panel = &g.panel;
            let active = panel.selected || !g.target.is_empty();
            let pitch = g.pitch.x.min(g.pitch.y);
            if active {
                window.paint_quad(quad(
                    rect(panel.center, panel.half),
                    px((pitch * 0.25).min(12.)),
                    rgba(0),
                    px(1.),
                    accent(if panel.selected { 212 } else { 120 }),
                    BorderStyle::Dashed,
                ));
            }
            let tint = g
                .color
                .map(|c| crate::tab_icon::blend(c, pal.text, pal.bg == crate::LIGHT.bg))
                .unwrap_or(if active { pal.highlight } else { pal.muted });
            let ink = rgba((tint << 8) | if active { 200 } else { 162 });
            let radius = (pitch * 0.045).clamp(2., 5.);
            let hollow = pitch >= 38.;
            // Empty seats don't overlap each other. Submit their quads as
            // a single layer, including the centre dot at larger scales.
            if !g.empty.is_empty() {
                window.paint_layer(|window| {
                    for &seat in &g.empty {
                        window.paint_quad(quad(
                            rect(seat, p(radius, radius)),
                            px(radius),
                            if hollow { rgb(pal.bg) } else { ink },
                            px(if hollow { 1. } else { 0. }),
                            ink,
                            BorderStyle::Solid,
                        ));
                        if hollow && radius >= 3.5 {
                            window.paint_quad(quad(
                                rect(seat, p(1., 1.)),
                                px(1.),
                                ink,
                                px(0.),
                                ink,
                                BorderStyle::Solid,
                            ));
                        }
                    }
                });
            }
            for &at in &g.target {
                // A centred note can obscure the seat. The outer cell halo
                // still shows where the user is about to drop the selection.
                let half = (g.pitch * 0.5 - p(2., 2.)).max(p(5., 5.));
                window.paint_quad(quad(
                    rect(at, half),
                    px((pitch * 0.15).clamp(4., 12.)),
                    accent(38),
                    px(2.),
                    rgb(pal.highlight),
                    BorderStyle::Solid,
                ));
                let r = (pitch * 0.14).clamp(3., 16.);
                window.paint_quad(quad(
                    rect(at, p(r, r)),
                    px(r),
                    accent(60),
                    px(1.5),
                    rgb(pal.highlight),
                    BorderStyle::Solid,
                ));
            }
        }
        for panel in self.panels() {
            let Some(grip) = panel.grip else { continue };
            let bg = if panel.selected {
                pal.active
            } else {
                pal.panel
            };
            let dots = if panel.selected {
                pal.highlight
            } else {
                pal.muted
            };
            window.paint_quad(quad(
                rect(grip, GRIP_HALF),
                px(9.),
                rgb(bg),
                px(1.),
                accent(if panel.selected { 230 } else { 105 }),
                BorderStyle::Solid,
            ));
            for dy in [-2.5, 2.5] {
                for dx in [-6., 0., 6.] {
                    window.paint_quad(quad(
                        rect(grip + p(dx, dy), p(1.3, 1.3)),
                        px(1.3),
                        rgb(dots),
                        px(0.),
                        rgb(dots),
                        BorderStyle::Solid,
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_phase_is_anchored_to_the_grid() {
        let cols = |lo| visible_axis(3., 6., 100, lo, lo + 50.).collect::<Vec<_>>();
        assert_eq!(cols(3.), [0, 4, 8]);
        assert_eq!(cols(7.), [4, 8]);
        assert_eq!(cols(-90.), Vec::<usize>::new());
        assert_eq!(cols(576.), [96]);
    }

    #[test]
    fn handle_stays_clear_of_the_first_row() {
        let grid = Grid::new(1, p(35., 70.), 3, 2);
        for zoom in [0.04, 0.58, 1., 5.] {
            let camera = Camera {
                center: p(41., 60.),
                zoom,
            };
            let at = grid_handle(&grid, camera);
            assert_eq!(at.x, camera.screen(grid.center).x);
            assert!(camera.screen(grid.position(0)).y - at.y >= 21.99);
        }
    }
}
