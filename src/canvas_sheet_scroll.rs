//! Follow the pointer during a range, fill or reference drag. The camera moves
//! in logical pixels; all picking stays in the target sheet's local space.
use super::*;
use std::time::Instant;

fn step(at: f32, start: f32, end: f32, lo: f32, hi: f32, seconds: f32) -> f32 {
    if end <= start + 8. || seconds <= 0. {
        return 0.;
    }
    let band = 36f32.min((end - start) / 3.);
    let speed = |distance: f32| {
        let amount = (1. - distance / band).clamp(0., 1.);
        amount * amount * 1000. * seconds.min(0.05)
    };
    if at < start + band && lo < start - 0.1 {
        -speed(at - start).min(start - lo)
    } else if at > end - band && hi > end + 0.1 {
        speed(end - at).min(hi - end)
    } else {
        0.
    }
}

impl Editor {
    // Keyboard jumps may cross the entire sheet. Pan only as far as required
    // to show the destination, respecting rotation and the formula bar.
    pub(crate) fn reveal_sheet_cell(&mut self, index: usize, row: usize, col: usize) {
        let Some(state) = self.board.as_deref() else {
            return;
        };
        let table = self.object(index);
        let Some((a, b)) = crate::editor_widgets::CanvasGrid::geometry(table)
            .and_then(|grid| grid.bounds(row, col))
        else {
            return;
        };
        let camera = state.camera;
        let size = pos(self.viewport.bottom_right() - self.viewport.origin);
        if size.x < 80. || size.y < 200. {
            return;
        }
        let corners = [a, p(a.x, b.y), b, p(b.x, a.y)]
            .map(|point| camera.screen(cm::world_point(table, point)));
        let lo = corners.iter().copied().reduce(Pos::min).unwrap();
        let hi = corners.iter().copied().reduce(Pos::max).unwrap();
        let pan = |a: f32, b: f32, lo: f32, hi: f32| {
            if b - a > hi - lo {
                (a + b - lo - hi) * 0.5
            } else {
                (a - lo).min(0.) + (b - hi).max(0.)
            }
        };
        let half = size * 0.5;
        let delta = p(
            pan(lo.x, hi.x, 12. - half.x, half.x - 12.),
            pan(lo.y, hi.y, 86. - half.y, half.y - 36.),
        );
        self.state_mut().camera.center = camera.center + delta * (1. / camera.zoom);
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_sheet_camera(&mut self, center: Pos) {
        let s = self.state_mut();
        s.camera.center = center;
        s.camera.zoom = 1.;
        s.ready = true;
        s.chart_hover = None;
    }

    fn sheet_camera_delta(&self, cursor: Point<Pixels>, seconds: f32) -> Option<Pos> {
        let drag = self.board.as_deref()?.drag.as_ref()?;
        let Motion::Cells(i) = drag.kind else {
            return None;
        };
        if !drag.moved {
            return None;
        }
        let (x, y) = self.sheet_drag_axes()?;
        let (lo, hi) = cm::bounds(self.scene(), &[i])?;
        let (lo, hi) = (self.screen(lo), self.screen(hi));
        let at = pos(cursor);
        // Keep the active cells clear of the formula strip and footer.
        let a = pos(self.viewport.origin) + p(8., 46.);
        let b = pos(self.viewport.bottom_right()) - p(8., 40.);
        let delta = p(
            step(at.x, a.x, b.x, lo.x, hi.x, seconds),
            step(at.y, a.y, b.y, lo.y, hi.y, seconds),
        );
        let d = if x && y {
            delta
        } else {
            // Column and row headers extend along only one local axis.
            let table = self.object(i);
            let unit = cm::world_point(table, if x { p(1., 0.) } else { p(0., 1.) })
                - cm::world_point(table, p(0., 0.));
            unit * (delta.x * unit.x + delta.y * unit.y)
        };
        (d.norm2() > 0.000001).then_some(d * (1. / self.state().camera.zoom))
    }

    pub(super) fn follow_sheet_pointer(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.state().sheet_frame || self.pointer_step(0.016).is_none() {
            return;
        }
        self.state_mut().sheet_frame = true;
        let mut last = Instant::now();
        let mut active = w.is_window_active();
        cx.spawn_in(w, async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                let keep = view.update_in(cx, |ed, w, cx| {
                    let seconds = last.elapsed().as_secs_f32();
                    last = Instant::now();
                    let Some(board) = &mut ed.board else {
                        return false;
                    };
                    board.sheet_frame = false;
                    if active && !w.is_window_active() {
                        return false;
                    }
                    active = w.is_window_active();
                    let Some((cursor, delta)) = ed.pointer_step(seconds) else {
                        return false;
                    };
                    ed.state_mut().camera.center = ed.state().camera.center + delta;
                    ed.track_board(cursor, w.modifiers(), None, cx);
                    ed.state_mut().sheet_frame = true;
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn pointer_step(&self, seconds: f32) -> Option<(Point<Pixels>, Pos)> {
        let at = self.screen(self.board.as_deref()?.cursor?);
        let cursor = point(px(at.x), px(at.y));
        self.sheet_camera_delta(cursor, seconds)
            .map(|d| (cursor, d))
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_sheet_edge(&self) -> Option<Pos> {
        self.pointer_step(0.016).map(|(_, d)| d)
    }
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn sheet_edge_pan_stops_at_bounds_and_clamps_delayed_frames() {
        let delta = |at, lo, hi| step(at, 50., 650., lo, hi, 0.016);
        assert_eq!(delta(100., -100., 2200.), 0.);
        assert_eq!(delta(20., 50., 2200.), 0.);
        assert_eq!(delta(800., -100., 650.), 0.);
        assert_eq!(delta(20., 43., 2200.), -7.);
        assert_eq!(delta(800., -100., 654.), 4.);
        assert!(delta(630., -100., 2200.) < delta(642., -100., 2200.));
        assert_eq!(step(650., 50., 650., 0., 2200., 12.), 50.);
    }
}
