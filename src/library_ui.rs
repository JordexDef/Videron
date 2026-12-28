//! Commands for the workspace switcher. Forms never modify the catalog until
//! Submit follows validation. The session writer serializes edits with autosave.
use super::*;
use ink_text::CaptionInput;
#[path = "working_copy.rs"]
pub(crate) mod working_copy;
use std::path::PathBuf;
use videron_map::{
    profile::Profile,
    storage::{OpenFile, SpaceInfo, Store},
};

#[derive(Default, Clone)]
pub(super) enum Page {
    #[default]
    List,
    Security,
    Sync,
    Server,
    Voice,
    Manage,
    Relocate(PathBuf),
    Copy(Box<working_copy::Review>),
    Import,
    Export,
    Extensions,
    Agents,
    Help,
    Create,
    Note,
    Rename(String),
    Delete(String),
    Forget(PathBuf, bool),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CatalogItem {
    Space(String),
    File(PathBuf),
    Demo,
    Create,
    Attach,
    Open,
    Import,
    Export,
    Server,
    Security,
    Manage,
}
#[derive(Clone)]
pub(super) enum Command {
    Create,
    Note,
    Rename(String),
    Delete(String),
    Forget(PathBuf),
    Demo,
    Inline,
    Protect,
    Choose,
    Security,
    Sync,
    Server,
    Settings(settings::Section),
    #[cfg(windows)]
    Update(update_ui::Action),
    Manage,
    Relocate,
    Copy(working_copy::Action),
    Reveal,
    Help,
    Submit,
    DiscardAndForget(PathBuf),
    SyncCheck,
    SyncChoose(bool),
    SyncPrevious,
    SyncConfirm,
    SyncLater,
    ServerMode,
    ServerSettings,
    ServerDetails,
    ServerStrict,
    ServerRemember,
    ServerRefresh,
    ServerDisconnect,
    Device(server_ui::DeviceAction),
    Audit(server_ui::audit::Action),
    Shield(space_protection::Action),
    Backup(backup_ui::Action),
    Import(import_ui::Action),
    Export(export_ui::Action),
    Extension(extension_ui::Action),
    Agent(mcp_ui::Action),
    ServerProject(String),
    Project(server_projects::Action),
    ServerPublish,
    ServerBack,
    ServerSync,
    ServerPause,
    ServerAutomatic,
    ServerResume,
    Cancel,
}

pub(super) enum NewBody {
    Text(String),
    Extension(String),
    Checklist,
    Canvas,
    Data(&'static str),
    Quick,
}

pub(super) enum Change {
    New(String),
    Note {
        title: String,
        body: NewBody,
        folder: Option<String>,
        at: Pos,
        seat: Option<(u64, usize)>,
    },
    Rename(String, String),
    Delete(String),
    Demo,
}
impl Change {
    pub fn execute(self, store: &Store) -> Result<OpenFile, &'static str> {
        match self {
            Self::Note {
                title,
                body,
                folder,
                seat: Some((grid, slot)),
                ..
            } => {
                use videron_map::storage::CellKind;
                let kind = match &body {
                    NewBody::Text(text) => CellKind::Text(text),
                    NewBody::Canvas => CellKind::Canvas,
                    NewBody::Data(language) => CellKind::Data(language),
                    NewBody::Quick => CellKind::Quick,
                    NewBody::Checklist => CellKind::Checklist,
                    NewBody::Extension(_) => return Err("Папка или сетка недоступна"),
                };
                store.create_in_cell(&title, kind, folder.as_deref(), grid, slot)
            }
            Self::Note {
                title,
                body,
                folder,
                at,
                seat: None,
            } => match body {
                NewBody::Extension(text) => {
                    store.extension_create(&title, &text, folder.as_deref(), at.x, at.y)
                }
                NewBody::Canvas => store.create_canvas(&title, "", folder.as_deref(), at.x, at.y),
                NewBody::Text(body) => {
                    store.create_note(&title, &body, folder.as_deref(), at.x, at.y)
                }
                NewBody::Data(format) => {
                    store.create_data_note(&title, "", format, folder.as_deref(), at.x, at.y)
                }
                NewBody::Quick => {
                    store.create_quick_note(&title, "", folder.as_deref(), at.x, at.y)
                }
                NewBody::Checklist => store.create_checklist(folder.as_deref(), at.x, at.y),
            },
            Self::New(name) => store.create_space(&name),
            Self::Rename(id, name) => store.rename_space(&id, &name),
            Self::Delete(id) => store.delete_space(&id),
            Self::Demo => store.add_demo(),
        }
    }
    pub fn message(&self) -> &'static str {
        match self {
            Self::Note { .. } => "Заметка создана",
            Self::New(_) => "Пространство создано",
            Self::Rename(..) => "Название изменено",
            Self::Delete(_) => "Пространство удалено",
            Self::Demo => "Пример добавлен в библиотеку",
        }
    }
}

#[derive(Default)]
pub(super) struct Library {
    pub(crate) sealed_preview: Option<library_panel::sealed_preview::Form>,
    pub startup: library_start::Startup,
    pub profile: Option<Profile>,
    pub server: server_ui::State,
    pub protection: Option<space_protection::Form>,
    pub cleanup_pending: bool,
    pub fallback: bool,
    pub switch_hold: Option<Task<()>>,
    pub reveal: Option<Instant>,
    pub detach: Option<working_copy::Leaving>,
    pub page: Page,
    pub settings: Option<settings::Section>,
    // Unlike the short opening animation, this survives a complete download.
    // Leaving the form cancels the update's one-time permission to restart.
    #[cfg(windows)]
    pub form_generation: u64,
    pub idle_picker: std::cell::OnceCell<crate::session_panel::time_picker::TimePicker>,
    pub return_focus: Option<WeakFocusHandle>,
    pub help: Option<library_panel::help::Guide>,
    pub voice: Option<voice_ui::Panel>,
    pub importing: Option<import_ui::Panel>,
    pub drop_folder: Option<usize>,
    pub agents: Option<mcp_ui::Panel>,
    pub agent_profile: acp_ui::Profile,
    pub shared_note: Option<mcp_ui::Access>,
    pub extensions: Option<extension_ui::Panel>,
    pub language: language_ui::State,
    pub exporting: Option<export_ui::Panel>,
    pub import_undo: Option<videron_map::storage::UndoImport>,
    pub name: Option<Entity<CaptionInput>>,
    pub body: Option<Entity<CaptionInput>>,
    pub paused: Option<videron_map::storage::PausedNote>,
    pub toast: Option<(&'static str, Instant)>,
    pub toast_timer: Option<Task<()>>,
    pub passwords: Option<[Entity<CaptionInput>; 2]>,
    pub move_password: Option<Entity<CaptionInput>>,
    pub folder: bool,
    pub directory: Option<PathBuf>,
    pub opened: Option<Instant>,
    pub entries: Vec<SpaceInfo>,

    pub current: Option<SpaceInfo>,
    pub menu: shell::KeyboardMenu<CatalogItem>,
    pub spaces_scroll: ScrollHandle,
}
impl Library {
    pub fn clear_form(&mut self) {
        self.clear_detail();
        self.settings = None;
        self.return_focus = None;
        self.opened = None;
        self.current = None;
        self.entries.clear();
    }
    pub fn clear_detail(&mut self) {
        #[cfg(windows)]
        {
            self.form_generation = self.form_generation.wrapping_add(1);
        }
        self.idle_picker.take();
        self.sealed_preview = None;
        self.drop_folder = None;
        self.help = None;
        self.importing = None;
        self.extensions = None;
        self.agents = None;
        self.exporting = None;
        self.protection = None;
        self.server.leave_form();
        self.voice = None;
        self.name = None;
        self.body = None;
        self.passwords = None;
        self.move_password = None;
        self.directory = None;
        self.page = Page::List;
        self.folder = false;
        self.menu = Default::default();
        self.spaces_scroll = ScrollHandle::new();
    }
}
pub(super) fn field(
    value: Option<String>,
    dark: bool,
    cx: &mut Context<MapView>,
) -> Entity<CaptionInput> {
    field_with_hint(value, "", dark, cx)
}

pub(super) fn field_with_hint(
    value: Option<String>,
    hint: &'static str,
    dark: bool,
    cx: &mut Context<MapView>,
) -> Entity<CaptionInput> {
    cx.new(|cx| {
        let mut input = match value {
            Some(text) => CaptionInput::single_line(text, cx),
            None => CaptionInput::password(cx),
        };
        input.dark = dark;
        input.fill_width().placeholder(hint)
    })
}
impl MapView {
    pub(super) fn note_form(
        &mut self,
        title: String,
        body: String,
        dark: bool,
        cx: &mut Context<Self>,
    ) {
        self.access.menu = true;
        self.library.clear_form();
        self.library.page = Page::Note;
        self.library.opened = Some(Instant::now());
        self.library.name = Some(field(Some(title), dark, cx));
        self.library.body = Some(cx.new(|cx| {
            let mut input = CaptionInput::new(body, cx).fill_width();
            input.dark = dark;
            input
        }));
    }

    pub(super) fn pending_note(&self, cx: &App) -> Option<(String, String)> {
        let text = self.library.body.as_ref()?.read(cx).value();
        let title = self.library.name.as_ref()?.read(cx).value();
        (!title.trim().is_empty() || !text.trim().is_empty()).then_some((title, text))
    }

    pub(super) fn open_catalog(&mut self, cx: &mut Context<Self>) {
        let Some(store) = &self.io.store else { return };
        self.access.menu = true;
        self.tools = None;
        self.search = Default::default();
        self.search_return = Default::default();
        self.tasks = Default::default();
        self.connect = None;
        self.access.custom = None;
        self.library.clear_form();
        let mut current = store.current_space();
        current.folders = self.maps[FOLDERS..].iter().map(|m| m.markers.len()).sum();
        self.library.entries = store.catalog();
        if let Some(active) = self.library.entries.iter_mut().find(|s| s.id == current.id) {
            active.folders = current.folders;
        }
        self.library.current = Some(current);

        self.library.opened = Some(Instant::now());
        self.io.error = None;
        cx.notify();
    }

    pub(super) fn catalog_action(
        &mut self,
        action: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(
            action,
            Command::Agent(mcp_ui::Action::Local(acp_ui::Action::Stop))
        ) {
            self.stop_acp(cx);
            return;
        }
        if matches!(action, Command::Agent(mcp_ui::Action::Stop)) {
            self.stop_mcp();
            cx.notify();
            return;
        }
        if self.io.blocked() || self.shielded() || session::pending(cx) {
            return;
        }
        let Some(store) = &self.io.store else { return };
        self.io.error = None;
        let dark = self.dark(w);
        if matches!(action, Command::Cancel) && matches!(self.library.page, Page::Copy(_)) {
            self.copy_back(w, cx);
            return;
        }
        if matches!(action, Command::Cancel)
            && let Some(section) = self.library.settings
        {
            match self.library.page {
                Page::Security if self.access.custom.take().is_some() => {
                    self.focus.focus(w, cx);
                    cx.notify();
                    return;
                }
                Page::Server | Page::Sync | Page::Manage => {
                    self.enter_settings(section, w, cx);
                    return;
                }
                Page::Create
                | Page::Rename(_)
                | Page::Delete(_)
                | Page::Forget(..)
                | Page::Relocate(_) => {
                    self.library.clear_detail();
                    self.library.page = Page::Manage;
                    self.focus.focus(w, cx);
                    cx.notify();
                    return;
                }
                Page::Extensions | Page::Agents => {}
                _ => {
                    self.dismiss_session_menu(w, cx);
                    return;
                }
            }
        }
        match action {
            Command::Shield(action) => self.protection_action(action, w, cx),
            Command::Backup(action) => self.backup_action(action, w, cx),
            Command::Import(action) => self.import_action(action, w, cx),
            Command::Export(action) => self.export_action(action, w, cx),
            Command::Agent(action) => self.agent_action(action, w, cx),
            Command::Cancel if matches!(self.library.page, Page::Agents) => {
                self.agent_action(mcp_ui::Action::Back, w, cx)
            }
            Command::Extension(action) => self.extension_action(action, w, cx),
            Command::Cancel if matches!(self.library.page, Page::Extensions) => {
                self.extension_action(extension_ui::Action::Back, w, cx)
            }
            Command::Device(action) => self.device_action(action, w, cx),
            Command::Audit(action) => self.audit_action(action, w, cx),
            Command::Server => self.open_server(false, w, cx),
            Command::ServerSettings => {
                self.open_server(false, w, cx);
                let state = &mut self.library.server;
                state.details = state.access.is_some() && state.live.is_some();
            }
            Command::ServerMode => self.open_server(!self.library.server.pair, w, cx),
            Command::ServerDetails => {
                let state = &mut self.library.server;
                state.details = !state.details;
            }
            Command::ServerRefresh => self.refresh_server(false, cx),
            Command::ServerStrict => self.server_strict(cx),
            #[cfg(windows)]
            Command::Update(action) => self.update_action(action, w, cx),
            Command::ServerRemember => self.server_remember(cx),
            Command::ServerDisconnect => self.disconnect_server(w, cx),
            Command::Project(action) => self.project_action(action, w, cx),
            Command::ServerProject(id) => self.enter_project(id, false, w, cx),
            Command::ServerPublish => {
                if let Some(id) = self.library.server.form.confirm.clone() {
                    self.enter_project(id, true, w, cx);
                }
            }
            Command::ServerBack => self.project_back(w, cx),
            Command::ServerSync => {
                self.library.server.transfer.requested = true;
                self.flush_for_sync(w, cx);
            }
            Command::ServerPause => self.pause_project(cx),
            Command::ServerAutomatic => self.toggle_project_automatic(w, cx),
            Command::ServerResume => {
                self.resume_project(w, cx);
                if self.library.server.visit.is_some() {
                    self.dismiss_session_menu(w, cx);
                }
            }
            Command::Submit if matches!(self.library.page, Page::Server) => {
                self.submit_server(w, cx)
            }
            Command::Settings(section) => self.enter_settings(section, w, cx),
            Command::Help => self.enter_settings(settings::Section::Help, w, cx),
            Command::Copy(action) => self.copy_action(action, w, cx),
            Command::Reveal => self.reveal_working_file(cx),
            Command::Relocate => {
                if !(self.can_relocate() || self.can_move_inline())
                    || !matches!(self.library.page, Page::Manage)
                {
                    return;
                }
                let source = store.path().to_owned();
                self.library.clear_detail();
                self.library.page = Page::Relocate(source);
                if store.library() && store.encrypted() {
                    self.library.move_password = Some(field(None, dark, cx));
                }
                self.focus.focus(w, cx);
            }
            Command::Manage => {
                self.library.page = Page::Manage;
                self.focus.focus(w, cx);
            }
            Command::Note => {
                self.note_form(String::new(), String::new(), dark, cx);
                self.library
                    .name
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .focus_handle(cx)
                    .focus(w, cx);
            }
            Command::Sync => {
                self.library.page = Page::Sync;
                self.focus.focus(w, cx);
            }
            Command::SyncCheck => {
                self.io.shared.requested = true;
                self.flush_for_sync(w, cx);
            }
            Command::SyncChoose(remote) => {
                if !self.io.shared.busy
                    && let Some(c) = &mut self.io.shared.conflict
                {
                    if c.count + c.position() > 1 {
                        c.select(remote);
                    } else {
                        let choice = c.choose(remote);
                        self.check_folder(true, Some(choice), cx)
                    }
                }
            }
            Command::SyncPrevious => {
                if let Some(choices) = self.io.shared.conflict.as_ref().and_then(|c| c.previous()) {
                    self.check_folder(true, Some(choices), cx)
                }
            }
            Command::SyncConfirm => {
                if let Some(c) = &self.io.shared.conflict
                    && let Some(side) = c.selected()
                {
                    self.check_folder(true, Some(c.choose(side)), cx)
                }
            }
            Command::SyncLater => self.dismiss_session_menu(w, cx),
            Command::Security => self.enter_settings(settings::Section::Security, w, cx),
            Command::Cancel => {
                if matches!(
                    self.library.page,
                    Page::Forget(..) | Page::Rename(_) | Page::Delete(_) | Page::Relocate(_)
                ) {
                    self.library.clear_detail();
                    self.library.page = Page::Manage;
                    self.focus.focus(w, cx);
                } else if matches!(
                    self.library.page,
                    Page::List | Page::Note | Page::Import | Page::Export
                ) {
                    self.dismiss_session_menu(w, cx);
                } else {
                    self.open_catalog(cx);
                    self.focus.focus(w, cx);
                }
            }
            Command::Create | Command::Rename(_) => {
                let (page, name) = if let Command::Rename(id) = action {
                    let Some(space) = self
                        .library
                        .entries
                        .iter()
                        .chain(self.library.current.iter())
                        .find(|s| s.id == id)
                    else {
                        return;
                    };
                    (Page::Rename(id), space.name.clone())
                } else {
                    (Page::Create, String::new())
                };
                self.library.folder = !store.library();
                self.library.page = page;
                let input = field(Some(name), dark, cx);
                input.read(cx).focus_handle(cx).focus(w, cx);
                self.library.name = Some(input);
            }
            Command::Delete(id) => {
                if !self.library.entries.iter().any(|entry| entry.id == id) {
                    return;
                }
                self.library.page = Page::Delete(id);
                self.focus.focus(w, cx);
            }
            Command::Forget(path) => match self.quick.needs_draft_consent(&path) {
                Ok(drafts) => {
                    self.library.page = Page::Forget(path, drafts);
                    self.focus.focus(w, cx);
                }
                Err(message) => self.io.error = Some(message),
            },
            Command::Protect => {
                if self.library.passwords.is_some() {
                    self.library.passwords = None;
                } else {
                    let inputs = [field(None, dark, cx), field(None, dark, cx)];
                    inputs[0].read(cx).focus_handle(cx).focus(w, cx);
                    self.library.passwords = Some(inputs);
                }
            }
            Command::Inline => {
                self.library.folder = false;
                self.library.passwords = None;
                self.library.directory = None;
            }
            Command::Choose => self.choose_project_folder(cx),
            Command::Demo => self.switch_to(session::Target::Edit(Change::Demo), cx),
            Command::Submit | Command::DiscardAndForget(_) => {
                let consent = match &action {
                    Command::DiscardAndForget(target) => {
                        if !matches!(&self.library.page, Page::Forget(path, true) if path == target)
                        {
                            return;
                        }
                        true
                    }
                    _ => false,
                };
                if let Err(message) = self.submit_catalog(consent, cx) {
                    self.io.error = Some(message);
                }
            }
        }
        cx.notify()
    }

    pub(super) fn create_text_note(&mut self, name: String, body: String, cx: &mut Context<Self>) {
        self.create_entry(name, NewBody::Text(body), cx);
    }
    pub(super) fn create_canvas(&mut self, cx: &mut Context<Self>) {
        self.create_entry(String::new(), NewBody::Canvas, cx);
    }
    pub(super) fn create_data(&mut self, format: &'static str, cx: &mut Context<Self>) {
        self.create_entry(String::new(), NewBody::Data(format), cx);
    }
    pub(super) fn create_quick(&mut self, cx: &mut Context<Self>) {
        self.create_entry(String::new(), NewBody::Quick, cx);
    }
    pub(super) fn create_checklist(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        self.create_entry(String::new(), NewBody::Checklist, cx);
    }
    pub(super) fn create_entry(&mut self, name: String, body: NewBody, cx: &mut Context<Self>) {
        self.create_entry_in(self.idx, name, body, cx);
    }

    pub(super) fn create_entry_in(
        &mut self,
        page: usize,
        name: String,
        body: NewBody,
        cx: &mut Context<Self>,
    ) {
        self.create_entry_at(page, name, body, None, None, cx);
    }

    pub(crate) fn create_entry_at(
        &mut self,
        page: usize,
        name: String,
        body: NewBody,
        point: Option<Pos>,
        seat: Option<(u64, usize)>,
        cx: &mut Context<Self>,
    ) {
        if self.io.store.is_none()
            || self.io.blocked()
            || self.archive.version.is_some()
            || page < FOLDERS
            || !self.explorer.index.contains(page - FOLDERS)
        {
            return;
        }
        let map = &self.maps[page];
        let folder = (!map.id.is_empty()).then(|| map.id.clone());
        let at = point.unwrap_or_else(|| crate::creation::vacancy(map));
        self.switch_to(
            session::Target::Edit(Change::Note {
                title: name,
                body,
                folder,
                at,
                seat,
            }),
            cx,
        );
    }
    fn submit_catalog(
        &mut self,
        discard_drafts: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let name = self
            .library
            .name
            .as_ref()
            .map(|field| field.read(cx).value().trim().to_owned())
            .unwrap_or_default();
        if let Some(input) = &self.library.body {
            let body = input.read(cx).value();
            if name.is_empty() && body.trim().is_empty() {
                return Err("Введите название или текст заметки");
            }
            if name.chars().count() > 500 {
                return Err("Сократите название до 500 символов");
            }
            self.create_text_note(name, body, cx);
            return Ok(());
        }
        if self.library.name.is_some()
            && (name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control))
        {
            return Err("Введите название от 1 до 80 символов");
        }
        let edit = match self.library.page.clone() {
            Page::Relocate(source) => {
                let folder = self
                    .library
                    .directory
                    .clone()
                    .ok_or("Выберите пустую папку")?;
                self.relocate_workspace(source, folder, cx);
                return Ok(());
            }
            Page::Create if self.library.folder => {
                let path = self
                    .library
                    .directory
                    .as_ref()
                    .ok_or("Выберите пустую папку")?
                    .join("Videron.space");
                let password = if let Some(inputs) = self.library.passwords.as_ref() {
                    let take = |f: &Entity<CaptionInput>, cx: &mut Context<Self>| {
                        f.update(cx, |field, cx| {
                            cx.notify();
                            field.take_password()
                        })
                    };
                    let pass = take(&inputs[0], cx);
                    let repeat = take(&inputs[1], cx);
                    if pass.chars().count() < 8 {
                        return Err("Пароль должен содержать не менее 8 символов");
                    }
                    if pass != repeat {
                        return Err("Пароли не совпадают. Введите их заново");
                    }
                    Some(pass)
                } else {
                    None
                };
                self.switch_to(session::Target::CreateFile(path, name, password), cx);
                return Ok(());
            }
            Page::Create => Change::New(name),
            Page::Rename(id) => Change::Rename(id, name),
            Page::Delete(id) => Change::Delete(id),
            Page::Forget(path, warned) => {
                // A stale ordinary submit must never discard a parked or newly recovered draft.
                if !discard_drafts && (warned || self.quick.needs_draft_consent(&path)?) {
                    self.library.page = Page::Forget(path, true);
                    return Ok(());
                }
                let mut profile = self
                    .library
                    .profile
                    .clone()
                    .ok_or("Библиотека недоступна")?;
                if self.io.store.as_ref().is_some_and(|s| s.path() == path) {
                    self.library.detach = Some(working_copy::Leaving {
                        path,
                        removal: None,
                    });
                    self.switch_file(profile.personal().to_owned(), None, cx);
                } else {
                    self.io.busy = Some("Отключаю файл…");
                    let ticket = session::epoch(cx);
                    let task = cx.background_spawn(async move {
                        let result = profile.forget(&path);
                        (profile, path, result)
                    });
                    cx.spawn(async move |view, cx| {
                        let (profile, path, result) = task.await;
                        let _ = view.update(cx, |v, cx| {
                            if result.is_ok() {
                                v.library.profile = Some(profile);
                                v.forget_registered_file(&path);
                            }
                            if session::valid(ticket, cx) {
                                v.io.busy = None;
                                if let Err(msg) = result {
                                    v.io.error = Some(msg);
                                } else {
                                    v.open_catalog(cx);
                                    v.notice =
                                        Some("Файл убран из списка · Данные остались на диске");
                                }
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.switch_to(session::Target::Edit(edit), cx);
        Ok(())
    }

    pub(super) fn attach_folder(&mut self, cx: &mut Context<Self>) {
        let ticket = session::epoch(cx);
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            directories: true,
            files: false,
            multiple: false,
            prompt: Some(crate::tr("Открыть папку пространства")),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) || v.io.blocked() || v.shielded() {
                    return;
                }
                match result {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            v.switch_file(path.join("Videron.space"), None, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => v.notice = Some("Не удалось выбрать папку"),
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn choose_project_folder(&mut self, cx: &mut Context<Self>) {
        let ticket = session::epoch(cx);
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            directories: true,
            files: false,
            multiple: false,
            prompt: Some(crate::tr("Выбрать пустую папку")),
        });
        let owner = self.library.name.clone();
        let opened = self.library.opened;
        let moving = matches!(self.library.page, Page::Relocate(_));
        cx.spawn(async move |view, cx| {
            let result = prompt.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx)
                    || v.library.name != owner
                    || v.library.opened != opened
                    || !matches!(v.library.page, Page::Create | Page::Relocate(_))
                    || moving != matches!(v.library.page, Page::Relocate(_))
                {
                    return;
                }
                match result {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            v.library.folder = true;
                            v.library.directory = Some(path);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => v.io.error = Some("Не удалось выбрать папку"),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn library_key(
        &mut self,
        k: &Keystroke,
        held: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(self.library.page, Page::List) {
            if !self.library.menu.active()
                && matches!(k.key.as_str(), "up" | "down")
                && let Some(id) = self.io.store.as_ref().and_then(Store::active)
            {
                self.library
                    .menu
                    .focus(Some(CatalogItem::Space(id.to_owned())));
            }
            if self.library.menu.navigate(k) {
                cx.notify();
            } else if !held {
                match k.key.as_str() {
                    "escape" => self.catalog_action(Command::Cancel, w, cx),
                    "enter" | "space" if let Some(item) = self.library.menu.current() => {
                        self.choose_catalog_item(item, w, cx);
                    }
                    _ => {}
                }
            }
            return true;
        }
        if self.library.sealed_preview.is_some() && matches!(self.library.page, Page::Sync) {
            if !held && k.key == "escape" {
                self.hide_sealed_preview(w, cx);
            } else if !held && k.key == "enter" {
                self.submit_sealed_preview(w, cx);
            }
            return true;
        }
        if matches!(self.library.page, Page::Copy(_)) {
            // Enter in a project name field must never confirm a removal.
            if !held && k.key == "escape" {
                self.copy_back(w, cx);
            }
            return true;
        }
        if matches!(self.library.page, Page::Agents) {
            match k.key.as_str() {
                "escape" if !held => self.catalog_action(Command::Cancel, w, cx),
                "enter" if !held && self.library.name.is_some() => {
                    self.catalog_action(Command::Agent(mcp_ui::Action::Register), w, cx)
                }
                _ => {}
            }
            return true;
        }
        if matches!(self.library.page, Page::Extensions) {
            if k.key == "escape" && !held {
                self.catalog_action(Command::Cancel, w, cx);
            }
            return true;
        }
        if matches!(self.library.page, Page::Export) {
            return self.export_key(k, held, w, cx);
        }
        if matches!(self.library.page, Page::Import) {
            match k.key.as_str() {
                "escape" => self.catalog_action(Command::Cancel, w, cx),
                "enter" if !held => {
                    self.catalog_action(Command::Import(import_ui::Action::Submit), w, cx)
                }
                _ => {}
            }
            return true;
        }
        if self.library.server.backups.is_some() {
            return self.backup_key(k, held, w, cx);
        }
        if self.library.protection.is_some() {
            return self.protection_key(k, held, w, cx);
        }
        if matches!(self.library.page, Page::Server) && self.server_key(k, held, w, cx) {
            return true;
        }
        if matches!(self.library.page, Page::Voice) && self.voice_key(k, held, cx) {
            return true;
        }
        if held && k.key == "enter" {
            return true;
        }
        match k.key.as_str() {
            "escape" => self.catalog_action(Command::Cancel, w, cx),
            "enter" if self.access.custom.is_some() => self.apply_minutes(cx),
            "tab" if self.library.move_password.is_some() => {
                if let Some(input) = &self.library.move_password {
                    input.read(cx).focus_handle(cx).focus(w, cx);
                }
            }
            "tab" if self.library.name.is_some() => {
                let fields: Vec<_> = self
                    .library
                    .name
                    .iter()
                    .chain(self.library.body.iter())
                    .chain(self.library.passwords.iter().flatten())
                    .map(|f| f.read(cx).focus_handle(cx))
                    .collect();
                let index = fields
                    .iter()
                    .position(|f| f.is_focused(w))
                    .unwrap_or_default();
                let step = if k.modifiers.shift {
                    fields.len() - 1
                } else {
                    1
                };
                fields[(index + step) % fields.len()].focus(w, cx);
            }
            "enter"
                if self.library.body.is_some() && !k.modifiers.control && !k.modifiers.platform =>
            {
                let body = self
                    .library
                    .body
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .focus_handle(cx);
                if body.is_focused(w) {
                    return false;
                }
                body.focus(w, cx);
            }
            "enter"
                if matches!(self.library.page, Page::Relocate(_))
                    && self.library.directory.is_none() =>
            {
                self.catalog_action(Command::Choose, w, cx)
            }
            "enter"
                if self.library.name.is_some()
                    || matches!(self.library.page, Page::Relocate(_)) =>
            {
                self.catalog_action(Command::Submit, w, cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}
