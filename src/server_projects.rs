//! Selection and transfer of the active local working copy. A completed
//! network job can never install a projection over a newer editor session.
use super::*;
use library_ui::Page;
use std::path::PathBuf;
use videron_map::sync_server::Project as Entry;
use zeroize::Zeroizing;
#[path = "server_events.rs"]
mod events;
#[path = "server_management.rs"]
mod management;
pub(super) use management::{Action, Panel};
use management::{Outcome, Work};
use std::time::Duration;
use videron_map::{
    save_layout::Layout,
    storage::Store,
    sync_server::{
        Error,
        project::{Cache, Cancel, Link, Project, WorkingCopy},
    },
};

#[derive(Default)]
pub(super) struct Form {
    pub confirm: Option<String>,
    pub panel: Option<Panel>,
    pub folder: Option<PathBuf>,
    pub previous: Option<PathBuf>,
    pub copies: Vec<WorkingCopy>,
    pub copy: bool,
    pub compact: Option<Link>,
    pub status: &'static str,
    pub sending: bool,
    pub job: Option<Cancel>,
    pub error: Option<Error>,
    pulse: Option<Task<()>>,
}
impl Form {
    pub fn active(&self) -> bool {
        self.confirm.is_some() || self.job.is_some() || self.panel.is_some()
    }
}
impl Drop for Form {
    fn drop(&mut self) {
        if let Some(token) = &self.job {
            token.stop()
        }
    }
}
#[derive(Default)]
pub(super) struct Transfer {
    pub link: Option<Link>,
    pub error: Option<Error>,
    pub busy: bool,
    pub requested: bool,
    // Periodic safety checks keep the last acknowledgement visible.
    checking: bool,
    #[cfg(feature = "screenshots")]
    pub manual_exchanges: usize,
    #[cfg(feature = "screenshots")]
    pub traffic: (u64, u64, usize),
    pub checked: Option<Instant>,
    /// Wall time of a successful exchange for this binding, not a poll
    /// attempt or a guarantee that edits made afterwards were delivered.
    pub last_success_ms: Option<i64>,
    ack: Option<[u8; 32]>,
    discovered: bool,
    cache: Cache,
    // Keep the last confirmed count visible while the worker owns the cache.
    pub(super) versions: Option<usize>,
    pub(super) rolling: bool,
    events: events::Events,
    #[cfg(feature = "screenshots")]
    pub notified_at: Option<Instant>,
    cancel: Cancel,
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.stop_listening();
        self.cancel.stop()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Delivery {
    Synced,
    Offline,
    Paused,
    Protected,
    Pending(&'static str),
    Warning(&'static str),
}

impl Delivery {
    pub fn label(self) -> &'static str {
        match self {
            Self::Synced => "Синхронизировано",
            Self::Offline => "Нет подключения",
            Self::Paused => "Обмен приостановлен",
            Self::Protected => "Ввести пароль…",
            Self::Pending(label) | Self::Warning(label) => label,
        }
    }
}

// Only wake a visible progress counter when the worker actually advanced.
// The task lives with this particular form or relocation.
pub(super) fn progress_task(
    cx: &mut Context<MapView>,
    current: fn(&MapView) -> Option<&Cancel>,
) -> Task<()> {
    cx.spawn(async move |view, cx| {
        let mut last = (0, 0);
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            if view
                .update(cx, |v, cx| {
                    let Some(job) = current(v) else {
                        return false;
                    };
                    let next = job.progress();
                    if next != last {
                        last = next;
                        cx.notify()
                    }
                    true
                })
                .ok()
                != Some(true)
            {
                break;
            }
        }
    })
}

impl MapView {
    pub(super) fn reset_project_watch(&mut self) {
        self.library.server.transfer = Default::default();
        self.library.server.form = Default::default();
    }
    pub(super) fn server_delivered(&self) -> bool {
        let t = &self.library.server.transfer;
        t.link.is_some()
            && self.library.server.online()
            && t.error.is_none()
            && !self.io.auto.dirty()
            && self.io.auto.error.is_none()
            && self.io.shared.ready
            && self.io.shared.conflict.is_none()
            && self.io.shared.waiting.is_none()
            && self.io.shared.error.is_none()
            && self
                .io
                .store
                .as_ref()
                .is_some_and(|s| Some(s.server_version()) == t.ack)
    }
    pub(super) fn delivery(&self) -> Delivery {
        use Delivery::*;
        let server = &self.library.server;
        let t = &server.transfer;
        let folder = &self.io.shared;
        if folder.conflict.is_some()
            || folder.error.is_some()
            || folder.waiting.is_some()
            || folder.deferred.is_some()
        {
            return Warning(folder.label());
        }
        if self.io.auto.error.is_some() {
            return Warning("Не удалось сохранить");
        }
        if self.io.auto.dirty() {
            return Pending(self.io.auto.feedback().label());
        }
        let current = self.io.store.as_ref().and_then(|store| {
            server
                .links
                .iter()
                .chain(t.link.iter())
                .find(|l| l.matches(store))
        });
        if server.denied || (server.error.is_some() && server.error != Some(Error::Offline)) {
            return Warning("Проверить подключение");
        }
        if server.busy && !server.online() {
            return Pending("Проверяю сервер…");
        }
        if !server.online() || server.access.is_none() {
            return Offline;
        }
        let Some(link) = current else {
            return Warning("Проверить подключение");
        };
        if !server.permits(link) {
            return Paused;
        }
        match t.error {
            Some(Error::Offline) => return Offline,
            Some(Error::Protected) => return Protected,
            Some(_) => return Warning("Проверить обмен"),
            None => (),
        }
        if t.requested
            || t.checking
            || t.events.triggered.is_some()
            || t.busy && matches!(self.library.page, Page::Server)
            || folder.busy
            || folder.requested
            || !folder.ready
        {
            return Pending("Сверяю с сервером…");
        }
        if t.link.as_ref() == Some(link) && self.server_delivered() {
            Synced
        } else if t.busy {
            Pending("Сверяю с сервером…")
        } else {
            Pending("Ожидает отправки")
        }
    }
    pub(super) fn enter_project(
        &mut self,
        id: String,
        publish: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.library.server;
        let Some(entry) = state.projects().iter().find(|p| p.id == id) else {
            return;
        };
        if publish && state.form.confirm.as_ref() != Some(&id) || !publish && state.form.active() {
            return;
        }
        let work = if publish {
            Work::Publish(id)
        } else {
            Work::Open(entry.clone())
        };
        self.begin_project_job(work, w, cx)
    }

    fn begin_project_job(&mut self, work: Work, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let Some(store) = self.io.store.clone() else {
            return;
        };
        let state = &mut self.library.server;
        if !matches!(self.library.page, Page::Server)
            || !state.online()
            || state.busy
            || state.form.job.is_some()
        {
            return;
        }
        let Some(access) = state.access.clone() else {
            return;
        };
        let snapshot = work.needs_snapshot();
        let switching = matches!(
            work,
            Work::Open(_)
                | Work::List(_)
                | Work::Existing(..)
                | Work::Create(..)
                | Work::StartEmpty(..)
                | Work::Publish(_)
        );
        if snapshot
            && (self.io.auto.dirty()
                || self.io.auto.error.is_some()
                || self.io.shared.conflict.is_some()
                || self.io.shared.waiting.is_some()
                || self.io.shared.error.is_some()
                || self.io.private.is_some())
        {
            self.io.error = Some("Завершите сохранение и сверку пространства перед публикацией");
            cx.notify();
            return;
        }
        let folder = state.form.folder.clone();
        if let (Work::Open(entry), Some(dest)) = (&work, &folder)
            && !matches!(state.form.panel, Some(Panel::Copies(_)))
            && state
                .links
                .iter()
                .any(|l| l.id() == entry.id && l.matches(&store))
        {
            self.focus.focus(w, cx);
            self.relocate_workspace(store.path().to_owned(), dest.clone(), cx);
            return;
        }
        let ticket = session::epoch(cx);
        let token = Cancel::default();
        let is_create = matches!(work, Work::Create(..));
        let refresh = !switching || is_create;
        state.form.status = work.label();
        state.form.sending = snapshot || matches!(work, Work::Create(..) | Work::StartEmpty(..));
        state.form.job = Some(token.clone());
        state.form.error = None;
        state.form.pulse = Some(progress_task(cx, |v| v.library.server.form.job.as_ref()));
        let cancel = token.clone();
        let layout = snapshot.then(|| Layout::capture(&self.maps[FOLDERS..]));
        let window = w.window_handle();
        self.focus.focus(w, cx);
        let task = cx.background_spawn(async move {
            work.run(
                &dir,
                &access,
                cancel,
                folder.as_deref(),
                layout.as_ref().map(|l| (&store, l)),
            )
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| {
                    if !session::valid(ticket, cx) || v.shielded() {
                        return;
                    }
                    if token.stopped() || !matches!(v.library.page, Page::Server) {
                        if refresh
                            && v.library.server.access.is_some()
                            && !v.library.server.form.active()
                        {
                            v.refresh_server(true, cx);
                        }
                        return;
                    }
                    v.finish_project_job(result, refresh, w, cx)
                });
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_project_job(
        &mut self,
        result: Result<Outcome, Error>,
        refresh: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(
            result,
            Err(Error::Auth) | Ok(Outcome::Reserved(Error::Auth))
        ) {
            self.server_denied(cx);
            return;
        }
        let state = &mut self.library.server;
        state.form.job = None;
        state.form.pulse = None;
        let stale = matches!(
            result,
            Err(Error::Missing | Error::Changed | Error::Deleted)
        );
        if matches!(result, Ok(Outcome::Empty(_))) {
            state.form.panel = None;
            self.library.name = None;
        } else if result.is_ok() || stale {
            state.form = Form::default();
            self.library.name = None;
            self.library.passwords = None;
        }
        match result {
            Ok(Outcome::Empty(id)) => state.form.confirm = Some(id),
            Ok(Outcome::Copies(entry, copies)) => {
                if state.projects().contains(&entry) {
                    state.form.copies = copies;
                    state.form.panel = Some(Panel::Copies(entry.clone()));
                    self.library.name = Some(library_ui::field(
                        Some(entry.display_name(crate::tr_owned)),
                        self.dark(w),
                        cx,
                    ));
                } else {
                    self.io.error = Some(Error::Changed.message());
                }
            }
            Ok(Outcome::Ready(link, pass)) => {
                state.links.retain(|l| l.id() != link.id());
                state.links.push(link.clone());
                if self.io.store.as_ref().is_some_and(|s| link.matches(s)) {
                    self.dismiss_session_menu(w, cx);
                    self.reset_project_watch();
                    self.io.shared.binding = folder_sync::Binding::Linked;
                    self.library.server.visit = Some(link.clone());
                    self.library.server.transfer.link = Some(link);
                    self.poll_project(true, cx);
                } else {
                    self.switch_to(session::Target::Server(Box::new(link), pass), cx)
                }
            }
            Ok(Outcome::Reserved(e)) => {
                state.form.error = Some(e);
                self.io.error =
                    Some("Проект создан. Обновите список и откройте его для завершения настройки.");
            }
            Ok(Outcome::Renamed(updated)) => {
                if let Some(item) = state
                    .live
                    .as_mut()
                    .and_then(|c| c.projects.iter_mut().find(|p| p.id == updated.id))
                {
                    *item = updated;
                }
                self.notice = Some("Название на сервере изменено");
            }
            Ok(Outcome::Removed(entry)) => {
                if let Some(conn) = state.live.as_mut() {
                    conn.projects.retain(|p| p.id != entry.id)
                }
                if self.io.store.as_ref().is_some_and(|s| {
                    state
                        .links
                        .iter()
                        .any(|l| l.id() == entry.id && l.matches(s))
                }) {
                    self.io.shared.binding = folder_sync::Binding::Folder;
                }
                state.forget_project(&entry.id);
                if let Some(panel) = &mut state.audit {
                    panel.details = None;
                }
                self.notice = Some("Проект удалён с сервера. Локальные файлы сохранены");
            }
            Ok(Outcome::Detached(link)) => {
                if self.io.store.as_ref().is_some_and(|s| link.matches(s)) {
                    self.io.shared.binding = folder_sync::Binding::Folder;
                }
                state.forget_project(link.id());
                self.notice = Some("Обмен отключён на этом ПК. Проект на сервере сохранён");
            }
            Err(e) => {
                state.form.error = Some(e);
                if e == Error::Changed {
                    self.io.error =
                        Some("Проверьте актуальные данные проекта и подтвердите действие заново");
                }
            }
        }
        if refresh || stale {
            self.refresh_server(true, cx)
        }
        cx.notify()
    }

    pub(super) fn toggle_project_automatic(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        let state = &mut self.library.server;
        let Some(link) = state.links.iter().find(|l| l.matches(store)).cloned() else {
            return;
        };
        let enabled = !state.automatic.enabled(link.path());
        let was_active = state.permits(&link);
        match state.automatic.set(&dir, &link, enabled) {
            Ok(()) => {
                state.preference_revision += 1;
                if !enabled && was_active {
                    state.visit = Some(link);
                } else if enabled && !was_active && !link.paused() && state.online() {
                    self.resume_project(w, cx);
                }
            }
            Err(error) => {
                self.io.error = Some(error.message());
                self.refresh_server(true, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn resume_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        let state = &mut self.library.server;
        if !state.online() || state.transfer.busy || state.denied {
            return;
        }
        let Some(link) = state
            .links
            .iter()
            .find(|l| l.matches(store) && !l.paused())
            .cloned()
        else {
            return;
        };
        state.visit = Some(link.clone());
        state.transfer.link = Some(link);
        state.transfer.requested = true;
        self.flush_for_sync(w, cx);
    }

    pub(super) fn pause_project(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let t = &mut self.library.server.transfer;
        if let Some(link) = &t.link {
            t.cancel.stop();
            match link.pause(&dir) {
                Ok(()) => {
                    *t = Default::default();
                    if let Some(access) = &self.library.server.access {
                        self.library.server.links =
                            Link::approved(&dir, access).unwrap_or_default();
                    }
                    self.library.server.visit = None;
                    self.notice = Some("Обмен приостановлен. Копии сохранены")
                }
                Err(e) => {
                    *t = Default::default();
                    self.io.error = Some(e.message())
                }
            }
            cx.notify()
        }
    }

    // One background job per active copy. Autosave continues while the HTTP
    // request is in flight. Acknowledgement belongs to the saved digest only.
    pub(super) fn poll_project(&mut self, manual: bool, cx: &mut Context<Self>) -> bool {
        self.exchange_project(manual, None, cx)
    }

    // This is a delivery check, not a new sign-in, discovery or link operation.
    // The local copy stays authoritative when the network deadline expires.
    pub(super) fn pending_server_on_close(
        &mut self,
        sent: &mut bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = &self.library.server;
        if !state.online() || state.denied || state.access.is_none() {
            return false;
        }
        let Some(store) = self.io.store.as_ref().filter(|s| s.shared_folder()) else {
            return false;
        };
        let t = &state.transfer;
        if t.busy {
            return true;
        }
        if *sent
            || (t.ack == Some(store.server_version()) && !t.requested)
            || t.error.is_some_and(|e| e != Error::Changed)
            || self.io.shared.conflict.is_some()
            || self.io.shared.waiting.is_some()
            || self.io.shared.error.is_some()
        {
            return false;
        }
        let Some(link) = state
            .links
            .iter()
            .find(|l| l.matches(store))
            .or(t.link.as_ref())
            .filter(|l| state.permits(l) && l.matches(store))
            .cloned()
        else {
            return false;
        };
        if self.io.shared.busy {
            return true;
        }
        *sent = self.exchange_project(false, Some(link), cx);
        *sent
    }

    fn exchange_project(
        &mut self,
        manual: bool,
        final_link: Option<Link>,
        cx: &mut Context<Self>,
    ) -> bool {
        let final_send = final_link.is_some();
        if self.shielded()
            || session::pending(cx)
            || (!final_send && self.io.closing)
            || self.access.writing
            || self.io.shared.busy
            || (!final_send && self.io.shared.requested)
            || self.io.auto.dirty()
            || self.io.auto.error.is_some()
            || (!final_send && self.io.busy.is_some())
            || !self.library.server.online()
            || self.library.protection.is_some()
            || self.library.server.form.job.is_some()
            || (!final_send && self.library.server.form.active())
            || matches!(self.library.page, Page::Copy(_))
        {
            return false;
        }
        let Some(dir) = self.server_dir() else {
            return false;
        };
        let Some(store) = self.io.store.clone().filter(Store::shared_folder) else {
            return false;
        };
        let Some(access) = self.library.server.access.clone() else {
            return false;
        };
        // The device login is not permission to exchange a manual copy.
        // On a one-visit connection, recheck the full link in the worker.
        let state = &self.library.server;
        let visit = if state.automatic.enabled(store.path()) {
            None
        } else {
            let Some(link) = state
                .visit
                .as_ref()
                .filter(|l| l.matches(&store) && state.permits(l))
            else {
                return false;
            };
            Some(link.clone())
        };
        let t = &mut self.library.server.transfer;
        if t.busy {
            return true;
        }
        // A click during a save or an exchange belongs to the next request.
        // An automatic wakeup can consume it too, with manual semantics.
        let requested = std::mem::take(&mut t.requested);
        let manual = manual || requested;
        #[cfg(feature = "screenshots")]
        if requested {
            t.manual_exchanges += 1;
        }
        if !manual && t.error == Some(Error::Protected) {
            return false;
        }
        if t.discovered && t.link.is_none() && !manual && !final_send && t.error.is_none() {
            return false;
        }
        if !manual
            && t.error == Some(Error::Rate)
            && t.checked
                .is_some_and(|c| c.elapsed() < Duration::from_secs(60))
        {
            return false;
        }
        let ticket = session::epoch(cx);
        t.stop_listening();
        t.busy = true;
        let token = t.cancel.clone();
        let cancel = token.clone();
        let mut cache = std::mem::take(&mut t.cache);
        let version = store.server_version();
        // A newly saved revision needs visible feedback even when the
        // exchange itself was scheduled automatically. Quiet polls do not.
        let announce = manual
            || t.events.triggered.is_some()
            || (t.link.is_some() && t.error.is_none() && t.ack != Some(version));
        t.checking = announce;
        let expected = final_link
            .map(Some)
            .or_else(|| requested.then(|| t.link.clone()));
        let job = cx.background_spawn(async move {
            let link = Link::for_store(&dir, &access, &store).and_then(|link| {
                if visit
                    .as_ref()
                    .is_some_and(|approved| link.as_ref() != Some(approved))
                    || expected.is_some_and(|prior| prior != link)
                {
                    return Err(Error::Changed);
                }
                Ok(link)
            });
            let result = match &link {
                Ok(Some(l)) => {
                    Project::new(&dir, &access, l.id(), cancel).exchange(l, &store, &mut cache)
                }
                Ok(None) => Ok(Default::default()),
                Err(e) => Err(*e),
            };
            (link.ok().flatten(), cache, result)
        });
        cx.spawn(async move |view, cx| {
            let (link, cache, stats) = job.await;
            let result = stats.map(|s| s.downloaded != 0);
            let _ = view.update(cx, |v, cx| {
                if token.stopped() || !session::valid(ticket, cx) {
                    return;
                }
                if result == Err(Error::Auth) {
                    v.server_denied(cx);
                    return;
                }
                let f = &mut v.library.server.transfer;
                #[cfg(feature = "screenshots")]
                if let Ok(stats) = stats && link.is_some() {
                    f.traffic.0 += stats.sent;
                    f.traffic.1 += stats.received;
                    f.traffic.2 += 1;
                }
                let ack = (link.as_ref().is_some_and(|l|cache.cursor(l).is_some()) && result.is_ok()).then_some(version);
                let changed = f.link != link || f.error != result.err() || f.ack != ack;
                f.busy = false;
                f.checking = false;
                f.checked = Some(Instant::now());
                f.discovered = true;
                f.error = result.err();
                f.ack = ack;
                if ack.is_some() {
                    f.last_success_ms = Some(jiff::Timestamp::now().as_millisecond());
                } else if f.link != link {
                    f.last_success_ms = None;
                }
                if f.link != link {
                    f.requested = false;
                }
                let previous_versions = f.versions;
                f.versions = link.as_ref().and_then(|l| cache.versions(l));
                let rolling = link.as_ref().is_some_and(|l|cache.rolling_history(l));
                let changed = changed || previous_versions != f.versions || f.rolling!=rolling;
                f.rolling=rolling;
                f.link = link;
                f.cache = cache;
                let saved_during_exchange = f.link.is_some()
                    && (result.is_ok() || result == Err(Error::Changed))
                    && v.io
                        .store
                        .as_ref()
                        .is_some_and(|s| s.server_version() != version);
                if result == Ok(true) {
                    // Do not mark the new head as applied until the folder
                    // has been read, even on coarse timestamp filesystems.
                    v.io.shared.invalidate();
                }
                // The close task owns the only follow-up. Do not refresh the
                // catalog or apply a remote projection while the UI is closing.
                if v.io.closing {
                    return;
                }
                if changed && result == Err(Error::Protected) {
                    v.notice = Some("На сервере включена защита. Введите пароль пространства для продолжения обмена");
                }
                if announce || changed || matches!(v.library.page, Page::Server) {
                    cx.notify()
                }
                if changed
                    && matches!(
                        result,
                        Err(Error::Offline
                            | Error::Certificate
                            | Error::Policy
                            | Error::Deleted
                            | Error::Missing)
                    )
                {
                    v.refresh_server(true, cx);
                }
                if (saved_during_exchange || v.library.server.transfer.requested)
                    && v.poll_project(false, cx)
                {
                    return;
                }
                v.listen_project(cx);
                v.check_folder(false, None, cx);
            });
        })
        .detach();
        if announce {
            cx.notify()
        }
        true
    }
}
