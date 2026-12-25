use super::{
    ACTIVE, CLAIMED, Clip, Kind, Phase, Sample,
    gesture::{Action, Tracker},
};
use crate::{MapView, editor::Editor, session};
use gpui::{
    App, Context, Entity, EntityId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, Point, Window, point, px,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use videron_map::{Pos, p};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Map(usize),
    Canvas(EntityId),
}

#[derive(Default)]
struct Stream {
    tracker: Tracker,
    target: Option<Surface>,
    claimed: bool,
    clicks: usize,
    last: Option<(Instant, Pos, Kind)>,
    start: Pos,
}
#[derive(Default)]
pub(crate) struct Bridge {
    // Native map contacts are dispatched as GPUI mouse events. Retain the
    // input modality for painting controls after dispatch has completed.
    pub(crate) using_touch: bool,
    clip: Rc<Cell<Option<Clip>>>,
    stream: RefCell<Stream>,
    #[cfg(all(windows, feature = "screenshots"))]
    installed: bool,
    #[cfg(target_os = "macos")]
    _native: Option<super::macos::Native>,
}
impl Bridge {
    pub(crate) fn install(w: &Window, cx: &mut Context<MapView>) -> Self {
        let clip = Rc::new(Cell::new(None));
        let (tx, rx) = async_channel::unbounded();
        #[cfg(windows)]
        let installed = super::windows::install(w, tx, clip.clone());
        #[cfg(target_os = "macos")]
        let native = super::macos::install(w, tx, clip.clone());
        #[cfg(target_os = "macos")]
        let installed = native.is_some();
        #[cfg(target_os = "linux")]
        let installed = super::linux::install(w, cx, tx);
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let installed = {
            drop(tx);
            false
        };
        if installed {
            let handle = w.window_handle();
            // Do not re-enter GPUI during a native callback. Drain a bounded
            // batch on the UI executor so pen history does not starve paint.
            cx.spawn(async move |_, cx| {
                while let Ok(first) = rx.recv().await {
                    if handle
                        .update(cx, |_, w, cx| {
                            for s in std::iter::once(first)
                                .chain(std::iter::from_fn(|| rx.try_recv().ok()).take(63))
                            {
                                #[cfg(target_os = "linux")]
                                let s = super::linux::to_physical(s, w, cx);
                                dispatch(s, w, cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                    if !rx.is_empty() {
                        cx.background_executor()
                            .timer(Duration::from_millis(1))
                            .await;
                    }
                }
            })
            .detach();
        }
        // A touch-only Windows machine should expose insertion targets even
        // before the first contact. On hybrid devices follow actual input.
        #[cfg(windows)]
        let using_touch = {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetSystemMetrics, SM_MAXIMUMTOUCHES, SM_MOUSEPRESENT,
            };
            // SAFETY: both calls read scalar hardware capabilities.
            unsafe {
                GetSystemMetrics(SM_MOUSEPRESENT) == 0 && GetSystemMetrics(SM_MAXIMUMTOUCHES) > 0
            }
        };
        #[cfg(not(windows))]
        let using_touch = w.last_input_was_touch();
        Self {
            using_touch,
            clip,
            stream: RefCell::default(),
            #[cfg(all(windows, feature = "screenshots"))]
            installed,
            #[cfg(target_os = "macos")]
            _native: native,
        }
    }
    pub(crate) fn clear_clip(&self) {
        self.clip.set(None)
    }
    pub(crate) fn reset(&self) {
        self.stream.replace(Stream::default());
    }
}

fn canvas(v: &MapView, cx: &App) -> Option<Entity<Editor>> {
    let editor = v.editors.current.as_ref()?;
    Some(
        editor
            .read(cx)
            .expanded_board()
            .unwrap_or_else(|| editor.clone()),
    )
}
pub(crate) fn abort(v: &mut MapView, w: &mut Window, cx: &mut Context<MapView>) {
    let state = v.pen.stream.take();
    if !state.claimed {
        return;
    }
    if let Some(editor) = canvas(v, cx) {
        editor.update(cx, |ed, cx| ed.cancel_contact(w, cx));
    } else {
        v.cancel_drag();
        cx.notify();
    }
}

fn surface(v: &MapView, w: &Window, cx: &App) -> Option<(Surface, Clip)> {
    if v.shielded()
        || v.io.blocked()
        || v.archive.open
        || v.search.open
        || v.tasks.open
        || v.access.menu
        || v.assignment.is_some()
        || v.note_style.is_some()
        || v.stage_popup.is_some()
        || v.explorer.picker.is_some()
        || v.color_edit.is_some()
        || v.tools.is_some()
        || v.drawing.editing()
    {
        return None;
    }
    let (kind, start, extent) = if let Some(ed) = canvas(v, cx) {
        let bounds = ed.read(cx).contact_bounds()?;
        (
            Surface::Canvas(ed.entity_id()),
            crate::pos(bounds.origin),
            p(bounds.size.width.into(), bounds.size.height.into()),
        )
    } else {
        if v.preview.is_some() && v.reader.active() {
            return None;
        }
        let extent = v.extent(w);
        (Surface::Map(v.idx), v.center(w) - extent * 0.5, extent)
    };
    let z = w.scale_factor();
    Some((
        kind,
        Clip {
            left: start.x * z,
            top: start.y * z,
            right: (start.x + extent.x) * z,
            bottom: (start.y + extent.y) * z,
        },
    ))
}

// Run after the current layout pass, including the inline editor's own paint.
// No frame timers or polling while there is no input.
pub(crate) fn refresh_clip(w: &mut Window, cx: &mut App) {
    let Some(root) = w.root::<MapView>().flatten() else {
        return;
    };
    let v = root.read(cx);
    let next = surface(v, w, cx);
    v.pen.clip.set(next.map(|(_, rect)| rect));
    let previous = v.pen.stream.borrow().target;
    if previous.is_some() && previous != next.map(|(t, _)| t) {
        root.update(cx, |v, cx| abort(v, w, cx));
    }
}

fn pt(a: Pos) -> Point<Pixels> {
    point(px(a.x), px(a.y))
}
fn camera(root: &Entity<MapView>, from: Pos, to: Pos, factor: f32, w: &mut Window, cx: &mut App) {
    if let Some(editor) = canvas(root.read(cx), cx) {
        editor.update(cx, |v, cx| {
            v.canvas_multitouch(pt(from), pt(to), factor, w, cx)
        });
    } else {
        root.update(cx, |v, cx| {
            v.map_multitouch(pt(from), pt(to), factor, w, cx)
        });
    }
}
fn dispatch(mut s: Sample, w: &mut Window, cx: &mut App) {
    let Some(root) = w.root::<MapView>().flatten() else {
        return;
    };
    let v = root.read(cx);
    if session::pending(cx) || v.shielded() {
        v.pen.reset();
        return;
    }
    let Some((target, bounds)) = surface(v, w, cx) else {
        root.update(cx, |v, cx| abort(v, w, cx));
        return;
    };
    if s.phase == Phase::Down && !bounds.contains(s.x, s.y) {
        return;
    }
    let scale = w.scale_factor();
    s.x /= scale;
    s.y /= scale;
    let at = p(s.x, s.y);
    let mut state = v.pen.stream.borrow_mut();
    if state.target != Some(target) {
        *state = Stream {
            target: Some(target),
            ..Default::default()
        };
    }
    let Some(action) = state.tracker.next(s) else {
        return;
    };
    let claimed = state.claimed;
    if matches!(action, Action::Press { .. }) {
        state.start = at;
        state.clicks = if state.last.take().is_some_and(|(t, old, k)| {
            k == s.kind && t.elapsed() < Duration::from_millis(400) && (at - old).norm2() < 25.
        }) {
            2
        } else {
            1
        };
    }
    if action == Action::Release && state.clicks == 1 && (at - state.start).norm2() < 25. {
        state.last = Some((Instant::now(), at, s.kind));
    }
    let click_count = state.clicks;
    if !state.tracker.active() {
        state.claimed = false;
    }
    drop(state);
    let position = pt(at);
    let button = MouseButton::Left;
    let modifiers = w.modifiers();
    let event = match action {
        Action::Camera { from, to, factor } => {
            if claimed && session::user_activity(cx) {
                camera(&root, from, to, factor, w, cx);
            }
            return;
        }
        Action::Cancel => {
            if claimed {
                camera(&root, at, at, 1., w, cx);
            }
            return;
        }
        Action::Press { cancel_touch } => {
            if cancel_touch && claimed {
                camera(&root, at, at, 1., w, cx);
            }
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count,
                ..Default::default()
            })
        }
        Action::Drag => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(button),
            modifiers,
        }),
        Action::Release => PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        }),
    };
    // GPUI routes the event through hit testing and modal controls as usual.
    // Only the surface which actually handled Down may receive a pinch.
    let old = ACTIVE.replace(Some(s));
    let before = CLAIMED.replace(false);
    w.dispatch_event(event, cx);
    let hit = CLAIMED.replace(before);
    ACTIVE.set(old);
    if s.phase == Phase::Down {
        root.read(cx).pen.stream.borrow_mut().claimed = hit;
    }
}

#[cfg(feature = "screenshots")]
pub(crate) fn inject(
    h: gpui::WindowHandle<MapView>,
    cx: &mut gpui::AsyncApp,
    id: u32,
    phase: &str,
    at: (f32, f32),
    pressure: Option<f32>,
) {
    gpui::AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            let phase = match phase {
                "down" => Phase::Down,
                "move" => Phase::Move,
                "up" => Phase::Up,
                "cancel" => Phase::Cancel,
                _ => panic!("unknown test phase"),
            };
            let z = w.scale_factor();
            let kind = if pressure.is_some() {
                Kind::Pen
            } else {
                Kind::Touch
            };
            let s = Sample {
                id,
                kind,
                phase,
                x: at.0 * z,
                y: at.1 * z,
                pressure,
            };
            if phase == Phase::Down {
                let view = w.root::<MapView>().flatten().unwrap();
                let pen = &view.read(cx).pen;
                #[cfg(windows)]
                assert!(pen.installed, "native pointer hook missing");
                assert!(
                    pen.clip.get().is_some_and(|c| c.contains(s.x, s.y)),
                    "down @ {at:?} outside {:?}",
                    pen.clip.get()
                );
            }
            dispatch(s, w, cx);
        })
        .unwrap();
}
