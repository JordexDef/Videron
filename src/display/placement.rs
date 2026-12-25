//! Desktop coordinates never include Videron's UI zoom or the map camera.
//! On Windows, GPUI converts WINDOWPLACEMENT.rcNormalPosition to client
//! bounds in workspace units. A top or left taskbar shifts the *screen*
//! origin, but not the origin used by Get/SetWindowPlacement.
use super::{MIN_HEIGHT, MIN_WIDTH};
use gpui::{
    App, Bounds, DisplayId, Pixels, PlatformDisplay, Window, WindowBounds, WindowOptions, point,
    px, size,
};
use videron_map::profile::{WindowFile, WindowPosition};

#[cfg(windows)]
mod native;

struct Screen {
    id: DisplayId,
    uuid: Option<String>,
    work: Bounds<Pixels>,
}

impl Screen {
    fn new(display: &dyn PlatformDisplay) -> Self {
        let visible = display.visible_bounds();
        let origin = if cfg!(windows) {
            display.bounds().origin
        } else {
            visible.origin
        };
        Self {
            id: display.id(),
            uuid: display.uuid().ok().map(|u| u.to_string()),
            work: Bounds::new(origin, visible.size),
        }
    }

    fn capture(&self, rect: Bounds<Pixels>, maximized: bool) -> WindowPosition {
        let offset = rect.origin - self.work.origin;
        WindowPosition {
            display: self.uuid.clone(),
            x: offset.x.as_f32(),
            y: offset.y.as_f32(),
            width: rect.size.width.as_f32(),
            height: rect.size.height.as_f32(),
            maximized,
        }
    }

    fn place(&self, record: Option<&WindowPosition>, options: &mut WindowOptions) {
        let previous = record.filter(|s| s.valid());
        // GPUI's Windows frame is centred around its reported client bounds.
        // Leave the non-client area inside the work area on a small display.
        let (dx, dy) = if cfg!(windows) { (8., 20.) } else { (0., 14.) };
        let axis = |span: Pixels, requested: f32, min: f32, inset: f32, offset: Option<f32>| {
            let outer = span.as_f32().max(1.);
            let frame = inset.min((outer - 1.) / 2.);
            let available = (outer - 2. * frame).max(1.);
            let minimum = min.min(available);
            let extent = requested.clamp(minimum, available);
            let room = outer - extent;
            let position = offset
                .unwrap_or(room / 2.)
                .clamp(frame, (room - frame).max(frame));
            (px(position), px(extent), px(minimum))
        };
        let same = previous.filter(|state| state.display == self.uuid);
        let (x, width, min_w) = axis(
            self.work.size.width,
            previous.map_or(1340., |s| s.width),
            MIN_WIDTH,
            dx,
            same.map(|s| s.x),
        );
        let (y, height, min_h) = axis(
            self.work.size.height,
            previous.map_or(860., |s| s.height),
            MIN_HEIGHT,
            dy,
            same.map(|s| s.y),
        );
        let rect = Bounds::new(self.work.origin + point(x, y), size(width, height));
        options.display_id = Some(self.id);
        options.window_min_size = Some(size(min_w, min_h));
        options.window_bounds = Some(if previous.is_some_and(|s| s.maximized) {
            WindowBounds::Maximized(rect)
        } else {
            WindowBounds::Windowed(rect)
        });
    }
}

fn choose<'a>(
    screens: &'a [Screen],
    primary: Option<DisplayId>,
    saved: Option<&WindowPosition>,
) -> Option<&'a Screen> {
    let desired = saved.filter(|p| p.valid()).and_then(|p| p.display.as_ref());
    desired
        .and_then(|id| screens.iter().find(|s| s.uuid.as_ref() == Some(id)))
        .or_else(|| screens.iter().find(|s| Some(s.id) == primary))
        .or_else(|| screens.first())
}

pub(crate) fn prepare(smoke: bool, options: &mut WindowOptions, cx: &App) -> Option<WindowFile> {
    let file = if smoke {
        // Only explicit restart fixtures may opt in. Benchmarks and other
        // smoke tests always keep their fixed, profile-independent viewport.
        #[cfg(all(feature = "screenshots", windows))]
        if std::env::args().any(|a| {
            a.starts_with("--library-check=placement-") || a.starts_with("--library-check=exit-")
        }) {
            let root = std::path::PathBuf::from(std::env::var_os("VIDERON_LIBRARY_FIXTURE")?);
            assert!(root.file_name()?.to_str()?.starts_with("vd-library-test-"));
            WindowFile::open(&root)
        } else {
            return None;
        }
        #[cfg(not(all(feature = "screenshots", windows)))]
        return None;
    } else {
        WindowFile::local()
    };
    let saved = file.as_ref().and_then(|f| f.previous.as_ref());
    let screens: Vec<_> = cx.displays().iter().map(|d| Screen::new(&**d)).collect();
    if let Some(screen) = choose(&screens, cx.primary_display().map(|d| d.id()), saved) {
        screen.place(saved, options);
    }
    file
}

// Revision windows open on their source display and never modify window.json.
pub(crate) fn secondary(w: &Window, cx: &App, options: &mut WindowOptions) {
    if let Some(display) = w.display(cx) {
        let screen = Screen::new(display.as_ref());
        let mut state = screen.capture(w.window_bounds().get_bounds(), false);
        state.x += 26.;
        state.y += 26.;
        screen.place(Some(&state), options);
    }
}

// A maximized Unix window may report the monitor as its restore
// rectangle. Keep the last normal one, or compute the same fitted
// rectangle we would use on a first launch. A hidden surface may be
// minimized or completely obscured. Neither should overwrite the file.
#[cfg(any(not(windows), test))]
fn unix_position(
    screen: &Screen,
    previous: Option<&WindowPosition>,
    bounds: WindowBounds,
    visible: bool,
) -> Option<WindowPosition> {
    if !visible {
        return None;
    }
    let position = match bounds {
        WindowBounds::Fullscreen(_) => return None,
        WindowBounds::Windowed(rect) => screen.capture(rect, false),
        WindowBounds::Maximized(_) => {
            let mut options = WindowOptions::default();
            screen.place(previous, &mut options);
            screen.capture(options.window_bounds?.get_bounds(), true)
        }
    };
    position.valid().then_some(position)
}

#[cfg(not(windows))]
fn current(w: &Window, cx: &App, previous: Option<&WindowPosition>) -> Option<WindowPosition> {
    unix_position(
        &Screen::new(w.display(cx)?.as_ref()),
        previous,
        w.window_bounds(),
        w.is_visible(),
    )
}

#[cfg(windows)]
fn current(w: &Window, cx: &App, _previous: Option<&WindowPosition>) -> Option<WindowPosition> {
    let bounds = w.window_bounds();
    if matches!(bounds, WindowBounds::Fullscreen(_)) {
        return None;
    }
    let (screen, maximized) = native::state(w, cx)?;
    let position = Screen::new(screen.as_ref()).capture(bounds.get_bounds(), maximized);
    position.valid().then_some(position)
}

impl crate::MapView {
    pub(crate) fn remember_window(&mut self, w: &Window, cx: &App) {
        if let Some(file) = self.window_file.take()
            && let Some(state) = current(w, cx, file.previous.as_ref())
        {
            // A preference failure must not block a completed document save.
            let _ = file.save(&state);
        }
    }
}

#[cfg(all(feature = "screenshots", windows))]
pub(crate) use native::apply_hidden;
#[cfg(windows)]
pub(crate) use native::observe;
#[cfg(all(feature = "screenshots", windows))]
pub(crate) fn snapshot(w: &Window, cx: &App) -> Option<WindowPosition> {
    current(w, cx, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(id: u64, x: f32, y: f32, width: f32, height: f32, dpi: f32) -> Screen {
        Screen {
            id: DisplayId::new(id),
            uuid: Some(format!("screen-{id}")),
            work: Bounds::new(
                point(px(x / dpi), px(y / dpi)),
                size(px(width / dpi), px(height / dpi)),
            ),
        }
    }
    fn restored(screen: &Screen, state: &WindowPosition) -> Bounds<Pixels> {
        let mut options = WindowOptions::default();
        screen.place(Some(state), &mut options);
        assert_eq!(options.display_id, Some(screen.id));
        let win = options.window_bounds.unwrap();
        assert_eq!(
            matches!(win, WindowBounds::Maximized(_)),
            state.maximized && state.valid()
        );
        win.get_bounds()
    }
    #[test]
    fn left_display_moves_above_primary_and_changes_dpi_without_zoom_drift() {
        let a = screen(1, 0., 0., 1920., 1040., 1.);
        let b = screen(2, -2560., -180., 2560., 1400., 1.25);
        let logical_size = size(px(1080.), px(632.));
        let offset = point(px(100.), px(80.));
        let mut saved = b.capture(Bounds::new(b.work.origin + offset, logical_size), true);
        let screens = [a, screen(2, 0., -2160., 3840., 2100., 2.)];
        let selected = choose(&screens, Some(screens[0].id), Some(&saved)).unwrap();
        assert_eq!(selected.id, b.id);
        for dpi in [2., 1.5, 1.25, 1., 1.75, 2.] {
            let b = screen(2, 0., -2160., 3840., 2100., dpi);
            let restored = restored(&b, &saved);
            assert_eq!(restored.size, logical_size);
            assert_eq!(restored.origin, b.work.origin + offset);
            assert_eq!(
                (restored.size.width.as_f32() * dpi).round(),
                (1080. * dpi).round()
            );
            saved = b.capture(restored, true);
        }
    }
    #[test]
    fn unix_hidden_fullscreen_and_first_maximize_keep_restore_rectangle() {
        let d = screen(4, 1920., 0., 2048., 1152., 1.);
        let normal = Bounds::new(point(px(2120.), px(90.)), size(px(1200.), px(760.)));
        let old = unix_position(&d, None, WindowBounds::Windowed(normal), true).unwrap();
        assert_eq!(restored(&d, &old), normal);
        let full = WindowBounds::Fullscreen(d.work);
        let maximized = WindowBounds::Maximized(d.work);
        assert!(unix_position(&d, Some(&old), full, true).is_none());
        assert!(unix_position(&d, Some(&old), maximized, false).is_none());
        assert!(unix_position(&d, None, WindowBounds::Windowed(d.work), false).is_none());
        let again = unix_position(&d, Some(&old), maximized, true).unwrap();
        assert!(again.maximized);
        assert_eq!(restored(&d, &again), normal);
        let first = unix_position(&d, None, maximized, true).unwrap();
        assert!(first.maximized);
        assert_eq!(first.width, 1340.);
        assert_eq!(first.height, 860.);
        assert_eq!(restored(&d, &first).center(), d.work.center());
        let small = screen(1, 0., 0., 960., 540., 1.);
        let moved = unix_position(
            &small,
            Some(&again),
            WindowBounds::Maximized(small.work),
            true,
        )
        .unwrap();
        assert!(moved.maximized && moved.width <= 960. && moved.height <= 540.);
        assert_eq!(restored(&small, &moved).center(), small.work.center());
    }
    #[test]
    fn absent_display_centres_the_restore_rect_on_primary_and_keeps_maximized() {
        let b = screen(2, -2600., 0., 2600., 1600., 1.);
        let saved = b.capture(
            Bounds::new(point(px(-2500.), px(800.)), size(px(1040.), px(690.))),
            true,
        );
        let primary = screen(1, 0., 0., 1920., 1040., 1.);
        let id = primary.id;
        let screens = [screen(3, 1920., 0., 1900., 1200., 1.), primary];
        let d = choose(&screens, Some(id), Some(&saved)).unwrap();
        assert_eq!(d.id, id);
        assert_eq!(restored(d, &saved).center(), d.work.center());
        assert!(choose(&[], Some(id), Some(&saved)).is_none());
    }
    #[test]
    fn clamped_to_work_area_even_below_normal_minimum_and_for_corrupted_positions() {
        for d in [
            screen(1, 0., 0., 1024., 750., 1.5),
            screen(2, 1200., -1080., 1920., 1016., 1.),
        ] {
            for x in [-131073., -130000., 0., f32::NAN, 131071.] {
                let mut saved = d.capture(d.work, false);
                saved.x = x;
                saved.y = 9000.;
                saved.width = 2200.;
                let result = restored(&d, &saved);
                assert!(result.left() >= d.work.left() && result.top() >= d.work.top());
                assert!(result.right() <= d.work.right() && result.bottom() <= d.work.bottom());
                assert_eq!(restored(&d, &d.capture(result, false)), result);
            }
        }
    }
}
