//! Process-wide inactivity and OS lock boundary. Device consent is separate from session leases.
//! Key handles stay local to the window and are never kept with UI preferences.
use super::*;
use std::{
    cell::Cell,
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use videron_map::{
    idle::{Idle, NoteTerm, Preferences, RETRY_AFTER, Stamp},
    save_layout::Layout,
    storage::{FileAccess, LOCKED, NoteAccess, PrivateNote, SharedChoices, Store, UndoSpace},
};
use zeroize::Zeroizing;

mod relocation;

#[derive(Clone)]
struct Signal {
    epoch: Arc<AtomicU64>,
    send: async_channel::Sender<()>,
}
impl Signal {
    fn request(&self) {
        if self.send.is_closed() {
            return;
        }
        self.epoch.fetch_add(1, Ordering::SeqCst);
        let _ = self.send.try_send(());
    }
}

struct Hub {
    signal: Signal,
    handled: Cell<u64>,
    listener: Option<windows_session::Listener>,
    preferences: Preferences,
    idle: RefCell<Idle>,
    timer: Option<Task<()>>,
    smoke: bool,
    autosaves: bool,
    device: Option<videron_map::device::Device>,
    prefs_error: Option<&'static str>,
    listener_error: Option<&'static str>,
}
impl Global for Hub {}

pub(super) fn install(smoke: bool, cx: &mut App) {
    let (send, receive) = async_channel::bounded(1);
    let signal = Signal {
        epoch: Arc::default(),
        send,
    };
    let (preferences, prefs_error) = match if smoke {
        Ok(Preferences::default())
    } else {
        Preferences::load()
    } {
        Ok(p) => (p, None),
        Err(e) => (
            Preferences {
                idle_minutes: 1,
                ..Default::default()
            },
            Some(e),
        ),
    };
    cx.set_global(Hub {
        signal: signal.clone(),
        handled: Cell::new(0),
        listener: None,
        preferences,
        idle: RefCell::new(Idle::new(preferences.idle_minutes, Stamp::now())),
        timer: None,
        smoke,
        // The read-only visual suite opens repository fixtures in place.
        // Crash checks run on private copies with the normal writer enabled.
        autosaves: !smoke
            || std::env::args().any(|a| {
                a.starts_with("--recovery-check=")
                    || a.starts_with("--library-check=")
                    || a == "--sessions-only"
            }),
        device: (!smoke).then(videron_map::device::Device::local),
        prefs_error,
        listener_error: None,
    });
    cx.spawn(async move |cx| {
        while receive.recv().await.is_ok() {
            cx.update(|cx| {
                let hub = cx.global::<Hub>();
                let id = epoch(cx);
                if hub.handled.get() == id {
                    return;
                }
                if let Some(device) = &hub.device {
                    device.lock_all();
                }
                hub.idle
                    .borrow_mut()
                    .reset(hub.preferences.idle_minutes, Stamp::now());
                for win in cx
                    .windows()
                    .iter()
                    .filter_map(|win| win.downcast::<MapView>())
                {
                    let _ = win.update(cx, |v, w, cx| v.lock_session(w, cx));
                }
                cx.global::<Hub>().handled.set(id);
            });
        }
    })
    .detach();
    // Registration may have to wait for Terminal Services at logon.
    cx.spawn(async move |cx| {
        loop {
            let tx = signal.clone();
            let result = cx
                .background_spawn(async move {
                    // Invalidate in the notification callback, before the next GPUI
                    // frame. Wake/unlock is also a boundary if the earlier event
                    // was missed. Repeated signals never release the shield.
                    windows_session::listen(move |_| tx.request())
                })
                .await;
            let finished = cx.update(|cx| {
                let hub = cx.global_mut::<Hub>();
                // A registration started before quit can return after the
                // shutdown callback. Drop its listener instead of reviving it.
                if hub.signal.send.is_closed() {
                    return true;
                }
                let registered = result.is_ok();
                match result {
                    Ok(l) => {
                        hub.listener = Some(l);
                        hub.listener_error = None;
                    }
                    Err(e) => hub.listener_error = Some(e),
                }
                cx.refresh_windows();
                registered
            });
            if finished {
                break;
            }
            cx.background_executor().timer(Duration::from_secs(2)).await;
        }
    })
    .detach();
    arm_timer(cx);
    cx.on_app_quit(|cx| {
        stop_observation(cx);
        std::future::ready(())
    })
    .detach();
}

// This observer belongs to the process. Closing an individual file window
// must leave other windows protected. Repeated teardown is harmless.
pub(super) fn stop_observation(cx: &mut App) {
    let hub = cx.global_mut::<Hub>();
    hub.signal.send.close();
    hub.timer = None;
    hub.listener = None;
}

#[cfg(all(windows, feature = "screenshots"))]
pub(super) fn watching_session(cx: &App) -> bool {
    cx.global::<Hub>().listener.is_some()
}

#[cfg(windows)]
pub(super) fn simulate_lock(cx: &App) -> bool {
    let hub = cx.global::<Hub>();
    hub.smoke && hub.listener.as_ref().is_some_and(|l| l.simulate_lock())
}
#[cfg(all(windows, feature = "screenshots"))]
pub(super) fn simulate_event(cx: &App, event: windows_session::Event) -> bool {
    let hub = cx.global::<Hub>();
    hub.smoke && hub.listener.as_ref().is_some_and(|l| l.simulate(event))
}
pub(super) fn lock_all(cx: &App) {
    cx.global::<Hub>().signal.request()
}
pub(super) fn clock(cx: &App) -> Arc<AtomicU64> {
    cx.global::<Hub>().signal.epoch.clone()
}

pub(super) fn epoch(cx: &App) -> u64 {
    cx.global::<Hub>().signal.epoch.load(Ordering::SeqCst)
}
pub(super) fn pending(cx: &App) -> bool {
    let hub = cx.global::<Hub>();
    if hub.handled.get() != epoch(cx) {
        return true;
    }
    if hub.idle.borrow().expired(Stamp::now()) {
        lock_all(cx);
        return true;
    }
    false
}
pub(super) fn valid(id: u64, cx: &App) -> bool {
    id == epoch(cx) && !pending(cx)
}
pub(super) fn library_window(cx: &App) -> bool {
    !cx.global::<Hub>().smoke
        || std::env::args().any(|a| a == "--desktop-bench")
        || (cfg!(feature = "screenshots")
            && std::env::args().any(|a| a.starts_with("--library-check=")))
}
pub(super) fn autosaves(cx: &App) -> bool {
    cx.global::<Hub>().autosaves
}
pub(super) fn smoke(cx: &App) -> bool {
    cx.global::<Hub>().smoke
}
pub(super) fn device(cx: &App) -> Option<videron_map::device::Device> {
    cx.global::<Hub>().device.clone()
}
pub(super) fn preferences(cx: &App) -> Preferences {
    cx.global::<Hub>().preferences
}
pub(super) fn warning(cx: &App) -> Option<&'static str> {
    let hub = cx.global::<Hub>();
    hub.listener_error.or(hub.prefs_error)
}
fn update_preferences(p: Preferences, cx: &mut App) -> Result<(), &'static str> {
    let hub = cx.global_mut::<Hub>();
    if !hub.smoke {
        p.save()?
    }
    hub.preferences = p;
    hub.prefs_error = None;
    Ok(())
}
pub(super) fn set_minutes(minutes: u32, cx: &mut App) -> Result<(), &'static str> {
    update_preferences(
        Preferences {
            idle_minutes: minutes,
            ..preferences(cx)
        },
        cx,
    )?;
    cx.global::<Hub>()
        .idle
        .borrow_mut()
        .reset(minutes, Stamp::now());
    arm_timer(cx);
    cx.refresh_windows();
    Ok(())
}
fn arm_timer(cx: &mut App) {
    // At most one timer for the entire process. Pointer motion only changes a stamp.
    let task = (preferences(cx).idle_minutes != 0).then(|| {
        cx.spawn(async move |cx| {
            loop {
                let wait = cx.update(|cx| {
                    let _ = pending(cx);
                    cx.global::<Hub>().idle.borrow().remaining(Stamp::now())
                });
                let Some(wait) = wait else { break };
                cx.background_executor()
                    .timer(wait.clamp(Duration::from_millis(100), Duration::from_secs(10)))
                    .await;
            }
        })
    });
    cx.global_mut::<Hub>().timer = task;
}

pub(super) fn input(w: &mut Window, cx: &mut App) {
    if !user_activity(cx) {
        w.prevent_default();
        cx.stop_propagation();
    }
}
pub(super) fn user_activity(cx: &App) -> bool {
    let hub = cx.global::<Hub>();
    if hub.handled.get() != epoch(cx) || hub.idle.borrow_mut().touch(Stamp::now()) {
        if hub.handled.get() == epoch(cx) {
            lock_all(cx)
        }
        return false;
    }
    true
}
pub(super) fn pointer_monitor(look: &quick_look::State) -> impl IntoElement {
    let wheel = look.wheel.clone();
    canvas(
        |_, _, _| (),
        move |_, _, w, cx| {
            w.defer(cx, crate::pen_input::refresh_clip);
            let mut last = w.mouse_position();
            w.on_mouse_event::<MouseMoveEvent>(move |e, phase, w, cx| {
                if phase == DispatchPhase::Capture && last != e.position {
                    last = e.position;
                    input(w, cx);
                }
            });
            fn capture<E>(_: &E, phase: DispatchPhase, w: &mut Window, cx: &mut App) {
                if phase == DispatchPhase::Capture {
                    input(w, cx);
                }
            }
            w.on_mouse_event::<MouseDownEvent>(capture);
            w.on_mouse_event::<MouseUpEvent>(capture);
            w.on_mouse_event::<ScrollEvent>(move |e, phase, w, cx| {
                if phase == DispatchPhase::Capture {
                    wheel.set(true);
                }
                capture(e, phase, w, cx);
            });
            w.on_mouse_event::<PinchEvent>(capture);
        },
    )
    .absolute()
    .size(px(1.))
}

#[derive(Default)]
pub(super) struct Access {
    pub window: Option<AnyWindowHandle>,
    pub menu: bool,
    pub custom: Option<Entity<ink_text::CaptionInput>>,
    pub recent: Vec<(PathBuf, Option<FileAccess>)>,
    // Park only the choice trail, never the source documents or previews.
    pub comparisons: HashMap<UndoSpace, SharedChoices>,
    // A user-supplied title must not be copied to the on-disk profile.
    pub restored_names: HashMap<PathBuf, Zeroizing<String>>,
    pub leases: HashMap<String, Lease>,
    pub copied_notes: Option<Arc<videron_map::storage::NoteCopies>>,
    pub frozen: Option<Frozen>,
    location: Option<Location>,
    pub(super) focus_title: bool,
    pub writing: bool,
    pub relocating: Option<videron_map::sync_server::project::Cancel>,
    relocation_pulse: Option<Task<()>>,
    pub switching: Option<PathBuf>,
    deferred: bool,
    committed: Option<(PathBuf, bool)>,
    retry_id: u64,
    timer: Option<Task<()>>,
}
// A lock destroys the actual editor, inputs, keys and tab labels. Resolve
// identities against the newly opened file only after authentication.
struct Location {
    space: videron_map::storage::UndoSpace,
    tabs: tab_session::TabSnapshot,
    folder: String,
    note: Option<String>,
    view: videron_map::storage::Navigation,
    title: bool,
}

pub(super) struct Frozen {
    path: PathBuf,
    pub encrypted: bool,
    pub pending: Option<(Store, Layout)>,
    pub error: Option<&'static str>,
}
pub(super) struct Lease {
    key: NoteAccess,
    // Render-only caption. It leaves with the key, not with the map or
    // navigation history. It is never made searchable or persisted.
    caption: Zeroizing<String>,
    term: NoteTerm,
    start: Stamp,
}

pub(super) fn term_label(term: NoteTerm) -> &'static str {
    match term {
        NoteTerm::Close => "До закрытия",
        NoteTerm::Minutes(5) => "5 мин",
        NoteTerm::Minutes(15) => "15 мин",
        NoteTerm::Minutes(_) => "60 мин",
        NoteTerm::Workspace => "До смены пространства",
    }
}
impl MapView {
    pub(super) fn shielded(&self) -> bool {
        self.access.deferred || self.access.frozen.is_some()
    }

    fn cancel_workspace_effects(&mut self) {
        self.transition = Default::default();
        self.zoom_frame = Default::default();
        self.library.reveal = None;
        self.library.switch_hold = None;
        self.library.toast = None;
        self.library.toast_timer = None;
    }

    pub(super) fn lock_session(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // A write can defer freeze(). Invalidate active and parked choices
        // at the actual lock boundary, including in-flight comparison probes.
        self.io.shared = Default::default();
        self.cancel_workspace_effects();
        self.access.comparisons.clear();
        self.stop_mcp();
        self.commit_data_cell(cx);
        self.tab_return = None;
        self.tool_cursor = None;
        self.library.import_undo = None;
        self.access.copied_notes = None;
        self.flush_quick_draft(cx);
        self.quick = Default::default();
        if let Some((title, body)) = self.pending_note(cx)
            && let Some(store) = &self.io.store
        {
            self.library.paused = store
                .pause_note(&self.maps[self.idx].id, &title, &body)
                .ok();
        }
        // Preserve the actual folder before removing a temporary search lens.
        self.sample_views();
        let origin = self.temporary_origin();
        self.tools = None;
        self.search = Default::default();
        self.search_return = Default::default();
        self.discard_map_search();
        self.tasks = Default::default();
        self.connect = None;
        self.access.menu = false;
        self.library.clear_form();
        self.library.language.reset();
        self.library.server = Default::default();
        self.library.detach = None;
        self.access.custom = None;
        self.access.switching = None;
        self.access.recent.clear();
        self.access.restored_names.clear();
        self.access.leases.clear();
        self.access.timer = None;
        self.space = false;
        self.explorer.look.clear();
        self.notice = None;
        self.io.pending_path = None;
        self.io.cancel_close_wait();
        let title = self.editors.current.as_ref().is_some_and(|editor| {
            let ed = editor.read(cx);
            !ed.private && ed.title.read(cx).focus_handle(cx).is_focused(w)
        });
        self.focus.focus(w, cx);
        cx.notify();
        if self.imported && self.archive.version.is_some() {
            w.remove_window();
            return;
        }
        if self.shielded() || self.io.store.is_none() {
            self.io.dismiss();
            if !self.access.writing {
                self.io.busy = None;
            }
            return;
        }
        if !self.access.writing || self.io.auto.running {
            self.io.auto.after = None;
            if self.io.auto.running {
                self.io.busy = None;
            }
            self.commit_rename(w, cx);
            self.commit_map_inputs(w, cx);
        }
        self.cancel_drag();
        self.finish_board();
        self.io.dismiss();
        self.access.location = self
            .io
            .store
            .as_ref()
            .filter(|_| self.idx >= FOLDERS && self.library.profile.is_some())
            .and_then(Store::undo_space)
            .map(|space| {
                let view = origin.unwrap_or_else(|| self.browsing_view());
                Location {
                    space,
                    folder: self.maps[FOLDERS + view.page].id.clone(),
                    note: self.preview_id().map(str::to_owned),
                    view,
                    tabs: self.take_tab_state(),
                    title,
                }
            });
        self.park_editors(cx);
        self.io.private = None;
        self.reader.release(cx);
        self.reader.reset_for_document(Default::default());
        self.archive.reset_for_document(None);
        if self.access.writing {
            // A write already holds the previous file digest. Never race it with a second save.
            self.access.deferred = true;
        } else {
            self.freeze(cx);
        }
    }

    pub(super) fn wrote(&mut self, cx: &mut Context<Self>) {
        self.access.writing = false;
        if self.access.deferred {
            self.freeze(cx);
        }
        cx.notify();
    }

    fn freeze(&mut self, cx: &mut Context<Self>) {
        self.flush_cameras(cx);
        let Some(store) = self.io.store.take() else {
            return;
        };
        let layout = Layout::capture(&self.maps[FOLDERS..]);
        let committed = self.access.committed.take();
        let changed = committed.is_none() && (store.changed(&layout) || self.io.auto.dirty());
        let (path, encrypted) =
            committed.unwrap_or_else(|| (store.path().to_owned(), store.encrypted()));
        self.access.deferred = false;
        self.access.recent.clear();
        self.access.restored_names.clear();
        self.access.switching = None;
        self.access.frozen = Some(Frozen {
            path,
            encrypted,
            pending: changed.then_some((store, layout)),
            error: None,
        });
        let file_status = std::mem::take(&mut self.io.device.file);
        self.io = Default::default();
        self.io.device.file = file_status;
        self.clear_projection(cx);
        if changed {
            self.flush_pending(cx);
        }
        cx.notify();
    }
    pub(super) fn clear_projection(&mut self, cx: &mut Context<Self>) {
        self.access.focus_title = false;
        self.access.copied_notes = None;
        self.idea = Default::default();
        self.stop_mcp();
        if self.library.extensions.is_some() || self.library.agents.is_some() {
            self.access.menu = false;
            self.library.clear_form();
        }
        self.cancel_ai();
        if let Some(editor) = self.editors.current.take() {
            editor.update(cx, |v, cx| v.deactivate(cx));
        }
        self.cancel_workspace_effects();
        self.editors = Default::default();
        self.focus_mode = Default::default();
        self.links_panel = false;
        self.location = None;
        self.tools = None;
        self.search = Default::default();
        self.search_return = Default::default();
        self.discard_map_search();
        self.tasks = Default::default();
        self.connect = None;
        self.access.leases.clear();
        self.access.timer = None;
        self.io.device.note = Default::default();
        self.io.auto = Default::default();
        self.io.device.preview = None;
        self.io.device.checking = false;
        self.reader.release(cx);
        self.reader.reset_for_document(Default::default());
        self.archive.reset_for_document(None);
        self.maps.truncate(FOLDERS);
        self.maps.push(FolderMap::default());
        self.idx = FOLDERS;
        self.seen = vec![false; self.maps.len()];
        self.cameras = Default::default();
        self.board = Default::default();
        self.drawing = Default::default();
        self.color_edit = None;
        self.other_workspace = None;
        self.stage_drop = None;
        self.selected_grid = None;
        self.draft = None;
        self.grid_hover = None;
        self.grid_drag = None;
        self.stage_popup = None;
        self.assignment = None;
        self.note_style = None;
        self.metrics = Default::default();
        self.grids_open = false;
        self.trail.clear();
        self.notice = None;
        self.preview = None;
        self.io.private = None;
        self.layers = Rc::default();
        self.label_hits = Rc::default();
        self.explorer = Explorer::new(&self.maps[FOLDERS..]);
        self.last_frame = None;
        self.hand = false;
        self.space = false;
        self.skipped = 0;
    }
    fn flush_pending(&mut self, cx: &mut Context<Self>) {
        if self.access.writing {
            return;
        }
        let Some(frozen) = self.access.frozen.as_mut() else {
            return;
        };
        let Some((mut store, layout)) = frozen.pending.take() else {
            return;
        };
        frozen.error = None;
        self.access.writing = true;
        self.access.retry_id += 1;
        let serial = self.access.retry_id;
        let work =
            cx.background_spawn(
                async move { store.flush(&layout).err().map(|e| (e, store, layout)) },
            );
        cx.spawn(async move |view, cx| {
            let failure = work.await;
            let retry = failure.is_some();
            let _ = view.update(cx, |v, cx| {
                v.access.writing = false;
                if let Some((error, store, layout)) = failure {
                    let frozen = v.access.frozen.as_mut().unwrap();
                    frozen.pending = Some((store, layout));
                    frozen.error = Some(error);
                }
                cx.notify()
            });
            if retry {
                cx.background_executor().timer(RETRY_AFTER).await;
                let _ = view.update(cx, |v, cx| {
                    if v.access.retry_id == serial {
                        v.flush_pending(cx)
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }
    fn restore_location(&mut self) {
        let Some(place) = self.access.location.take() else {
            return;
        };
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        if store.undo_space().as_ref() != Some(&place.space) {
            return;
        }
        self.restore_tab_state(place.tabs);
        // A peer may have moved or deleted this note while the computer slept.
        let target = place.note.as_deref().and_then(|id| {
            self.maps
                .iter()
                .enumerate()
                .skip(FOLDERS)
                .find_map(|(page, map)| {
                    map.scene
                        .nodes
                        .iter()
                        .position(|node| node.id == id)
                        .map(|i| (page, i))
                })
        });
        if let Some((page, index)) = target {
            self.apply_browsing_view(
                videron_map::storage::Navigation {
                    page: page - FOLDERS,
                    ..place.view
                },
                Some(index),
            );
            self.access.focus_title = place.title
                && self.library.paused.is_none()
                && !self
                    .io
                    .store
                    .as_ref()
                    .unwrap()
                    .protected(&self.maps[page].scene.nodes[index].id);
        } else {
            let page = self.maps[FOLDERS..]
                .iter()
                .position(|map| map.id == place.folder)
                .unwrap_or(usize::MAX);
            self.apply_browsing_view(
                videron_map::storage::Navigation { page, ..place.view },
                None,
            );
        }
    }

    pub(super) fn resume_session(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.access.writing || self.io.blocked() || pending(cx) {
            return;
        }
        let Some(frozen) = &self.access.frozen else {
            return;
        };
        if frozen.pending.is_some() {
            self.flush_pending(cx);
            return;
        }
        if frozen.encrypted {
            self.io.pending_path = Some(frozen.path.clone());
            cx.notify();
        } else {
            self.reopen_locked(frozen.path.clone(), None, cx);
        }
    }
    pub(super) fn reopen_locked(
        &mut self,
        path: PathBuf,
        password: Option<Zeroizing<String>>,
        cx: &mut Context<Self>,
    ) {
        let Some(frozen) = &self.access.frozen else {
            return;
        };
        if frozen.path != path || frozen.pending.is_some() || self.access.writing {
            return;
        }
        let encrypted = frozen.encrypted;
        let registry = self.library.profile.clone();
        let device = self.io.enrollment_device(cx);
        let remember = self.io.remember();
        let manual = password.is_some();
        let id = epoch(cx);
        self.io.busy = Some("Открываю пространство…");
        let task = cx.background_spawn(async move {
            let mut status = device_ui::Status::default();
            let path = if let Some(profile) = registry {
                profile.checked_file(&path)?
            } else {
                path
            };
            let opened = status.open(
                &path,
                password.as_ref().map(|p| p.as_str()),
                remember,
                device.as_ref(),
            )?;
            if encrypted && !opened.store.encrypted() {
                return Err("Файл заменён. Откройте его заново.");
            }
            Ok((opened, status))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if !valid(id, cx) {
                    return;
                }
                v.io.busy = None;
                match result {
                    Ok((opened, status)) => {
                        v.access.frozen = None;
                        v.io.dismiss();
                        v.install_file(opened, None, cx);
                        v.file_ready(status, manual, cx);
                        v.restore_location();
                        if let Some(form) = v.library.paused.take() {
                            match v.io.store.as_ref().unwrap().resume_note_form(&form) {
                                Ok((folder, title, text)) => {
                                    if let Some(i) =
                                        v.maps[FOLDERS..].iter().position(|m| m.id == folder)
                                    {
                                        v.navigate(FOLDERS + i, None);
                                        v.rebuild_path();
                                    }
                                    v.note_form(title, text, v.dark.unwrap_or(true), cx);
                                }
                                Err(e) => v.notice = Some(e),
                            }
                        }
                    }
                    Err(e) => {
                        v.io.error = Some(e);
                        v.io.refocus = true;
                        if let Some(frozen) = v.access.frozen.as_mut() {
                            if e == LOCKED {
                                frozen.encrypted = true;
                            }
                            frozen.error = Some(e);
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}
pub(super) enum Target {
    File(PathBuf, Option<Zeroizing<String>>),
    Server(
        Box<videron_map::sync_server::project::Link>,
        Option<Zeroizing<String>>,
    ),
    Space(String),
    Edit(library_ui::Change),
    Import(Box<videron_map::note_import::Batch>),
    Paste(Box<videron_map::storage::NotePaste>),
    UndoImport(videron_map::storage::UndoImport),
    Restored(Box<backup_ui::Restored>),
    CreateFile(PathBuf, String, Option<Zeroizing<String>>),
}
impl MapView {
    /// Only after the profile committed the removal. The folder itself can
    /// be offline. Match the stored paths, never reopen the file to identify it.
    pub(super) fn forget_registered_file(&mut self, path: &std::path::Path) {
        self.access.recent.retain(|(file, _)| file != path);
        self.access.restored_names.remove(path);
        self.access
            .comparisons
            .retain(|space, _| !space.for_file(path));
        self.undo_sessions.forget_file(path);
        self.quick.unregister_file(path);
    }

    pub(super) fn switch_file(
        &mut self,
        path: PathBuf,
        password: Option<Zeroizing<String>>,
        cx: &mut Context<Self>,
    ) {
        if self.io.store.as_ref().is_some_and(|s| s.path() == path) {
            return;
        }
        self.switch_to(Target::File(path, password), cx);
    }
    pub(super) fn switch_inline(&mut self, id: String, cx: &mut Context<Self>) {
        if self.io.store.as_ref().and_then(Store::active) == Some(&id) {
            return;
        }
        self.switch_to(Target::Space(id), cx);
    }
    pub(super) fn switch_to(&mut self, target: Target, cx: &mut Context<Self>) {
        if self.keep_live_dictation(cx) {
            return;
        }
        if matches!(
            &target,
            Target::Space(_)
                | Target::File(..)
                | Target::Server(..)
                | Target::CreateFile(..)
                | Target::Restored(_)
                | Target::Edit(library_ui::Change::New(_))
        ) {
            self.stop_mcp();
        }
        self.commit_data_cell(cx);
        if self.library.voice.take().is_some() {
            self.library.page = library_ui::Page::Security;
            cx.notify();
        }
        // A switch can wait for autosave and the new store to load. Revoke
        // outstanding file inserts before queuing it or copying the old store,
        // not just when the old editor is eventually parked.
        if let Some(editor) = &self.editors.current {
            editor.update(cx, |v, cx| v.invalidate_file_reads(cx));
        }
        if self.io.auto.running {
            self.after_write(autosave::AfterWrite::Switch(target), cx);
            return;
        }
        if self.io.busy.is_some() || self.shielded() || pending(cx) {
            return;
        }
        let Some(mut store) = self.io.store.clone() else {
            return;
        };
        self.cancel_drag();
        self.finish_board();
        self.flush_current_view(cx);
        let layout = Layout::capture(&self.maps[FOLDERS..]);
        let changed = store.changed(&layout) || self.io.auto.dirty();
        // Preserve the explicit catalog action through a pending save or a password prompt.
        // Simply opening this folder from Recents does not grant a connection.
        let (target, connecting) = match target {
            Target::Server(link, pass) => (Target::File(link.path().to_owned(), pass), Some(*link)),
            Target::File(ref path, _) if self.access.switching.as_ref() == Some(path) => {
                let pending = self
                    .library
                    .server
                    .unlock_visit
                    .take()
                    .filter(|l| l.path() == path);
                (target, pending)
            }
            other => (other, None),
        };
        let path = match &target {
            Target::File(p, _) | Target::CreateFile(p, ..) => Some(p.clone()),
            Target::Restored(r) => Some(r.file.store.path().to_owned()),
            _ => None,
        };
        let key = self
            .access
            .recent
            .iter()
            .find(|(p, _)| Some(p) == path.as_ref())
            .and_then(|(_, key)| key.clone());
        let ticket = epoch(cx);
        let mut profile = self.library.profile.clone();
        let detach = self.library.detach.clone();
        let detached_file = detach.as_ref().map(|d| d.path.clone());
        let removing = detach.as_ref().is_some_and(|d| d.removal.is_some());
        let deleted = match &target {
            Target::Edit(library_ui::Change::Delete(id)) => Some(id.clone()),
            _ => None,
        };
        // Finish a queued checkpoint before removing its profile entries.
        // On failure retain the active capture and the entire registration.
        if (detach.is_some() || deleted.is_some())
            && let Err(error) = self.checkpoint_before_removal(cx)
        {
            self.library.detach = None;
            self.io.error = Some(error);
            cx.notify();
            return;
        }
        let extension_create = matches!(
            &target,
            Target::Edit(library_ui::Change::Note {
                body: library_ui::NewBody::Extension(_),
                ..
            })
        );
        let checklist = matches!(
            &target,
            Target::Edit(library_ui::Change::Note {
                body: library_ui::NewBody::Checklist,
                ..
            })
        );
        let quick = matches!(
            &target,
            Target::Edit(library_ui::Change::Note {
                body: library_ui::NewBody::Quick,
                ..
            })
        );
        let pasted = match &target {
            Target::Paste(request) => Some(request.folder().to_owned()),
            Target::UndoImport(undo) => undo.pasted_into().map(str::to_owned),
            _ => None,
        };
        let import_page = match &target {
            Target::Import(batch) => Some(batch.destination().to_owned()),
            Target::UndoImport(_) if pasted.is_none() => Some(String::new()),
            _ => None,
        };
        let note_folder = if let Some(folder) = &pasted {
            Some(folder.clone())
        } else if let Target::Edit(library_ui::Change::Note { folder, .. }) = &target {
            Some(folder.clone().unwrap_or_default())
        } else {
            None
        };
        let creating_file = matches!(target, Target::CreateFile(..));
        let restoring = matches!(target, Target::Restored(_));
        let success = match &target {
            Target::Edit(edit) => Some(edit.message()),
            Target::Import(_) => Some("Импорт завершён · Ctrl+Z отменит импорт"),
            Target::Paste(_) => Some("Копии на карте · Ctrl+Z отменит вставку"),
            Target::UndoImport(_) if pasted.is_some() => Some("Вставка отменена"),
            Target::UndoImport(_) => Some("Импорт отменён"),
            Target::Restored(_) => {
                Some("Открыта отдельная копия · Синхронизация с сервером отключена")
            }
            Target::CreateFile(..) => Some("Пространство создано в папке"),
            _ if removing => Some("Рабочая копия удалена с диска"),
            _ if detach.is_some() => Some("Файл убран из списка · Данные остались на диске"),
            _ => None,
        };
        self.tools = None;
        self.search = Default::default();
        self.search_return = Default::default();
        self.discard_map_search();
        self.tasks = Default::default();
        self.connect = None;
        // Suppress the busy overlay on fast switches. A single cancellable
        // wakeup replaces the old frame loop during the invisible interval.
        let hold = cx.background_executor().timer(Duration::from_millis(110));
        self.library.switch_hold = Some(cx.spawn(async move |view, cx| {
            hold.await;
            let _ = view.update(cx, |v, cx| {
                v.library.switch_hold = None;
                if v.io.busy.is_some() {
                    cx.notify();
                }
            });
        }));
        self.access.writing = changed || path.is_none() || profile.is_some();
        let writing = self.access.writing;
        let device = self.io.enrollment_device(cx);
        let manual = matches!(
            target,
            Target::File(_, Some(_)) | Target::CreateFile(_, _, Some(_))
        );
        let remember = self.io.remember();
        self.io.error = None;
        self.io.busy = Some(if removing {
            "Проверяю и удаляю локальную копию…"
        } else if import_page.is_some() {
            "Сохраняю изменения…"
        } else if note_folder.is_some() {
            "Сохраняю заметку…"
        } else if changed {
            "Сохраняю изменения и переключаюсь…"
        } else {
            "Открываю пространство…"
        });
        let task = cx.background_spawn(async move {
            let mut status = device_ui::Status::default();
            let history = if changed {
                match store.flush(&layout) {
                    Ok(a) => Some(a),
                    Err(e) => return (store, None, Err(e), status, profile,None,None),
                }
            } else {
                None
            };
            let mut profile_warning=None;
            let mut restored_folder = None;
            let mut import_undo = None;
            let result = (|| {
                let target = match (target, profile.as_ref()) {
                    (Target::File(path, pass), Some(p)) => {
                        Target::File(p.checked_file(&path)?, pass)
                    }
                    (Target::CreateFile(path, n, pw), Some(p)) => {
                        Target::CreateFile(p.checked_destination(&path)?, n, pw)
                    }
                    (v, _) => v,
                };
                match target {
                    Target::File(path, None)
                        if key.as_ref().is_some_and(|k| {
                            device.as_ref().is_none_or(|d| d.allowed(&k.target()))
                        }) =>
                    {
                        let key = key.unwrap();
                        if let Some(d) = device.as_ref() {
                            status = device_ui::Status::lookup(d, key.target());
                        }
                        key.reopen(&path)
                    }
                    Target::File(path, password) => status.open(
                        &path,
                        password.as_ref().map(|p| p.as_str()),
                        remember,
                        device.as_ref(),
                    ),
                    Target::Server(..) => unreachable!("server request resolved before I/O"),
                    Target::Space(id) => store.switch(&id),
                    Target::CreateFile(path, name, password) => {
                        let opened=Store::create_workspace(&path, &name, password.as_ref().map(|p| p.as_str()))?;
                        if let Some(device)=device.as_ref() && let Ok(target)=opened.store.current_file_target(){
                            status=device_ui::Status::lookup(device,target);
                        }
                        Ok(opened)
                    }
                    Target::Restored(r) => {
                        let backup_ui::Restored { folder, file } = *r;
                        let registry = profile.as_ref().ok_or("Не удалось открыть список пространств")?;
                        if registry.checked_file(file.store.path())? != file.store.path() {
                            return Err("Папка копии изменилась. Повторите восстановление");
                        }
                        file.store.server_files()?;
                        if let Some(d) = device.as_ref() && let Ok(target) = file.store.current_file_target() {
                            status = device_ui::Status::lookup(d, target);
                        }
                        restored_folder = Some(folder);
                        Ok(file)
                    }
                    Target::Edit(edit) => edit.execute(&store),
                    Target::Import(batch) => {
                        let (file, undo) = store.import_notes(*batch)?;
                        import_undo = Some(undo);
                        Ok(file)
                    }
                    Target::Paste(request) => {
                        let (file, undo) = store.paste_notes(*request)?;
                        import_undo = Some(undo);
                        Ok(file)
                    }
                    Target::UndoImport(undo) => store.undo_import(&undo),
                }
            })()
            .and_then(|opened| {
                if let Some(registry) = &mut profile {
                    if let Some(old) = &detach {
                        if registry.personal() != opened.store.path()
                            || (registry.was_encrypted(registry.personal())
                                && !opened.store.encrypted())
                        {
                            return Err("Проверьте защиту личной библиотеки");
                        }
                        if old.path != store.path() || registry.active() != old.path {
                            return Err("Рабочая копия изменилась. Выберите её заново.");
                        }
                        if let Some(removal) = &old.removal {
                            if !removal.matches(&store) || changed {
                                return Err("Содержимое изменилось. Проверьте копию перед удалением.");
                            }
                            // The personal library must open successfully before
                            // the original working file may be removed.
                            registry.activate(opened.store.path(), opened.store.encrypted())?;
                            profile_warning = removal.finish(registry, &store, device.as_ref());
                        } else {
                            registry.forget(&old.path)?;
                        }
                    } else if opened.store.path() != store.path() {
                        let registered = registry.activate(opened.store.path(), opened.store.encrypted());
                        if let Err(why)=registered {
                            return Err(if creating_file{
                                "Файл создан. Откройте его через «Открыть из папки…» после восстановления списка пространств."
                            }else{why});
                        }
                    } else if store.active()!=opened.store.active() && registry.active()!=store.path(){
                        // A deliberate inline switch overrides a missing drive fallback.
                        // The library has already committed. Keep that fresh revision
                        // even if another instance won the profile write.
                        if registry.activate(opened.store.path(),opened.store.encrypted()).is_err(){
                            profile_warning=Some("Проект сохранён. Не удалось обновить выбор для следующего запуска.");
                        }
                    }
                }
                // Only a committed profile entry takes ownership of the new folder.
                if let Some(folder) = restored_folder {
                    let _ = folder.keep();
                }
                Ok(opened)
            });
            (store, history, result, status, profile,profile_warning,import_undo)
        });
        cx.spawn(async move |view, cx| {
            let (store, history, result, status, profile, profile_warning, import_undo) =
                task.await;
            let _ = view.update(cx, |v, cx| {
                let stale = !valid(ticket, cx);
                if stale && !writing {
                    return;
                }
                v.io.busy = None;
                v.library.switch_hold = None;
                let unregistered = detached_file.as_ref().is_some_and(|old| {
                    profile
                        .as_ref()
                        .is_some_and(|pr| !pr.external().contains(old))
                });
                if let Ok(ref file) = result {
                    if deleted.is_some() || detached_file.is_some() {
                        v.park_editors(cx);
                    }
                    if let Some(id) = &deleted {
                        v.undo_sessions.forget_project(&store, id);
                        v.quick.forget_project(&store, id);
                        if let Some(registry) = &profile {
                            registry.forget_camera_project(store.path(), id);
                        }
                    }
                    if let Some(old) = &detached_file
                        && unregistered
                    {
                        if removing {
                            v.library.server.links.retain(|l| l.path() != old);
                        }
                        v.forget_registered_file(old);
                    }
                    if stale {
                        // This write finished as the session locked. Reopen its
                        // actual destination, never the old in-memory projection.
                        v.access.committed =
                            Some((file.store.path().to_owned(), file.store.encrypted()));
                        v.library.paused = None;
                        v.library.clear_form();
                    }
                    v.library.profile = profile;
                }
                if let Some(history) = history {
                    v.archive.source = history;
                    v.archive.list = None;
                    v.io.store = Some(store.clone());
                    v.io.auto.reset(v.board.revision(), true);
                }
                if !stale {
                    let result = if result.is_ok() && !manual && !status.allowed(cx) {
                        Err(LOCKED)
                    } else {
                        result
                    };
                    match result {
                        Ok(opened) => {
                            let other_file = path.is_some();
                            if other_file {
                                v.library.server.unlock_visit = None;
                                v.library.server.visit =
                                    connecting.filter(|l| l.matches(&opened.store));
                            }
                            if restoring
                                || v.access.restored_names.contains_key(opened.store.path())
                            {
                                v.access.restored_names.insert(
                                    opened.store.path().to_owned(),
                                    Zeroizing::new(opened.store.current_space().name),
                                );
                            }
                            if let Some(path) = path {
                                v.access
                                    .recent
                                    .retain(|(p, _)| p != &path && p != store.path());
                                if !unregistered {
                                    let cached = store.access().filter(|key| {
                                        self::device(cx).is_none_or(|d| d.allowed(&key.target()))
                                    });
                                    v.access.recent.insert(0, (store.path().to_owned(), cached));
                                }
                            }
                            v.library.detach = None;
                            v.access.switching = None;
                            // Only our own create-in-place request may cross this reload.
                            let manager = if extension_create {
                                v.library
                                    .extensions
                                    .take()
                                    .filter(|p| p.pending_create.is_some())
                            } else {
                                None
                            };
                            v.access.menu = false;
                            v.library.clear_form();
                            v.io.dismiss();
                            let previous =
                                note_folder.as_ref().or(import_page.as_ref()).map(|folder| {
                                    // A search filter can create in a different folder.
                                    // Preserve that map's own zoom across the reload.
                                    let camera = v.maps[FOLDERS..]
                                        .iter()
                                        .find(|m| m.id == *folder)
                                        .map_or_else(|| v.scene().camera, |m| m.scene.camera);
                                    (
                                        v.take_tab_state(),
                                        v.explorer.pane.open,
                                        v.explorer.list,
                                        v.explorer.scope,
                                        camera,
                                    )
                                });
                            // Creating a sibling reloads the same committed workspace.
                            // Keep public undo histories without carrying a private editor
                            // over the boundary of its unlock lease.
                            let cache = previous.as_ref().map(|_| {
                                v.park_private(cx);
                                std::mem::take(&mut v.editors)
                            });
                            if !unregistered
                                && let Some(space) = store.undo_space()
                                && let Some(draft) = v.io.shared.take_draft()
                            {
                                v.access.comparisons.insert(space, draft);
                            }
                            let copied = pasted.as_ref().and_then(|_| v.access.copied_notes.take());
                            v.install_file(opened, None, cx);
                            v.access.copied_notes = copied;
                            if let Some(cache) = cache {
                                v.editors = cache;
                            }
                            if let Some(dest) = &import_page {
                                if let Some((tabs, ..)) = previous {
                                    v.restore_tab_state(tabs);
                                }
                                v.library.import_undo = import_undo;
                                let page = v.maps[FOLDERS..]
                                    .iter()
                                    .position(|m| m.id == *dest)
                                    .unwrap_or_default()
                                    + FOLDERS;
                                v.explorer.list = false;
                                v.seen[page] = false;
                                v.navigate_in(page, None, page > FOLDERS);
                                v.rebuild_path();
                            } else if let Some((tabs, floating, list, scope, mut camera)) = previous
                                && let Some(page) = v
                                    .maps
                                    .iter()
                                    .enumerate()
                                    .skip(FOLDERS)
                                    .find(|(_, m)| Some(&m.id) == note_folder.as_ref())
                                    .map(|(i, _)| i)
                            {
                                v.restore_tab_state(tabs);
                                v.explorer.list = list;
                                v.explorer.scope = scope;
                                if pasted.is_some() {
                                    let count =
                                        import_undo.as_ref().map_or(0, |undo| undo.note_count());
                                    v.library.import_undo = import_undo;
                                    if count != 0 && v.explorer.scope == collection::Scope::Pinned {
                                        // Copies are free notes. Make them visible even if the
                                        // original was selected in the pinned-only collection.
                                        v.explorer.scope = collection::Scope::All;
                                    }
                                    v.maps[page].scene.camera = camera;
                                    v.seen[page] = true;
                                    v.navigate_in(page, None, floating);
                                    v.select_pasted_notes(count);
                                } else {
                                    if let Some(node) = v.maps[page].scene.nodes.last_mut() {
                                        node.selected = true;
                                        camera.center = node.pos;
                                        if quick {
                                            v.quick.start_on_map(node.id.clone());
                                        }
                                        if checklist {
                                            v.tasks.note_created(&node.id);
                                        }
                                    }
                                    v.maps[page].scene.camera = camera;
                                    v.seen[page] = true;
                                    v.navigate_in(
                                        page,
                                        if quick {
                                            None
                                        } else {
                                            v.maps[page].scene.nodes.len().checked_sub(1)
                                        },
                                        floating,
                                    );
                                }
                                v.rebuild_path();
                            }
                            if let Some(mut panel) = manager {
                                panel.complete_create(
                                    v.preview_id()
                                        .map(str::to_owned)
                                        .ok_or("Не удалось открыть новую заметку"),
                                );
                                v.open_catalog(cx);
                                v.library.page = library_ui::Page::Extensions;
                                v.library.extensions = Some(panel);
                            }
                            if removing {
                                v.refresh_server(true, cx);
                            }
                            if removing || v.notice.is_none() {
                                v.notice = profile_warning.or(success);
                            }
                            if other_file {
                                v.file_ready(status, manual, cx);
                            }
                        }
                        Err(LOCKED) if path.is_some() && v.io.dialog.is_none() => {
                            v.access.menu = false;
                            v.library.clear_form();
                            v.io.device.prompt = status;
                            v.library.server.unlock_visit = connecting;
                            v.access.switching = path.clone();
                            v.io.pending_path = path;
                        }
                        Err(e) => {
                            if extension_create && let Some(panel) = &mut v.library.extensions {
                                panel.complete_create(Err("Не удалось создать заметку"));
                            }
                            if v.io.dialog.is_none() {
                                v.library.detach = None;
                            }
                            if v.io.dialog.is_some() || v.access.menu {
                                v.io.error = Some(e);
                                v.io.refocus = true;
                            }
                            v.notice = Some(e);
                        }
                    }
                }
                v.wrote(cx);
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn copy_access(&self, id: &str) -> Option<NoteAccess> {
        if let Some(lease) = self.access.leases.get(id) {
            return (!lease.term.expired(lease.start, Stamp::now())).then(|| lease.key.clone());
        }
        self.io
            .private
            .as_ref()
            .filter(|n| n.id() == id)
            .map(PrivateNote::access)
    }

    pub(super) fn visible_private_caption<'a>(&'a self, id: &str, cx: &App) -> Option<&'a str> {
        let current = self.io.private.as_ref().filter(|n| n.id() == id);
        let lease = self.access.leases.get(id);
        if (lease.is_none() && current.is_none()) || self.access.frozen.is_some() || pending(cx) {
            return None;
        }
        if lease.is_some_and(|l| l.term.expired(l.start, Stamp::now())) {
            return None;
        }
        let text = if let Some(note) = current {
            note.title()
        } else {
            let l = lease?;
            if !l.key.same_projection(self.io.store.as_ref()?, id) {
                return None;
            }
            l.caption.as_str()
        };
        (!text.trim().is_empty()).then_some(text)
    }
    pub(super) fn remember_note(
        &mut self,
        note: &PrivateNote,
        term: NoteTerm,
        cx: &mut Context<Self>,
    ) {
        if preferences(cx).note != term
            && let Err(e) = update_preferences(
                Preferences {
                    note: term,
                    ..preferences(cx)
                },
                cx,
            )
        {
            self.notice = Some(e);
        }
        if term == NoteTerm::Close {
            self.access.leases.remove(note.id());
        } else {
            self.access.leases.insert(
                note.id().to_owned(),
                Lease {
                    key: note.access(),
                    caption: Zeroizing::new(note.title().to_owned()),
                    term,
                    start: Stamp::now(),
                },
            );
            self.schedule_notes(cx);
        }
    }
    pub(super) fn refresh_note_key(&mut self) {
        if let Some(note) = self.io.private.as_ref()
            && let Some(l) = self.access.leases.get_mut(note.id())
        {
            l.key = note.access();
            if l.caption.as_str() != note.title() {
                l.caption = Zeroizing::new(note.title().to_owned());
            }
        }
    }
    /// A note may have been closed while its timed unlock is still active.
    /// Drop the matching lease without opening its content or closing another note.
    pub(super) fn lock_map_note(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.io.private.as_ref().is_some_and(|note| note.id() == id) {
            self.lock_note(cx);
            return;
        }
        if self.access.leases.remove(id).is_some() {
            if let (Some(device), Some(store)) = (device(cx), &self.io.store)
                && let Ok(target) = store.note_target(id)
            {
                device.lock(&target);
            }
            self.reader.sources.remove(id);
            self.schedule_notes(cx);
            cx.notify();
        }
    }

    pub(super) fn lock_note(&mut self, cx: &mut Context<Self>) {
        self.cancel_ai();
        self.commit_data_cell(cx);
        self.park_private(cx);
        if let Some(note) = self.io.private.take() {
            // The tag popup can carry a private title fragment.
            self.search = Default::default();
            self.search_return = Default::default();
            self.links_panel = false;
            self.location = None;
            if let (Some(device), Some(store)) = (device(cx), &self.io.store)
                && let Ok(t) = store.note_target(note.id())
            {
                device.lock(&t);
            }
            self.access.leases.remove(note.id());
            self.reader.sources.remove(note.id());
            self.sync_reader(cx);
            self.schedule_notes(cx);
            cx.notify();
        }
    }
    fn schedule_notes(&mut self, cx: &mut Context<Self>) {
        let now = Stamp::now();
        let wait = self
            .access
            .leases
            .values()
            .filter_map(|l| l.term.remaining(l.start, now))
            .min();
        let Some(win) = self.access.window else {
            return;
        };
        self.access.timer = wait.map(|wait| {
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(wait.min(Duration::from_secs(10)))
                    .await;
                let _ = win.update(cx, |_, w, cx| {
                    let _ = view.update(cx, |v, cx| {
                        let count = v.access.leases.len();
                        v.expire_notes(w, cx);
                        if count == v.access.leases.len() {
                            v.schedule_notes(cx);
                        }
                    });
                });
            })
        });
    }
    pub(super) fn expire_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.access.leases.is_empty() {
            return;
        }
        let now = Stamp::now();
        let before = self.access.leases.len();
        let expire_open = self
            .io
            .private
            .as_ref()
            .and_then(|n| self.access.leases.get(n.id()))
            .is_some_and(|l| l.term.expired(l.start, now));
        self.access.leases.retain(|id, l| {
            if !l.term.expired(l.start, now) {
                return true;
            }
            if let (Some(d), Some(s)) = (device(cx), &self.io.store)
                && let Ok(t) = s.note_target(id)
            {
                d.lock(&t);
            }
            false
        });
        if before == self.access.leases.len() {
            return;
        }
        if expire_open {
            self.commit_rename(w, cx);
            self.lock_note(cx);
            if !self.io.blocked()
                && self
                    .io
                    .store
                    .as_ref()
                    .is_some_and(|s| s.changed(&Layout::capture(&self.maps[FOLDERS..])))
            {
                self.save_file(false, cx);
            }
        } else {
            self.schedule_notes(cx);
        }
        cx.notify();
    }
    pub(super) fn resume_note(&mut self, cx: &mut Context<Self>) {
        if self.io.private.is_some()
            || self.io.blocked()
            || self.access.leases.is_empty()
            || pending(cx)
        {
            return;
        }
        let Some(id) = self.preview_id().map(String::from) else {
            return;
        };
        let Some(lease) = self.access.leases.get(&id) else {
            return;
        };
        let Some(store) = self.io.store.clone() else {
            return;
        };
        let key = lease.key.clone();
        self.io.device.preview = Some(id.clone());
        self.io.device.note = Default::default();
        let device = device(cx);
        let ticket = epoch(cx);
        self.io.busy = Some("Открываю заметку…");
        let work = cx.background_spawn(async move {
            let status = device
                .as_ref()
                .map(|d| device_ui::Status::note(d, &store, &id))
                .unwrap_or_default();
            let result = store.reopen_note(&id, &key).map(|note| {
                let src = note.source();
                (note, src)
            });
            (id, result, status)
        });
        cx.spawn(async move |view, cx| {
            let (id, result, status) = work.await;
            let _ = view.update(cx, |v, cx| {
                if !valid(ticket, cx) {
                    return;
                }
                v.io.busy = None;
                match result {
                    Ok((note, src))
                        if v.preview_id() == Some(&id)
                            && status.allowed(cx)
                            && v.access
                                .leases
                                .get(&id)
                                .is_some_and(|l| !l.term.expired(l.start, Stamp::now())) =>
                    {
                        v.io.device.preview = Some(id.clone());
                        v.io.device.note = status;
                        if let Some(src) = src {
                            v.reader.sources.insert(id, src);
                        }
                        v.io.private = Some(note);
                    }
                    Err(e) => {
                        v.access.leases.remove(&id);
                        v.notice = Some(e);
                    }
                    _ => {
                        v.access.leases.remove(&id);
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
}
// Test only clock offsets. Keep registration, dispatch, saving and UI paths real.
pub(super) fn simulate_elapsed(v: &mut MapView, whole_session: bool, cx: &mut Context<MapView>) {
    let hub = cx.global::<Hub>();
    assert!(hub.smoke);
    let elapsed = Duration::from_secs(301);
    let start = Stamp::from_clocks(
        Instant::now() - elapsed,
        std::time::SystemTime::now() - elapsed,
    );
    if whole_session {
        hub.idle.borrow_mut().reset(1, start);
    } else {
        v.access.leases.get_mut("log").unwrap().start = start;
        v.schedule_notes(cx);
    }
}
#[cfg(feature = "screenshots")]
pub(super) fn set_test_profile(root: &std::path::Path, cx: &mut App) {
    let hub = cx.global_mut::<Hub>();
    assert!(hub.smoke);
    hub.device = Some(videron_map::device::Device::in_profile(root));
}
