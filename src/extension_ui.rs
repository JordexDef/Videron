//! The manager owns the session. Leaving it revokes permission, including
//! callbacks that were already queued on the UI thread.
use super::*;
use library_ui::{NewBody, Page};
use std::collections::HashMap;
use videron_map::{
    extensions::{
        ExtensionEdit, Grant, InstalledFile, LanguageEdit, LanguagePack, Manifest,
        save_language_template,
    },
    save_layout::Layout,
    storage::Store,
};

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[path = "extension_run.rs"]
mod runner;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use runner::Running;

#[path = "extension_navigation.rs"]
mod navigation;

pub(super) enum CatalogEdit {
    View(ExtensionEdit),
    Language(LanguageEdit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Languages,
    Use(String),
    Language(usize),
    Template,
    Update,
    Open(Option<String>),
    Pick,
    Back,
    Details(usize),
    Toggle,
    Remove,
    Confirm,
    View(Option<usize>),
    Direct(usize, usize),
    Spectrum,
    Tag(usize),
    Visit(String),
    Next,
    Previous,
}

pub(super) enum Screen {
    List,
    Languages,
    Language(usize),
    Review(LanguagePack, Option<usize>),
    ForgetLanguage(usize),
    Install(Manifest),
    Details(usize),
    Remove(usize),
    Ask(usize, Grant),
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    Running(Running),
    Spectrum(Vec<(String, Vec<(String, usize)>)>, Option<usize>),
}

pub(super) struct Panel {
    pub nav: shell::KeyboardMenu<Action>,
    id: Rc<()>,
    pub target: Option<String>,
    pub views: Vec<Manifest>,
    pub packs: Vec<LanguagePack>,
    from_settings: bool,
    pub screen: Screen,
    pub page: usize,
    pub loading: bool,
    pub unavailable: Option<&'static str>,
    pub status: Option<&'static str>,
    pub pending_create: Option<String>,
}

impl Panel {
    pub fn target_kind(&self, store: &Store) -> Option<&'static str> {
        store.extension_note_type(self.target.as_deref()?)
    }

    pub fn target_title<'a>(&self, store: &'a Store) -> Option<&'a str> {
        self.target_kind(store)?;
        store.public_title(self.target.as_deref()?)
    }

    fn set(&mut self, screen: Screen) {
        self.screen = screen;
        self.page = 0;
        if self.nav.active() {
            self.nav.focus(None);
        }
        self.status = None;
    }

    pub fn languages(&self) -> bool {
        matches!(
            self.screen,
            Screen::Languages
                | Screen::Language(_)
                | Screen::Review(..)
                | Screen::ForgetLanguage(_)
        )
    }

    pub(crate) fn review(&mut self, file: InstalledFile) -> Result<(), &'static str> {
        match file {
            InstalledFile::View(view) if matches!(self.screen, Screen::List) => {
                self.set(Screen::Install(view))
            }
            InstalledFile::View(_) => return Err("Нужен языковой пакет с apiVersion 1"),
            InstalledFile::Language(pack) => {
                let update = if let Screen::Language(i) = self.screen {
                    let current = &self.packs[i];
                    if pack.id != current.id || pack.locale != current.locale {
                        return Err("Выберите пакет с тем же идентификатором и кодом языка");
                    }
                    Some(i)
                } else {
                    None
                };
                self.set(Screen::Review(pack, update))
            }
        }
        Ok(())
    }

    fn back(&mut self) -> bool {
        let resume = self.parent_item();
        let next = match &mut self.screen {
            Screen::List => return false,
            Screen::Languages if self.from_settings => return false,
            Screen::ForgetLanguage(i) | Screen::Review(_, Some(i)) => Screen::Language(*i),
            Screen::Language(_) | Screen::Review(_, None) => Screen::Languages,
            Screen::Remove(i) | Screen::Ask(i, _) => Screen::Details(*i),
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            Screen::Running(run) => Screen::Details(run.index),
            Screen::Spectrum(_, tag @ Some(_)) => {
                self.page = tag.take().unwrap() / PAGE;
                if self.nav.active() {
                    self.nav.focus(resume);
                }
                return true;
            }
            _ => Screen::List,
        };
        self.set(next);
        if let Some(Action::Details(i) | Action::Language(i)) = &resume {
            self.page = *i / PAGE;
        }
        if self.nav.active() {
            self.nav.focus(resume);
        }
        true
    }

    pub fn complete_create(&mut self, result: Result<String, &'static str>) {
        if let Some(request) = self.pending_create.take() {
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            if let Screen::Running(run) = &mut self.screen {
                run.reply(&request, result.map(|id| serde_json::json!({"id":id})));
            }
            #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
            let _ = (request, result);
        }
    }
}

pub(super) const PAGE: usize = 12;
const CLOSED: &str = "Откройте расширение заново";
const NO_LIBRARY: &str = "Для управления расширениями откройте личную библиотеку";

impl MapView {
    fn extension_load(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        self.commit_data_cell(cx);
        if self.library.settings.is_none() {
            self.open_catalog(cx);
        }
        let Some(store) = &self.io.store else { return };
        let profile = self.library.profile.clone();
        let library = store.library().then(|| store.clone());
        let target = target.filter(|id| store.extension_note_type(id).is_some());
        let id = Rc::new(());
        self.library.page = Page::Extensions;
        self.library.extensions = Some(Panel {
            nav: Default::default(),
            id: id.clone(),
            target,
            views: Vec::new(),
            packs: Vec::new(),
            from_settings: false,
            screen: Screen::List,
            page: 0,
            loading: true,
            unavailable: None,
            status: None,
            pending_create: None,
        });
        let ticket = session::epoch(cx);
        let task = cx.background_spawn(async move {
            if let Some(store) = library {
                store.extension_catalogue()
            } else {
                profile.ok_or(NO_LIBRARY)?.extension_catalogue()
            }
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if let Some(panel) = v.active_extensions(&id, ticket, cx) {
                    panel.loading = false;
                    match result {
                        Ok((views, packs)) => {
                            panel.views = views;
                            panel.packs = packs;
                        }
                        Err(err) => panel.unavailable = Some(err),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
    }

    fn active_extensions(&mut self, id: &Rc<()>, ticket: u64, cx: &App) -> Option<&mut Panel> {
        if !self.access.menu
            || self.shielded()
            || !session::valid(ticket, cx)
            || !matches!(self.library.page, Page::Extensions)
        {
            return None;
        }
        self.library
            .extensions
            .as_mut()
            .filter(|p| Rc::ptr_eq(&p.id, id))
    }

    pub(super) fn export_language(
        &mut self,
        path: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.library.extensions.as_mut() else {
            return;
        };
        let id = panel.id.clone();
        let ticket = session::epoch(cx);
        panel.loading = true;
        let prompt = path.is_none().then(|| {
            let dir = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| ".".into());
            cx.prompt_for_new_path(&dir, Some("Videron.language.json"))
        });
        cx.spawn(async move |view, cx| {
            let selected = match prompt {
                None => Ok(path),
                Some(prompt) => match prompt.await {
                    Ok(Ok(path)) => Ok(path),
                    _ => Err("Не удалось выбрать файл"),
                },
            };
            let result = match selected {
                Ok(Some(mut file)) => {
                    if !view
                        .update(cx, |v, cx| v.active_extensions(&id, ticket, cx).is_some())
                        .unwrap_or(false)
                    {
                        return;
                    }
                    if file.extension().is_none() {
                        file.set_extension("json");
                    }
                    cx.background_executor()
                        .spawn(async move { save_language_template(&file) })
                        .await
                        .map(|_| Some("Шаблон сохранён"))
                }
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = view.update(cx, |v, cx| {
                if let Some(panel) = v.active_extensions(&id, ticket, cx) {
                    panel.loading = false;
                    match result {
                        Ok(status) => panel.status = status,
                        Err(e) => v.io.error = Some(e),
                    }
                    cx.notify()
                }
            });
        })
        .detach()
    }

    fn pick_extension(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.library.extensions.as_mut() else {
            return;
        };
        let id = panel.id.clone();
        panel.loading = true;
        let ticket = session::epoch(cx);
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::tr("Открыть манифест JSON")),
        });
        cx.spawn(async move |view, cx| {
            let result = match prompt.await {
                Ok(Ok(Some(mut items))) if !items.is_empty() => {
                    if !view
                        .update(cx, |v, cx| v.active_extensions(&id, ticket, cx).is_some())
                        .unwrap_or(false)
                    {
                        return;
                    }
                    let path = items.pop().unwrap();
                    cx.background_executor()
                        .spawn(async move { InstalledFile::from_path(&path) })
                        .await
                        .map(Some)
                }
                Ok(Ok(_)) => Ok(None),
                _ => Err("Не удалось открыть окно выбора файла"),
            };
            let _ = view.update(cx, |v, cx| {
                if let Some(panel) = v.active_extensions(&id, ticket, cx) {
                    panel.loading = false;
                    match result {
                        Ok(Some(m)) => {
                            if let Err(e) = panel.review(m) {
                                v.io.error = Some(e)
                            }
                        }
                        Ok(None) => (),
                        Err(err) => v.io.error = Some(err),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
    }

    pub(super) fn edit_extensions(&mut self, edit: CatalogEdit, cx: &mut Context<Self>) {
        if self.io.auto.running {
            self.after_write(autosave::AfterWrite::Extension(edit), cx);
            return;
        }
        let Some(panel) = &self.library.extensions else {
            return;
        };
        let Some(store) = &self.io.store else { return };
        let id = panel.id.clone();
        let profile = self.library.profile.clone();
        let library = store
            .library()
            .then(|| (store.clone(), Layout::capture(&self.maps[FOLDERS..])));
        let ticket = session::epoch(cx);
        let language = matches!(&edit, CatalogEdit::Language(_));
        let reset = matches!(&edit,CatalogEdit::Language(LanguageEdit::Remove(id)) if panel.packs.iter().any(|p|&p.id==id && p.locale==self.library.language.locale()));
        let (detail, status) = match &edit {
            CatalogEdit::View(ExtensionEdit::Install(m)) => (
                Some(m.id.clone()),
                "Установлено. Для запуска выберите команду или откройте окно расширения.",
            ),
            CatalogEdit::View(ExtensionEdit::Enable(i, on)) => (
                Some(i.clone()),
                if *on {
                    "Расширение включено"
                } else {
                    "Расширение отключено"
                },
            ),
            CatalogEdit::View(ExtensionEdit::Remove(_)) => (None, "Расширение удалено"),
            CatalogEdit::Language(LanguageEdit::Install(m)) => {
                (Some(m.id.clone()), "Языковой пакет установлен")
            }
            CatalogEdit::Language(LanguageEdit::Update(_, m)) => {
                (Some(m.id.clone()), "Языковой пакет обновлён")
            }
            CatalogEdit::Language(LanguageEdit::Remove(_)) => (None, "Языковой пакет удалён"),
        };
        self.io.busy = Some("Сохраняю список расширений…");
        self.access.writing = true;
        let task = cx.background_spawn(async move {
            if let Some((mut store, layout)) = library {
                match edit {
                    CatalogEdit::View(edit) => store.edit_extensions(edit, &layout)?,
                    CatalogEdit::Language(edit) => store.edit_languages(edit, &layout)?,
                }
                Ok((store.extension_catalogue(), Some(store)))
            } else {
                let profile = profile.ok_or(NO_LIBRARY)?;
                match edit {
                    CatalogEdit::View(edit) => profile.edit_extensions(edit)?,
                    CatalogEdit::Language(edit) => profile.edit_languages(edit)?,
                }
                Ok((profile.extension_catalogue(), None))
            }
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                v.io.busy = None;
                match result {
                    Ok((views, store)) => {
                        if let Some(store) = store {
                            v.io.store = Some(store);
                            v.io.auto.reset(v.board.revision(), true);
                        }
                        if language && reset {
                            let previous = crate::tr("Без названия");
                            v.library.language.start("en".into());
                            v.refresh_language(&previous);
                            if let Some(profile) = v.library.profile.as_ref()
                                && let Err(e) = profile.set_preferred_language("en")
                            {
                                v.io.error = Some(e)
                            }
                        } else if language
                            && session::valid(ticket, cx)
                            && !v.shielded()
                            && let Ok((_, packs)) = &views
                        {
                            let previous = crate::tr("Без названия");
                            v.library.language.apply(packs);
                            v.refresh_language(&previous);
                        }
                        if let Some(panel) = v.active_extensions(&id, ticket, cx) {
                            panel.unavailable = views.as_ref().err().copied();
                            (panel.views, panel.packs) = views.unwrap_or_default();
                            let next = if language {
                                panel
                                    .packs
                                    .iter()
                                    .position(|p| Some(&p.id) == detail.as_ref())
                                    .map(Screen::Language)
                                    .unwrap_or(Screen::Languages)
                            } else {
                                panel
                                    .views
                                    .iter()
                                    .position(|m| Some(&m.id) == detail.as_ref())
                                    .map(Screen::Details)
                                    .unwrap_or(Screen::List)
                            };
                            panel.set(next);
                            panel.status = Some(status);
                        }
                    }
                    Err(e) if v.active_extensions(&id, ticket, cx).is_some() => {
                        v.io.error = Some(e)
                    }
                    _ => (),
                }
                v.wrote(cx);
            });
        })
        .detach();
    }

    pub(super) fn extension_action(&mut self, a: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.idx < FOLDERS || self.archive.version.is_some() {
            return;
        }
        if matches!(a, Action::Languages) && self.library.extensions.is_none() {
            self.extension_load(None, cx);
            if let Some(panel) = self.library.extensions.as_mut() {
                panel.from_settings = true;
                panel.set(Screen::Languages)
            }
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        if let Action::Open(id) = a {
            self.extension_load(id, cx);
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        let Some(panel) = self.library.extensions.as_mut() else {
            return;
        };
        let Some(store) = &self.io.store else { return };
        if panel.loading && !matches!(a, Action::Back) {
            return;
        }
        panel.status = None;
        match a {
            Action::Open(_) => (),
            Action::Languages => panel.set(Screen::Languages),
            Action::Language(i) if i < panel.packs.len() => panel.set(Screen::Language(i)),
            Action::Use(locale)
                if matches!(locale.as_str(), "ru" | "en")
                    || panel.packs.iter().any(|p| p.locale == locale) =>
            {
                let previous = crate::tr("Без названия");
                self.library.language.select(locale.clone(), &panel.packs);
                panel.set(Screen::Languages);
                panel.status = Some("Выбор языка действует до закрытия окна.");
                if let Some(profile) = self.library.profile.as_ref() {
                    match profile.set_preferred_language(&locale) {
                        Ok(()) => panel.status = Some("Язык сохранён на этом устройстве"),
                        Err(e) => self.io.error = Some(e),
                    }
                }
                self.refresh_language(&previous);
            }
            Action::Template => self.export_language(None, cx),
            Action::Update if matches!(panel.screen, Screen::Language(_)) => {
                self.pick_extension(cx)
            }
            Action::Remove if let Screen::Language(i) = panel.screen => {
                panel.set(Screen::ForgetLanguage(i))
            }
            Action::Back => {
                if !panel.back() {
                    if panel.target.is_some()
                        || self.library.settings == Some(settings::Section::Extensions)
                    {
                        self.dismiss_session_menu(w, cx);
                    } else {
                        self.library.extensions = None;
                        self.library.page = Page::Security;
                    }
                }
            }
            Action::Pick if panel.unavailable.is_none() => self.pick_extension(cx),
            Action::Details(i) if i < panel.views.len() => panel.set(Screen::Details(i)),
            Action::Toggle if let Screen::Details(i) = panel.screen => {
                let view = &panel.views[i];
                let edit = ExtensionEdit::Enable(view.id.clone(), !view.enabled);
                self.edit_extensions(CatalogEdit::View(edit), cx)
            }
            Action::Remove if let Screen::Details(i) = panel.screen => panel.set(Screen::Remove(i)),
            Action::Confirm => match &panel.screen {
                Screen::Review(pack, index) => {
                    let edit = match index {
                        Some(i) => LanguageEdit::Update(panel.packs[*i].id.clone(), pack.clone()),
                        None => LanguageEdit::Install(pack.clone()),
                    };
                    self.edit_extensions(CatalogEdit::Language(edit), cx);
                }
                Screen::ForgetLanguage(i) => {
                    let edit = LanguageEdit::Remove(panel.packs[*i].id.clone());
                    self.edit_extensions(CatalogEdit::Language(edit), cx);
                }
                Screen::Install(m) => {
                    let edit = ExtensionEdit::Install(m.clone());
                    self.edit_extensions(CatalogEdit::View(edit), cx)
                }
                Screen::Remove(i) => {
                    let edit = ExtensionEdit::Remove(panel.views[*i].id.clone());
                    self.edit_extensions(CatalogEdit::View(edit), cx)
                }
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                Screen::Ask(..) => {
                    if let Err(e) = self.launch_extension(w, cx) {
                        self.io.error = Some(e)
                    }
                }
                _ => (),
            },
            Action::Direct(i, j)
                if i < panel.views.len() && matches!(panel.screen, Screen::List) =>
            {
                panel.set(Screen::Details(i));
                self.extension_action(Action::View(Some(j)), w, cx);
            }
            Action::View(cmd) if let Screen::Details(i) = panel.screen => {
                let view = &panel.views[i];
                let note = cmd
                    .and_then(|index| view.commands.get(index))
                    .is_some_and(|c| c.scope == "note");
                let target = if note {
                    panel.target.clone().zip(panel.target_kind(store))
                } else {
                    None
                };
                match Grant::new(view, cmd, target) {
                    Ok(grant) => panel.set(Screen::Ask(i, grant)),
                    Err(err) => self.io.error = Some(err),
                }
            }
            Action::Spectrum => {
                let mut tags = HashMap::<String, Vec<(String, usize)>>::new();
                for (page, map) in self.maps.iter().enumerate().skip(FOLDERS) {
                    for node in &map.scene.nodes {
                        if store.extension_visible(&node.id) {
                            for tag in store.public_tags(&node.id) {
                                tags.entry(tag).or_default().push((node.id.clone(), page));
                            }
                        }
                    }
                }
                let mut tags = tags.into_iter().collect::<Vec<_>>();
                tags.sort_unstable_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
                panel.set(Screen::Spectrum(tags, None));
            }
            Action::Tag(i)
                if let Screen::Spectrum(tags, chosen) = &mut panel.screen
                    && i < tags.len() =>
            {
                *chosen = Some(i);
                panel.page = 0;
                if panel.nav.active() {
                    panel.nav.focus(None);
                }
            }
            Action::Visit(id) if store.extension_visible(&id) => {
                self.dismiss_session_menu(w, cx);
                self.open_target(&id, w, cx);
            }
            Action::Next | Action::Previous => {
                if matches!(a, Action::Next) {
                    panel.page += 1;
                } else {
                    panel.page = panel.page.saturating_sub(1);
                }
                if panel.nav.active() {
                    panel.nav.focus(None);
                }
            }
            _ => (),
        }
        cx.notify();
    }
}
