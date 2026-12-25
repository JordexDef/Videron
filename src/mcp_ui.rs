//! A registration belongs to the device. A live grant belongs to one
//! window, workspace and note and is never part of a saved project.
use super::*;
use library_ui::Page;
use std::{path::PathBuf, rc::Rc, time::Duration};
use videron_map::{
    mcp::{
        self,
        clients::{self, Client},
    },
    save_layout::Layout,
    storage::{SharedRevision, TaskSaved},
};

pub(super) const ENDED: &str = "Доступ завершён";
const NO_PROFILE: &str = "Откройте личную библиотеку для настройки агентов.";
const INVALID: &str = "Эту заметку нельзя открыть для агента.";

#[derive(Clone)]
pub(super) enum Action {
    Open(Option<String>),
    Local(acp_ui::Action),
    Back,
    Add,
    Register,
    Copy(String),
    Ask(Client, bool),
    Mode(bool),
    Confirm,
    Stop,
}

pub(super) struct Panel {
    owner: Rc<()>,
    pub target: Option<String>,
    pub launch: Option<acp_ui::Form>,
    pub clients: Vec<Client>,
    pub confirm: Option<(Client, bool)>,
    pub status: Option<&'static str>,
    pub busy: bool,
    pub settings: bool,
    pub tasks: bool,
}

pub(super) struct Access {
    pub acp: Option<acp_ui::Session>,
    pub owner: Rc<()>,
    epoch: u64,
    pub root: String,
    pub tasks: bool,
    pub client: Client,
    pub status: &'static str,
    revision: SharedRevision,
    workspace: (PathBuf, Option<String>, bool),
    pub grant: Option<mcp::Grant>,
    last: Option<Instant>,
}

enum Registry {
    List,
    Add(String),
    Copy(String),
    Forget(String),
}

impl MapView {
    fn mcp_dir(&self) -> Option<PathBuf> {
        self.library
            .profile
            .as_ref()
            .map(|p| p.personal().with_file_name("mcp"))
    }

    pub(super) fn mcp_button(
        &self,
        id: &str,
        editor: bool,
        compact: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<crate::session_panel::Control> {
        if self.library.profile.is_none() || self.archive.version.is_some() {
            return None;
        }
        let id = id.to_owned();
        let live = self
            .library
            .shared_note
            .as_ref()
            .is_some_and(|a| a.root == id && a.grant.is_some());
        Some(
            session_panel::password_control(if editor { "ed-mcp" } else { "map-mcp" }, p)
                .role(accesskit::Role::Button)
                .aria_label(crate::tr("Доступ ИИ-агентов к заметке"))
                .when(compact, |b| b.relative().w(px(30.)).flex_shrink_0().px_0())
                .when(live, |b| {
                    b.bg(rgb(p.active)).child(
                        div()
                            .size(px(7.))
                            .rounded_full()
                            .bg(rgb(p.outline[2]))
                            .when(compact, |dot| dot.absolute().right(px(2.)).top(px(2.))),
                    )
                })
                .when(compact, |b| {
                    b.child(tab_icon::icon("lucide/bot", p.muted, 16.))
                })
                .when(!compact, |b| b.child(crate::tr("ИИ-агент")))
                .tooltip(move |_, cx| {
                    cx.new(move |_| library_tools::Hint("Доступ ИИ-агентов к заметке", p))
                        .into()
                })
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.catalog_action(
                        library_ui::Command::Agent(Action::Open(Some(id.clone()))),
                        w,
                        cx,
                    )
                })),
        )
    }

    pub(super) fn stop_mcp(&mut self) {
        if self.library.shared_note.take().is_some() {
            if let Some(panel) = self.library.agents.as_mut() {
                panel.status = Some(ENDED);
            }
        }
    }

    pub(super) fn live_agent_root(&self, cx: &App) -> Option<&str> {
        use videron_map::acp::Status;
        let a = self.library.shared_note.as_ref()?;
        (a.tasks
            && a.grant.is_some()
            && !self.shielded()
            && session::valid(a.epoch, cx)
            && a.acp.as_ref().is_none_or(|s| {
                !s.stopping()
                    && matches!(
                        s.status(),
                        Status::Waiting | Status::Working | Status::Permission
                    )
            }))
        .then_some(a.root.as_str())
    }

    pub(super) fn reconcile_mcp(&mut self, cx: &App) {
        let Some(access) = self.library.shared_note.as_mut() else {
            return;
        };
        if session::valid(access.epoch, cx)
            && let Some(store) = &self.io.store
            && store.path() == access.workspace.0
            && store.active() == access.workspace.1.as_deref()
            && store.encrypted() == access.workspace.2
        {
            if access.revision.matches(store, &access.root) {
                return;
            }
            if let Some(revision) = store.shared_revision(&access.root) {
                access.revision = revision;
                return;
            }
        }
        self.stop_mcp();
    }

    pub(super) fn agent_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if let Action::Open(target) = action {
            self.commit_data_cell(cx);
            let settings = self.access.menu && matches!(self.library.page, Page::Security);
            if let Some(id) = &target
                && self
                    .library
                    .shared_note
                    .as_ref()
                    .is_some_and(|a| a.root != *id && a.acp.as_ref().is_some_and(|s| s.finished()))
            {
                self.stop_mcp();
            }
            let target =
                target.or_else(|| self.library.shared_note.as_ref().map(|a| a.root.clone()));
            if self.library.settings.is_none() {
                self.open_catalog(cx);
            }
            self.focus.focus(w, cx);
            self.library.page = Page::Agents;
            self.library.agents = Some(Panel {
                owner: Rc::new(()),
                target,
                launch: None,
                clients: vec![],
                confirm: None,
                status: None,
                busy: false,
                settings,
                tasks: false,
            });
            self.agent_registry(Registry::List, cx);
            return;
        }
        if let Action::Local(local) = action {
            self.acp_action(local, w, cx);
            return;
        }
        let Some(panel) = self.library.agents.as_mut() else {
            return;
        };
        if panel.busy && !matches!(action, Action::Stop | Action::Back) {
            return;
        }
        panel.status = None;
        match action {
            Action::Open(_) | Action::Local(_) => unreachable!(),
            Action::Back => {
                if panel.launch.is_none() {
                    self.decline_visible_acp();
                }
                let Some(panel) = self.library.agents.as_mut() else {
                    return;
                };
                if panel.launch.take().is_none()
                    && panel.confirm.take().is_none()
                    && self.library.name.take().is_none()
                {
                    if panel.settings && self.library.settings.is_none() {
                        self.library.page = Page::Security;
                        self.library.agents = None;
                    } else {
                        self.dismiss_session_menu(w, cx);
                    }
                }
                self.focus.focus(w, cx);
            }
            Action::Add => {
                let field = library_ui::field(Some(String::new()), self.dark(w), cx);
                field.read(cx).focus_handle(cx).focus(w, cx);
                self.library.name = Some(field);
            }
            Action::Register => {
                if let Some(field) = &self.library.name {
                    self.focus.focus(w, cx);
                    self.agent_registry(Registry::Add(field.read(cx).value()), cx);
                }
            }
            Action::Copy(id) => self.agent_registry(Registry::Copy(id), cx),
            Action::Stop => self.stop_mcp(),
            Action::Ask(client, remove) => {
                panel.tasks = false;
                panel.confirm = Some((client, remove));
            }
            Action::Mode(tasks) => panel.tasks = tasks,
            Action::Confirm => {
                let Some((client, remove)) = panel.confirm.take() else {
                    return;
                };
                if remove {
                    if self
                        .library
                        .shared_note
                        .as_ref()
                        .is_some_and(|a| a.client.id == client.id)
                    {
                        self.stop_mcp();
                    }
                    self.agent_registry(Registry::Forget(client.id), cx);
                } else if let Some(root) = panel.target.clone() {
                    let tasks = panel.tasks;
                    self.start_mcp(root, client, tasks, None, cx);
                }
            }
        }
        cx.notify();
    }

    fn agent_registry(&mut self, job: Registry, cx: &mut Context<Self>) {
        let Some(dir) = self.mcp_dir() else {
            self.io.error = Some(NO_PROFILE);
            return;
        };
        let Some(panel) = &mut self.library.agents else {
            return;
        };
        panel.busy = true;
        let owner = panel.owner.clone();
        let ticket = session::epoch(cx);
        let task = cx.background_spawn(async move {
            let (copy, status) = match job {
                Registry::List => (None, None),
                Registry::Add(name) => (
                    Some(clients::register(&dir, name.trim())?.id),
                    Some("Агент добавлен. Вставьте настройки в клиент MCP."),
                ),
                Registry::Copy(id) => (
                    Some(id),
                    Some("Настройки скопированы. Вставьте их в клиент MCP."),
                ),
                Registry::Forget(id) => {
                    clients::forget(&dir, &id)?;
                    (None, Some("Регистрация удалена"))
                }
            };
            let config = copy.map(|id| clients::config(&dir, &id)).transpose()?;
            Ok::<_, &'static str>((clients::list(&dir)?, config, status))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) || v.shielded() {
                    return;
                }
                let Some(panel) = v
                    .library
                    .agents
                    .as_mut()
                    .filter(|p| Rc::ptr_eq(&p.owner, &owner))
                else {
                    return;
                };
                panel.busy = false;
                match result {
                    Ok((clients, config, status)) => {
                        panel.clients = clients;
                        panel.status = status;
                        if let Some(config) = config {
                            v.library.name = None;
                            #[cfg(feature = "screenshots")]
                            let fixture = std::env::var_os("VIDERON_LIBRARY_FIXTURE").is_some();
                            #[cfg(not(feature = "screenshots"))]
                            let fixture = false;
                            if !fixture {
                                cx.write_to_clipboard(ClipboardItem::new_string(config));
                            } else {
                                #[cfg(feature = "screenshots")]
                                crate::library_checks::capture_mcp_config(config);
                            }
                        }
                    }
                    Err(e) => v.io.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn start_mcp(
        &mut self,
        root: String,
        client: Client,
        tasks: bool,
        launch: Option<(acp_ui::Session, videron_map::acp::Config)>,
        cx: &mut Context<Self>,
    ) {
        if self.library.shared_note.as_ref().is_some_and(|a| {
            a.acp.as_ref().is_some_and(|s| !s.finished()) || (launch.is_some() && a.acp.is_none())
        }) {
            self.io.error = Some("Завершите текущий сеанс или отзовите доступ.");
            return;
        }
        self.commit_data_cell(cx);
        let Some(dir) = self.mcp_dir() else {
            self.io.error = Some(NO_PROFILE);
            return;
        };
        let Some(revision) = self
            .io
            .store
            .as_ref()
            .and_then(|s| s.shared_revision(&root))
        else {
            self.io.error = Some(INVALID);
            return;
        };
        self.stop_mcp();
        if let Some(panel) = &mut self.library.agents {
            panel.status = None;
        }
        let owner = Rc::new(());
        let ticket = session::epoch(cx);
        let clock = session::clock(cx);
        let id = client.id.clone();
        let store = self.io.store.as_ref().unwrap();
        let (acp, config) = launch.map_or((None, None), |(mut run, config)| {
            run.draft = self
                .library
                .agents
                .as_mut()
                .and_then(|panel| panel.launch.take());
            (Some(run), Some(config))
        });
        self.library.shared_note = Some(Access {
            acp,
            workspace: (
                store.path().to_owned(),
                store.active().map(str::to_owned),
                store.encrypted(),
            ),
            root,
            tasks,
            client,
            owner: owner.clone(),
            epoch: ticket,
            status: "Открываем доступ…",
            revision,
            grant: None,
            last: None,
        });
        let task = cx.background_spawn(async move {
            if let Some(config) = config {
                mcp::temporary(&dir, clock, ticket, tasks)
                    .map(|(grant, rx, reader, server)| (grant, rx, reader, Some((config, server))))
            } else {
                mcp::start(&dir, &id, clock, ticket, tasks)
                    .map(|(grant, rx, reader)| (grant, rx, reader, None))
            }
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let work = view.update(cx, |v, cx| {
                v.reconcile_mcp(cx);
                let access = v
                    .library
                    .shared_note
                    .as_mut()
                    .filter(|a| Rc::ptr_eq(&a.owner, &owner))?;
                cx.notify();
                match result {
                    Ok((grant, rx, reader, local)) => {
                        if let Some(s) = &mut access.acp
                            && s.stopping()
                        {
                            s.fail("VD_AGENT_REVOKED");
                            return None;
                        }
                        access.grant = Some(grant);
                        access.status = "Ожидаем запрос";
                        if let Some((config, server)) = local {
                            v.launch_acp(owner.clone(), config, server, cx);
                        }
                        Some((rx, reader))
                    }
                    Err(e) => {
                        if let Some(run) = &mut access.acp {
                            run.fail("VD_AGENT_CHANNEL");
                            return None;
                        }
                        v.stop_mcp();
                        v.io.error = Some(e);
                        if !v.access.menu {
                            v.notice = Some(e);
                        }
                        None
                    }
                }
            });
            let Ok(Some((requests, mut reader))) = work else {
                return;
            };
            while let Ok(query) = requests.recv().await {
                let writing = query.writes();
                let Ok(Some((snapshot, id, layout, revision))) = view.update(cx, |v, cx| {
                    if !v.can_answer(&owner, cx) || (writing && !v.can_write_mcp()) {
                        return None;
                    }
                    if writing
                        || v.library
                            .shared_note
                            .as_ref()
                            .is_some_and(|a| v.preview_id() == Some(&a.root))
                    {
                        v.commit_data_cell(cx);
                    }
                    v.reconcile_mcp(cx);
                    Some((
                        v.io.store.clone()?,
                        v.library.shared_note.as_ref()?.root.clone(),
                        writing.then(|| Layout::capture(&v.maps[FOLDERS..])),
                        v.board.revision(),
                    ))
                }) else {
                    query.cancel();
                    continue;
                };
                let (next, snapshot, query, id, outcome) = cx
                    .background_executor()
                    .spawn(async move {
                        let outcome = reader.prepare(&query, &snapshot, &id, layout);
                        (reader, snapshot, query, id, outcome)
                    })
                    .await;
                reader = next;
                let answer = match outcome {
                    mcp::Response::Reply(answer) => answer,
                    mcp::Response::Publish(plan) => {
                        // The expensive preparation never owns the UI. Re-check
                        // both the editor snapshot and map before reserving save.
                        let Ok(Some(window)) = view.update(cx, |v, _| v.access.window) else {
                            query.cancel();
                            continue;
                        };
                        let Ok(Ok(Some(prior))) = window.update(cx, |_, w, cx| {
                            view.update(cx, |v, cx| {
                                if !v.can_answer(&owner, cx)
                                    || !v.can_write_mcp()
                                    || v.board.revision() != revision
                                    || !v.io.store.as_ref()?.same_snapshot(&snapshot)
                                {
                                    return None;
                                }
                                v.access.writing = true;
                                v.io.busy = Some("Сохраняю задачи агента…");
                                let prior = w.focused(cx);
                                v.focus.focus(w, cx);
                                cx.notify();
                                Some(prior)
                            })
                        }) else {
                            query.cancel();
                            continue;
                        };
                        let (next, query, saved, answer) = cx
                            .background_executor()
                            .spawn(async move {
                                let saved = plan.commit(&|| query.check());
                                let answer = match &saved {
                                    Ok(saved) => reader.answer(&query, saved.store(), &id),
                                    Err(e) => Err(*e),
                                };
                                (reader, query, saved, answer)
                            })
                            .await;
                        reader = next;
                        let _ = window.update(cx, |_, w, cx| {
                            view.update(cx, |v, cx| {
                                v.io.busy = None;
                                let published = saved.is_ok();
                                if let Ok(saved) = saved {
                                    v.apply_agent_tasks(saved);
                                }
                                v.wrote(cx);
                                if !v.shielded() && !session::pending(cx) {
                                    if let Some(prior) = prior {
                                        prior.focus(w, cx);
                                    }
                                    if published && v.library.server.transfer.link.is_some() {
                                        v.poll_project(false, cx);
                                    }
                                }
                                if !v.can_answer(&owner, cx) {
                                    query.cancel();
                                    return;
                                }
                                v.agent_activity(answer.is_ok(), cx);
                                query.finish(answer);
                            })
                        });
                        continue;
                    }
                };
                if view
                    .update(cx, |v, cx| {
                        if !v.can_answer(&owner, cx)
                            || !v
                                .io
                                .store
                                .as_ref()
                                .is_some_and(|s| s.same_snapshot(&snapshot))
                        {
                            query.cancel();
                            return;
                        }
                        v.agent_activity(answer.is_ok(), cx);
                        query.finish(answer);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn can_write_mcp(&self) -> bool {
        self.library.shared_note.as_ref().is_some_and(|a| a.tasks)
            && !self.access.writing
            && !self.io.auto.running
            && !self.io.shared.busy
            && !self.library.server.transfer.busy
            && !self.io.closing
            && self.idx >= FOLDERS
            && self.draft.is_none()
            && self.grid_drag.is_none()
            && !self.scene().active()
            && !self.drawing.active()
            && self.explorer.pane.drag.is_none()
            && self.archive.version.is_none()
    }

    fn apply_agent_tasks(&mut self, saved: TaskSaved) {
        match saved {
            TaskSaved::Updated(store, history) => {
                self.io.store = Some(*store);
                self.archive.reset_for_document(history);
            }
            TaskSaved::Added(file) => {
                // Creation only appends children. Keep live editors, tabs,
                // private sources, selections and per-folder cameras intact.
                let mut file = *file;
                let preview = self.preview_id().map(str::to_owned);
                for (old, new) in self.maps[FOLDERS..].iter().zip(&mut file.file.maps) {
                    if new.id != old.id {
                        continue;
                    }
                    new.scene.camera = old.scene.camera;
                    new.layout_prepared = old.layout_prepared;
                    new.selected_ink.clone_from(&old.selected_ink);
                    let selected: std::collections::HashSet<_> = old
                        .scene
                        .nodes
                        .iter()
                        .filter(|n| n.selected)
                        .map(|n| &n.id)
                        .collect();
                    for n in &mut new.scene.nodes {
                        n.selected = selected.contains(&n.id);
                    }
                }
                for (id, source) in file.file.documents {
                    self.reader.sources.entry(id).or_insert(source);
                }
                self.io.store = Some(file.store);
                self.archive.reset_for_document(file.history);
                self.maps.truncate(FOLDERS);
                for map in &mut file.file.maps {
                    map.scene.restore_automatic(!self.free_layout);
                }
                self.maps.extend(file.file.maps);
                self.translate_node_labels(None);
                self.preview =
                    preview.and_then(|id| self.scene().nodes.iter().position(|n| n.id == id));
                self.board = file.file.board;
                self.layers = Rc::default();
                self.sync_explorer(false);
                self.library.import_undo = None;
            }
        }
        self.refresh_open_tasks();
        self.metrics = Default::default();
        self.sync_metrics();
        self.io.auto.reset(self.board.revision(), true);
    }

    fn can_answer(&self, owner: &Rc<()>, cx: &App) -> bool {
        !self.shielded()
            && !self.io.blocked()
            && self.library.shared_note.as_ref().is_some_and(|a| {
                Rc::ptr_eq(&a.owner, owner) && a.grant.is_some() && session::valid(a.epoch, cx)
            })
    }

    fn agent_activity(&mut self, ok: bool, cx: &mut Context<Self>) {
        let Some(access) = self.library.shared_note.as_mut() else {
            return;
        };
        if access.acp.is_some() {
            return;
        }
        access.status = if ok {
            "Запрос получен"
        } else {
            "Ошибка запроса"
        };
        let last = Instant::now();
        let scheduled = access.last.is_some();
        access.last = Some(last);
        cx.notify();
        if scheduled {
            return;
        }
        let owner = access.owner.clone();
        cx.spawn(async move |view, cx| {
            let mut remaining = Duration::from_secs(30);
            loop {
                cx.background_executor().timer(remaining).await;
                let Ok(Some(next)) = view.update(cx, |v, cx| {
                    let access = v
                        .library
                        .shared_note
                        .as_mut()
                        .filter(|a| Rc::ptr_eq(&a.owner, &owner))?;
                    let wait = Duration::from_secs(30).saturating_sub(access.last?.elapsed());
                    if wait.is_zero() {
                        access.status = "Ожидаем запрос";
                        access.last = None;
                        cx.notify();
                        None
                    } else {
                        Some(wait)
                    }
                }) else {
                    break;
                };
                remaining = next;
            }
        })
        .detach();
    }
}
