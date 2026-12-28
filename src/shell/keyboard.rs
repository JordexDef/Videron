//! Route shortcuts in focus order. Inputs and modal interactions get first refusal.
use super::*;

impl MapView {
    pub(crate) fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if shortcuts::prefers_text(e) || shortcuts::composing(w) || self.quick.showing() {
            return;
        }
        if self.shielded() && k.key == "enter" && (e.is_held || k.modifiers != Modifiers::default())
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.io.blocked() {
            self.dialog_key(k, w, cx);
            return;
        }
        if self.access.menu {
            if !self.library_key(k, e.is_held, w, cx) {
                return;
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.shielded() {
            if k.key == "enter" {
                w.prevent_default();
                cx.stop_propagation();
                self.resume_session(w, cx);
            }
            return;
        }
        if self.destinations().is_some() {
            if e.is_held && matches!(k.key.as_str(), "escape" | "enter") {
                w.prevent_default();
                cx.stop_propagation();
            } else {
                self.batch_picker_key(k, w, cx);
            }
            return;
        }
        if self.metrics.open() {
            self.metric_key(k, w, cx);
            return;
        }
        if self.note_style.is_some() {
            if self.color_edit.is_some() {
                self.color_key(k, w, cx);
            } else {
                self.style_key(k, w, cx);
            }
            // Printable keystrokes are delivered to the active native input
            // method after key dispatch. Do not suppress the search or HEX field.
            if matches!(k.key.as_str(), "escape" | "tab" | "enter" | "down" | "up")
                || k.modifiers.control
                || k.modifiers.platform
            {
                w.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if self.archive.open {
            self.version_key(k, w, cx);
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        // One press should dismiss one layer, even while the OS repeats Esc.
        if e.is_held
            && k.key == "escape"
            && (self.tasks.open || self.search.open || self.map_search.is_some())
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.tasks.open {
            self.task_key(k, w, cx);
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.search.open {
            if e.is_held && k.key == "enter" {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            self.search_key(k, w, cx);
            return;
        }
        if self.explorer.routes.open() {
            if self.route_key(e, w, cx) {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            if self
                .explorer
                .routes
                .input()
                .is_some_and(|input| input.focus_handle(cx).is_focused(w))
            {
                return;
            }
        }
        if k.key == "escape" && self.dismiss_reading(w, cx) {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if k.key == "escape" && self.idea.dismiss_picker() {
            cx.notify();
            return;
        }
        if k.key == "escape" && self.links_panel {
            self.close_details();
            cx.notify();
            return;
        }
        if k.key == "escape" && self.from_tasks() && self.editors.current.is_none() {
            self.act(Action::Close, w, cx);
            return;
        }
        if k.key == "escape" && self.notice == Some(note_delete::STALE_UNDO) {
            self.notice = None;
            cx.notify();
            return;
        }
        if k.key == "escape" && self.connect.take().is_some() {
            self.notice = None;
            cx.notify();
            return;
        }
        if k.key == "escape" && self.tools.take().is_some() {
            cx.notify();
            return;
        }
        if e.is_held
            && shortcuts::physical(k) == "p"
            && k.modifiers == Modifiers::default()
            && self.preview.is_none()
        {
            return;
        }
        // A held Delete must never reach the items underneath a container.
        if e.is_held
            && (matches!(k.key.as_str(), "delete" | "backspace")
                || self.stage_popup.is_some() && k.key == "enter")
        {
            return;
        }
        if self.assignment.is_some() {
            self.assignment_key(k, w, cx);
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.stage_popup.is_some() {
            self.stage_key(k, w, cx);
            return;
        }
        if self.color_edit.is_some() {
            self.color_key(k, w, cx);
            return;
        }
        if self.map_search.is_some() && self.map_search_key(k, w, cx) {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.explorer.picker.is_some()
            || self.tab_focus.is_focused(w)
            || self.explorer.tree_cursor.is_some()
        {
            return;
        }
        let key = shortcuts::physical(k);
        let cmd = shortcuts::command(k);
        if self.library.profile.is_some()
            && self.explorer.naming.is_none()
            && !self.drawing.editing()
            && self.draft.is_none()
            && self.grid_drag.is_none()
            && self.explorer.pane.drag.is_none()
        {
            if key == "down"
                && k.modifiers.alt
                && !(k.modifiers.shift || k.modifiers.control || k.modifiers.platform)
                && self.focus.is_focused(w)
                && self.folder_path_active()
            {
                if !e.is_held {
                    self.open_ancestors(self.sidebar(w) + 52., w, cx);
                }
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            // AltGr text was handled above. These two explicit chords are
            // the exception to the shell's exclusion of Alt from commands.
            if (k.modifiers.control || k.modifiers.platform)
                && k.modifiers.alt
                && key == "n"
                && (!k.modifiers.shift || self.preview.is_none() && self.focus.is_focused(w))
            {
                if !e.is_held {
                    let action = if k.modifiers.shift {
                        Action::Edit(Edit::NewFolder)
                    } else {
                        Action::DraftNote
                    };
                    self.act(action, w, cx);
                }
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            if cmd
                && self.editors.current.is_none()
                && self.focus.is_focused(w)
                && !self.scene().active()
                && !self.explorer.selection.choosing
                && !self.drawing.active()
                && matches!(
                    (key, k.modifiers.shift),
                    ("1" | "2" | "3" | "4", false) | ("k" | "o", true)
                )
            {
                if !e.is_held {
                    match key {
                        "k" => self.open_tasks(w, cx),
                        "o" => self.act(Action::SessionMenu, w, cx),
                        "3" => self.act(
                            Action::Browse(Browse::Collection(collection::Scope::All)),
                            w,
                            cx,
                        ),
                        "4" => self.act(
                            Action::Browse(Browse::Collection(collection::Scope::Pinned)),
                            w,
                            cx,
                        ),
                        "1" => self.act(Action::Browse(self.folder_map_action()), w, cx),
                        _ => self.act(Action::Browse(Browse::List(true)), w, cx),
                    }
                }
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            if cmd && key == "k" && !k.modifiers.shift && self.editors.current.is_none() {
                self.tools = None;
                self.open_search(w, cx);
                return;
            }
        }
        if cmd && k.modifiers.shift && key == "f" {
            self.open_search(w, cx);
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.editors.current.is_some() {
            self.editor_key(k, w, cx);
            return;
        }
        if key == "enter"
            && k.modifiers == Modifiers::default()
            && self.focus.is_focused(w)
            && self.io.private.is_none()
            && self.preview_id().is_some_and(|id| {
                self.io
                    .store
                    .as_ref()
                    .is_some_and(|store| store.protected(id))
            })
        {
            if !e.is_held {
                self.act(Action::UnlockNote, w, cx);
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.grid_drag.is_some() || self.explorer.pane.drag.is_some() {
            if k.key == "escape" {
                self.cancel_drag();
                cx.notify();
            }
            return;
        }
        if k.modifiers.alt {
            return;
        }
        if !self.focus.is_focused(w) && self.explorer.naming.is_none() && !self.drawing.editing() {
            return;
        }
        if self.note_copy_key(e, None, w, cx) || self.folder_map_key(e, w, cx) {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.idx >= FOLDERS
            && !self.drawing.editing()
            && self.explorer.naming.is_none()
            && self.tabs_key(k, w, cx)
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.explorer.picker.is_some() {
            return;
        }
        if cmd
            && key == "s"
            && self.io.store.is_some()
            && self.explorer.naming.is_none()
            && !self.scene().active()
        {
            if !e.is_held {
                self.act(
                    if k.modifiers.shift {
                        Action::CopyFile
                    } else {
                        Action::SaveFile
                    },
                    w,
                    cx,
                );
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if cmd && key == "o" && !self.drawing.editing() && self.explorer.naming.is_none() {
            self.act(Action::OpenFile, w, cx);
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if key == "space"
            && k.modifiers == Modifiers::default()
            && self.explorer.naming.is_none()
            && !self.drawing.editing()
            && self.focus.is_focused(w)
        {
            self.begin_look(e, w, cx);
            return;
        }
        if self.idx >= FOLDERS && !self.drawing.editing() && self.browse_key(k, cmd, w, cx) {
            return;
        }
        if self.idx >= FOLDERS && self.ink_key(k, cmd, w, cx) {
            return;
        }
        let a = match (key, cmd) {
            ("escape", _) => {
                if self.scene().active() || self.draft.is_some() {
                    self.cancel_drag()
                } else if self.selected_grid.take().is_none() && self.preview.take().is_none() {
                    if self.explorer.pane.open && self.scene().count() == 0 && !self.hand {
                        self.act(Action::Browse(Browse::Dismiss), w, cx);
                        return;
                    }
                    if !self.trail.is_empty() && self.scene().count() == 0 && !self.hand {
                        self.act(Action::Back, w, cx);
                        return;
                    }
                    self.hand = false;
                    self.space = false;
                    self.scene_mut().select_all(false)
                }
                cx.notify();
                return;
            }
            ("enter", false) => {
                if self.scene().count() == 1 {
                    self.preview = self.scene().nodes.iter().position(|n| n.selected);
                    if let Some(i) = self.preview {
                        self.request_note_open(cx);
                        self.start_map_visit(i);
                    }
                    cx.notify()
                }
                return;
            }
            ("a", true) => {
                self.cancel_drag();
                self.selected_grid = None;
                self.scene_mut().select_all(true);
                let m = &mut self.maps[self.idx];
                m.selected_ink = m.ink.iter().map(|o| o.id).collect();
                cx.notify();
                return;
            }
            ("g", true) if self.idx >= FOLDERS => Action::Edit(if k.modifiers.shift {
                Edit::Separate
            } else {
                Edit::Group
            }),
            ("f2", false) if self.selected_grid.is_some() => Action::NameGrid,
            // The key labelled Delete on a Mac normally sends Backspace.
            // In a sample without a store, Backspace still exits subfolders:
            // a selection left by a move there must not erase the drawing.
            ("delete" | "backspace", false)
                if self.idx >= FOLDERS
                    && (key == "delete" || self.io.store.is_some() || self.trail.is_empty())
                    && self.preview.is_none()
                    && !self.listing()
                    && !self.show_tiles()
                    && (self.selected_grid.is_some()
                        || !self.maps[self.idx].selected_ink.is_empty()
                        || self.scene().count() > 0
                        || !self.explorer.selection.is_empty()) =>
            {
                w.prevent_default();
                cx.stop_propagation();
                if k.modifiers.shift
                    || self.explorer.naming.is_some()
                    || self.explorer.press.is_some()
                    || self.explorer.resizing.is_some()
                    || self.explorer.selection.choosing
                    || self.draft.is_some()
                    || self.connect.is_some()
                    || self.drawing.active()
                    || self.scene().active()
                {
                    return;
                }
                if self.selected_grid.is_some() {
                    Action::Edit(Edit::DeleteGrid)
                } else if self.whole_frame_selected() {
                    Action::RemoveFrame
                } else if self.can_delete_notes() {
                    Action::DeleteNotes
                } else if !self.maps[self.idx].selected_ink.is_empty()
                    && (self.scene().count() == 0 || self.io.store.is_none())
                {
                    // In a standalone sample the notes are read-only, but
                    // its drawing layer can still be edited and undone.
                    Action::Ink(InkAction::Delete)
                } else {
                    return;
                }
            }
            ("z", true) => Action::Undo(k.modifiers.shift),
            ("y", true) => Action::Undo(true),
            ("l", false) if self.can_connect() && !e.is_held => Action::Connect,
            ("v", false) => Action::Hand(false),
            ("h", false) => Action::Hand(true),
            ("backspace", false) if !self.trail.is_empty() => Action::Back,
            ("p", false) if self.scene().count() > 0 => Action::Pin,
            ("f", false) => Action::Fit,
            ("0", _) => Action::Reset,
            ("+" | "=", _) => Action::Zoom(self.zoom_step(true)),
            ("-", _) => Action::Zoom(self.zoom_step(false)),
            _ => return,
        };
        self.act(a, w, cx)
    }
}
