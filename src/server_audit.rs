//! Read-only inventory of a single project in the current server account.
//! Deletion and backup management deliberately use their existing reviews.
use super::*;
use server::{
    Audit, AuditFile,
    project::{Cancel, Project as RemoteProject},
};
use std::sync::Arc;
use videron_map::storage::server_files::audit::Breakdown;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Revisions,
    Objects,
}

impl Group {
    pub fn records(self, audit: &Audit) -> &[AuditFile] {
        match self {
            Self::Revisions => &audit.revisions,
            Self::Objects => &audit.objects,
        }
    }

    pub fn bytes(self, audit: &Audit) -> Option<u64> {
        match self {
            Self::Revisions => audit.revision_bytes,
            Self::Objects => audit.object_bytes,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Action {
    Open,
    Enter,
    Select(Project),
    Refresh,
    ToggleDetails,
    Toggle(Group),
    Inspect(Group, usize),
    CopyName,
    Backups(Project),
    AskDelete(Project),
    Back,
}

pub(crate) struct Details {
    pub project: Project,
    pub result: Option<Result<Arc<Audit>, Error>>,
    pub breakdown: Option<([u8; 32], Breakdown)>,
    pub expanded: bool,
    pub group: Option<Group>,
    pub selected: Option<usize>,
    pub copied: bool,
    cancel: Cancel,
    request: Option<Task<()>>,
}

impl Details {
    pub fn file(&self) -> Option<&AuditFile> {
        let data = self.result.as_ref()?.as_ref().ok()?;
        self.group?.records(data).get(self.selected?)
    }
}

impl Drop for Details {
    fn drop(&mut self) {
        self.cancel.stop();
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    from_settings: bool,
    pub entered: bool,
    pub details: Option<Details>,
}

impl Panel {
    fn current(&self, project: &Project) -> Option<&Audit> {
        let selection = self.details.as_ref()?;
        if !self.entered || selection.project != *project {
            return None;
        }
        selection.result.as_ref()?.as_ref().ok().map(Arc::as_ref)
    }

    fn toggle_details(&mut self) {
        if let Some(details) = self.details.as_mut()
            && let Some(Ok(files)) = &details.result
            && files.count() > 0
        {
            details.expanded = !details.expanded;
            details.group = None;
            details.selected = None;
            details.copied = false;
        }
    }

    fn toggle(&mut self, group: Group) {
        if let Some(details) = self.details.as_mut()
            && details.expanded
            && let Some(Ok(files)) = &details.result
            && !group.records(files).is_empty()
        {
            details.selected = None;
            details.copied = false;
            details.group = (details.group != Some(group)).then_some(group);
        }
    }
}

impl State {
    pub fn audit_scroll_id(&self) -> &'static str {
        match self.audit.as_ref() {
            _ if self.form.active() => "audit-confirm",
            Some(panel) if panel.details.is_some() => "audit-project",
            Some(panel) if panel.entered => "audit-projects",
            _ => "audit-intro",
        }
    }
    pub fn audit_can_manage(&self) -> bool {
        self.online()
            && self
                .live
                .as_ref()
                .is_some_and(|c| c.can_manage && c.access.can_edit_catalog())
    }
}

impl MapView {
    // The existing backup sheet is scoped to the currently verified working
    // copy. backup_link checks the local lineage, and Project::backups
    // verifies that lineage remotely before displaying any settings.
    pub(crate) fn audit_backup_available(&self, project: &Project) -> bool {
        let state = &self.library.server;
        let Some(data) = state.audit.as_ref().and_then(|a| a.current(project)) else {
            return false;
        };
        state.audit_can_manage()
            && state.projects().contains(project)
            && !data.lineage.is_empty()
            && self
                .backup_link()
                .is_some_and(|link| link.id() == project.id)
    }

    pub(crate) fn audit_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let state = &self.library.server;
        if state.devices.is_some()
            || state.form.active()
            || state.backups.is_some()
            || state.access.is_none()
        {
            return;
        }
        let from_settings = matches!(self.library.page, Page::Security)
            && self.library.settings == Some(settings::Section::Sync);
        if matches!(action, Action::Open) {
            if state.audit.is_some()
                || !state.online()
                || !(from_settings || matches!(self.library.page, Page::Server))
            {
                return;
            }
            self.library.page = Page::Server;
            self.library.server.audit = Some(Panel {
                from_settings,
                ..Default::default()
            });
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        let Some(panel) = state.audit.as_ref() else {
            return;
        };
        if !matches!(self.library.page, Page::Server)
            || !panel.entered && !matches!(action, Action::Enter | Action::Back)
        {
            return;
        }
        self.focus.focus(w, cx);
        cx.notify();
        match action {
            Action::Open => {}
            Action::Back => {
                let panel = self.library.server.audit.as_mut().unwrap();
                if panel.details.take().is_none() {
                    let from_settings = panel.from_settings;
                    self.library.server.audit = None;
                    if from_settings {
                        self.enter_settings(settings::Section::Sync, w, cx);
                    }
                }
            }
            Action::Enter if !panel.entered => {
                self.library.server.audit.as_mut().unwrap().entered = true;
            }
            Action::Enter => {}
            Action::ToggleDetails => self.library.server.audit.as_mut().unwrap().toggle_details(),
            Action::Toggle(group) => self.library.server.audit.as_mut().unwrap().toggle(group),
            Action::Inspect(group, index) => {
                if let Some(details) = self.library.server.audit.as_mut().unwrap().details.as_mut()
                    && details.group == Some(group)
                    && let Some(Ok(data)) = &details.result
                    && index < group.records(data).len()
                {
                    details.selected = (details.selected != Some(index)).then_some(index);
                    details.copied = false;
                }
            }
            Action::CopyName => {
                if let Some(details) = self.library.server.audit.as_mut().unwrap().details.as_mut()
                    && let Some(file) = details.file()
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(format!("{}.json", file.id)));
                    details.copied = true;
                }
            }
            Action::Select(project) if panel.details.is_none() => self.inspect_project(project, cx),
            Action::Select(_) => {}
            Action::Refresh => {
                if let Some(details) = &panel.details
                    && state.online()
                    && state.projects().contains(&details.project)
                {
                    self.inspect_project(details.project.clone(), cx);
                } else {
                    self.library.server.audit.as_mut().unwrap().details = None;
                    self.refresh_server(false, cx);
                }
            }
            Action::Backups(project) => {
                if self.audit_backup_available(&project) {
                    self.backup_action(backup_ui::Action::Open, w, cx);
                }
            }
            Action::AskDelete(project) => {
                // Keep the entire approved catalog entry, including its
                // original name. No refresh can redirect the confirmation.
                if !state.busy
                    && state.audit_can_manage()
                    && state.projects().contains(&project)
                    && panel.current(&project).is_some()
                {
                    self.library.server.form.panel = Some(server_projects::Panel::Delete(project));
                    self.io.error = None;
                }
            }
        }
    }

    fn inspect_project(&mut self, project: Project, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let local = self
            .backup_link()
            .filter(|link| link.id() == project.id)
            .cloned()
            .zip(self.io.store.clone());
        let state = &mut self.library.server;
        if !state.online() || state.busy || !state.projects().contains(&project) {
            return;
        }
        let Some(access) = state.access.clone() else {
            return;
        };
        let Some(panel) = state.audit.as_mut() else {
            return;
        };
        let cancel = Cancel::default();
        let token = cancel.clone();
        let id = project.id.clone();
        let ticket = session::epoch(cx);
        let origin = access.origin().to_owned();
        let device = access.device_id().to_owned();
        let task = cx.background_spawn(async move {
            let result = RemoteProject::new(&dir, &access, &id, token.clone())
                .audit()
                .map(Arc::new);
            // Recheck the approved binding in this account without opening
            // another local document or changing any connection preferences.
            let breakdown = local.and_then(|(link, store)| {
                let audit = result.as_ref().ok()?;
                if token.stopped()
                    || audit.bytes.is_none()
                    || !server::project::Link::approved(&dir, &access)
                        .ok()?
                        .contains(&link)
                    || server::project::Link::local_for(&dir, &store).ok()?? != link
                {
                    return None;
                }
                let usage = store.audit_breakdown(audit, &|| token.stopped()).ok()?;
                Some((store.server_version(), usage))
            });
            (result, breakdown)
        });
        let owner = cancel.clone();
        let request = cx.spawn(async move |view, cx| {
            let (result, breakdown) = task.await;
            let _ = view.update(cx, |v, cx| {
                if owner.stopped()
                    || !session::valid(ticket, cx)
                    || v.shielded()
                    || !matches!(v.library.page, Page::Server)
                {
                    return;
                }
                let state = &mut v.library.server;
                if !state
                    .access
                    .as_ref()
                    .is_some_and(|a| a.origin() == origin && a.device_id() == device)
                {
                    return;
                }
                if matches!(result, Err(Error::Auth)) {
                    v.server_denied(cx);
                    return;
                }
                let Some(details) = state.audit.as_mut().and_then(|a| a.details.as_mut()) else {
                    return;
                };
                details.request = None;
                details.result = Some(result);
                details.breakdown = breakdown;
                cx.notify()
            });
        });
        let expanded = panel
            .details
            .as_ref()
            .is_some_and(|d| d.project == project && d.expanded);
        panel.details = Some(Details {
            project,
            expanded,
            cancel,
            request: Some(request),
            result: None,
            breakdown: None,
            group: None,
            selected: None,
            copied: false,
        });
    }
}
#[cfg(test)]
mod tests {
    use super::{Arc, Audit, AuditFile, Cancel, Details, Error, Group, Panel, Project, State};
    use serde_json::json;

    fn entry(name: &str) -> Project {
        serde_json::from_value(json!({"id":"c".repeat(64),"name":name})).unwrap()
    }

    fn details() -> Details {
        let record = |c: &str, n| AuditFile {
            id: c.repeat(64),
            bytes: Some(n),
        };
        let audit = Audit {
            lineage: "f".repeat(64),
            main: Some(AuditFile {
                id: "Videron.space".into(),
                bytes: Some(10),
            }),
            revisions: vec![record("a", 8)],
            objects: vec![record("b", 7), record("c", 4)],
            disk_files: None,
            disk_bytes: None,
            container_count: None,
            revision_bytes: Some(8),
            object_bytes: Some(11),
            bytes: Some(29),
        };
        Details {
            project: entry("Workspace"),
            expanded: false,
            result: Some(Ok(Arc::new(audit))),
            breakdown: None,
            group: None,
            selected: None,
            copied: false,
            cancel: Cancel::default(),
            request: None,
        }
    }

    #[test]
    fn only_a_reviewed_loaded_and_unchanged_project_can_be_managed() {
        let mut panel = Panel {
            details: Some(details()),
            ..Default::default()
        };
        let target = entry("Workspace");
        assert!(panel.current(&target).is_none());
        panel.entered = true;
        assert_eq!(panel.current(&target).unwrap().count(), 4);
        assert!(panel.current(&entry("Renamed")).is_none());
        panel.details.as_mut().unwrap().result = Some(Err(Error::Offline));
        assert!(panel.current(&target).is_none());
        panel.details.as_mut().unwrap().result = None;
        assert!(panel.current(&target).is_none());
    }

    #[test]
    fn file_selection_is_scoped_to_a_single_expanded_group() {
        let mut panel = Panel {
            entered: true,
            details: Some(details()),
            ..Default::default()
        };
        panel.toggle(Group::Objects);
        assert!(panel.details.as_ref().unwrap().group.is_none());
        panel.toggle_details();
        panel.toggle(Group::Objects);
        let selected = panel.details.as_mut().unwrap();
        selected.selected = Some(1);
        assert_eq!(selected.file().unwrap().bytes, Some(4));
        panel.toggle(Group::Revisions);
        let selected = panel.details.as_mut().unwrap();
        assert!(selected.file().is_none());
        selected.selected = Some(0);
        assert_eq!(selected.file().unwrap().bytes, Some(8));
        panel.toggle(Group::Revisions);
        assert!(panel.details.as_ref().unwrap().group.is_none());
        let target = entry("Workspace");
        let files = panel.current(&target).unwrap();
        assert_eq!(Group::Objects.bytes(files), Some(11));
        assert_eq!(Group::Revisions.bytes(files), Some(8));
        panel.toggle(Group::Objects);
        let selected = panel.details.as_mut().unwrap();
        selected.selected = Some(0);
        selected.copied = true;
        panel.toggle_details();
        let closed = panel.details.as_ref().unwrap();
        assert!(!closed.expanded && !closed.copied);
        assert!(closed.group.is_none() && closed.selected.is_none());
    }

    #[test]
    fn leaving_the_server_cancels_the_inventory_and_resets_the_warning() {
        let details = details();
        let token = details.cancel.clone();
        let mut state = State::default();
        state.audit = Some(Panel {
            entered: true,
            details: Some(details),
            ..Default::default()
        });
        assert_eq!(state.audit_scroll_id(), "audit-project");
        assert!(!state.audit_can_manage());
        state.leave_form();
        assert!(state.audit.is_none());
        assert!(token.stopped());
    }
}
