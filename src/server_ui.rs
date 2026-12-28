//! Connection lifecycle is independent from the local folder's write queue.
use super::*;
use library_ui::{Command, Page, field, field_with_hint};
use std::{path::PathBuf, time::Duration};
use videron_map::sync_server::{
    self as server, Access, Connection, Error, Project, address::Prefs,
};
use zeroize::Zeroizing;
#[path = "server_audit.rs"]
pub(crate) mod audit;
#[path = "server_devices.rs"]
mod devices;
pub(super) use devices::{Action as DeviceAction, Devices};

#[derive(Default)]
pub(super) struct State {
    pub form: server_projects::Form,
    pub links: Vec<server::project::Link>,
    pub transfer: server_projects::Transfer,
    pub automatic: server::project::AutoConnect,
    pub preference_revision: u64,
    /// Explicit connection to the current copy, never persisted across visits.
    pub visit: Option<server::project::Link>,
    pub unlock_visit: Option<server::project::Link>,
    pub devices: Option<Devices>,
    pub audit: Option<audit::Panel>,
    pub backups: Option<backup_ui::Panel>,
    pub denied: bool,
    pub pair: bool,
    pub details: bool,
    pub busy: bool,
    pub live: Option<Connection>,
    /// Session-only display data. Never reused to authenticate or choose a transport.
    pub last_exchange: Option<String>,
    pub access: Option<Access>,
    pub error: Option<Error>,
    pub remembered: bool,
    pub strict: bool,
    pub password: Option<Entity<ink_text::CaptionInput>>,
    pending_login: bool,
    generation: u64,
    timer: Option<Task<()>>,
    retries: u8,
}
impl State {
    pub fn online(&self) -> bool {
        self.live.is_some() && self.error.is_none()
    }
    pub fn permits(&self, link: &server::project::Link) -> bool {
        !link.paused() && (self.automatic.enabled(link.path()) || self.visit.as_ref() == Some(link))
    }
    pub(super) fn forget_project(&mut self, id: &str) {
        self.links.retain(|l| l.id() != id);
        self.visit.take_if(|link| link.id() == id);
        self.unlock_visit.take_if(|link| link.id() == id);
        if self.transfer.link.as_ref().is_some_and(|l| l.id() == id) {
            self.transfer = Default::default()
        }
    }
    pub fn project_for(&self, path: &std::path::Path) -> Option<(&Project, bool)> {
        let link = self.links.iter().find(|l| l.path() == path)?;
        Some((
            self.projects().iter().find(|p| p.id == link.id())?,
            !self.permits(link),
        ))
    }
    pub fn projects(&self) -> &[Project] {
        self.live
            .as_ref()
            .map(|c| c.projects.as_slice())
            .unwrap_or_default()
    }
    pub fn leave_form(&mut self) {
        if self.pending_login {
            self.generation += 1;
            self.pending_login = false;
            self.busy = false;
        }
        if self.access.is_none() {
            self.error = None;
        }
        self.devices = None;
        self.audit = None;
        self.backups = None;
        self.form = Default::default();
        self.password = None;
        self.pair = false;
        self.details = false;
    }
    pub fn status(&self) -> &'static str {
        if self.busy {
            "Проверяю сервер…"
        } else if self.online() {
            "Сервер подключён"
        } else if self.denied {
            "Доступ закрыт · Войти снова"
        } else if self.error == Some(Error::Offline) {
            "Сервер недоступен"
        } else if self.error.is_some() {
            "Проверить подключение"
        } else {
            "Подключиться к серверу…"
        }
    }
}
impl MapView {
    pub(super) fn server_dir(&self) -> Option<PathBuf> {
        Some(
            self.library
                .profile
                .as_ref()?
                .personal()
                .parent()?
                .to_owned(),
        )
    }
    pub(super) fn resume_server(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let ticket = session::epoch(cx);
        let seq = self.library.server.generation;
        let job = cx.background_spawn(async move {
            let pref = Prefs::load(&dir);
            if pref.address.is_empty() || !server::remembered(&dir, &pref.address)? {
                return Ok::<_, Error>(None);
            }
            Ok(server::restore(&dir, &pref.address)?.map(|access| (access, pref.strict)))
        });
        cx.spawn(async move |view, cx| {
            let result = job.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx)
                    || v.library.server.generation != seq
                    || matches!(v.library.page, Page::Server)
                {
                    return;
                }
                match result {
                    Ok(Some((access, strict))) => {
                        v.library.server.strict = strict;
                        v.library.server.access = Some(access);
                        v.library.server.remembered = true;
                        v.refresh_server(false, cx);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        v.notice = Some(e.message());
                        cx.notify()
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn open_server(&mut self, pair: bool, w: &mut Window, cx: &mut Context<Self>) {
        let existing_address = if matches!(self.library.page, Page::Server)
            && self.library.server.password.is_some()
        {
            self.library.name.clone()
        } else {
            None
        };
        self.library.page = Page::Server;
        let Some(dir) = self.server_dir() else {
            self.io.error = Some(Error::Settings.message());
            return;
        };
        let dark = self.dark(w);
        let state = &mut self.library.server;
        if state.access.is_some() || state.busy {
            self.focus.focus(w, cx);
            return;
        }
        state.pair = pair;
        state.error = None;
        let name = existing_address.unwrap_or_else(|| {
            let pref = Prefs::load(&dir);
            state.strict = pref.strict;
            field_with_hint(
                Some(pref.address),
                "sync.example.org или 192.168.1.5:8743",
                dark,
                cx,
            )
        });
        let hint = if pair {
            "videron-sync://…"
        } else {
            "Пароль, заданный при установке"
        };
        let password = field_with_hint(None, hint, dark, cx);
        if pair || !name.read(cx).as_str().is_empty() {
            password.read(cx).focus_handle(cx).focus(w, cx)
        } else {
            name.read(cx).focus_handle(cx).focus(w, cx)
        }
        self.library.name = Some(name);
        self.library.server.password = Some(password);
    }

    pub(super) fn server_key(
        &mut self,
        k: &Keystroke,
        held: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(panel) = &self.library.server.devices {
            let action = match k.key.as_str() {
                "escape" => DeviceAction::Back,
                "enter" if panel.password.is_some() => DeviceAction::Verify,
                "enter" if panel.target.is_none() => DeviceAction::Open,
                // Repeated Enter must never confirm a destructive action.
                "enter" | "tab" => return true,
                _ => return false,
            };
            if !held {
                self.catalog_action(Command::Device(action), w, cx);
            }
            return true;
        }
        if self.library.server.form.active() {
            return self.project_key(k, held, w, cx);
        }
        if self.library.server.audit.is_some() {
            if k.key == "escape" && !held {
                self.catalog_action(Command::Audit(audit::Action::Back), w, cx);
            }
            return matches!(k.key.as_str(), "escape" | "enter" | "tab");
        }
        if !matches!(k.key.as_str(), "enter" | "tab") {
            return false;
        }
        if held || self.library.server.busy {
            return true;
        }
        if let (Some(name), Some(pw)) = (&self.library.name, &self.library.server.password) {
            let address = name.read(cx).focus_handle(cx);
            let pass = pw.read(cx).focus_handle(cx);
            if !self.library.server.pair && address.is_focused(w) {
                pass.focus(w, cx);
            } else if k.key == "tab" {
                if !self.library.server.pair {
                    address.focus(w, cx)
                } else {
                    pass.focus(w, cx)
                }
            } else {
                self.catalog_action(Command::Submit, w, cx);
            }
        } else if k.key == "enter" {
            self.refresh_server(false, cx);
        }
        true
    }

    pub(super) fn submit_server(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let state = &mut self.library.server;
        if state.busy || state.access.is_some() {
            return;
        }
        let (Some(name), Some(pw)) = (&self.library.name, &state.password) else {
            return;
        };
        let address = name.read(cx).value();
        let password = Zeroizing::new(pw.read(cx).secret().unwrap_or_default().to_owned());
        let pair = state.pair;
        let strict = state.strict;
        self.focus.focus(w, cx);
        state.pending_login = true;
        self.server_run(false, cx, move || {
            if pair {
                server::pair(&dir, &password, strict)
            } else {
                server::login(&dir, &address, &password, strict, None)
            }
        });
    }
    pub(super) fn refresh_server(&mut self, quiet: bool, cx: &mut Context<Self>) {
        if self.library.server.busy
            || self.library.server.pending_login
            || self.shielded()
            || session::pending(cx)
        {
            return;
        }
        let Some(access) = self.library.server.access.clone() else {
            return;
        };
        let Some(dir) = self.server_dir() else { return };
        self.server_run(quiet, cx, move || access.check(&dir));
    }
    fn server_run(
        &mut self,
        quiet: bool,
        cx: &mut Context<Self>,
        run: impl FnOnce() -> Result<Connection, Error> + Send + 'static,
    ) {
        let Some(dir) = self.server_dir() else { return };
        let state = &mut self.library.server;
        state.generation += 1;
        state.timer = None;
        let seq = state.generation;
        let ticket = session::epoch(cx);
        state.busy = !quiet;
        if !quiet {
            state.error = None;
            cx.notify()
        }
        let profile = dir.clone();
        let revision = state.preference_revision;
        let task = cx.background_spawn(async move {
            let conn = run()?;
            let (links, removed) = if conn.catalog && conn.access.can_edit_catalog() {
                server::project::Link::prune_missing(&profile, &conn.access, &conn.projects)?
            } else {
                (
                    server::project::Link::approved(&profile, &conn.access)?,
                    Vec::new(),
                )
            };
            let automatic = server::project::AutoConnect::load(&profile)?;
            Ok::<_, Error>((conn, links, removed, automatic))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) || v.shielded() || v.library.server.generation != seq
                {
                    return;
                }
                let state = &mut v.library.server;
                let was_online = state.online();
                state.busy = false;
                let login = std::mem::take(&mut state.pending_login);
                if !login && matches!(result, Err(Error::Auth)) {
                    v.server_denied(cx);
                    return;
                }
                let mut delay = 60;
                match result {
                    Ok((conn, links, removed, automatic)) => {
                        let origin = conn.access.origin().to_owned();
                        if login {
                            let pref = Prefs {
                                address: origin.clone(),
                                strict: conn.strict,
                            };
                            if pref.confirm(&dir).is_err() {
                                state.error = Some(Error::Settings);
                                cx.notify();
                                return;
                            }
                            v.library.name = None;
                            state.password = None;
                            state.remembered = server::remembered(&dir, &origin).unwrap_or(false);
                            if state.remembered && conn.access.remember(&dir).is_err() {
                                v.io.error = Some(Error::Device.message());
                            }
                        }
                        // A quiet catalog refresh can overlap the user's local toggle.
                        let policy_changed =
                            revision == state.preference_revision && state.automatic != automatic;
                        if policy_changed {
                            state.automatic = automatic;
                        }
                        state.visit.take_if(|link| !links.contains(link));
                        let changed = policy_changed
                            || state.projects() != conn.projects
                            || state.links != links;
                        if v.io
                            .store
                            .as_ref()
                            .is_some_and(|s| removed.iter().any(|l| l.matches(s)))
                        {
                            v.io.shared.binding = folder_sync::Binding::Folder;
                            v.notice =
                                Some("Проект удалён на сервере. Рабочая копия осталась на этом ПК");
                            cx.notify();
                        }
                        if state
                            .transfer
                            .link
                            .as_ref()
                            .is_some_and(|bound| !links.contains(bound) || !state.permits(bound))
                        {
                            state.transfer = Default::default();
                        }
                        if v.io
                            .store
                            .as_ref()
                            .is_some_and(|s| links.iter().any(|l| l.matches(s)))
                        {
                            v.io.shared.binding = folder_sync::Binding::Linked;
                        }
                        state.links = links;
                        if changed {
                            cx.notify();
                        }
                        state.denied = false;
                        state.access = Some(conn.access.clone());
                        state.strict = conn.strict;
                        state.last_exchange = (!conn.tls.exchange.is_empty())
                            .then(|| format!("{} · {}", conn.tls.version, conn.tls.exchange));
                        state.live = Some(conn);
                        state.error = None;
                        state.retries = 0;
                    }
                    Err(e) => {
                        state.transfer.stop_listening();
                        state.live = None;
                        state.error = Some(e);
                        if !matches!(e, Error::Offline | Error::Rate) || state.access.is_none() {
                            cx.notify();
                            return;
                        }
                        if e == Error::Offline {
                            // Recover from a brief outage quickly for an open
                            // working copy. A catalog-only session can wait.
                            let initial = if state.transfer.link.is_some() {
                                1u64
                            } else {
                                5
                            };
                            delay = (initial << state.retries.min(6)).min(60);
                        }
                        state.retries = state.retries.saturating_add(1);
                    }
                }
                state.timer = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(delay))
                        .await;
                    let _ = view.update(cx, |v, cx| {
                        if v.library.server.generation == seq && session::valid(ticket, cx) {
                            v.refresh_server(true, cx);
                        }
                    });
                }));
                if state.online() && (!was_online || login) {
                    v.folder_network_restored(cx);
                    cx.notify();
                    return;
                }
                if !quiet || was_online != state.online() || matches!(v.library.page, Page::Server)
                {
                    cx.notify()
                }
            });
        })
        .detach();
    }

    // Only an authenticated request can invalidate a session. A bad password
    // during login or device registration must not discard an existing key.
    pub(crate) fn server_denied(&mut self, cx: &mut Context<Self>) {
        let Some(access) = self.library.server.access.take() else {
            return;
        };
        let remembered = self.library.server.remembered;
        let generation = self.library.server.generation + 1;
        // Dropping the transfer cancels its request and its live listener.
        // Leave the working folder, local saves and project links untouched.
        self.library.server = State {
            denied: true,
            generation,
            ..Default::default()
        };
        if matches!(self.library.page, Page::Server) {
            self.library.name = None;
            self.library.passwords = None;
        }
        self.notice = Some("Сервер отклонил доступ. Правки сохраняются на этом устройстве");
        if remembered && let Some(dir) = self.server_dir() {
            let job = cx.background_spawn(async move { access.forget_if_current(&dir) });
            cx.spawn(async move |view, cx| {
                if job.await.is_err() {
                    let _ = view.update(cx, |v, cx| {
                        if v.library.server.generation == generation && v.library.server.denied {
                            v.notice =
                                Some("Не удалось удалить прежний ключ входа на этом устройстве");
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
        cx.notify();
    }

    pub(super) fn server_remember(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let state = &mut self.library.server;
        let Some(access) = &state.access else { return };
        let result = if state.remembered {
            server::forget(&dir, access.origin())
        } else if state.online() {
            access.remember(&dir)
        } else {
            return;
        };
        match result {
            Ok(()) => state.remembered = !state.remembered,
            Err(e) => self.io.error = Some(e.message()),
        }
        cx.notify();
    }
    pub(super) fn server_strict(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let state = &mut self.library.server;
        if state.busy {
            return;
        }
        if let Some(access) = &state.access {
            let pref = Prefs {
                address: access.origin().into(),
                strict: !state.strict,
            };
            if pref.save(&dir).is_err() {
                self.io.error = Some(Error::Settings.message());
                return;
            }
            state.strict = pref.strict;
            state.transfer = Default::default();
            state.live = None;
            self.refresh_server(false, cx);
        } else {
            if state.strict
                && let Some(input) = &self.library.name
            {
                let pref = Prefs::load(&dir);
                if pref.strict
                    && input.read(cx).as_str().trim() == pref.address
                    && !state.pair
                    && (Prefs {
                        address: pref.address,
                        strict: false,
                    })
                    .save(&dir)
                    .is_err()
                {
                    self.io.error = Some(Error::Settings.message());
                    return;
                }
            }
            state.strict = !state.strict;
        }
        cx.notify()
    }
    pub(super) fn disconnect_server(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let state = &mut self.library.server;
        if let Some(access) = &state.access
            && state.remembered
            && let Err(e) = server::forget(&dir, access.origin())
        {
            self.io.error = Some(e.message());
            return;
        }
        let generation = state.generation + 1;
        *state = State {
            generation,
            ..Default::default()
        };
        self.open_server(false, w, cx);
    }
}
