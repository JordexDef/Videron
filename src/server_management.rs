//! Project operations use a snapshot of the selected catalog entry. A refresh
//! may change the live list, but must never re-target a pending confirmation.
use super::*;
use crate::library_ui::{Command, field};
use std::path::Path;
use videron_map::sync_server::{
    Access,
    project::{Checkout, Choice, validate_empty_folder},
};

#[derive(Clone)]
pub(crate) enum Action {
    New,
    Compact,
    Settings(String),
    Copy(bool),
    ChooseFolder,
    DefaultFolder,
    OpenHere,
    Copies,
    UseCopy(PathBuf),
    Reconnect,
    Save,
    AskDelete,
    AskDetach,
    Delete,
    Detach,
    StartEmpty,
}

#[derive(Clone)]
pub(crate) enum Panel {
    New,
    Settings(Entry),
    Copies(Entry),
    Delete(Entry),
    Detach(Entry, Link),
    Empty(Entry),
}

type Password = Option<Zeroizing<String>>;
pub(super) enum Work {
    Open(Entry),
    List(Entry),
    Existing(Entry, Box<WorkingCopy>),
    Publish(String),
    Create(String, bool, Password, Option<Link>),
    StartEmpty(Entry, Password),
    Rename(Entry, String),
    Delete(Entry),
    Detach(Link),
}

pub(super) enum Outcome {
    Empty(String),
    Ready(Link, Password),
    Copies(Entry, Vec<WorkingCopy>),
    Reserved(Error),
    Renamed(Entry),
    Removed(Entry),
    Detached(Link),
}

impl Work {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::List(_) => "Ищу рабочие копии проекта…",
            Self::Open(_) | Self::Existing(..) => "Проверяю папку и загружаю историю проекта…",
            Self::Publish(_) => "Отправляю проект и его историю…",
            Self::Create(..) | Self::StartEmpty(..) => "Создаю проект и рабочую копию…",
            Self::Rename(..) => "Меняю название на сервере…",
            Self::Delete(_) => "Удаляю проект с сервера…",
            Self::Detach(_) => "Отключаю рабочую копию…",
        }
    }

    pub(super) fn needs_snapshot(&self) -> bool {
        matches!(self, Self::Publish(_) | Self::Create(_, true, _, _))
    }

    pub(super) fn run(
        self,
        dir: &Path,
        access: &Access,
        cancel: Cancel,
        folder: Option<&Path>,
        source: Option<(&Store, &Layout)>,
    ) -> Result<Outcome, Error> {
        let project = |id: &str| Project::new(dir, access, id, cancel.clone());
        let open = |entry: Entry, choice: Choice<'_>| {
            Ok(match project(&entry.id).checkout(choice)? {
                Checkout::Ready(link) => Outcome::Ready(link, None),
                Checkout::Empty => Outcome::Empty(entry.id),
                Checkout::Copies(copies) => Outcome::Copies(entry, copies),
            })
        };
        let publish = |id: &str| {
            let (store, layout) = source.ok_or(Error::Changed)?;
            project(id)
                .publish_in(store, layout, folder)
                .map(|(l, _)| Outcome::Ready(l, None))
        };
        let empty = |entry: &Entry, password: Password| {
            project(&entry.id)
                .publish_empty(&entry.name, password.as_deref().map(String::as_str), folder)
                .map(|(link, _)| Outcome::Ready(link, password))
        };
        if cancel.stopped() {
            return Err(Error::Cancelled);
        }
        match self {
            Self::Open(entry) => open(
                entry,
                if folder.is_some() {
                    Choice::Folder(folder)
                } else {
                    Choice::Default
                },
            ),
            Self::List(entry) => open(entry, Choice::List),
            Self::Existing(entry, copy) => open(entry, Choice::Existing(&copy)),
            Self::Publish(id) => publish(&id),
            Self::Create(name, copy, password, compact) => {
                if let Some(path) = folder {
                    validate_empty_folder(dir, path)?;
                }
                if let Some((store, layout)) = source
                    && store.changed(layout)
                {
                    return Err(Error::Changed);
                }
                if cancel.stopped() {
                    return Err(Error::Cancelled);
                }
                if let Some(link) = compact {
                    let (store, layout) = source.ok_or(Error::Changed)?;
                    return Ok(
                        match project(link.id())
                            .create_recent(&link, store, layout, folder, &name)?
                        {
                            Ok((link, _)) => Outcome::Ready(link, None),
                            Err(error) => Outcome::Reserved(error),
                        },
                    );
                }
                let created = access.create_project(dir, &name)?;
                // Never delete a successfully reserved project on a later
                // failure: a second client may already have populated it.
                let result = if copy {
                    publish(&created.id)
                } else {
                    empty(&created, password)
                };
                Ok(result.unwrap_or_else(Outcome::Reserved))
            }
            Self::StartEmpty(entry, pass) => empty(&entry, pass),
            Self::Rename(entry, name) => access
                .rename_project(dir, &entry, &name)
                .map(Outcome::Renamed),
            Self::Delete(entry) => {
                access.delete_project(dir, &entry)?;
                Ok(Outcome::Removed(entry))
            }
            Self::Detach(link) => {
                link.detach(dir)?;
                Ok(Outcome::Detached(link))
            }
        }
    }
}

impl MapView {
    pub(crate) fn project_key(
        &mut self,
        k: &Keystroke,
        held: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let form = &self.library.server.form;
        match k.key.as_str() {
            "escape" => self.project_back(w, cx),
            "enter" => {
                if !held
                    && matches!(
                        form.panel,
                        Some(Panel::New | Panel::Settings(_) | Panel::Empty(_))
                    )
                {
                    self.catalog_action(Command::Project(Action::Save), w, cx);
                }
            }
            "tab" if matches!(form.panel, Some(Panel::Empty(_))) => {
                if let Some(fields) = &self.library.passwords {
                    let i = usize::from(fields[0].read(cx).focus_handle(cx).is_focused(w));
                    fields[i].read(cx).focus_handle(cx).focus(w, cx);
                }
            }
            "tab" => {
                return form.job.is_some()
                    || self.library.name.is_none()
                    || matches!(
                        form.panel,
                        Some(Panel::Delete(_) | Panel::Detach(..) | Panel::Copies(_))
                    );
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn project_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let form = &mut self.library.server.form;
        if self.library.server.audit.is_none()
            && form.job.is_none()
            && let Some(Panel::Delete(entry) | Panel::Detach(entry, _)) = form.panel.take()
        {
            form.panel = Some(Panel::Settings(entry));
            form.error = None;
        } else {
            *form = Form::default();
            self.library.name = None;
            self.library.passwords = None;
        }
        self.io.error = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn choose_working_folder(&mut self, cx: &mut Context<Self>) {
        let owner = self.library.name.clone();
        let ticket = session::epoch(cx);
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            directories: true,
            files: false,
            multiple: false,
            prompt: Some(crate::tr("Выбрать рабочую папку")),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx)
                    || v.shielded()
                    || !matches!(v.library.page, Page::Server)
                    || owner.is_none()
                    || v.library.name != owner
                    || v.library.server.form.job.is_some()
                {
                    return;
                }
                match result {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            v.set_working_folder(Some(path), cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => {
                        v.io.error = Some("Не удалось выбрать рабочую папку");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn set_working_folder(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let form = &mut self.library.server.form;
        if !matches!(
            form.panel,
            Some(Panel::Settings(_) | Panel::Copies(_) | Panel::New | Panel::Empty(_))
        ) {
            return;
        }
        form.folder = path;
        form.error = None;
        self.io.error = None;
        cx.notify()
    }

    fn project_password(&mut self, cx: &mut Context<Self>) -> Result<Password, &'static str> {
        let Some(inputs) = &self.library.passwords else {
            return Ok(None);
        };
        let one = inputs[0].read(cx).secret().unwrap_or("");
        let two = inputs[1].read(cx).secret().unwrap_or("");
        if one.chars().count() < 8 {
            return Err("Пароль должен содержать не менее 8 символов");
        }
        if one != two {
            return Err("Пароли не совпадают");
        }
        Ok(Some(Zeroizing::new(one.to_owned())))
    }

    pub(crate) fn project_action(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(message) = self.try_project_action(action, w, cx) {
            self.io.error = Some(message);
        }
        cx.notify();
    }

    // Checking a receipt never establishes a connection. Only an explicit
    // click on the suggestion enters the normal authenticated checkout.
    fn suggest_previous_folder(&self, cx: &mut Context<Self>) {
        let state = &self.library.server;
        let Some(Panel::Settings(entry)) = &state.form.panel else {
            return;
        };
        let Some(store) = self.io.store.clone().filter(Store::shared_folder) else {
            return;
        };
        if state
            .links
            .iter()
            .any(|l| l.id() == entry.id || l.path() == store.path())
        {
            return;
        }
        let (Some(dir), Some(access), Some(owner)) = (
            self.server_dir(),
            state.access.clone(),
            self.library.name.clone(),
        ) else {
            return;
        };
        let id = entry.id.clone();
        let ticket = session::epoch(cx);
        let task = cx.background_spawn(async move {
            Link::can_reattach(&dir, &access, &id, &store).then(|| store.path().to_owned())
        });
        cx.spawn(async move |view, cx| {
            let Some(path) = task.await else { return };
            let _ = view.update(cx, |v, cx| {
                if session::valid(ticket, cx)
                    && matches!(v.library.page, Page::Server)
                    && v.library.name.as_ref() == Some(&owner)
                    && v.io.store.as_ref().is_some_and(|s| s.path() == path)
                {
                    v.library.server.form.previous = Some(path);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn try_project_action(
        &mut self,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let state = &self.library.server;
        if !matches!(self.library.page, Page::Server) || state.form.job.is_some() || state.busy {
            return Ok(());
        }
        let live = state
            .live
            .as_ref()
            .filter(|_| state.online())
            .ok_or("Проверьте подключение к серверу")?;
        let edit = live.access.can_edit_catalog();
        let manage = live.can_manage && edit;
        let get = |id: &str| {
            state
                .projects()
                .iter()
                .find(|p| p.id == id)
                .cloned()
                .ok_or("Проект недоступен. Обновите список проектов")
        };
        let panel = state.form.panel.clone();
        if matches!(panel, Some(Panel::Copies(_)))
            && matches!(action, Action::UseCopy(_) | Action::OpenHere)
            && (self.io.auto.dirty()
                || self.io.auto.error.is_some()
                || self.io.shared.busy
                || self.io.shared.conflict.is_some()
                || self.io.shared.waiting.is_some()
                || self.io.shared.error.is_some()
                || self.io.private.is_some()
                || state.transfer.busy)
        {
            return Err("Дождитесь окончания сохранения и сверки");
        }
        let job = match action {
            Action::Compact if live.catalog && manage => {
                let Some(Panel::Settings(entry)) = panel else {
                    return Ok(());
                };
                let store = self.io.store.as_ref().ok_or(Error::Changed.message())?;
                let link = state
                    .links
                    .iter()
                    .find(|l| l.id() == entry.id && !l.paused() && l.matches(store))
                    .ok_or(Error::Changed.message())?
                    .clone();
                if get(&entry.id)? != entry
                    || state.transfer.link.as_ref() != Some(&link)
                    || state.transfer.versions.unwrap_or_default() <= Store::HISTORY_DEPTH
                {
                    return Err("Дождитесь окончания сохранения и сверки");
                }
                let title: String = entry
                    .display_name(crate::tr_owned)
                    .chars()
                    .take(76)
                    .collect();
                let input = field(Some(format!("{title} · 2")), self.dark(w), cx);
                input.read(cx).focus_handle(cx).focus(w, cx);
                self.library.name = Some(input);
                self.library.passwords = None;
                let form = &mut self.library.server.form;
                *form = Form::default();
                form.panel = Some(Panel::New);
                form.copy = true;
                form.compact = Some(link);
                return Ok(());
            }
            Action::New | Action::Settings(_) | Action::StartEmpty => {
                let (panel, name) = match action {
                    Action::New if live.catalog && edit => (Panel::New, String::new()),
                    Action::Settings(id) => {
                        let entry = get(&id)?;
                        let name = entry.display_name(crate::tr_owned);
                        (Panel::Settings(entry), name)
                    }
                    Action::StartEmpty => {
                        let entry = get(state
                            .form
                            .confirm
                            .as_deref()
                            .ok_or("Выберите пустой проект")?)?;
                        let name = entry.display_name(crate::tr_owned);
                        (Panel::Empty(entry), name)
                    }
                    _ => return Err("Создание проекта недоступно для этого подключения"),
                };
                let preserve_folder = matches!(panel, Panel::Empty(_))
                    .then(|| state.form.folder.clone())
                    .flatten();
                let input = field(Some(name), self.dark(w), cx);
                if matches!(panel, Panel::New) {
                    input.read(cx).focus_handle(cx).focus(w, cx);
                } else {
                    self.focus.focus(w, cx)
                }
                self.library.name = Some(input);
                self.library.passwords = None;
                let form = &mut self.library.server.form;
                *form = Default::default();
                form.panel = Some(panel);
                form.folder = preserve_folder;
                self.suggest_previous_folder(cx);
                return Ok(());
            }
            Action::Copy(copy)
                if matches!(panel, Some(Panel::New)) && state.form.compact.is_none() =>
            {
                self.library.server.form.copy = copy;
                self.library.server.form.error = None;
                self.library.passwords = None;
                self.focus.focus(w, cx);
                return Ok(());
            }
            Action::ChooseFolder => {
                self.choose_working_folder(cx);
                return Ok(());
            }
            Action::DefaultFolder => {
                self.set_working_folder(None, cx);
                return Ok(());
            }
            Action::Reconnect => {
                let Some(Panel::Settings(entry)) = panel else {
                    return Ok(());
                };
                let Some(path) = state.form.previous.as_ref() else {
                    return Ok(());
                };
                if state.form.folder.is_some()
                    || get(&entry.id)? != entry
                    || !self.io.store.as_ref().is_some_and(|s| s.path() == path)
                    || state
                        .links
                        .iter()
                        .any(|l| l.id() == entry.id || l.path() == path)
                {
                    return Err(Error::Changed.message());
                }
                if self.io.auto.dirty()
                    || self.io.auto.error.is_some()
                    || self.io.shared.busy
                    || self.io.shared.conflict.is_some()
                    || self.io.shared.waiting.is_some()
                {
                    return Err("Дождитесь окончания сохранения и сверки");
                }
                self.library.server.form.folder = path.parent().map(Path::to_owned);
                Work::Open(entry)
            }
            Action::Copies => {
                let Some(Panel::Settings(entry)) = panel else {
                    return Ok(());
                };
                if get(&entry.id)? != entry {
                    return Err(Error::Changed.message());
                }
                Work::List(entry)
            }
            Action::UseCopy(path) => {
                let Some(Panel::Copies(entry)) = panel else {
                    return Ok(());
                };
                if get(&entry.id)? != entry {
                    return Err(Error::Changed.message());
                }
                let copy = state
                    .form
                    .copies
                    .iter()
                    .find(|c| c.path() == path)
                    .ok_or(Error::Changed.message())?;
                Work::Existing(entry, Box::new(copy.clone()))
            }
            Action::OpenHere => {
                let Some(Panel::Settings(entry) | Panel::Copies(entry)) = panel else {
                    return Ok(());
                };
                if state.form.folder.is_none() {
                    return Err("Выберите рабочую папку");
                }
                if get(&entry.id)? != entry {
                    return Err(Error::Changed.message());
                }
                Work::Open(entry)
            }
            Action::AskDelete | Action::AskDetach => {
                let Some(Panel::Settings(entry)) = panel else {
                    return Ok(());
                };
                let next = if matches!(action, Action::AskDelete) && manage {
                    Panel::Delete(entry)
                } else if matches!(action, Action::AskDetach) {
                    let link = state
                        .links
                        .iter()
                        .find(|l| l.id() == entry.id)
                        .ok_or("У проекта нет рабочей копии")?
                        .clone();
                    Panel::Detach(entry, link)
                } else {
                    return Err("Удаление с сервера недоступно");
                };
                self.library.server.form.panel = Some(next);
                self.library.server.form.error = None;
                self.focus.focus(w, cx);
                return Ok(());
            }
            Action::Delete if manage => {
                let Some(Panel::Delete(entry)) = panel else {
                    return Ok(());
                };
                Work::Delete(entry)
            }
            Action::Detach => {
                let Some(Panel::Detach(_, link)) = panel else {
                    return Ok(());
                };
                Work::Detach(link)
            }
            Action::Save => {
                let name = self
                    .library
                    .name
                    .as_ref()
                    .ok_or("Укажите название проекта")?
                    .read(cx)
                    .as_str()
                    .trim()
                    .to_owned();
                if !Entry::valid_name(&name) {
                    return Err("Введите название от 1 до 80 символов");
                }
                // The unnamed default slot also has a visible label. Do not
                // offer two indistinguishable destinations in the same list.
                let current = match &panel {
                    Some(Panel::Settings(entry) | Panel::Empty(entry)) => Some(entry.id.as_str()),
                    _ => None,
                };
                if state.projects().iter().any(|entry| {
                    Some(entry.id.as_str()) != current
                        && entry.display_name(crate::tr_owned).to_lowercase() == name.to_lowercase()
                }) {
                    return Err(Error::Exists.message());
                }
                match panel {
                    Some(Panel::New) if live.catalog && edit => {
                        let copy = state.form.copy;
                        let compact = state.form.compact.clone();
                        if let Some(link) = &compact
                            && (!manage
                                || !copy
                                || state.transfer.busy
                                || self.io.shared.busy
                                || self.io.store.as_ref().is_none_or(|store| {
                                    !link.matches(store) || !state.transfer.cache.confirmed(store)
                                }))
                        {
                            return Err("Дождитесь окончания сохранения и сверки");
                        }
                        let pass = if copy {
                            None
                        } else {
                            self.project_password(cx)?
                        };
                        Work::Create(name, copy, pass, compact)
                    }
                    Some(Panel::Empty(entry)) => {
                        Work::StartEmpty(entry, self.project_password(cx)?)
                    }
                    Some(Panel::Settings(entry)) if manage => {
                        if entry.display_name(crate::tr_owned) == name {
                            return Err("Введите новое название");
                        }
                        Work::Rename(entry, name)
                    }
                    _ => return Ok(()),
                }
            }
            _ => return Ok(()),
        };
        self.begin_project_job(job, w, cx);
        Ok(())
    }
}
