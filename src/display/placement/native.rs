//! GPUI already consumes WM_DPICHANGED and Windows' suggested rectangle.
//! Only correct an unreachable frame after display topology has settled.
use gpui::{App, PlatformDisplay, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, rc::Rc, time::Duration};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::WindowsAndMessaging::*,
};

pub(super) fn hwnd(w: &Window) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(w).ok()?.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

fn restore_maximized(command: u32, flags: u32) -> bool {
    command == SW_SHOWMAXIMIZED as u32
        || (command == SW_SHOWMINIMIZED as u32 && flags & WPF_RESTORETOMAXIMIZED != 0)
}

pub(super) fn state(w: &Window, cx: &App) -> Option<(Rc<dyn PlatformDisplay>, bool)> {
    let handle = hwnd(w)?;
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: GPUI owns this window on the current thread. MonitorFromWindow
    // uses the restored position even when the window is minimized.
    let monitor = unsafe {
        if GetWindowPlacement(handle, &mut placement) == 0 {
            return None;
        }
        MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST)
    };
    let screen = cx
        .displays()
        .into_iter()
        .find(|d| u64::from(d.id()) == monitor as u64)?;
    Some((
        screen,
        restore_maximized(placement.showCmd, placement.flags),
    ))
}

fn rescue(frame: RECT, work: RECT) -> Option<RECT> {
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let (available_w, available_h) = (work.right - work.left, work.bottom - work.top);
    if width <= 0 || height <= 0 || available_w <= 0 || available_h <= 0 {
        return None;
    }
    // A window may deliberately straddle monitors. Leave it alone if its
    // title is reachable and the window fits the available screen.
    let visible = frame.right.min(work.right) - frame.left.max(work.left);
    if visible >= width.min(120)
        && frame.top >= work.top - 8
        && frame.top + 32 <= work.bottom
        && width <= available_w + 16
        && height <= available_h + 16
    {
        return None;
    }
    let (width, height) = (width.min(available_w), height.min(available_h));
    let left = frame.left.clamp(work.left, work.right - width);
    let top = frame.top.clamp(work.top, work.bottom - height);
    Some(RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    })
}

fn recover(handle: HWND) {
    // SAFETY: called synchronously on the window thread, outside GPUI borrows
    // since SetWindowPos can immediately dispatch WM_SIZE and WM_MOVE.
    unsafe {
        if IsWindowVisible(handle) == 0 || IsIconic(handle) != 0 || IsZoomed(handle) != 0 {
            return;
        }
        let mut frame = RECT::default();
        let monitor = MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetWindowRect(handle, &mut frame) == 0 || GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        if let Some(r) = rescue(frame, info.rcWork) {
            SetWindowPos(
                handle,
                std::ptr::null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            );
        }
    }
}

pub(crate) fn observe(cx: &mut App) {
    let pending = Rc::new(Cell::new(false));
    cx.observe_displays(move |_, cx| {
        if pending.replace(true) {
            return;
        }
        let pending = pending.clone();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            pending.set(false);
            for handle in cx.update(|cx| cx.windows()) {
                let Some(window) = handle.downcast::<crate::MapView>() else {
                    continue;
                };
                if let Ok(Some(hwnd)) =
                    window.update(cx, |_, w, _| if w.is_fullscreen() { None } else { hwnd(w) })
                {
                    recover(hwnd)
                }
            }
        })
        .detach();
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disappearing_monitor_recovers_title_without_stealing_a_spanning_window() {
        let work = RECT {
            left: -1600,
            top: 48,
            right: 0,
            bottom: 900,
        };
        let off = RECT {
            left: 400,
            top: -900,
            right: 2100,
            bottom: 260,
        };
        let fixed = rescue(off, work).unwrap();
        assert_eq!(
            (fixed.left, fixed.top, fixed.right, fixed.bottom),
            (-1600, 48, 0, 900)
        );
        assert!(rescue(fixed, work).is_none());
        let spanning = RECT {
            left: -800,
            top: 133,
            right: 250,
            bottom: 810,
        };
        assert!(rescue(spanning, work).is_none());
        let hidden = RECT {
            top: -400,
            ..spanning
        };
        assert_eq!(rescue(hidden, work).unwrap().top, 48);
    }
    #[test]
    fn restore_maximized_after_minimize_but_never_restore_minimized() {
        assert!(restore_maximized(SW_SHOWMAXIMIZED as u32, 0));
        assert!(restore_maximized(
            SW_SHOWMINIMIZED as u32,
            WPF_RESTORETOMAXIMIZED
        ));
        assert!(!restore_maximized(SW_SHOWMINIMIZED as u32, 0));
        assert!(!restore_maximized(
            SW_SHOWNORMAL as u32,
            WPF_RESTORETOMAXIMIZED
        ));
    }
}

// Native GPUI applies the initial WINDOWPLACEMENT on activation. The hidden
// integration harness must not activate a window on the developer's desktop.
// Apply its requested client bounds with SW_HIDE, exercising real Win32
// positions, DPI and non-client dimensions without stealing keyboard focus.
#[cfg(feature = "screenshots")]
pub(crate) fn apply_hidden(
    h: gpui::WindowHandle<crate::MapView>,
    cx: &mut gpui::AsyncApp,
    bounds: gpui::WindowBounds,
) {
    let (handle, dpi_scale) = h
        .update(cx, |v, w, _| {
            (
                hwnd(w).unwrap(),
                w.scale_factor() / (v.display.percent() as f32 / 100.),
            )
        })
        .unwrap();
    let mut p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let rect = bounds.get_bounds();
    let to_device = |v: gpui::Pixels| (v.as_f32() * dpi_scale).round() as i32;
    unsafe {
        let mut frame = RECT::default();
        let mut client = RECT::default();
        assert_eq!(IsWindowVisible(handle), 0);
        assert_ne!(GetWindowPlacement(handle, &mut p), 0);
        assert_ne!(GetWindowRect(handle, &mut frame), 0);
        assert_ne!(GetClientRect(handle, &mut client), 0);
        let x = frame.right - frame.left - client.right;
        let y = frame.bottom - frame.top - client.bottom;
        let left = to_device(rect.left()) - x / 2;
        let top = to_device(rect.top()) - y / 2;
        p.rcNormalPosition = RECT {
            left,
            top,
            right: left + to_device(rect.size.width) + x,
            bottom: top + to_device(rect.size.height) + y,
        };
        p.showCmd = SW_HIDE as u32;
        assert_ne!(SetWindowPlacement(handle, &p), 0);
    }
}
