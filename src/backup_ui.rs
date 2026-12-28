//! Backup operations use the current server binding. No downloaded folder is
//! retained until the regular workspace switch commits it to the local profile.
use super::*;
use ink_text::CaptionInput;
use library_ui::{Command, Page, field};
use std::sync::Arc;
use std::time::Duration;
use videron_map::{
    storage::OpenFile,
    sync_server::{
        self as server, Error,
        project::{Backup, Backups, Cancel, Link, Project},
    },
};

pub(crate) struct Restored {
    pub folder: tempfile::TempDir,
    pub file: OpenFile,
}

#[derive(Clone)]
pub(crate) enum Action {
    Open,
    Refresh,
    Page(usize),
    Step(i8),
    Save,
    Create,
    Restore(String),
    Confirm,
    Back,
}

pub(crate) enum Review {
    Create(usize),
    Reduce(usize),
    Restore(Backup, Entity<CaptionInput>),
}

pub(crate) const PAGE_SIZE: usize = 5;
pub(crate) struct Panel {
    pub title: String,
    pub origin: String,
    link: Link,
    pub list: Option<Arc<Backups>>,
    pub rolling: usize,
    pub limit: u8,
    pub page: usize,
    pub review: Option<Review>,
    pub error: Option<&'static str>,
    pub success: Option<&'static str>,
    pub progress: Option<&'static str>,
    pub waiting: bool,
    cancel: Cancel,
    request: Option<Task<()>>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.cancel.stop()
    }
}

pub(crate) fn calendar_day(local: jiff::civil::DateTime, iso: bool) -> String {
    if iso {
        local.date().to_string()
    } else {
        format!("{:02}.{:02}.{}", local.day(), local.month(), local.year())
    }
}

pub(crate) fn date(created: i64) -> String {
    timestamp(created, !crate::language_ui::russian())
}

fn timestamp(created: i64, iso: bool) -> String {
    let Ok(timestamp) = jiff::Timestamp::from_millisecond(created) else {
        return "—".into();
    };
    let local = jiff::tz::TimeZone::system().to_datetime(timestamp);
    format!(
        "{}  {:02}:{:02}:{:02}",
        calendar_day(local, iso),
        local.hour(),
        local.minute(),
        local.second()
    )
}

enum Job {
    Fetch,
    Limit(u8),
    Create,
    Restore(String, String),
}
enum Reply {
    Listed(Backups, Option<&'static str>),
    Open(Box<Restored>),
}

impl MapView {
    pub(crate) fn backup_link(&self) -> Option<&Link> {
        let state = &self.library.server;
        let store = self.io.store.as_ref()?;
        if !state.online()
            || state.access.is_none()
            || state.transfer.error == Some(Error::Protected)
        {
            return None;
        }
        state.transfer.link.iter().chain(&state.links).find(|l| {
            !l.paused() && l.matches(store) && state.projects().iter().any(|e| e.id == l.id())
        })
    }

    pub(crate) fn backup_key(
        &mut self,
        k: &Keystroke,
        held: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(panel) = self.library.server.backups.as_ref() else {
            return false;
        };
        let action = match k.key.as_str() {
            "escape" => Action::Back,
            "enter" if matches!(panel.review, Some(Review::Restore(..))) => Action::Confirm,
            "enter" => return true,
            _ => return false,
        };
        if !held {
            self.catalog_action(Command::Backup(action), w, cx)
        }
        true
    }

    pub(crate) fn backup_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.library.page, Page::Security | Page::Server)
            || self.library.protection.is_some()
            || self.library.server.devices.is_some()
            || self.library.server.form.active()
        {
            return;
        }
        let dark = self.dark(w);
        cx.notify();
        if matches!(action, Action::Open) && self.library.server.backups.is_none() {
            let Some(link) = self.backup_link().cloned() else {
                return;
            };
            let state = &mut self.library.server;
            let Some(project) = state.projects().iter().find(|p| p.id == link.id()) else {
                return;
            };
            state.backups = Some(Panel {
                title: project.display_name(crate::tr_owned),
                origin: state.access.as_ref().unwrap().origin().to_owned(),
                link,
                list: None,
                rolling: 0,
                limit: 3,
                page: 0,
                review: None,
                error: None,
                success: None,
                progress: None,
                waiting: false,
                cancel: Cancel::default(),
                request: None,
            });
        }
        let Some(panel) = self.library.server.backups.as_mut() else {
            return;
        };
        if matches!(action, Action::Back) {
            self.focus.focus(w, cx);
            if panel.progress.is_some() || panel.review.take().is_none() {
                self.library.server.backups = None;
            } else {
                panel.error = None;
            }
            return;
        }
        if panel.progress.is_some() {
            return;
        }
        panel.error = None;
        panel.success = None;
        let job = if let Some(current) = &panel.review {
            if !matches!(action, Action::Confirm) {
                return;
            }
            match current {
                Review::Reduce(_) => Job::Limit(panel.limit),
                Review::Create(_) => Job::Create,
                Review::Restore(item, input) => {
                    let name = input.read(cx).value().trim().to_owned();
                    let lower = name.to_lowercase();
                    let id = item.id.clone();
                    if !server::Project::valid_name(&name) {
                        panel.error = Some(Error::Name.message());
                        return;
                    }
                    if self
                        .library
                        .entries
                        .iter()
                        .any(|entry| entry.name.to_lowercase() == lower)
                        || self
                            .access
                            .restored_names
                            .values()
                            .any(|entry| entry.to_lowercase() == lower)
                        || self.library.server.projects().iter().any(|entry| {
                            entry.display_name(crate::tr_owned).to_lowercase() == lower
                        })
                    {
                        self.library.server.backups.as_mut().unwrap().error =
                            Some("Выберите другое название, чтобы отличить копию от оригинала");
                        return;
                    }
                    Job::Restore(id, name)
                }
            }
        } else if matches!(action, Action::Open | Action::Refresh) {
            Job::Fetch
        } else {
            let Some(list) = &panel.list else { return };
            match action {
                Action::Page(page) => {
                    if page < list.items.len().div_ceil(PAGE_SIZE) {
                        panel.page = page
                    }
                    return;
                }
                Action::Step(delta) => {
                    panel.limit = panel.limit.saturating_add_signed(delta).clamp(1, 30);
                    return;
                }
                Action::Save if list.limit != panel.limit => {
                    let removed = panel.rolling.saturating_sub(usize::from(panel.limit));
                    if removed > 0 {
                        panel.review = Some(Review::Reduce(removed));
                        return;
                    }
                    Job::Limit(panel.limit)
                }
                Action::Create if list.limit == panel.limit => {
                    let removed = (panel.rolling + 1).saturating_sub(usize::from(list.limit));
                    if removed > 0 {
                        panel.review = Some(Review::Create(removed));
                        return;
                    }
                    Job::Create
                }
                Action::Restore(id) => {
                    let Some(item) = list.items.iter().find(|i| i.id == id) else {
                        return;
                    };
                    let title = panel.title.chars().take(42).collect::<String>();
                    let base = crate::tr_format(
                        "{name} · Копия {index}",
                        &[
                            ("name", title.trim_end()),
                            ("index", &timestamp(item.created, false)),
                        ],
                    );
                    let mut name = base.clone();
                    let mut suffix = 2;
                    while self
                        .access
                        .restored_names
                        .values()
                        .any(|known| known.as_str() == name)
                    {
                        name = format!("{base} ({suffix})");
                        suffix += 1;
                    }
                    let input = field(Some(name), dark, cx);
                    input.read(cx).focus_handle(cx).focus(w, cx);
                    panel.review = Some(Review::Restore(item.clone(), input));
                    return;
                }
                _ => return,
            }
        };
        self.focus.focus(w, cx);
        if matches!(job, Job::Create) {
            self.commit_data_cell(cx);
            self.sync_autosave(w, cx);
            if !self.server_delivered() {
                self.await_backup_delivery(cx);
                return;
            }
        }
        self.start_backup(job, cx)
    }

    // Only a user-initiated snapshot waits for a new acknowledgement. No
    // permanent timer or polling of the backup catalog when the sheet is idle.
    fn await_backup_delivery(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.library.server.backups.as_mut() else {
            return;
        };
        p.progress = Some("Сохраняю и отправляю последние изменения…");
        p.waiting = true;
        let start = Instant::now();
        let ticket = session::epoch(cx);
        p.request = Some(cx.spawn(async move |view, cx| {
            let mut polled = false;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let again = view.update(cx, |v, cx| {
                    session::valid(ticket, cx)
                        && !v.shielded()
                        && v.library.server.backups.is_some()
                        && v.backup_sync_tick(start, &mut polled, cx)
                });
                if again.ok() != Some(true) {
                    break;
                }
            }
        }));
    }

    fn backup_sync_tick(
        &mut self,
        start: Instant,
        polled: &mut bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.server_delivered() {
            self.start_backup(Job::Create, cx);
            return false;
        }
        let transfer = &self.library.server.transfer;
        if start.elapsed() >= Duration::from_secs(30)
            || self.io.auto.error.is_some()
            || self.io.shared.error.is_some()
            || self.io.shared.conflict.is_some()
            || self.io.shared.waiting.is_some()
            || self.io.private.is_some()
            || !self.library.server.online()
            || (*polled && transfer.error.is_some() && !transfer.busy)
        {
            self.backup_failed(
                "Копия не создана. Проверьте синхронизацию и дождитесь отправки изменений",
                cx,
            );
            return false;
        }
        if !self.io.auto.dirty() && !self.io.auto.running && !transfer.busy {
            if !*polled {
                *polled = self.poll_project(true, cx);
            } else if !self.io.shared.ready {
                self.check_folder(false, None, cx);
            }
        }
        true
    }

    fn backup_failed(&mut self, message: &'static str, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.library.server.backups {
            p.error = Some(message);
            p.progress = None;
            p.review = None;
            p.request = None;
            p.waiting = false;
            // Do not retry a possibly committed mutation against an old list.
            p.list = None;
            cx.notify()
        }
    }

    fn start_backup(&mut self, job: Job, cx: &mut Context<Self>) {
        let (Some(dir), Some(store), Some(access)) = (
            self.server_dir(),
            self.io.store.clone(),
            self.library.server.access.clone(),
        ) else {
            self.backup_failed("Откройте подключённое пространство", cx);
            return;
        };
        let current = self.backup_link().cloned();
        let Some(p) = &mut self.library.server.backups else {
            return;
        };
        if current.as_ref() != Some(&p.link) || p.origin != access.origin() {
            self.backup_failed(Error::Changed.message(), cx);
            return;
        }
        p.waiting = false;
        p.progress = Some(match job {
            Job::Fetch => "Получаю список копий…",
            Job::Create => "Создаю копию на сервере…",
            Job::Limit(_) => "Меняю количество копий…",
            Job::Restore(..) => "Скачиваю и проверяю копию…",
        });
        cx.notify();
        let link = p.link.clone();
        let list = p.list.clone();
        let token = p.cancel.clone();
        let ticket = session::epoch(cx);
        let work = cx.background_spawn(async move {
            let remote = Project::new(&dir, &access, link.id(), token);
            if matches!(job, Job::Fetch) {
                return remote
                    .backups(&link, &store)
                    .map(|rows| Reply::Listed(rows, None));
            }
            let list = list.ok_or(Error::BackupChanged)?;
            match job {
                Job::Create => remote
                    .create_backup(&link, &store, &list.revision)
                    .map(|rows| Reply::Listed(rows, Some("Копия создана"))),
                Job::Limit(limit) => remote
                    .set_backup_limit(&link, &store, &list.revision, limit)
                    .map(|rows| Reply::Listed(rows, Some("Количество сохранено"))),
                Job::Restore(id, name) => {
                    // A private, random directory name does not disclose the title.
                    let item = list
                        .items
                        .iter()
                        .find(|i| i.id == id)
                        .ok_or(Error::BackupChanged)?;
                    let label = format!(
                        "Videron {} - ",
                        timestamp(item.created, false).replace(':', "-")
                    );
                    let folder = tempfile::Builder::new()
                        .prefix(&label)
                        .tempdir_in(&dir)
                        .map_err(|_| Error::Local)?;
                    let file =
                        remote.restore_backup(&link, &store, &list, &id, &name, folder.path())?;
                    Ok(Reply::Open(Box::new(Restored { folder, file })))
                }
                Job::Fetch => unreachable!(),
            }
        });
        p.request = Some(cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) || v.shielded() {
                    return;
                }
                let Some(p) = &v.library.server.backups else {
                    return;
                };
                if matches!(result, Err(Error::Auth)) {
                    v.server_denied(cx);
                    return;
                }
                if v.backup_link() != Some(&p.link)
                    || v.library
                        .server
                        .access
                        .as_ref()
                        .is_none_or(|a| a.origin() != p.origin)
                {
                    v.backup_failed(Error::Changed.message(), cx);
                    return;
                }
                match result {
                    Ok(Reply::Listed(mut rows, success)) => {
                        // Keep newest first within each group. Maintenance
                        // archives have their own retention policy.
                        rows.items.sort_by_key(|i| i.kind == "maintenance");
                        let p = v.library.server.backups.as_mut().unwrap();
                        p.rolling = rows.rolling_count();
                        p.limit = rows.limit;
                        p.list = Some(Arc::new(rows));
                        p.page = 0;
                        p.success = success;
                        p.progress = None;
                        p.request = None;
                        p.review = None;
                    }
                    Ok(Reply::Open(r)) => {
                        v.library.server.backups = None;
                        v.switch_to(session::Target::Restored(r), cx)
                    }
                    Err(e) => v.backup_failed(e.message(), cx),
                }
                cx.notify()
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_calendar_day_is_unambiguous_in_english() {
        let local = jiff::civil::date(2026, 3, 5).at(23, 55, 0, 0);
        assert_eq!(super::calendar_day(local, true), "2026-03-05");
        assert_eq!(super::calendar_day(local, false), "05.03.2026");
    }
}
