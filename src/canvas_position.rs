//! Capture only world coordinates. Screen bounds, tools and selected object
//! indices belong to a particular render or a particular revision.
use super::{Camera, Canvas, Editor, Tool, cm, p};
use gpui::{Context, Window};

impl Editor {
    pub(crate) fn focus_board_fragment(
        &mut self,
        index: Option<usize>,
        line: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_edit(w, cx);
        let focus = index.and_then(|i| {
            let item = self.scene()["elements"].as_array()?.get(i)?;
            let (lo, hi) = cm::bounds(self.scene(), &[i])?;
            let span = hi - lo;
            let zoom = ((self.width - 88.).max(60.) / span.x.max(1.))
                .min((f32::from(w.viewport_size().height) - 310.).max(60.) / span.y.max(1.))
                .clamp(0.04, 1.);
            let task = line
                .filter(|j| {
                    item["type"] == "text"
                        && item["body"].as_array().is_some_and(|rows| *j < rows.len())
                })
                .map(|j| (i, j));
            Some((
                Camera {
                    center: (lo + hi) * 0.5,
                    zoom,
                },
                task,
            ))
        });
        let s = self.state_mut();
        s.ready = focus.is_some();
        s.preserve_center = false;
        s.selection.clear();
        s.tool = Tool::Select;
        s.find = None;
        s.task = None;
        if let Some((camera, task)) = focus {
            s.camera = camera;
            s.task = task;
        }
        cx.notify();
    }

    pub(crate) fn clear_board_destination(&mut self) {
        if let Some(s) = &mut self.board {
            s.task = None;
        }
    }

    pub(crate) fn canvas_position(&self) -> Option<[f32; 3]> {
        self.board.as_deref()?.position()
    }

    pub(crate) fn restore_canvas_position(&mut self, position: [f32; 3]) -> bool {
        self.board
            .as_deref_mut()
            .is_some_and(|s| s.restore_position(position))
    }
}

fn valid([x, y, zoom]: [f32; 3]) -> bool {
    // Fit can reach 4%, slightly below the 5% wheel/pinch limit.
    x.abs() <= 16_777_216. && y.abs() <= 16_777_216. && (0.04..=8.).contains(&zoom)
}

impl Canvas {
    fn position(&self) -> Option<[f32; 3]> {
        let c = self.camera;
        let position = [c.center.x, c.center.y, c.zoom];
        (self.ready && valid(position)).then_some(position)
    }

    fn restore_position(&mut self, position: [f32; 3]) -> bool {
        // A task, search result or explicit fit always takes precedence.
        if self.ready || !valid(position) {
            return false;
        }
        let [x, y, zoom] = position;
        self.camera = Camera {
            center: p(x, y),
            zoom,
        };
        // paint_board auto-fits uninitialized cameras on the first frame.
        self.ready = true;
        self.preserve_center = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_limits_and_negative_centers_round_trip_without_reselecting_objects() {
        for zoom in [0.04, 0.05, 1.18, 8.] {
            let from = Canvas {
                ready: true,
                camera: Camera {
                    center: p(-22.75, 58.5),
                    zoom,
                },
                selection: vec![0, 3],
                ..Default::default()
            };
            let mut to = Canvas::default();
            assert!(to.position().is_none());
            assert!(to.restore_position(from.position().unwrap()));
            assert_eq!(to.camera, from.camera);
            assert!(to.selection.is_empty());
            assert!(!to.restore_position([500., 300., 2.]));
            assert_eq!(to.camera, from.camera);
        }
    }

    #[test]
    fn unsafe_canvas_cameras_fall_back_to_initial_fit() {
        let mut to = Canvas::default();
        for invalid in [
            [0., 0., 0.],
            [0., 0., 0.03],
            [0., 0., 8.01],
            [0., 0., f32::NAN],
            [f32::INFINITY, 0., 1.],
            [0., f32::NAN, 1.],
            [0., -1e20, 1.],
        ] {
            assert!(!to.restore_position(invalid));
            assert!(!to.ready);
            assert_eq!(to.camera, Camera::default());
        }
    }
}
