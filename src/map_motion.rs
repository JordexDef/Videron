//! Short, reversible transitions for controls on the map. Element state is
//! discarded with the virtual row or track, so leaving a folder costs no timers.
use gpui::{App, ElementId, Window};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(crate) enum Motion {
    Cover,
    Stage,
}

struct Level {
    from: f32,
    target: f32,
    start: Instant,
}

#[cfg(feature = "screenshots")]
thread_local! {
    pub(crate) static CLOCK: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

impl Motion {
    fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Cover => 140,
            Self::Stage => 120,
        })
    }

    // The original cover uses CSS ease, stage buttons use ease-out.
    fn curve(self, x: f32) -> f32 {
        let (x1, y1, x2) = match self {
            Self::Cover => (0.25, 0.1, 0.25),
            Self::Stage => (0., 0., 0.58),
        };
        let cubic = |t: f32, a: f32, b: f32| {
            let u = 1. - t;
            t * (3. * u * u * a + t * (3. * u * b + t))
        };
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..12 {
            let t = (lo + hi) * 0.5;
            if cubic(t, x1, x2) < x {
                lo = t;
            } else {
                hi = t;
            }
        }
        cubic((lo + hi) * 0.5, y1, 1.)
    }

    pub(crate) fn sample(
        self,
        id: impl Into<ElementId>,
        target: f32,
        w: &mut Window,
        cx: &App,
    ) -> f32 {
        let reduced = crate::display::reduced_motion(cx);
        #[cfg(feature = "screenshots")]
        let now = CLOCK.get().unwrap_or_else(Instant::now);
        #[cfg(not(feature = "screenshots"))]
        let now = Instant::now();
        w.with_global_id(id.into(), |id, w| {
            w.with_element_state::<Level, _>(id, |state, w| {
                let mut level = state.unwrap_or(Level {
                    from: target,
                    target,
                    start: now,
                });
                let value = level.advance(self, now, target, reduced);
                if level.from != level.target && w.is_visible() {
                    w.request_animation_frame();
                }
                (value, level)
            })
        })
    }
}

impl Level {
    fn advance(&mut self, motion: Motion, now: Instant, target: f32, reduced: bool) -> f32 {
        let elapsed = now.saturating_duration_since(self.start);
        let value = if reduced {
            self.from = target;
            self.target = target;
            target
        } else if self.from == self.target || elapsed >= motion.duration() {
            self.from = self.target;
            self.target
        } else if elapsed.is_zero() {
            self.from
        } else {
            let t = motion.curve(elapsed.as_secs_f32() / motion.duration().as_secs_f32());
            self.from + (self.target - self.from) * t
        };
        if self.target != target {
            self.from = value;
            self.target = target;
            self.start = now;
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_and_stage_reverse_without_jumping_and_respect_reduced_motion() {
        let start = Instant::now();
        for (motion, ms) in [(Motion::Cover, 140), (Motion::Stage, 120)] {
            let mut level = Level {
                from: 0.,
                target: 0.,
                start,
            };
            let at = |ms| start + Duration::from_millis(ms);
            assert_eq!(level.advance(motion, start, 1., false), 0.);
            let middle = level.advance(motion, at(ms / 2), 1., false);
            assert!((0.5..1.).contains(&middle));
            assert_eq!(level.advance(motion, at(ms / 2), 0., false), middle);
            assert!(level.advance(motion, at(ms), 0., false) < middle);
            assert_eq!(level.advance(motion, at(ms * 2), 0., false), 0.);
            assert_eq!(level.advance(motion, at(ms * 2), 1., true), 1.);
            assert_eq!(level.advance(motion, at(ms * 2), 0., true), 0.);
        }
    }
}
