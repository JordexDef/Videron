//! Protect the current working copy. Password entry is intentionally after
//! the server preflight, and the commit shares the session's single writer.
use super::*;
use ink_text::CaptionInput;
use library_ui::{Command, Page, field};
use std::path::Path;
use videron_map::{
    profile::Profile,
    save_layout::Layout,
    storage::{OpenFile, Store},
    sync_server::{
        Access, Error,
        project::{Cancel, Link, Project, ProtectionPolicy},
    },
};

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Open,
    Back,
    Remember,
    TouchId,
    Apply,
    Cleanup,
}

#[derive(Clone)]
pub(crate) enum Destination {
    Inline,
    Folder,
    Server(Link, ProtectionPolicy, String),
}

pub(crate) struct Form {
    pub destination: Destination,
    pub password: Entity<CaptionInput>,
    pub again: Option<Entity<CaptionInput>>,
    pub remember: bool,
    pub touch_id: Option<bool>,
    cancel: Cancel,
}
impl Drop for Form {
    fn drop(&mut self) {
        self.cancel.stop();
    }
}

const RECONNECT: &str =
    "Возобновите подключение к проекту в Videron Sync, чтобы защитить и серверную копию.";
const CHANGED: &str = "Пространство изменилось. Повторите проверку перед шифрованием.";

enum Failure {
    Local(&'static str),
    Server(Error),
}
impl From<&'static str> for Failure {
    fn from(s: &'static str) -> Self {
        Self::Local(s)
    }
}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Self::Server(e)
    }
}
impl Failure {
    fn show(self, v: &mut MapView, cx: &mut Context<MapView>) {
        let msg = match self {
            Self::Local(s) => s,
            Self::Server(e) => {
                if e == Error::Auth {
                    v.server_denied(cx);
                }
                if matches!(e, Error::ProtectionPending | Error::Protected) {
                    v.library.server.transfer.error = Some(Error::Protected);
                }
                e.message()
            }
        };
        v.io.error = Some(msg);
        v.notice = Some(msg);
    }
}

fn destination(dir: &Path, store: &Store, access: Option<Access>) -> Result<Destination, Failure> {
    if store.library() {
        return Ok(Destination::Inline);
    }
    if store.encrypted() || !(store.shared_folder() || store.can_start_history()) {
        return Err(CHANGED.into());
    }
    if !Link::bound(dir, store)? {
        return Ok(Destination::Folder);
    }
    let access = access.ok_or(RECONNECT)?;
    let link = Link::for_store(dir, &access, store)?.ok_or(RECONNECT)?;
    let project = Project::new(dir, &access, link.id(), Cancel::default());
    let policy = project.protection_policy(&link, store)?;
    Ok(Destination::Server(
        link,
        policy,
        access.origin().to_owned(),
    ))
}

struct Outcome {
    file: OpenFile,
    link: Option<Link>,
    cleanup: bool,
    warning: Option<&'static str>,
}

impl Destination {
    pub fn adopt(&self) -> bool {
        matches!(self, Self::Server(_, p, _) if p.adopt)
    }
    fn run(
        &self,
        store: &Store,
        layout: &Layout,
        profile: &mut Profile,
        access: Option<Access>,
        password: &str,
        cancel: Cancel,
        report: impl Fn(&'static str),
    ) -> Result<Outcome, Failure> {
        let dir = profile.personal().parent().ok_or(CHANGED)?.to_owned();
        if cancel.stopped() || store.changed(layout) {
            return Err(CHANGED.into());
        }
        let (file, link, cleanup) = match self {
            Self::Inline => {
                report("Шифрую и проверяю отдельное пространство…");
                (
                    store.protect_inline(profile, layout, password)?,
                    None,
                    false,
                )
            }
            Self::Folder => {
                if Link::bound(&dir, store)? {
                    return Err(CHANGED.into());
                }
                report("Шифрую заметки, вложения и историю…");
                let staged = store.prepare_protection(password)?;
                if cancel.stopped() {
                    return Err(CHANGED.into());
                }
                report("Сохраняю проверенную копию в рабочей папке…");
                let (file, cleanup) = staged.commit(&dir)?;
                (file, None, cleanup)
            }
            Self::Server(link, policy, origin) => {
                let access = access.filter(|a| a.origin() == origin).ok_or(RECONNECT)?;
                if Link::for_store(&dir, &access, store)?.as_ref() != Some(link) {
                    return Err(CHANGED.into());
                }
                let project = Project::new(&dir, &access, link.id(), cancel);
                let (new, file, cleanup) =
                    project.protect(link, store, password, *policy, report)?;
                (file, Some(new), cleanup)
            }
        };
        // A successful replace is irreversible here. Always install this
        // session, even if local preferences or OS credential storage fail.
        let mut warning = file.store.recovery_warning();
        if !matches!(self, Self::Inline) {
            profile.forget_cameras(store.path());
            if profile.activate(file.store.path(), true).is_err() {
                warning = Some(
                    "Файл зашифрован. Откройте его заново, чтобы обновить список пространств.",
                );
            }
        }
        Ok(Outcome {
            file,
            link,
            cleanup,
            warning,
        })
    }
}

impl MapView {
    pub(crate) fn protection_key(
        &mut self,
        k: &Keystroke,
        held: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(form) = self.library.protection.as_ref() else {
            return false;
        };
        match k.key.as_str() {
            "escape" => self.catalog_action(Command::Shield(Action::Back), w, cx),
            "enter" | "tab" => {
                if held {
                    return true;
                }
                let first = form.password.read(cx).focus_handle(cx);
                if let Some(again) = &form.again
                    && first.is_focused(w)
                {
                    again.read(cx).focus_handle(cx).focus(w, cx);
                } else if k.key == "tab" {
                    first.focus(w, cx)
                } else {
                    self.catalog_action(Command::Shield(Action::Apply), w, cx)
                }
            }
            _ => return false,
        }
        true
    }
    pub(crate) fn protection_action(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.io.blocked() || self.shielded() || session::pending(cx) {
            return;
        }
        match action {
            Action::Back => {
                self.library.protection = None;
                self.focus.focus(w, cx);
            }
            Action::Open => self.begin_protection(w, cx),
            Action::Remember => {
                if let Some(form) = self.library.protection.as_mut() {
                    form.remember = !form.remember
                }
            }
            Action::TouchId => {
                if let Some(form) = self.library.protection.as_mut()
                    && form.remember
                {
                    form.touch_id = form.touch_id.map(|x| !x);
                }
            }
            Action::Apply => self.apply_protection(w, cx),
            Action::Cleanup => self.retry_cleanup(cx),
        }
        cx.notify();
    }

    fn begin_protection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.access.menu {
            self.open_catalog(cx);
            self.library.page = Page::Security;
        }
        self.commit_data_cell(cx);
        if self.io.auto.running {
            self.after_write(autosave::AfterWrite::Protect, cx);
            return;
        }
        let Some(mut store) = self.io.store.clone() else {
            return;
        };
        let Some(dir) = self.server_dir() else { return };
        if self.access.writing
            || self.library.server.form.active()
            || self.io.shared.busy
            || self.library.server.transfer.busy
        {
            self.io.error = Some("Дождитесь окончания сверки и повторите попытку");
            return;
        }
        if self.io.shared.conflict.is_some() || self.io.shared.waiting.is_some() {
            self.io.error = Some("Сначала сравните изменения в общей папке");
            return;
        }
        if self.io.private.is_some() {
            self.io.error = Some("Сначала закройте заметку с отдельным паролем");
            return;
        }
        self.finish_board();
        self.flush_cameras(cx);
        let layout = Layout::capture(&self.maps[FOLDERS..]);
        let access = self.library.server.access.clone();
        let ticket = session::epoch(cx);
        self.access.menu = true;
        self.library.page = Page::Security;
        self.library.protection = None;
        self.access.custom = None;
        self.focus.focus(w, cx);
        self.access.writing = true;
        self.io.busy = Some("Проверяю рабочую папку и резервные копии…");
        let job = cx.background_spawn(async move {
            let changed = store.changed(&layout);
            store.flush(&layout).map(|archive| {
                let dest = destination(&dir, &store, access);
                (store, changed, archive, dest)
            })
        });
        let window = w.window_handle();
        cx.spawn(async move |view, cx| {
            let result = job.await;
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.io.busy = None;
                    let active = session::valid(ticket, cx) && !v.shielded();
                    match result {
                        Ok((store, changed, archive, dest)) => {
                            v.io.store = Some(store);
                            v.io.auto.reset(v.board.revision(), true);
                            if changed {
                                v.archive.source = archive;
                                v.archive.list = None;
                            }
                            if active {
                                match dest {
                                    Err(e) => e.show(v, cx),
                                    Ok(destination) => {
                                        let dark = v.dark(w);
                                        let password = field(None, dark, cx);
                                        password.read(cx).focus_handle(cx).focus(w, cx);
                                        let again =
                                            (!destination.adopt()).then(|| field(None, dark, cx));
                                        v.library.protection = Some(Form {
                                            destination,
                                            password,
                                            again,
                                            remember: false,
                                            touch_id:
                                                videron_map::device::Device::touch_id_available()
                                                    .then_some(false),
                                            cancel: Cancel::default(),
                                        });
                                    }
                                }
                            }
                        }
                        Err(e) if active => v.io.error = Some(e),
                        Err(_) => {}
                    }
                    v.wrote(cx);
                })
            });
        })
        .detach();
    }

    fn apply_protection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.library.protection.as_ref() else {
            return;
        };
        let Some(mut profile) = self.library.profile.clone() else {
            return;
        };
        let Some(store) = self.io.store.clone() else {
            return;
        };
        if self.io.auto.dirty() || self.access.writing || self.library.server.transfer.busy {
            self.io.error = Some(CHANGED);
            return;
        }
        let password = form.password.read(cx).secret().unwrap_or_default();
        if password.is_empty() || (form.again.is_some() && password.chars().count() < 8) {
            self.io.error = Some(if form.again.is_some() {
                "Введите пароль от 8 символов"
            } else {
                "Введите пароль пространства"
            });
            form.password.read(cx).focus_handle(cx).focus(w, cx);
            return;
        }
        if let Some(again) = &form.again
            && again.read(cx).secret() != Some(password)
        {
            self.io.error = Some("Пароли не совпадают");
            again.update(cx, |f, cx| f.focus_and_select(w, cx));
            return;
        }
        let password = form.password.update(cx, |f, _| f.take_password());
        if let Some(again) = &form.again {
            drop(again.update(cx, |f, _| f.take_password()));
        }
        let remember = form.remember;
        let cancel = form.cancel.clone();
        let destination = form.destination.clone();
        let device =
            session::device(cx).map(|d| d.with_touch_id(remember && form.touch_id == Some(true)));
        // The background commit revokes the plaintext store, including
        // all of its clones. Finish parking before handing it to the writer.
        if !store.library() {
            self.park_editors(cx);
        }
        let access = self.library.server.access.clone();
        let layout = Layout::capture(&self.maps[FOLDERS..]);
        let ticket = session::epoch(cx);
        self.access.writing = true;
        self.io.busy = Some("Проверяю историю пространства…");
        self.library.server.transfer.stop_listening();
        self.focus.focus(w, cx);
        let (send, recv) = async_channel::unbounded();
        let progress = cx.spawn(async move |view, cx| {
            while let Ok(stage) = recv.recv().await {
                let _ = view.update(cx, |v, cx| {
                    if session::valid(ticket, cx)
                        && v.access.writing
                        && v.library.protection.is_some()
                    {
                        v.io.busy = Some(stage);
                        cx.notify();
                    }
                });
            }
        });
        let job = cx.background_spawn(async move {
            let result = destination.run(
                &store,
                &layout,
                &mut profile,
                access,
                &password,
                cancel,
                |msg| {
                    let _ = send.try_send(msg);
                },
            );
            drop(password);
            let mut status = device_ui::Status::default();
            if let Ok(out) = &result
                && let Some(d) = device
                && let Ok(target) = out.file.store.current_file_target()
            {
                status = device_ui::Status::lookup(&d, target);
                if remember {
                    status.stored(out.file.store.remember_file(&d));
                }
            }
            (store, profile, status, result)
        });
        let window = w.window_handle();
        cx.spawn(async move |view, cx| {
            let (store, profile, status, result) = job.await;
            drop(progress);
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |v, cx| {
                    let active = session::valid(ticket, cx) && !v.shielded();
                    v.io.busy = None;
                    v.library.profile = Some(profile);
                    match result {
                        Ok(out) => v.install_protected(&store, out, status, active, w, cx),
                        Err(e) if active => {
                            if !matches!(e, Failure::Server(Error::ProtectionPassword)) {
                                v.library.protection = None;
                            } else if let Some(form) = &v.library.protection {
                                form.password.read(cx).focus_handle(cx).focus(w, cx);
                            }
                            e.show(v, cx);
                        }
                        Err(_) => {}
                    }
                    v.wrote(cx);
                    if active {
                        v.poll_project(false, cx);
                    }
                })
            });
        })
        .detach();
    }

    fn install_protected(
        &mut self,
        old: &Store,
        out: Outcome,
        status: device_ui::Status,
        active: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = old.path();
        let tabs = self.take_tab_state();
        let id = self.preview_id().map(str::to_owned);
        let server = out.link.is_some();
        self.dismiss_session_menu(w, cx);
        if !old.library() {
            self.undo_sessions.protect_folder(old, &out.file.store);
        }
        self.install_file(out.file, id.as_deref(), cx);
        if let Some(id) = old.active() {
            self.quick.forget_project(old, id);
            self.undo_sessions.forget_project(old, id);
        } else {
            self.quick.forget_file(path);
        }
        self.access.recent.retain(|(file, _)| file != path);
        if !active {
            self.io.device.file = status;
            return;
        }
        self.restore_tab_state(tabs);
        self.file_ready(status, true, cx);
        if let Some(link) = out.link
            && self.library.server.online()
        {
            self.library.server.links.retain(|l| l.path() != path);
            self.library.server.links.push(link.clone());
            self.library.server.transfer.link = Some(link);
        }
        self.library.cleanup_pending = out.cleanup;
        self.notice = if out.cleanup {
            Some("Файл защищён. Завершите проверку и очистку в настройках.")
        } else {
            out.warning
                .or(self.io.device.file.message)
                .or(Some(if server {
                    "Пространство защищено · Начинаю сверку"
                } else {
                    "Пространство защищено паролем"
                }))
        };
    }

    pub(crate) fn check_cleanup(&mut self, cx: &mut Context<Self>) {
        self.library.cleanup_pending = false;
        let Some(store) = self
            .io
            .store
            .clone()
            .filter(|s| s.encrypted() && !s.library())
        else {
            return;
        };
        let Some(dir) = self.server_dir() else { return };
        let check = cx.background_spawn(async move {
            let pending = store.protection_pending(&dir);
            (store, pending)
        });
        cx.spawn(async move |view, cx| {
            let (store, pending) = check.await;
            if pending {
                let _ = view.update(cx, |v, cx| {
                    if v.io.store.as_ref().is_some_and(|s| {
                        s.path() == store.path() && s.server_version() == store.server_version()
                    }) {
                        v.library.cleanup_pending = true;
                        v.notice =
                            Some("Завершите очистку прежней истории в настройках пространства");
                        cx.notify()
                    }
                });
            }
        })
        .detach();
    }

    fn retry_cleanup(&mut self, cx: &mut Context<Self>) {
        if !self.library.cleanup_pending || self.access.writing {
            return;
        }
        let Some(store) = self.io.store.clone().filter(|s| s.encrypted()) else {
            return;
        };
        let Some(dir) = self.server_dir() else { return };
        self.access.writing = true;
        self.io.busy = Some("Проверяю прежнюю историю…");
        let access = self.library.server.access.clone();
        let work = cx.background_spawn(async move {
            store.finish_protection(&dir)?;
            if Link::bound(&dir, &store).map_err(|e| e.message())? {
                let access = access.ok_or(RECONNECT)?;
                Link::for_store(&dir, &access, &store)
                    .map_err(|e| e.message())?
                    .ok_or(RECONNECT)?;
            }
            Ok(())
        });
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |v, cx| {
                v.io.busy = None;
                if !v.shielded() {
                    match result {
                        Ok(()) => {
                            v.library.cleanup_pending = false;
                            v.notice = Some("Очистка завершена");
                        }
                        Err(e) => v.io.error = Some(e),
                    }
                }
                v.wrote(cx);
            });
        })
        .detach();
    }
}
