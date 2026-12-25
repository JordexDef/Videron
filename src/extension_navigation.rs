//! The settings rail owns Up/Down until Right enters the extension list.
//! Consent, file pickers and destructive actions require explicit activation.
use super::{Action, Panel, Screen};
use crate::{
    MapView,
    library_ui::{Command, Page},
    settings::Section,
};
use gpui::{Context, KeyDownEvent, Window};

impl Panel {
    pub(super) fn parent_item(&self) -> Option<Action> {
        Some(match &self.screen {
            Screen::Spectrum(_, Some(i)) => Action::Tag(*i),
            Screen::Spectrum(_, None) => Action::Spectrum,
            Screen::Languages => Action::Languages,
            Screen::Language(i) => Action::Language(*i),
            Screen::Details(i) => Action::Details(*i),
            Screen::Install(_) | Screen::Review(_, None) => Action::Pick,
            Screen::Review(_, Some(_)) => Action::Update,
            Screen::Remove(_) | Screen::ForgetLanguage(_) => Action::Remove,
            Screen::Ask(i, grant) => Action::View(
                self.views[*i]
                    .commands
                    .iter()
                    .position(|item| Some(&item.id) == grant.command.as_ref()),
            ),
            _ => return None,
        })
    }
}

impl MapView {
    pub(crate) fn extension_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        let m = k.modifiers;
        if !matches!(self.library.page, Page::Extensions) || m.control || m.platform || m.alt {
            return false;
        }
        let Some(panel) = self.library.extensions.as_mut() else {
            return false;
        };
        let key = k.key.as_str();
        let rail = self.library.settings == Some(Section::Extensions)
            && matches!(panel.screen, Screen::List);
        if rail && !panel.nav.active() && !matches!(key, "right" | "enter" | "space") {
            return false;
        }
        if panel.loading {
            return !matches!(key, "escape" | "left");
        }
        if panel.nav.navigate(k) {
            cx.notify();
            return true;
        }
        if !matches!(key, "right" | "left" | "enter" | "space" | "escape") {
            return false;
        }
        if e.is_held {
            return true;
        }
        if key == "left" && rail {
            panel.nav.leave();
            cx.notify();
        } else if matches!(key, "left" | "escape") {
            self.catalog_action(Command::Cancel, w, cx);
        } else if !panel.nav.active() {
            panel.nav.focus(None);
            cx.notify();
        } else if let Some(action) = panel.nav.current()
            && (key != "right"
                || matches!(
                    action,
                    Action::Languages
                        | Action::Language(_)
                        | Action::Details(_)
                        | Action::View(_)
                        | Action::Direct(..)
                        | Action::Spectrum
                        | Action::Tag(_)
                ))
        {
            self.catalog_action(Command::Extension(action), w, cx);
        }
        true
    }
}
