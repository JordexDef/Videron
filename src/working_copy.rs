//! Device-only actions on an opened, identified working copy. A link can
//! exist even when the user has not logged in to the server on this launch.
use super::*;
use videron_map::sync_server::project::{self, Link};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Options,
    Detach,
    Remove,
    Acknowledge,
    Confirm,
}

#[derive(Clone)]
pub(crate) struct Review {
    pub path: PathBuf,
    pub link: Option<Link>,
    pub action: Action,
    pub acknowledged: bool,
    pub from_server: bool,
}

impl Review {
    pub fn title(&self) -> &'static str {
        match self.action {
            Action::Remove => "Удалить копию с диска?",
            Action::Detach => "Отключить синхронизацию на этом ПК?",
            _ => "Рабочая копия",
        }
    }
}

// Survives only a switch to the personal library, including its password
// prompt. An ordinary "remove from list" request has no removal authority.
#[derive(Clone)]
pub(crate) struct Leaving {
    pub path: PathBuf,
    pub removal: Option<Removal>,
}

#[derive(Clone)]
pub(crate) struct Removal {
    link: Option<Link>,
    version: [u8; 32],
}

impl Removal {
    pub fn matches(&self, store: &Store) -> bool {
        store.server_version() == self.version
    }

    pub fn finish(
        &self,
        profile: &mut Profile,
        store: &Store,
        device: Option<&videron_map::device::Device>,
    ) -> Option<&'static str> {
        let result = project::remove_local(profile, store, self.link.as_ref());
        if profile.external().iter().any(|p| p == store.path()) {
            return Some("Не удалось удалить копию. Откройте её и проверьте состояние папки.");
        }
        let forgotten = device.is_none_or(|d| store.forget_copy_access(d));
        if result.is_err() {
            Some("Часть файлов могла остаться на диске. Проверьте прежнюю папку.")
        } else if !forgotten {
            Some("Копия удалена. Не удалось очистить сохранённый доступ на устройстве.")
        } else {
            None
        }
    }
}

impl MapView {
    pub(crate) fn copy_delivered(&self, review: &Review) -> bool {
        review.link.is_some()
            && review.link == self.library.server.transfer.link
            && self.server_delivered()
    }

    pub(crate) fn copy_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Page::Copy(r) = &mut self.library.page else {
            return;
        };
        if r.from_server {
            self.library.page = Page::Server;
        } else if r.action == Action::Options {
            self.library.page = Page::Manage;
        } else {
            r.action = Action::Options;
            r.acknowledged = false;
        }
        self.io.error = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn copy_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        if !self.can_relocate() {
            return;
        }
        let Some(dir) = self.server_dir() else { return };
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        match (&mut self.library.page, action) {
            (Page::Manage, Action::Options) | (Page::Server, Action::Remove) => {
                let from_server = action == Action::Remove;
                let expected = if from_server {
                    let form = &self.library.server.form;
                    let Some(server_projects::Panel::Settings(entry)) = &form.panel else {
                        return;
                    };
                    let Some(link) = self
                        .library
                        .server
                        .links
                        .iter()
                        .find(|l| l.id() == entry.id && l.matches(store))
                    else {
                        return;
                    };
                    Some(link.clone())
                } else {
                    None
                };
                let store = store.clone();
                let path = store.path().to_owned();
                let ticket = session::epoch(cx);
                self.io.busy = Some("Проверяю рабочую копию…");
                let check = cx.background_spawn(async move { Link::local_for(&dir, &store) });
                cx.spawn(async move |view, cx| {
                    let result = check.await;
                    let _ = view.update(cx, |v, cx| {
                        if !session::valid(ticket, cx) || v.shielded() {
                            return;
                        }
                        v.io.busy = None;
                        if v.access.menu && v.io.store.as_ref().is_some_and(|s| s.path() == path) {
                            match result {
                                Ok(link) if !from_server || link == expected => {
                                    v.library.page = Page::Copy(Box::new(Review {
                                        path,
                                        link,
                                        action,
                                        acknowledged: false,
                                        from_server,
                                    }));
                                }
                                Ok(_) => {
                                    v.io.error =
                                        Some("Привязка изменилась. Откройте настройки заново.")
                                }
                                Err(e) => v.io.error = Some(e.message()),
                            }
                        }
                        v.autosave(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            (Page::Copy(review), Action::Remove | Action::Detach)
                if review.action == Action::Options
                    && (action == Action::Remove || review.link.is_some()) =>
            {
                review.action = action;
                review.acknowledged = false;
            }
            (Page::Copy(review), Action::Acknowledge) if review.action == Action::Remove => {
                review.acknowledged = !review.acknowledged;
            }
            (Page::Copy(review), Action::Confirm) if review.path == store.path() => {
                let review = review.clone();
                if self.library.server.transfer.busy
                    || self.library.server.form.job.is_some()
                    || self.library.cleanup_pending
                    || self.access.writing
                    || self.io.shared.busy
                {
                    self.io.error = Some("Дождитесь окончания сохранения и сверки");
                    return;
                }
                match review.action {
                    Action::Detach => {
                        let Some(link) = review.link else { return };
                        self.disconnect_copy(dir, link, cx);
                    }
                    Action::Remove => {
                        if !review.acknowledged && !self.copy_delivered(&review) {
                            return;
                        }
                        self.commit_data_cell(cx);
                        let Some(store) = self.io.store.as_ref() else {
                            return;
                        };
                        if self.io.private.is_some() {
                            self.io.error =
                                Some("Закройте защищённую заметку перед удалением копии");
                            return;
                        }
                        if self.io.auto.dirty()
                            || self.io.auto.error.is_some()
                            || self.io.shared.conflict.is_some()
                            || self.io.shared.waiting.is_some()
                            || self.archive.version.is_some()
                            || store.recovery_warning().is_some()
                        {
                            self.io.error =
                                Some("Сохраните правки и завершите сверку перед удалением копии");
                            return;
                        }
                        let Some(profile) = &self.library.profile else {
                            return;
                        };
                        let personal = profile.personal().to_owned();
                        self.library.detach = Some(Leaving {
                            path: review.path,
                            removal: Some(Removal {
                                link: review.link,
                                version: store.server_version(),
                            }),
                        });
                        self.switch_file(personal, None, cx);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn disconnect_copy(&mut self, dir: PathBuf, link: Link, cx: &mut Context<Self>) {
        let ticket = session::epoch(cx);
        self.io.busy = Some("Отключаю рабочую копию…");
        let task = cx.background_spawn(async move {
            let result = link.detach(&dir);
            (link, result)
        });
        cx.spawn(async move |view, cx| {
            let (link, result) = task.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) || v.shielded() {
                    return;
                }
                v.io.busy = None;
                match result {
                    Ok(()) => {
                        v.reset_project_watch();
                        v.io.shared.binding = folder_sync::Binding::Folder;
                        v.library.server.links.retain(|l| l != &link);
                        v.access.menu = false;
                        v.library.clear_form();
                        v.notice = Some("Синхронизация отключена. Файлы остались на диске");
                        v.refresh_server(true, cx);
                    }
                    Err(e) => v.io.error = Some(e.message()),
                }
                v.autosave(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
