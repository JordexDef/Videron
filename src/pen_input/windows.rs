//! Windows implicitly captures the contact on WM_POINTERDOWN. Own the
//! entire down/update/up sequence if it started on a drawing surface.
//! Returning zero on that path avoids a second, promoted mouse stroke.
//! Leave ordinary mouse input, touchpad gestures and other controls to GPUI.
use super::{Clip, Kind, Phase, Sample};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Input::Pointer::{
            GetPointerInfo, GetPointerPenInfo, GetPointerPenInfoHistory, POINTER_FLAG_CANCELED,
            POINTER_FLAG_INCONTACT, POINTER_FLAG_SECONDBUTTON, POINTER_INFO, POINTER_PEN_INFO,
        },
        Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            PEN_MASK_PRESSURE, PT_PEN, PT_TOUCH, WM_ACTIVATEAPP, WM_CANCELMODE, WM_CAPTURECHANGED,
            WM_KILLFOCUS, WM_NCDESTROY, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERLEAVE,
            WM_POINTERUP, WM_POINTERUPDATE,
        },
    },
};

const SUBCLASS: usize = 1;
const MAX_HISTORY: usize = 64;

pub(super) fn install(
    w: &gpui::Window,
    tx: async_channel::Sender<Sample>,
    clip: Rc<Cell<Option<Clip>>>,
) -> bool {
    let Ok(handle) = HasWindowHandle::window_handle(w) else {
        return false;
    };
    let RawWindowHandle::Win32(win) = handle.as_raw() else {
        return false;
    };
    let hwnd = win.hwnd.get() as HWND;
    attach(
        hwnd,
        Rc::new(Bridge {
            tx,
            clip,
            active: RefCell::new(Vec::new()),
        }),
    )
}

fn attach(hwnd: HWND, bridge: Rc<Bridge>) -> bool {
    let mut existing = 0;
    // SAFETY: GPUI owns a live HWND on this thread. Don't replace the
    // reference data on a second call and leak the original owner.
    if unsafe { GetWindowSubclass(hwnd, Some(receive), SUBCLASS, &mut existing) } != 0 {
        return false;
    }
    let raw = Rc::into_raw(bridge);
    // SAFETY: the subclass runs on the installing thread. It owns this
    // reference until WM_NCDESTROY, unless installation itself fails.
    if unsafe { SetWindowSubclass(hwnd, Some(receive), SUBCLASS, raw as usize) } == 0 {
        unsafe { drop(Rc::from_raw(raw)) };
        return false;
    }
    true
}

struct Bridge {
    tx: async_channel::Sender<Sample>,
    clip: Rc<Cell<Option<Clip>>>,
    active: RefCell<Vec<Sample>>,
}

unsafe extern "system" fn receive(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let raw = data as *const Bridge;
    match msg {
        WM_NCDESTROY => {
            // SAFETY: this is the final callback for the window. Unregister
            // before releasing the reference, even if a wakeup re-enters.
            unsafe { RemoveWindowSubclass(hwnd, Some(receive), id) };
            let bridge = unsafe { Rc::from_raw(raw) };
            bridge.cancel_all();
        }
        WM_POINTERDOWN
        | WM_POINTERUPDATE
        | WM_POINTERUP
        | WM_POINTERCAPTURECHANGED
        | WM_POINTERLEAVE
        | WM_CANCELMODE
        | WM_CAPTURECHANGED
        | WM_KILLFOCUS
        | WM_ACTIVATEAPP => {
            // SAFETY: take a short-lived second reference before calling
            // Win32 or waking the receiver. Window messages can be reentrant.
            let bridge = unsafe {
                Rc::increment_strong_count(raw);
                Rc::from_raw(raw)
            };
            match msg {
                WM_CANCELMODE | WM_CAPTURECHANGED | WM_KILLFOCUS => bridge.cancel_all(),
                WM_ACTIVATEAPP => {
                    if wp == 0 {
                        bridge.cancel_all()
                    }
                }
                _ if bridge.pointer(hwnd, msg, (wp & 0xffff) as u32) => return 0,
                _ => {}
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

fn pressure(pen: &POINTER_PEN_INFO) -> Option<f32> {
    (pen.penMask & PEN_MASK_PRESSURE != 0).then(|| pen.pressure.min(1024) as f32 / 1024.)
}

fn sample(
    info: &POINTER_INFO,
    offset: POINT,
    phase: Phase,
    pressure: Option<f32>,
) -> Option<Sample> {
    let kind = match info.pointerType {
        PT_PEN => Kind::Pen,
        PT_TOUCH => Kind::Touch,
        _ => return None,
    };
    Some(Sample {
        id: info.pointerId,
        x: info.ptPixelLocation.x as f32 + offset.x as f32,
        y: info.ptPixelLocation.y as f32 + offset.y as f32,
        kind,
        phase,
        pressure,
    })
}

impl Bridge {
    fn active(&self, id: u32) -> Option<Sample> {
        self.active.borrow().iter().find(|s| s.id == id).copied()
    }

    fn send(&self, s: Sample) {
        {
            let mut active = self.active.borrow_mut();
            if s.phase == Phase::Down {
                active.push(s);
            } else if let Some(i) = active.iter().position(|a| a.id == s.id) {
                if s.phase == Phase::Move {
                    active[i] = s;
                } else {
                    active.swap_remove(i);
                }
            } else {
                return;
            }
        }
        // Keep memory bounded through a stalled UI, but always deliver
        // down, up and cancellation so a stroke cannot get stuck.
        if s.phase != Phase::Move || self.tx.len() < 1024 {
            let _ = self.tx.try_send(s);
        }
    }

    fn cancel_all(&self) {
        let active = self.active.take();
        for s in active {
            let _ = self.tx.try_send(Sample {
                phase: Phase::Cancel,
                ..s
            });
        }
    }

    fn accepts(&self, contact: Sample, flags: u32) -> bool {
        flags & POINTER_FLAG_SECONDBUTTON == 0
            && self
                .clip
                .get()
                .is_some_and(|c| c.contains(contact.x, contact.y))
            && !self.tx.is_closed()
    }

    fn pointer(&self, hwnd: HWND, msg: u32, id: u32) -> bool {
        let prev = self.active(id);
        if msg != WM_POINTERDOWN && prev.is_none() {
            return false;
        }
        let cancel = || {
            if let Some(s) = prev {
                self.send(Sample {
                    phase: Phase::Cancel,
                    ..s
                });
            }
            prev.is_some()
        };
        if msg == WM_POINTERCAPTURECHANGED {
            return cancel();
        }
        let mut info = POINTER_INFO::default();
        let mut offset = POINT::default();
        // SAFETY: query this pointer synchronously inside its window
        // message. One translation also covers the coalesced pen samples.
        if unsafe { GetPointerInfo(id, &mut info) } == 0
            || info.pointerFlags & POINTER_FLAG_CANCELED != 0
            || unsafe { ScreenToClient(hwnd, &mut offset) } == 0
        {
            return cancel();
        }
        let phase = match msg {
            WM_POINTERDOWN => Phase::Down,
            WM_POINTERUP => Phase::Up,
            _ if info.pointerFlags & POINTER_FLAG_INCONTACT == 0 => return cancel(),
            WM_POINTERLEAVE => return true,
            _ => Phase::Move,
        };
        let Some(mut contact) = sample(&info, offset, phase, None) else {
            return cancel();
        };
        if phase == Phase::Down {
            cancel(); // Windows can recycle an ID after a lost release.
            if !self.accepts(contact, info.pointerFlags) {
                return false;
            }
        }
        if contact.kind == Kind::Pen {
            if phase == Phase::Move && info.historyCount > 1 && self.history(id, offset) {
                return true;
            }
            let mut pen = POINTER_PEN_INFO::default();
            if unsafe { GetPointerPenInfo(id, &mut pen) } != 0 {
                contact.pressure = pressure(&pen);
            }
            if phase == Phase::Up && contact.pressure.is_none() {
                contact.pressure = prev.and_then(|s| s.pressure);
            }
        }
        self.send(contact);
        true
    }

    fn history(&self, id: u32, offset: POINT) -> bool {
        let mut pen = [POINTER_PEN_INFO::default(); MAX_HISTORY];
        let mut count = pen.len() as u32;
        // SAFETY: count is the actual buffer capacity on entry. On return
        // it can exceed capacity. Newest samples come first, including the
        // current point, which must not be sent twice.
        if unsafe { GetPointerPenInfoHistory(id, &mut count, pen.as_mut_ptr()) } == 0 {
            return false;
        }
        self.emit_history(id, offset, &pen[..(count as usize).min(pen.len())])
    }

    fn emit_history(&self, id: u32, offset: POINT, pen: &[POINTER_PEN_INFO]) -> bool {
        let mut sent = false;
        for packet in pen.iter().rev() {
            let info = &packet.pointerInfo;
            if info.pointerId != id || info.pointerFlags & POINTER_FLAG_INCONTACT == 0 {
                continue;
            }
            if let Some(s) = sample(info, offset, Phase::Move, pressure(packet)) {
                self.send(s);
                sent = true;
            }
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE, PT_MOUSE, PT_TOUCHPAD, SendMessageW,
        },
        w,
    };

    fn bridge() -> (Rc<Bridge>, async_channel::Receiver<Sample>) {
        let (tx, rx) = async_channel::unbounded();
        (
            Rc::new(Bridge {
                tx,
                clip: Rc::new(Cell::new(None)),
                active: RefCell::default(),
            }),
            rx,
        )
    }

    fn pen(x: i32, value: u32) -> POINTER_PEN_INFO {
        POINTER_PEN_INFO {
            pointerInfo: POINTER_INFO {
                pointerType: PT_PEN,
                pointerId: 7,
                pointerFlags: POINTER_FLAG_INCONTACT,
                ptPixelLocation: POINT { x, y: 80 },
                ..Default::default()
            },
            penMask: PEN_MASK_PRESSURE,
            pressure: value,
            ..Default::default()
        }
    }

    #[test]
    fn only_a_tip_inside_a_live_surface_can_take_the_native_contact() {
        let (bridge, rx) = bridge();
        let packet = pen(12, 300);
        let point = sample(
            &packet.pointerInfo,
            POINT::default(),
            Phase::Down,
            pressure(&packet),
        )
        .unwrap();
        assert!(!bridge.accepts(point, POINTER_FLAG_INCONTACT));
        bridge.clip.set(Some(Clip {
            left: 12.,
            top: 40.,
            right: 160.,
            bottom: 90.,
        }));
        assert!(bridge.accepts(point, POINTER_FLAG_INCONTACT));
        assert!(bridge.accepts(
            Sample {
                kind: Kind::Touch,
                ..point
            },
            POINTER_FLAG_INCONTACT
        ));
        assert!(!bridge.accepts(point, POINTER_FLAG_SECONDBUTTON | POINTER_FLAG_INCONTACT));
        assert!(!bridge.accepts(Sample { x: 160., ..point }, POINTER_FLAG_INCONTACT));
        assert!(!bridge.accepts(Sample { y: 39., ..point }, POINTER_FLAG_INCONTACT));
        drop(rx);
        assert!(!bridge.accepts(point, POINTER_FLAG_INCONTACT));
    }

    #[test]
    fn history_preserves_order_pressure_and_physical_offsets() {
        let (bridge, rx) = bridge();
        let offset = POINT { x: 225, y: -20 };
        let mut start = pen(-220, 0);
        let down = sample(&start.pointerInfo, offset, Phase::Down, pressure(&start)).unwrap();
        assert_eq!((down.x, down.y, down.pressure), (5., 60., Some(0.)));
        bridge.send(down);
        assert_eq!(rx.try_recv().unwrap().phase, Phase::Down);
        let mut hover = pen(-211, 0);
        hover.pointerInfo.pointerFlags = 0;
        let mut other = pen(-215, 384);
        other.pointerInfo.pointerId = 8;
        let mut missing = pen(-218, 0);
        missing.penMask = 0;
        let history = [pen(-212, 1024), hover, pen(-214, 512), other, missing];
        assert!(bridge.emit_history(7, offset, &history));
        for (x, p) in [(7., None), (11., Some(0.5)), (13., Some(1.))] {
            let point = rx.try_recv().unwrap();
            assert_eq!((point.x, point.y, point.pressure), (x, 60., p));
            assert_eq!(point.phase, Phase::Move);
        }
        assert!(rx.try_recv().is_err());
        assert_eq!(pressure(&pen(0, u32::MAX)), Some(1.));
        for kind in [PT_MOUSE, PT_TOUCHPAD] {
            start.pointerInfo.pointerType = kind;
            assert!(sample(&start.pointerInfo, offset, Phase::Down, None).is_none());
        }
    }

    #[test]
    fn window_cancels_only_claimed_contacts_and_releases_bridge_on_destroy() {
        // Only a private message-only window. No system pointer injection.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!hwnd.is_null());
        let (bridge, rx) = bridge();
        assert!(attach(hwnd, bridge.clone()));
        assert!(!attach(hwnd, bridge.clone()));
        for id in [6, 8] {
            bridge.send(Sample {
                id,
                kind: Kind::Touch,
                phase: Phase::Down,
                x: 1.,
                y: 2.,
                pressure: None,
            });
            assert_eq!(rx.try_recv().unwrap().id, id);
        }
        unsafe { SendMessageW(hwnd, WM_POINTERCAPTURECHANGED, 6, 0) };
        let (first, second) = (rx.try_recv().unwrap(), bridge.active(8).unwrap());
        assert_eq!((first.id, first.phase), (6, Phase::Cancel));
        assert!(bridge.active(6).is_none());
        unsafe { SendMessageW(hwnd, WM_CANCELMODE, 0, 0) };
        assert_eq!(rx.try_recv().unwrap().phase, Phase::Cancel);
        assert!(bridge.active(8).is_none());
        bridge.send(second);
        assert_eq!(rx.try_recv().unwrap().id, 8);
        let weak = Rc::downgrade(&bridge);
        drop(bridge);
        assert!(weak.upgrade().is_some());
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
        assert!(weak.upgrade().is_none());
        assert_eq!(rx.try_recv().unwrap().phase, Phase::Cancel);
        assert!(rx.try_recv().is_err());
    }
}
