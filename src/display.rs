//! Keep the OS's desktop coordinates intact. One logical UI pixel covers
//! (monitor DPI × preference) device pixels. GPUI lays out, draws and hit-tests
//! the whole window in those logical units, including custom canvases.
pub(super) mod placement;
mod platform;
mod window;
use crate::MapView;
use gpui::{App, Bounds, Context, Global, Pixels, Platform, Point, Size, Window};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use videron_map::profile::DisplayOptions;
use window::ScaledWindow;

pub(super) const MIN_WIDTH: f32 = 860.;
pub(super) const MIN_HEIGHT: f32 = 480.;
#[derive(Default)]
pub(super) struct Scale {
    #[cfg(target_os = "linux")]
    pub(super) contacts: RefCell<Option<crate::pen_input::linux::Input>>,
    #[cfg(target_os = "linux")]
    pub(super) picker: crate::import_ui::picker::WaylandPicker,
    options: Cell<DisplayOptions>,
    size: Cell<Size<Pixels>>,
    pub(super) dark: Cell<bool>,
}
#[derive(Default)]
struct State {
    options: Cell<DisplayOptions>,
    windows: RefCell<HashMap<gpui::WindowId, Weak<Scale>>>,
    motion: Cell<Option<(Instant, bool)>>,
    #[cfg(feature = "screenshots")]
    test_dark: Cell<Option<bool>>,
    #[cfg(feature = "screenshots")]
    test_motion: Cell<Option<bool>>,
}
impl State {
    fn open(&self, key: gpui::WindowId) -> Rc<Scale> {
        let scale = Rc::new(Scale::default());
        scale.options.set(self.options.get());
        let mut windows = self.windows.borrow_mut();
        windows.retain(|_, w| w.strong_count() > 0);
        windows.insert(key, Rc::downgrade(&scale));
        scale
    }
    fn motion_disabled(&self) -> bool {
        #[cfg(feature = "screenshots")]
        if let Some(reduced) = self.test_motion.get() {
            return reduced;
        }
        self.cached_motion(Instant::now(), crate::map_transition::system_reduced_motion)
    }
    fn cached_motion(&self, now: Instant, read: impl FnOnce() -> bool) -> bool {
        // Recheck the OS lazily. Several surfaces may draw in the same frame.
        if let Some((at, value)) = self.motion.get()
            && now.saturating_duration_since(at) < Duration::from_millis(500)
        {
            return value;
        }
        let value = read();
        self.motion.set(Some((now, value)));
        value
    }
}
impl Scale {
    fn limit(&self) -> u16 {
        let s = self.size.get();
        let max = (s.width.as_f32() / MIN_WIDTH).min(s.height.as_f32() / MIN_HEIGHT);
        ((max * 10.).floor() as u16)
            .saturating_mul(10)
            .clamp(100, DisplayOptions::MAX)
    }
    pub(super) fn percent(&self) -> u16 {
        self.options.get().percent.min(self.limit())
    }
    fn factor(&self) -> f32 {
        self.percent() as f32 / 100.
    }
}
#[derive(Clone, Default)]
pub(super) struct Display(Rc<State>);
impl Global for Display {}

impl Display {
    pub fn platform(&self, native: Rc<dyn Platform>) -> Rc<dyn Platform> {
        platform::wrap(native, self.0.clone())
    }
    pub(super) fn system_reduced_motion(cx: &App) -> bool {
        cx.reduce_motion() || cx.global::<Self>().0.motion_disabled()
    }
    pub fn options(cx: &App) -> DisplayOptions {
        cx.global::<Self>().0.options.get()
    }
    pub fn window(w: &Window, cx: &App) -> Rc<Scale> {
        cx.global::<Self>().0.windows.borrow()[&w.window_handle().window_id()]
            .upgrade()
            .expect("active GPUI window")
    }
    pub fn install(options: DisplayOptions, w: &mut Window, cx: &mut App) {
        cx.global::<Self>().0.options.set(options);
        let scale = Self::window(w, cx);
        let old = scale.percent();
        scale.options.set(options);
        if old != scale.percent() {
            w.bounds_changed(cx);
            w.invalidate_character_coordinates();
        }
    }
    pub fn system_dark(w: &Window, cx: &App) -> bool {
        #[cfg(feature = "screenshots")]
        if let Some(test) = cx.global::<Self>().0.test_dark.get() {
            return test;
        }
        let _ = cx;
        matches!(
            w.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        )
    }
    #[cfg(feature = "screenshots")]
    pub fn simulate_native_motion(cx: &App, reduced: Option<bool>) {
        cx.global::<Self>().0.test_motion.set(reduced);
    }
    #[cfg(feature = "screenshots")]
    pub fn simulate_theme(cx: &App, dark: Option<bool>) {
        cx.global::<Self>().0.test_dark.set(dark);
    }
}

// IME callbacks are in unzoomed native window units in both directions.
pub(crate) fn ime_bounds(rect: Bounds<Pixels>, w: &Window, cx: &App) -> Bounds<Pixels> {
    let z = Display::window(w, cx).factor();
    rect.map(|n| n * z)
}
pub(crate) fn ime_point(pt: Point<Pixels>, w: &Window, cx: &App) -> Point<Pixels> {
    pt / Display::window(w, cx).factor()
}
/// Duration of a jump from global search. Local search owns a persistent
/// selection and must not inherit the global destination's fade.
pub(crate) const SEARCH_HOLD: std::time::Duration = std::time::Duration::from_millis(2200);
pub(crate) const SEARCH_FADE: std::time::Duration = std::time::Duration::from_millis(240);

pub(crate) fn search_opacity(elapsed: std::time::Duration, reduced: bool) -> f32 {
    let left = SEARCH_HOLD.saturating_sub(elapsed);
    if left.is_zero() {
        0.
    } else if reduced || left >= SEARCH_FADE {
        1.
    } else {
        left.as_secs_f32() / SEARCH_FADE.as_secs_f32()
    }
}

pub(crate) fn reduced_motion(cx: &App) -> bool {
    Display::options(cx).reduce_motion || Display::system_reduced_motion(cx)
}
impl MapView {
    pub(super) fn reduced_motion(&self, cx: &App) -> bool {
        cx.reduce_motion()
            || Display::options(cx).reduce_motion
            || (self.transition.elapsed.is_none() && cx.global::<Display>().0.motion_disabled())
    }
    pub(super) fn update_other_windows(&self, cx: &mut Context<Self>) {
        let current = cx.entity_id();
        let dark = self.dark;
        cx.defer(move |cx| {
            for window in cx
                .windows()
                .into_iter()
                .filter_map(|h| h.downcast::<Self>())
            {
                let _ = window.update(cx, |v, w, cx| {
                    if cx.entity_id() != current {
                        v.dark = dark;
                        Display::install(Display::options(cx), w, cx);
                    }
                    w.refresh();
                    cx.notify();
                });
            }
        });
    }
    pub(super) fn adjust_display(
        &mut self,
        options: DisplayOptions,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if options == Display::options(cx) {
            return;
        }
        if let Some(p) = &self.library.profile
            && let Err(e) = p.save_display(options)
        {
            self.io.error = Some(e);
            cx.notify();
            return;
        }
        self.io.error = None;
        Display::install(options, w, cx);
        self.update_other_windows(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, size};
    #[test]
    fn system_motion_refreshes_without_overwriting_the_user_preference() {
        let state = State::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(!state.cached_motion(start, || false));
        assert!(!state.cached_motion(at(499), || panic!("duplicate OS query")));
        assert!(state.cached_motion(at(500), || true));
        assert!(!state.options.get().reduce_motion);
        state.options.set(DisplayOptions {
            reduce_motion: true,
            ..Default::default()
        });
        assert!(!state.cached_motion(at(1000), || false));
        assert!(state.options.get().reduce_motion);
    }
    #[test]
    fn small_windows_recover_the_requested_zoom_when_enlarged() {
        let s = Scale::default();
        s.options.set(DisplayOptions {
            percent: 150,
            ..Default::default()
        });
        for (x, y, expected) in [
            (1600., 1000., 150),
            (1220., 840., 140),
            (900., 480., 100),
            (0., 0., 100),
            (1600., 1000., 150),
        ] {
            s.size.set(size(px(x), px(y)));
            assert_eq!(s.percent(), expected);
        }
    }
}

#[::core::prelude::v1::test]
fn global_search_only_fades_during_the_final_240ms_unless_motion_is_reduced() {
    use std::time::Duration as D;
    for ms in [0, 100, 1960] {
        assert_eq!(search_opacity(D::from_millis(ms), false), 1.);
    }
    assert_eq!(search_opacity(D::from_millis(2080), false), 0.5);
    assert_eq!(search_opacity(D::from_millis(2199), true), 1.);
    for reduced in [true, false] {
        assert_eq!(search_opacity(D::from_millis(2200), reduced), 0.);
        assert_eq!(search_opacity(D::from_secs(3), reduced), 0.);
    }
}
