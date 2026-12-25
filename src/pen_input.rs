//! GPUI pinch events work independently of the Windows direct contact path.
//! Only scope the pressure to dispatch, never to the next frame or window.
use crate::MapView;
use gpui::{Context, PinchEvent, TouchPhase, Window};
use std::cell::Cell;

mod gesture;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
mod native;
mod route;
#[cfg(windows)]
mod windows;
#[cfg(feature = "screenshots")]
pub(crate) use route::inject;
pub(crate) use route::{Bridge, abort, refresh_clip};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Pen,
    Touch,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}
#[derive(Clone, Copy, Debug)]
struct Sample {
    id: u32,
    x: f32,
    y: f32,
    kind: Kind,
    phase: Phase,
    pressure: Option<f32>,
}
#[derive(Clone, Copy, Debug)]
struct Clip {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}
impl Clip {
    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.left && y >= self.top && x < self.right && y < self.bottom
    }
}
thread_local! {
    static ACTIVE:Cell<Option<Sample>>=const{Cell::new(None)};
    static CLAIMED:Cell<bool>=const{Cell::new(false)};
}
pub(crate) fn pressure() -> Option<f32> {
    if let Some(sample) = ACTIVE.get() {
        return sample.pressure.filter(|_| sample.kind == Kind::Pen);
    }
    #[cfg(target_os = "linux")]
    return linux::pressure();
    #[cfg(not(target_os = "linux"))]
    None
}
pub(crate) fn touch() -> bool {
    ACTIVE.get().is_some_and(|s| s.kind == Kind::Touch)
}
pub(crate) fn contact() -> bool {
    ACTIVE.get().is_some()
}
pub(crate) fn claim() {
    if contact() {
        CLAIMED.set(true)
    }
}

pub(crate) fn pinch_scale(e: &PinchEvent) -> Option<f32> {
    match e.phase {
        TouchPhase::Started => Some(1.),
        TouchPhase::Moved if e.delta.is_finite() && e.delta > -1. => Some(1. + e.delta),
        _ => None,
    }
}
impl MapView {
    pub(super) fn map_pinch(&mut self, e: &PinchEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.drawing.editing() || !crate::session::user_activity(cx) {
            return;
        }
        if let Some(factor) = pinch_scale(e) {
            self.map_multitouch(e.position, e.position, factor, w, cx);
        }
    }
}
