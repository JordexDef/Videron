//! The settings rail survives navigation inside a form. Each section owns its
//! transient inputs, including the microphone probe and password prompts.
use super::*;
use library_ui::{Command, Page};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    General,
    Space,
    Security,
    Sync,
    Voice,
    Extensions,
    Agents,
    Help,
}
impl Section {
    pub const ALL: [Self; 8] = [
        Self::General,
        Self::Space,
        Self::Security,
        Self::Sync,
        Self::Voice,
        Self::Extensions,
        Self::Agents,
        Self::Help,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::General => "settings-general",
            Self::Space => "settings-space",
            Self::Security => "settings-security",
            Self::Sync => "settings-sync",
            Self::Voice => "settings-voice",
            Self::Extensions => "ext-open",
            Self::Agents => "agent-settings",
            Self::Help => "settings-help",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::General => "Общие",
            Self::Space => "Пространство",
            Self::Security => "Защита",
            Self::Sync => "Синхронизация",
            Self::Voice => "Голосовой ввод",
            Self::Extensions => "Расширения",
            Self::Agents => "ИИ-агенты",
            Self::Help => "Сочетания клавиш",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Self::General => "lucide/palette",
            Self::Space => "lucide/folder-open",
            Self::Security => "lucide/shield-check",
            Self::Sync => "lucide/server",
            Self::Voice => "lucide/mic",
            Self::Extensions => "lucide/puzzle",
            Self::Agents => "lucide/bot",
            Self::Help => "lucide/keyboard",
        }
    }

    fn next(self, back: bool) -> Self {
        let n = Self::ALL.len();
        let i = Self::ALL.iter().position(|&s| s == self).unwrap();
        Self::ALL[(i + if back { n - 1 } else { 1 }) % n]
    }
}

impl MapView {
    pub(super) fn set_theme(&mut self, dark: Option<bool>, cx: &mut Context<Self>) {
        if let Some(profile) = &self.library.profile
            && let Err(e) = profile.save_theme(dark)
        {
            if self.access.menu {
                self.io.error = Some(e)
            } else {
                self.notice = Some(e)
            }
            cx.notify();
            return;
        }
        self.dark = dark;
        self.update_other_windows(cx);
        if self.access.menu {
            self.io.error = None;
        }
        cx.notify();
    }

    pub(super) fn enter_settings(
        &mut self,
        section: Section,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.io.store.is_none() || self.io.blocked() || self.shielded() || session::pending(cx) {
            return;
        }
        if self.access.menu
            && self.library.settings == Some(section)
            && self.settings_back().is_none()
        {
            return;
        }
        let direct = !self.access.menu;
        if direct {
            self.act(Action::SessionMenu, w, cx);
            if self.access.menu
                && self.library.settings == Some(section)
                && self.settings_back().is_none()
            {
                return;
            }
            if !self.access.menu {
                return;
            }
        }
        // Never carry an unanswered request, a running probe, or a stale
        // text input to the next page. Keep existing server/agent sessions.
        self.decline_visible_acp();
        self.access.custom = None;
        self.io.error = None;
        self.library.clear_detail();
        self.library.settings = Some(section);
        self.focus.focus(w, cx);
        self.library.page = Page::Security;
        let target = self.preview_id().map(str::to_owned);
        match section {
            Section::General | Section::Space | Section::Security | Section::Sync => {}
            Section::Help => {
                self.library.page = Page::Help;
                self.start_guide(direct, w, cx);
            }
            Section::Voice => {
                self.library.page = Page::Voice;
                self.open_voice(w, cx)
            }
            Section::Extensions => self.extension_action(extension_ui::Action::Open(target), w, cx),
            Section::Agents => self.agent_action(mcp_ui::Action::Open(target), w, cx),
        }
        cx.notify();
    }

    /// The common back button is only shown within a section. Top-level
    /// Escape closes settings, even when opened from an editor.
    pub(super) fn settings_back(&self) -> Option<Command> {
        use library_ui::Page::*;
        let section = self.library.settings?;
        if self.library.server.backups.is_some() {
            return Some(Command::Backup(backup_ui::Action::Back));
        }
        if self.library.protection.is_some() {
            return Some(Command::Shield(space_protection::Action::Back));
        }
        Some(match &self.library.page {
            Server if self.library.server.devices.is_some() => {
                Command::Device(server_ui::DeviceAction::Back)
            }
            Server if self.library.server.form.active() => Command::ServerBack,
            Server if self.library.server.audit.is_some() => {
                Command::Audit(server_ui::audit::Action::Back)
            }
            Server | Sync | Manage => Command::Settings(section),
            Create | Rename(_) | Delete(_) | Forget(..) | Relocate(_) | Copy(_) => Command::Cancel,
            Extensions
                if self.library.extensions.as_ref().is_some_and(|panel| {
                    section == Section::General
                        || !matches!(panel.screen, extension_ui::Screen::List)
                }) =>
            {
                Command::Cancel
            }
            Agents
                if self.library.name.is_some()
                    || self
                        .library
                        .agents
                        .as_ref()
                        .is_some_and(|a| a.launch.is_some() || a.confirm.is_some()) =>
            {
                Command::Cancel
            }
            _ => return None,
        })
    }

    pub(super) fn capture_settings_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        let m = k.modifiers;
        let cmd = shortcuts::command(k);
        let key = shortcuts::key(k);
        let f1 = !m.alt && !cmd && !m.shift && key == "f1";
        if self.shielded() || self.io.blocked() || session::pending(cx) || self.quick.showing() {
            return false;
        }
        if let Some(section) = self.library.settings.filter(|_| self.access.menu) {
            // The time picker owns its menu keys. Ctrl+Tab still navigates
            // settings, while plain Tab can reach the field from the rail.
            if section == Section::Security
                && !cmd
                && !m.alt
                && key == "tab"
                && self.access.custom.is_none()
                && self.settings_back().is_none()
                && let Some(picker) = self.library.idle_picker.get()
            {
                if picker.focus.is_focused(w) {
                    if !e.is_held {
                        // Only the rail owns Tab here. Discard an open menu
                        // without committing its highlighted duration.
                        if picker.is_open() {
                            self.library.idle_picker.take();
                            cx.notify();
                        }
                        if m.shift {
                            self.focus.focus(w, cx);
                        } else {
                            self.enter_settings(section.next(false), w, cx);
                        }
                    }
                    return true;
                }
                if !m.shift && self.focus.is_focused(w) {
                    if !e.is_held {
                        picker.focus.focus(w, cx);
                    }
                    return true;
                }
            }
            if section == Section::Help && self.guide_key(e, w, cx) {
                return true;
            }
            if f1 && self.settings_back().is_none() {
                if !e.is_held {
                    self.enter_settings(Section::Help, w, cx);
                }
                return true;
            }
            if section == Section::General
                && self.settings_back().is_none()
                && cmd
                && !m.alt
                && matches!(key, "=" | "+" | "-" | "0")
            {
                if !e.is_held {
                    let delta = match key {
                        "-" => -10,
                        "0" => 0,
                        _ => 10,
                    };
                    self.adjust_display(display::Display::options(cx).step(delta), w, cx);
                }
            } else if !m.alt
                && key == "tab"
                && (cmd
                    || (self.focus.is_focused(w)
                        && self.settings_back().is_none()
                        && self.library.name.is_none()
                        && self.access.custom.is_none()))
            {
                // A plain Tab on the rail has no field to leave. Keep forms,
                // search and custom inputs on their own traversal paths.
                if !e.is_held {
                    self.enter_settings(section.next(m.shift), w, cx);
                }
            } else if !cmd
                && !m.shift
                && !m.alt
                && self.focus.is_focused(w)
                && self.settings_back().is_none()
            {
                if matches!(key, "up" | "down") {
                    if section == Section::Voice && self.voice_key(k, e.is_held, cx) {
                        return true;
                    }
                    if !e.is_held {
                        self.enter_settings(section.next(key == "up"), w, cx);
                    }
                } else if section == Section::General && matches!(key, "left" | "right") {
                    let modes = [None, Some(false), Some(true)];
                    let i = modes.iter().position(|&mode| mode == self.dark).unwrap();
                    if !e.is_held {
                        self.set_theme(modes[(i + if key == "left" { 2 } else { 1 }) % 3], cx);
                    }
                } else {
                    return false;
                }
            } else {
                return false;
            }
            return true;
        }
        if self.access.menu
            || self.idx < FOLDERS
            || self.library.profile.is_none()
            || self.archive.open
            || self.archive.version.is_some()
            || self.search.open
            || self.tasks.open
            || self.explorer.picker.is_some()
            || self.explorer.routes.open()
            || self.metrics.open()
            || self.note_style.is_some()
            || self.explorer.naming.is_some()
            || self.assignment.is_some()
            || self.stage_popup.is_some()
            || self.color_edit.is_some()
            || self.drawing.editing()
            || self.grid_drag.is_some()
            || self.draft.is_some()
            || self.explorer.pane.drag.is_some()
        {
            return false;
        }
        let question = !m.alt
            && !cmd
            && self.editors.current.is_none()
            && self.focus.is_focused(w)
            && self.explorer.tree_cursor.is_none()
            && !self.scene().active()
            && !self.explorer.selection.choosing
            && (key == "?" || k.key_char.as_deref() == Some("?") || (m.shift && key == "/"));
        if f1 || question {
            if !e.is_held {
                self.enter_settings(Section::Help, w, cx);
            }
            return true;
        }
        if cmd && !m.shift && matches!(key, "," | "comma") {
            if !e.is_held {
                self.enter_settings(Section::General, w, cx);
            }
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{Section, tab_icon};
    #[test]
    fn both_directions_visit_each_section_once_and_wrap() {
        for reverse in [true, false] {
            let mut s = Section::General;
            let mut seen = std::collections::HashSet::new();
            for _ in Section::ALL {
                assert!(seen.insert(s.id()));
                assert!(tab_icon::sticker(s.icon()).is_some());
                s = s.next(reverse);
            }
            assert_eq!(s, Section::General);
        }
    }
}
