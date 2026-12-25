//! Native input is bound to the current GPUI window. Neither backend opens
//! an evdev node, selects events on the root window or grabs a device.
use super::{Sample, native::physical};
use crate::display::{Display, Scale};
use gpui::{App, PlatformInput, Window};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use rustix::event::{PollFd, PollFlags, poll};
use std::{
    cell::Cell,
    os::{fd::BorrowedFd, unix::net::UnixStream},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

mod wayland;
mod x11;

#[derive(Clone, Copy)]
struct Analog {
    at: Instant,
    pressure: f32,
    x: f32,
    y: f32,
}
type AxisState = Arc<Mutex<Option<Analog>>>;

pub(crate) struct Input {
    worker: Option<JoinHandle<()>>,
    stop: UnixStream,
    wayland: bool,
    dpi: Cell<f32>,
    axis: AxisState,
}
impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(std::net::Shutdown::Both);
        if let Some(thread) = self.worker.take() {
            let _ = thread.join();
        }
    }
}

fn readable(fd: BorrowedFd<'_>, stop: &UnixStream) -> bool {
    let mut fds = [
        PollFd::from_borrowed_fd(fd, PollFlags::IN),
        PollFd::new(stop, PollFlags::IN),
    ];
    loop {
        match poll(&mut fds, None) {
            Ok(_) => {
                return fds[1].revents().is_empty() && fds[0].revents().contains(PollFlags::IN);
            }
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => return false,
        }
    }
}

pub(super) fn install(w: &Window, cx: &App, tx: async_channel::Sender<Sample>) -> bool {
    let (Ok(raw), Ok(display), Ok((stop, listener))) = (
        HasWindowHandle::window_handle(w),
        HasDisplayHandle::display_handle(w),
        UnixStream::pair(),
    ) else {
        return false;
    };
    let axis = AxisState::default();
    let thread = std::thread::Builder::new().name("videron-contacts".into());
    let wayland = matches!(raw.as_raw(), RawWindowHandle::Wayland(_));
    let worker = match (raw.as_raw(), display.as_raw()) {
        (RawWindowHandle::Xcb(x), RawDisplayHandle::Xcb(_)) => {
            let window = x.window.get();
            let state = axis.clone();
            thread.spawn(move || {
                let _ = x11::listen(window, tx, state, listener);
            })
        }
        (RawWindowHandle::Wayland(x), RawDisplayHandle::Wayland(d)) => {
            let surface = x.surface.as_ptr() as usize;
            let display = d.display.as_ptr() as usize;
            thread.spawn(move || {
                // SAFETY: ScaledWindow drops and joins this worker before
                // destroying the native surface/display. The guest queue
                // only compares surface IDs and does not own the connection.
                unsafe { wayland::listen(display, surface, tx, listener) }
            })
        }
        _ => return false,
    };
    let Ok(worker) = worker else {
        return false;
    };
    let scale = Display::window(w, cx);
    let dpi = Cell::new(physical(1., w.scale_factor(), scale.percent()));
    scale.contacts.replace(Some(Input {
        worker: Some(worker),
        stop,
        wayland,
        dpi,
        axis,
    }));
    true
}

pub(super) fn to_physical(mut s: Sample, w: &Window, cx: &App) -> Sample {
    let scale = Display::window(w, cx);
    if scale
        .contacts
        .borrow()
        .as_ref()
        .is_some_and(|input| input.wayland)
    {
        s.x = physical(s.x, w.scale_factor(), scale.percent());
        s.y = physical(s.y, w.scale_factor(), scale.percent());
    }
    s
}

thread_local! {static PRESSURE:Cell<Option<f32>>=const{Cell::new(None)};}
pub(super) fn pressure() -> Option<f32> {
    PRESSURE.get()
}
pub(crate) struct Guard(Option<f32>);
impl Drop for Guard {
    fn drop(&mut self) {
        PRESSURE.set(self.0);
    }
}

pub(crate) fn resize(scale: &Scale, dpi: f32) {
    if let Some(input) = scale.contacts.borrow().as_ref() {
        input.dpi.set(dpi);
    }
}

// X11 already emits the pointer stream to GPUI. Reuse it and associate only
// recent tablet samples from the same window, rather than drawing a second path.
pub(crate) fn annotate(scale: &Scale, event: &PlatformInput) -> Guard {
    let value = (|| {
        let at = match event {
            PlatformInput::MouseMove(e) if e.pressed_button == Some(gpui::MouseButton::Left) => {
                e.position
            }
            PlatformInput::MouseDown(e) if e.button == gpui::MouseButton::Left => e.position,
            _ => return None,
        };
        let source = scale.contacts.borrow();
        let input = source.as_ref()?;
        if input.wayland {
            return None;
        }
        let sample = (*input.axis.lock().ok()?)?;
        let dpi = input.dpi.get();
        let d = (sample.x - f32::from(at.x) * dpi)
            .abs()
            .max((sample.y - f32::from(at.y) * dpi).abs());
        (sample.at.elapsed() < Duration::from_millis(45) && d < 40. * dpi)
            .then_some(sample.pressure)
    })();
    Guard(PRESSURE.replace(value))
}
