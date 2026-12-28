//! Automatic reconciliation for an open folder, independent of the cloud
//! provider. Neither the timer nor an unchanged probe requests a new frame.
use super::*;
use std::time::Duration;
use videron_map::{
    profile::Profile,
    save_layout::Layout,
    storage::{FolderPlan, FolderStamp, SharedChoices, SharedConflict, Store},
};

const CONFLICT_HINT: &str = "В общей папке есть две версии. Выберите нужную внизу слева";
const MARKER_WARNING: &str = "Не удалось обновить отметку отложенного сравнения";

// This local hint only selects a status and destination in the sidebar.
// It never grants access to the project or starts a network operation.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Binding {
    #[default]
    Folder,
    Checking,
    Linked,
    Unknown,
}

#[derive(Default)]
pub(super) struct Watch {
    pub binding: Binding,
    timer: Option<Task<()>>,
    focused: bool,
    // Distinguish a reopened copy even if it has exactly the same path.
    instance: Rc<()>,
    stamp: Option<FolderStamp>,
    checked: Option<Instant>,
    probe: bool,
    pub requested: bool,
    #[cfg(feature = "screenshots")]
    pub manual_checks: usize,
    #[cfg(feature = "screenshots")]
    pub probe_times: std::collections::VecDeque<Instant>,
    pub busy: bool,
    pub conflict: Option<SharedConflict>,
    pub comparison_scroll: ScrollHandle,
    pub draft: Option<SharedChoices>,
    pub deferred: Option<String>,
    pub error: Option<&'static str>,
    pub ready: bool,
    pub waiting: Option<String>,
}
impl Watch {
    #[cfg(feature = "screenshots")]
    pub fn check_watcher(&self) -> Option<std::rc::Weak<()>> {
        self.timer.as_ref().map(|_| Rc::downgrade(&self.instance))
    }

    #[cfg(feature = "screenshots")]
    pub fn check_probe_idle(&self) -> bool {
        !self.probe && !self.busy
    }

    /// Once the conflict is known, show the available remedy without
    /// clearing the write error that prevents premature server delivery.
    pub fn save_message(&self, error: Option<&'static str>) -> Option<&'static str> {
        match error {
            Some(videron_map::legacy_history::CHANGED) if self.conflict.is_some() => {
                Some(CONFLICT_HINT)
            }
            other => other,
        }
    }

    pub(super) fn take_draft(&mut self) -> Option<SharedChoices> {
        self.conflict
            .take()
            .map(|c| c.choices)
            .or_else(|| self.draft.take())
    }

    fn remember(&mut self, store: &Store, profile: Option<&Profile>, tip: Option<&str>) -> bool {
        if tip != self.deferred.as_deref() {
            if let Some(profile) = profile
                && store.save_deferred_revision(profile, tip).is_err()
            {
                return false;
            }
            self.deferred = tip.map(str::to_owned);
        }
        true
    }

    pub(super) fn invalidate(&mut self) {
        self.ready = false;
        self.checked = None;
    }
    pub fn label(&self) -> &'static str {
        if self.busy || self.requested {
            "Сверяю папку…"
        } else if self.conflict.is_some() {
            "Выбрать версию"
        } else if self.error.is_some() {
            "Проверить папку"
        } else if self.waiting.is_some() || self.deferred.is_some() {
            "Есть изменения"
        } else if self.ready {
            "Папка сверена"
        } else {
            "Общая папка"
        }
    }
}

impl MapView {
    // Login and a manual sync both finish on this page. A linked copy must
    // be able to apply downloads while its status is visible, without
    // resetting a project form or interrupting a management operation.
    fn viewing_sync_status(&self) -> bool {
        let server = &self.library.server;
        self.access.menu
            && matches!(self.library.page, library_ui::Page::Server)
            && server.online()
            && !server.busy
            && !server.form.active()
            && server.form.error.is_none()
            && server.devices.is_none()
            && server.audit.is_none()
            && server.backups.is_none()
            && !server.transfer.busy
            && server.transfer.link.as_ref().is_some_and(|link| {
                server.permits(link) && self.io.store.as_ref().is_some_and(|s| link.matches(s))
            })
    }

    // Drop a delayed result whenever the tab, lock state, draft, or operation
    // changed. A new check will be made from the latest store and board.
    fn folder_available(&self, cx: &App) -> bool {
        !self.io.blocked()
            && !self.io.closing
            && !self.access.writing
            && !self.shielded()
            && !session::pending(cx)
            && self.access.switching.is_none()
            && !self.io.auto.running
            && (!self.io.auto.dirty() || self.io.auto.error.is_some())
            && !self.quick.showing()
            && self.draft.is_none()
            && !self.scene().active()
            && !self.drawing.active()
            && self.grid_drag.is_none()
            && (!self.search.open || self.workspace_query())
            && self.explorer.naming.is_none()
            && !self.explorer.routes.editing()
            && self.note_style.is_none()
            && !self.archive.open
            && self.assignment.is_none()
            && self.stage_popup.is_none()
            && !self.metrics.open()
            && !self.tasks.open
            && (!self.access.menu
                || matches!(self.library.page, library_ui::Page::Sync)
                || self.viewing_sync_status()
                || self
                    .library
                    .server
                    .backups
                    .as_ref()
                    .is_some_and(|p| p.waiting))
            && !self
                .editors
                .current
                .as_ref()
                .is_some_and(|e| e.read(cx).delay_sync(cx))
    }

    pub(super) fn watch_folder(&mut self, cx: &mut Context<Self>) {
        if self.io.shared.timer.is_some()
            || !session::autosaves(cx)
            || !self.io.store.as_ref().is_some_and(Store::shared_folder)
        {
            return;
        }
        let owner = Rc::downgrade(&self.io.shared.instance);
        if let (Some(dir), Some(store)) = (self.server_dir(), self.io.store.clone()) {
            self.io.shared.binding = Binding::Checking;
            let instance = owner.clone();
            let check = cx.background_spawn(async move {
                match videron_map::sync_server::project::Link::local_for(&dir, &store) {
                    Ok(Some(_)) => Binding::Linked,
                    Ok(None) => Binding::Folder,
                    Err(_) => Binding::Unknown,
                }
            });
            cx.spawn(async move |view, cx| {
                let binding = check.await;
                let _ = view.update(cx, |v, cx| {
                    let watch = &mut v.io.shared;
                    if instance.ptr_eq(&Rc::downgrade(&watch.instance))
                        && watch.binding == Binding::Checking
                    {
                        watch.binding = binding;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        let timer = cx.spawn(async move |view, cx| {
            let mut first = true;
            loop {
                cx.background_executor()
                    .timer(if first {
                        Duration::from_millis(900)
                    } else {
                        Duration::from_secs(4)
                    })
                    .await;
                first = false;
                if !view
                    .update(cx, |v, cx| {
                        if !owner.ptr_eq(&Rc::downgrade(&v.io.shared.instance)) {
                            return false;
                        }
                        v.wake_folder(cx);
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        });
        self.io.shared.timer = Some(timer);
    }

    pub(super) fn folder_focus_changed(&mut self, focused: bool, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.io.shared.focused, focused) && focused {
            self.wake_folder(cx);
        }
    }

    pub(super) fn folder_network_restored(&mut self, cx: &mut Context<Self>) {
        self.library.server.transfer.reconnected();
        self.wake_folder(cx);
    }

    // Focus and a restored connection use the same guards as the timer.
    // Keep an established notification stream alive. Its local folder can
    // still receive edits independently of the server.
    fn wake_folder(&mut self, cx: &mut Context<Self>) {
        if self.io.shared.timer.is_none()
            || self.io.closing
            || self.shielded()
            || session::pending(cx)
            || !self.io.store.as_ref().is_some_and(Store::shared_folder)
        {
            return;
        }
        if !self.project_tick(cx) {
            self.check_folder(false, None, cx);
        }
    }

    // Re-read the current snapshot after a click during either phase of a
    // probe. A conflict decision is only valid for the revisions it compared.
    fn repeat_folder_check(&mut self, stale: bool, cx: &mut Context<Self>) -> bool {
        if stale && self.io.auto.error.is_none() {
            self.io.shared.requested = true;
        }
        if !self.io.shared.requested {
            return false;
        }
        if !self.io.auto.running && self.io.auto.error.is_some() {
            self.check_folder(true, None, cx);
        } else {
            self.resume_manual_sync(cx);
        }
        true
    }

    pub(super) fn check_folder(
        &mut self,
        manual: bool,
        choices: Option<SharedChoices>,
        cx: &mut Context<Self>,
    ) {
        if self.io.shared.busy || self.io.shared.probe {
            return;
        }
        if !manual && self.io.shared.requested {
            self.resume_manual_sync(cx);
            return;
        }
        if manual {
            self.io.shared.requested = false;
        }
        let Some(store) = self
            .io
            .store
            .clone()
            .filter(|s| s.shared_folder() || (manual && s.can_start_history()))
        else {
            return;
        };
        if !self.folder_available(cx) || self.io.private.is_some() {
            if manual {
                self.io.error = Some(if self.io.private.is_some() {
                    "Закройте защищённую заметку перед сверкой"
                } else {
                    "Завершите редактирование и повторите сверку"
                });
                cx.notify()
            }
            return;
        }
        let left_note = self
            .io
            .shared
            .waiting
            .as_deref()
            .is_some_and(|id| self.preview_id() != Some(id));
        let watch = &mut self.io.shared;
        let force = manual
            || left_note
            || self.io.auto.error.is_some()
            || watch.error.is_some()
            || watch
                .checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(60));
        let stamp = watch.stamp.clone();
        let instance = watch.instance.clone();
        let ticket = session::epoch(cx);
        watch.probe = true;
        #[cfg(feature = "screenshots")]
        {
            if watch.probe_times.len() == 16 {
                watch.probe_times.pop_front();
            }
            watch.probe_times.push_back(Instant::now());
        }
        if manual {
            #[cfg(feature = "screenshots")]
            if choices.is_none() {
                watch.manual_checks += 1;
            }
            watch.busy = true;
            self.io.error = None;
            cx.notify();
        }
        let task = cx.background_spawn(async move {
            let result = store.folder_stamp();
            (store, result)
        });
        cx.spawn(async move |view, cx| {
            let (store, result) = task.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx)
                    || !Rc::ptr_eq(&instance, &v.io.shared.instance)
                    || !v
                        .io
                        .store
                        .as_ref()
                        .is_some_and(|s| s.path() == store.path())
                {
                    return;
                }
                v.io.shared.probe = false;
                v.io.shared.busy = false;
                let stale = !v.io.store.as_ref().is_some_and(|s| s.same_snapshot(&store));
                if v.repeat_folder_check(
                    manual && choices.is_none() && (stale || v.io.auto.dirty()),
                    cx,
                ) {
                    return;
                }
                if !v.folder_available(cx) || stale {
                    if manual {
                        cx.notify()
                    }
                    return;
                }
                let now = match result {
                    Ok(s) => s,
                    Err(e) => {
                        if manual || v.io.shared.error != Some(e) {
                            v.io.shared.error = Some(e);
                            cx.notify()
                        }
                        return;
                    }
                };
                if !force && stamp == now {
                    return;
                }
                v.plan_shared(store, now, choices, manual, cx);
            });
        })
        .detach();
    }

    fn plan_shared(
        &mut self,
        store: Store,
        stamp: Option<FolderStamp>,
        choices: Option<SharedChoices>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(window) = self.access.window else {
            return;
        };
        self.io.shared.probe = true;
        let instance = self.io.shared.instance.clone();
        let ticket = session::epoch(cx);
        let retry = manual && choices.is_none();
        let resume = choices.is_none();
        let deferred = self.io.shared.deferred.clone();
        let choices = choices.or_else(|| {
            let watch = &self.io.shared;
            watch
                .conflict
                .as_ref()
                .map(|c| &c.choices)
                .or(watch.draft.as_ref())
                .cloned()
        });
        let seq = self.io.auto.seq;
        let board = self.board.revision();
        let layout = Layout::capture(&self.maps[FOLDERS..]);
        if manual {
            self.io.shared.busy = true;
            cx.notify()
        }
        let task = cx.background_spawn(async move {
            let result = if manual && store.can_start_history() {
                store.start_history(&layout)
            } else if resume {
                store.resume_folder(&layout, choices.as_ref(), deferred.as_deref())
            } else {
                store.plan_folder(&layout, choices.as_ref())
            };
            (store, result)
        });
        cx.spawn(async move |view, cx| {
            let (store, result) = task.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| {
                    if !session::valid(ticket, cx) || !Rc::ptr_eq(&instance, &v.io.shared.instance)
                        || !v.io.store.as_ref().is_some_and(|s| s.path() == store.path())
                    {
                        return;
                    }
                    v.io.shared.probe = false;
                    v.io.shared.busy = false;
                    let stale = !v.io.store.as_ref().is_some_and(|s| s.same_snapshot(&store))
                        || v.io.auto.seq != seq
                        || v.board.revision() != board;
                    if v.repeat_folder_check(retry && (stale || v.io.auto.dirty()), cx) {
                        return;
                    }
                    if !v.folder_available(cx) || v.io.private.is_some() || stale {
                        if manual {
                            v.io.error = Some("Данные изменились. Повторите сверку");
                            cx.notify()
                        }
                        return;
                    }
                    let wait_id = match &result {
                        Ok(FolderPlan::Ready(p)) if !manual || v.search.open => v
                            .preview_id()
                            .filter(|id| p.changes_note(id))
                            .map(str::to_owned),
                        _ => None,
                    };
                    let state = &mut v.io.shared;
                    let old = state.label();
                    state.checked = Some(Instant::now());
                    state.stamp = stamp;
                    state.error = None;
                    state.waiting = wait_id;
                    let previous = state.conflict.take();
                    let profile = v.library.profile.as_ref();
                    if result.is_ok() {
                        state.draft = None;
                    }
                    match result {
                        Err(e) => {
                            if let Some(c) = previous {
                                state.draft = Some(c.choices);
                            }
                            state.error = Some(e);
                        }
                        Ok(FolderPlan::Current) => {
                            state.ready = true;
                            if !state.remember(&store, profile, None) {
                                v.notice = Some(MARKER_WARNING);
                            }
                        }
                        Ok(FolderPlan::Conflict(mut c)) => {
                            if let Some(old) = previous.filter(|old| c.same_step(old)) {
                                // An automatic probe may overlap a radio click.
                                if resume {
                                    c.choices = old.choices;
                                }
                                c.comparison = old.comparison;
                            } else {
                                state.comparison_scroll.set_offset(Point::default());
                            }
                            let recorded = state.remember(&store, profile, Some(c.incoming_revision()));
                            state.conflict = Some(c);
                            if !recorded {
                                v.notice = Some(MARKER_WARNING);
                            } else if old != state.label() && !v.access.menu {
                                v.notice = Some(CONFLICT_HINT)
                            }
                        }
                        Ok(FolderPlan::Ready(_)) if state.waiting.is_some() => {
                            if old!=state.label(){
                                v.notice=Some("Заметка изменилась в папке. Обновите её через статус внизу слева");
                            }
                        }
                        Ok(FolderPlan::Ready(commit)) => {
                            v.library.sealed_preview = None;
                            v.publish_shared(*commit, w, cx);
                            return;
                        }
                    }
                    if v.library.sealed_preview.as_ref().is_some_and(|form|
                        !state.conflict.as_ref().is_some_and(|c| form.matches(c))
                    ) {
                        v.library.sealed_preview = None;
                    }
                    if manual || v.access.menu || old != v.io.shared.label() {
                        cx.notify()
                    }
                });
            });
        })
        .detach();
    }

    fn publish_shared(
        &mut self,
        commit: videron_map::storage::FolderCommit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let window = w.window_handle();
        let keep_status = self.viewing_sync_status();
        self.access.writing = true;
        self.io.shared.busy = true;
        self.io.busy = Some("Применяю изменения папки…");
        // Keep the search input (including its IME and selection) live while
        // the commit is running. It never writes to the workspace.
        let prior = if self.search.open {
            None
        } else {
            let prior = w.focused(cx);
            self.focus.focus(w, cx);
            prior
        };
        let projection = self.prepare_shared_map();
        let job = cx.background_spawn(async move {
            commit.commit().map(|file| {
                let rebased = projection.map(|compare| compare(&file.store));
                (file, rebased)
            })
        });
        cx.spawn(async move |view, cx| {
            let result = job.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| {
                    v.io.busy = None;
                    v.io.shared.busy = false;
                    match result {
                        Err(e) => {
                            v.io.shared.error = Some(e);
                            v.notice = Some(e);
                            if !v.shielded()
                                && !session::pending(cx)
                                && let Some(f) = prior.filter(|f| f.is_rendered(w))
                            {
                                f.focus(w, cx)
                            }
                        }
                        Ok((file, rebased)) => {
                            let recorded =
                                v.io.shared
                                    .remember(&file.store, v.library.profile.as_ref(), None);
                            let id = v.preview_id().map(str::to_owned);
                            let folder = v.maps[v.idx].id.clone();
                            let floating = v.explorer.pane.open;
                            let camera = v.scene().camera;
                            let tabs = v.take_tab_state();
                            if v.access.menu && !keep_status {
                                v.dismiss_session_menu(w, cx)
                            }
                            // Installing a merged projection of this same copy
                            // need not discard its potentially large server index.
                            let transfer = &mut v.library.server.transfer;
                            let same = !transfer.busy
                                && transfer
                                    .link
                                    .as_ref()
                                    .is_some_and(|l| l.matches(&file.store));
                            let prior_transfer = same.then(|| std::mem::take(transfer));
                            let look = v.take_look_order(&file.store, cx);
                            // Sample at publication, after any last keystrokes.
                            // Never keep query text or playback across a lock
                            // or a change of workspace identity.
                            let same_space = !v.shielded()
                                && !session::pending(cx)
                                && v.io
                                    .store
                                    .as_ref()
                                    .and_then(Store::undo_space)
                                    .is_some_and(|old| Some(old) == file.store.undo_space());
                            let search =
                                same_space.then(|| v.take_shared_search(&file, rebased, cx));
                            let playback = same_space.then(|| v.route_playback()).flatten();
                            v.install_file(*file, id.as_deref(), cx);
                            if let Some(transfer) = prior_transfer {
                                v.library.server.transfer = transfer;
                            }
                            v.restore_tab_state(tabs);
                            if id.is_none()
                                && let Some(i) = v
                                    .maps
                                    .iter()
                                    .enumerate()
                                    .skip(FOLDERS)
                                    .find_map(|(i, m)| (m.id == folder).then_some(i))
                            {
                                v.navigate_in(i, None, floating);
                                v.rebuild_path();
                                v.scene_mut().camera = camera;
                                v.seen[i] = true;
                            }
                            if let Some(order) = look {
                                v.restore_look_order(order, cx);
                            }
                            if let Some(playback) = playback {
                                v.restore_playback(playback);
                            }
                            if let Some(search) = search {
                                v.restore_shared_search(search, w, cx);
                            }
                            v.io.shared.ready = true;
                            v.notice =
                                v.io.store
                                    .as_ref()
                                    .and_then(Store::recovery_warning)
                                    .or((!recorded).then_some(MARKER_WARNING))
                                    .or(Some("Изменения из папки применены"));
                            if !v.shielded() && !session::pending(cx) {
                                v.sync_editor(w, if v.dark(w) { DARK } else { LIGHT }, cx);
                            }
                        }
                    }
                    v.wrote(cx);
                    if v.library.server.transfer.link.is_some()
                        && v.io.shared.ready
                        && v.io.shared.error.is_none()
                    {
                        v.poll_project(false, cx);
                    }
                });
            });
        })
        .detach();
        cx.notify();
    }
}
