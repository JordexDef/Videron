//! Transient paint state, independent of the undo stack and serialized data.
//! Only the displayed editor can ask GPUI for another frame.
use super::*;
use std::time::{Duration, Instant};

const MENU: Duration = Duration::from_millis(110);
const LANDED: Duration = Duration::from_millis(900);
pub(super) const GAP: f32 = 12.;
pub(super) const LINE: f32 = 2.;

#[derive(Default)]
pub(super) struct Feedback {
    #[cfg(feature = "screenshots")]
    elapsed: Option<Duration>,
    opening: Option<Instant>,
    moved: Option<(usize, Instant)>,
    pub menu_opacity: f32,
    pub highlight: Option<(usize, f32)>,
}

impl Feedback {
    pub fn menu(&mut self, open: bool) {
        self.opening = open.then(Instant::now);
    }

    pub fn clear_move(&mut self) {
        self.moved = None;
        self.highlight = None;
    }

    fn sample(&mut self, now: Instant, reduced: bool) -> bool {
        self.menu_opacity = 1.;
        if let Some(start) = self.opening {
            let elapsed = now.saturating_duration_since(start);
            if reduced || elapsed >= MENU {
                self.opening = None;
            } else {
                let t = elapsed.as_secs_f32() / MENU.as_secs_f32();
                self.menu_opacity = 1. - 0.5 * (1. - t).powi(2);
            }
        }
        if let Some((row, start)) = self.moved {
            let elapsed = now.saturating_duration_since(start);
            if elapsed >= LANDED {
                self.clear_move();
            } else {
                let t = elapsed.as_secs_f32() / LANDED.as_secs_f32();
                let fade = ((1. - t) / 0.65).min(1.);
                self.highlight = Some((row, if reduced { 1. } else { fade * fade }));
            }
        }
        self.opening.is_some() || self.moved.is_some()
    }

    pub fn frame(&mut self, window: &mut Window, cx: &App) {
        if self.opening.is_none() && self.moved.is_none() {
            self.menu_opacity = 1.;
            return;
        }
        let reduced = crate::display::reduced_motion(cx);
        let now = Instant::now();
        #[cfg(feature = "screenshots")]
        let now = self
            .elapsed
            .and_then(|elapsed| {
                self.opening
                    .or_else(|| self.moved.map(|(_, at)| at))
                    .map(|start| start + elapsed)
            })
            .unwrap_or(now);
        if self.sample(now, reduced) && window.is_visible() && !reduced {
            window.request_animation_frame();
        }
    }
}

impl Editor {
    #[cfg(feature = "screenshots")]
    pub(crate) fn sample_feedback(&mut self, millis: Option<u64>) {
        self.feedback.elapsed = millis.map(Duration::from_millis);
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn painted_feedback(&self) -> (f32, Option<(usize, f32)>) {
        (self.feedback.menu_opacity, self.feedback.highlight)
    }

    pub(crate) fn landed(&mut self, row: usize, cx: &mut Context<Self>) {
        self.feedback.moved = Some((row, Instant::now()));
        // One deadline also clears the static mark if motion is turned off
        // while the animation is already in progress.
        self.landing_timeout = Some({
            let delay = cx.background_executor().timer(LANDED);
            cx.spawn(async move |view, cx| {
                delay.await;
                let _ = view.update(cx, |v, cx| {
                    if v.feedback.moved.is_some() {
                        v.feedback.clear_move();
                        cx.notify();
                    }
                });
            })
        });
    }

    pub(super) fn clear_landing(&mut self) {
        self.landing_timeout = None;
        self.feedback.clear_move();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn menu_and_landing_end_exactly_and_reduced_motion_never_fades() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for reduced in [false, true] {
            let mut f = Feedback {
                opening: Some(start),
                moved: Some((4, start)),
                ..Default::default()
            };
            assert!(f.sample(start, reduced));
            assert_eq!(f.menu_opacity, if reduced { 1. } else { 0.5 });
            f.sample(at(55), reduced);
            assert_eq!(f.menu_opacity, if reduced { 1. } else { 0.875 });
            f.sample(at(110), reduced);
            assert_eq!(f.menu_opacity, 1.);
            assert!(f.opening.is_none());
            f.sample(at(315), reduced);
            assert_eq!(f.highlight, Some((4, 1.)));
            f.sample(at(650), reduced);
            assert_eq!(f.highlight.unwrap().1 < 1., !reduced);
            assert!(f.sample(at(899), reduced));
            assert!(!f.sample(at(900), reduced));
            assert!(f.highlight.is_none());
        }
    }
}
