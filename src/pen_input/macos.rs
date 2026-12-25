//! Local NSWindow monitor. The callback and teardown both run on AppKit's UI thread.
use super::{Clip, Kind, Phase, Sample, native::normalized};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::NonNull,
    rc::Rc,
};

type Callback = extern "C" fn(*mut c_void, u32, u8, bool, f32, f32, f32) -> bool;
unsafe extern "C" {
    fn vd_contact_install(view: *mut c_void, state: *mut c_void, callback: Callback)
    -> *mut c_void;
    fn vd_contact_remove(token: *mut c_void);
}
struct State {
    tx: async_channel::Sender<Sample>,
    clip: Rc<Cell<Option<Clip>>>,
    active: RefCell<Vec<u32>>,
}
pub(super) struct Native {
    token: NonNull<c_void>,
    _state: Box<State>,
}
impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY: the retained monitor is removed before the callback state drops.
        unsafe { vd_contact_remove(self.token.as_ptr()) };
    }
}
extern "C" fn event(
    state: *mut c_void,
    id: u32,
    phase: u8,
    pen: bool,
    x: f32,
    y: f32,
    pressure: f32,
) -> bool {
    // SAFETY: the retained local monitor borrows this stable box for its lifetime.
    let state = unsafe { &*(state.cast::<State>()) };
    let phase = match phase {
        0 => Phase::Down,
        1 => Phase::Move,
        2 => Phase::Up,
        _ => Phase::Cancel,
    };
    let Ok(mut active) = state.active.try_borrow_mut() else {
        return false;
    };
    if phase == Phase::Down {
        if !state.clip.get().is_some_and(|c| c.contains(x, y)) || active.contains(&id) {
            return false;
        }
        active.push(id);
    } else if !active.contains(&id) {
        return false;
    }
    if matches!(phase, Phase::Up | Phase::Cancel) {
        active.retain(|i| *i != id);
    }
    state
        .tx
        .try_send(Sample {
            id,
            phase,
            x,
            y,
            kind: if pen { Kind::Pen } else { Kind::Touch },
            pressure: if pen {
                normalized(pressure.into(), 0., 1.)
            } else {
                None
            },
        })
        .is_ok()
}
pub(super) fn install(
    w: &gpui::Window,
    tx: async_channel::Sender<Sample>,
    clip: Rc<Cell<Option<Clip>>>,
) -> Option<Native> {
    let RawWindowHandle::AppKit(raw) = HasWindowHandle::window_handle(w).ok()?.as_raw() else {
        return None;
    };
    let mut state = Box::new(State {
        clip,
        tx,
        active: Default::default(),
    });
    // SAFETY: GPUI exposes an active NSView on the main thread. The monitor
    // uses a weak view reference and is retained only by this bridge.
    let token = NonNull::new(unsafe {
        vd_contact_install(
            raw.ns_view.as_ptr(),
            std::ptr::from_mut(&mut *state).cast(),
            event,
        )
    })?;
    Some(Native {
        token,
        _state: state,
    })
}
