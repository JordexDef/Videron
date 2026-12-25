//! Edge scrolling follows elapsed time, not the mouse driver's event rate.
//! There is one cancellable task only while the pointer is in the edge band.
use super::*;
use std::time::{Duration, Instant};

pub(super) struct Pan {
    pointer: Point<Pixels>,
    _timer: Task<()>,
}

fn step(bounds: Bounds<Pixels>, pt: Point<Pixels>, seconds: f32) -> Pixels {
    if !bounds.contains(&pt) {
        return px(0.);
    }
    let band = (f32::from(bounds.size.height) * 0.25).min(30.);
    if band < 1. {
        return px(0.);
    }
    let top = f32::from(pt.y - bounds.top());
    let bottom = f32::from(bounds.bottom() - pt.y);
    let factor = (1. - top.min(bottom) / band).clamp(0., 1.);
    let speed = factor * (140. + factor * 660.);
    px((if top < bottom { speed } else { -speed }) * seconds.clamp(0., 0.04))
}

impl Editor {
    pub(super) fn stop_prose_drag(&mut self) {
        self.edge_pan = None;
        self.drag = None;
        self.grip.click = None;
    }

    pub(super) fn follow_edge(
        &mut self,
        pt: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if step(self.viewport, pt, 0.016) == px(0.) {
            self.edge_pan = None;
            return;
        }
        if let Some(pan) = self.edge_pan.as_mut() {
            pan.pointer = pt;
            return;
        }
        let was_active = w.is_window_active();
        let mut last = Instant::now();
        let mut previous = None;
        let mut stalled = 0;
        let timer = cx.spawn_in(w, async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep = view.update_in(cx, |v, w, cx| {
                    let Some(pt) = v.edge_pan.as_ref().map(|pan| pan.pointer) else {
                        return false;
                    };
                    if v.drag.is_none()
                        || !v.focus.is_focused(w)
                        || (was_active && !w.is_window_active())
                        || crate::session::pending(cx)
                    {
                        v.stop_prose_drag();
                        cx.notify();
                        return false;
                    }
                    let now = Instant::now();
                    let shift = step(v.viewport, pt, now.duration_since(last).as_secs_f32());
                    last = now;
                    // Re-resolve against the last painted layout. A virtual list
                    // can replace every visible row without another mouse move.
                    v.drag_at(pt, w, cx);
                    if let Some(list) = &v.windowed.list {
                        let top = list.logical_scroll_top();
                        let position = (top.item_ix, top.offset_in_item);
                        if previous == Some(position) {
                            stalled += 1;
                        } else {
                            stalled = 0;
                        }
                        previous = Some(position);
                        if stalled >= 3 || shift == px(0.) {
                            v.edge_pan = None;
                            return false;
                        }
                        list.scroll_by(-shift);
                    } else {
                        let at = v.scroll.offset();
                        let y = (at.y + shift).clamp(-v.scroll.max_offset().y, px(0.));
                        if y == at.y {
                            v.edge_pan = None;
                            return false;
                        }
                        v.scroll.set_offset(point(at.x, y));
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        });
        self.edge_pan = Some(Pan {
            pointer: pt,
            _timer: timer,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, point, px, size, step};

    #[test]
    fn drag_edge_speed_is_symmetric_bounded_and_stops_outside_the_editor() {
        let bounds = Bounds::new(point(px(10.), px(20.)), size(px(500.), px(260.)));
        let delta = |x, y, sec| step(bounds, point(px(x), px(y)), sec);
        assert!(delta(20., 21., 0.016) > delta(20., 40., 0.016));
        assert_eq!(delta(20., 21., 0.016), -delta(20., 279., 0.016));
        assert_eq!(delta(20., 21., 1.), delta(20., 21., 0.04));
        assert_eq!(delta(20., 80., 0.016), px(0.));
        assert_eq!(delta(1., 21., 0.016), px(0.));
        assert_eq!(delta(20., 19., 0.016), px(0.));
    }
}
