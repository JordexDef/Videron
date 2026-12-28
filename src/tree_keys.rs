//! Keyboard focus is independent of the batch selection. Walking the tree
//! must not close an editor, change the open folder or select map objects.
use super::*;
use crate::{explorer::Explorer, row_selection::selectable};
use videron_map::directory::Item as Row;

pub(super) struct Cursor {
    pub index: usize,
    restore: Option<WeakFocusHandle>,
    divider: bool,
}

// An inset ring does not shrink the title or shift the fold button.
pub(super) fn focus_ring(pal: Palette) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded_md()
        .border_1()
        .border_color(rgb(pal.outline[1]))
}

impl Explorer {
    pub(super) fn divider_focused(&self) -> bool {
        self.tree_cursor.as_ref().is_some_and(|c| c.divider)
    }

    pub(super) fn tree_focused(&self, index: usize) -> bool {
        self.tree_cursor
            .as_ref()
            .is_some_and(|c| !c.divider && c.index == index)
    }

    fn show_cursor(&self) {
        if let Some(c) = &self.tree_cursor {
            self.scroll.scroll_to_item(c.index, ScrollStrategy::Nearest);
        }
    }

    fn fold_action(&self, row: Row) -> Option<(Browse, bool)> {
        if row.note.is_some() {
            None
        } else if let Some(stage) = row.stage() {
            Some((
                Browse::FoldStage(stage),
                self.closed_stages.contains(&stage),
            ))
        } else if let Some(track) = row.track {
            Some((
                Browse::FoldTrack(track),
                self.closed_tracks.contains(&track),
            ))
        } else {
            Some((Browse::Fold(row.page), self.collapsed.contains(&row.page)))
        }
    }
}

// Start from the visible width. A temporary window constraint may have
// made it narrower than the user's preferred width.
fn divider_width(key: &str, shift: bool, locale: &str, visible: f32, max: f32) -> Option<f32> {
    let width = match key {
        "home" => 200.,
        "end" => max,
        "left" | "right" => {
            // Language packs select the interface direction independently of
            // the keyboard layout and the text in the current document.
            let rtl = locale.parse::<icu_locale::Locale>().is_ok_and(|lang| {
                icu_locale::LocaleDirectionality::new_common().is_right_to_left(&lang.id)
            });
            let step = if shift { 48. } else { 16. };
            visible + if (key == "right") != rtl { step } else { -step }
        }
        _ => return None,
    };
    Some(width.round().clamp(200., max))
}

// Rows are in preorder. Arrowing between adjacent items is O(1); only
// Left from a child may need to skip a previous sibling's subtree.
fn next_row(rows: &[Row], index: usize, key: &str, page: usize, range: bool) -> usize {
    let Some(row) = rows.get(index) else { return 0 };
    let last = rows.len() - 1;
    let target = match key {
        "up" => index.saturating_sub(1),
        "down" => (index + 1).min(last),
        "home" => 0,
        "end" => last,
        "pageup" => index.saturating_sub(page),
        "pagedown" => (index + page).min(last),
        "left" => {
            return rows[..index]
                .iter()
                .rposition(|r| r.depth < row.depth)
                .unwrap_or(index);
        }
        "right" if rows.get(index + 1).is_some_and(|r| r.depth > row.depth) => return index + 1,
        _ => return index,
    };
    if !range || selectable(rows[target]) {
        return target;
    }
    // Range endpoints need a real note or folder, even when crossing stages.
    match key {
        "home" => (0..=index).find(|&i| selectable(rows[i])),
        "end" => (index..=last).rev().find(|&i| selectable(rows[i])),
        "up" | "pageup" => (0..=target).rev().find(|&i| selectable(rows[i])),
        _ => (target..=last).find(|&i| selectable(rows[i])),
    }
    .unwrap_or(index)
}

impl MapView {
    pub(super) fn toggle_tree_keyboard(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(cursor) = self.explorer.tree_cursor.take() {
            self.clear_selection();
            if let Some(previous) = cursor
                .restore
                .and_then(|f| f.upgrade())
                .filter(|f| f.is_rendered(w))
            {
                previous.focus(w, cx);
            } else {
                self.focus.focus(w, cx);
            }
            cx.notify();
            return;
        }
        if self.idx < FOLDERS || self.explorer.selection.choosing {
            return;
        }
        // GPUI defers blur. Save the table cell against its owning editor
        // before any action can change the preview or the active document.
        self.commit_data_cell(cx);
        let restore = w.focused(cx).map(|h| h.downgrade());
        if !self.explorer.tree {
            self.act(Action::Browse(Browse::ToggleTree), w, cx);
        }
        let nav = &self.explorer;
        if !nav.tree || nav.rows.is_empty() {
            return;
        }
        let page = self.idx - FOLDERS;
        let index = nav
            .selection
            .tile_cursor(&nav.rows, &self.maps[FOLDERS..])
            .or_else(|| {
                let note = self.preview?;
                nav.rows
                    .iter()
                    .position(|row| row.page == page && row.note == Some(note))
            })
            .or_else(|| {
                nav.rows
                    .iter()
                    .position(|row| row.page == page && row.is_folder())
            })
            .unwrap_or(0);
        if !nav.selection.tree_active() && !nav.selection.is_empty() {
            self.clear_selection();
        }
        self.explorer.tree_cursor = Some(Cursor {
            index,
            restore,
            divider: false,
        });
        self.explorer.show_cursor();
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn move_tree_cursor(
        &mut self,
        key: &str,
        index: usize,
        mods: Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let nav = &self.explorer;
        let row = nav.rows[index];
        let lateral = matches!(key, "left" | "right");
        if lateral && let Some((action, closed)) = nav.fold_action(row) {
            let has_child = nav.rows.get(index + 1).is_some_and(|r| r.depth > row.depth);
            if (key == "right" && closed) || (key == "left" && has_child) {
                // A fold only changes the rows below its header.
                let cursor = self.explorer.tree_cursor.take();
                self.act(Action::Browse(action), w, cx);
                if self.explorer.rows.get(index) == Some(&row) {
                    self.explorer.tree_cursor = cursor;
                }
                self.explorer.show_cursor();
                return;
            }
        }
        let cmd = mods.control || mods.platform;
        let range = mods.shift && !lateral;
        let page = ((self.tree_height(w) / explorer::TREE_ROW) as usize)
            .saturating_sub(1)
            .max(1);
        let next = next_row(&nav.rows, index, key, page, range);
        if next != index {
            let target = nav.rows[next];
            if range {
                if nav.selection.is_empty() {
                    self.explorer
                        .selection
                        .open_anchor(row, true, &self.maps[FOLDERS..]);
                }
                self.choose_row(target, true, true, cmd);
            } else if !cmd {
                self.clear_selection();
            }
            if let Some(c) = &mut self.explorer.tree_cursor {
                c.index = next;
            }
        }
        self.explorer.show_cursor();
    }

    pub(super) fn tree_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        let m = k.modifiers;
        let key = crate::shortcuts::physical(k);
        let cmd = crate::shortcuts::command(k);
        let toggle = cmd && m.shift && key == "e";
        if (!toggle && self.explorer.tree_cursor.is_none())
            || self.idx < FOLDERS
            || self.explorer.naming.is_some()
            || self.explorer.picker.is_some()
            || self.explorer.press.is_some()
            || self.explorer.resizing.is_some()
            || self.explorer.routes.open()
            || self.explorer.pane.drag.is_some()
            || self.drawing.editing()
            || self.grid_drag.is_some()
            || self.draft.is_some()
            || self.scene().active()
            || m.alt
        {
            return false;
        }
        if self.explorer.selection.choosing {
            if self.explorer.tree_cursor.is_none() {
                return false;
            }
            if key == "m" && cmd && !m.shift && !e.is_held {
                self.toggle_batch_picker(w, cx);
            } else if !e.is_held || !matches!(key, "enter" | "escape") {
                self.batch_picker_key(k, w, cx);
            }
            return true;
        }
        if toggle {
            if !e.is_held {
                self.toggle_tree_keyboard(w, cx);
            }
            return true;
        }
        let divider = self.explorer.divider_focused();
        if !cmd && (key == "tab" || divider && matches!(key, "enter" | "escape")) {
            if !e.is_held
                && let Some(cursor) = &mut self.explorer.tree_cursor
            {
                cursor.divider = !divider;
                if divider {
                    self.explorer.show_cursor();
                }
                cx.notify();
            }
            return true;
        }
        if divider {
            if cmd {
                return false;
            }
            if let Some(width) = divider_width(
                key,
                m.shift,
                self.library.language.locale(),
                self.sidebar(w),
                Self::max_tree(w),
            ) {
                self.explorer.width = width;
                cx.notify();
            }
            // Do not move or delete the previously focused row.
            return !matches!(key, "f1" | "f6");
        }
        let Some(index) = self.explorer.tree_cursor.as_ref().map(|c| c.index) else {
            return false;
        };
        let Some(&row) = self.explorer.rows.get(index) else {
            self.explorer.tree_cursor = None;
            return false;
        };
        if self.note_copy_key(e, Some(row), w, cx) {
            return true;
        }
        match key {
            "escape" if !cmd => {
                if !e.is_held {
                    self.toggle_tree_keyboard(w, cx);
                }
            }
            "b" | "\\" if cmd && !m.shift => {
                if !e.is_held {
                    self.act(Action::Browse(Browse::ToggleTree), w, cx);
                }
            }
            "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown" => {
                self.move_tree_cursor(key, index, m, w, cx);
            }
            "enter" if !cmd => {
                if !e.is_held {
                    self.explorer.tree_cursor = None;
                    if let Some(track) = row.track.filter(|_| row.note.is_none()) {
                        self.act(Action::Browse(Browse::ViewTrack(track, row.column)), w, cx);
                    } else {
                        self.open_directory_row(row, true, w, cx);
                    }
                }
            }
            "space" => {
                if !e.is_held {
                    self.choose_row(row, true, m.shift, true);
                }
            }
            "a" if cmd && !m.shift => {
                if !e.is_held {
                    self.prepare_row_selection();
                    self.select_all_rows(true);
                }
            }
            "l" if cmd && !m.shift => {
                if !e.is_held
                    && self.can_connect()
                    && let Some(i) = row.note
                    && let Some(node) = self.maps[FOLDERS + row.page].scene.nodes.get(i)
                {
                    // The focused row owns the link, even when it belongs
                    // to a different folder than the current map or editor.
                    let source = node.id.clone();
                    self.link_picker(source, w, cx);
                    if self.search.open {
                        self.explorer.tree_cursor = None;
                        self.clear_selection();
                    }
                }
            }
            "f2" if !cmd => {
                if !e.is_held && row.is_folder() && row.page != 0 {
                    self.explorer.tree_cursor = None;
                    self.clear_selection();
                    self.preview = None;
                    if self.editors.current.is_some() {
                        self.sync_editor(w, if self.dark(w) { DARK } else { LIGHT }, cx);
                    }
                    self.begin_name(Some(row.page), w, cx);
                }
            }
            "p" if m == Modifiers::default()
                && !e.is_held
                && self.preview.is_none()
                && row.note.is_some() =>
            {
                if !self.explorer.selection.contains(row, &self.maps[FOLDERS..]) {
                    self.choose_row(row, true, false, false);
                }
                self.pin_selected_rows(w, cx);
            }
            "delete" | "backspace" if !cmd => self.tree_batch(row, true, e.is_held, w, cx),
            "m" if cmd && !m.shift => self.tree_batch(row, false, e.is_held, w, cx),
            // Never let ordinary map commands (e.g. Backspace) act behind the tree.
            _ => return !cmd && key != "f1" && key != "f6",
        }
        cx.notify();
        true
    }

    fn tree_batch(
        &mut self,
        row: Row,
        deleting: bool,
        held: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if held {
            return;
        }
        if self.explorer.selection.is_empty() {
            if !selectable(row) {
                return;
            }
            self.choose_row(row, true, false, false);
        }
        if deleting {
            if self.editors.current.is_some() {
                self.sync_editor(w, if self.dark(w) { DARK } else { LIGHT }, cx);
            }
            self.act(Action::DeleteNotes, w, cx);
        } else {
            self.toggle_batch_picker(w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Row, divider_width, next_row};
    use videron_map::directory::TrackKey;

    #[test]
    fn divider_respects_visible_limits_and_shift_step() {
        assert_eq!(divider_width("right", false, "ru", 224., 480.), Some(240.));
        assert_eq!(divider_width("right", true, "en", 224., 480.), Some(272.));
        assert_eq!(divider_width("left", true, "en", 224., 480.), Some(200.));
        assert_eq!(divider_width("right", false, "en", 298., 308.), Some(308.));
        assert_eq!(divider_width("left", false, "en", 308., 308.), Some(292.));
        assert_eq!(divider_width("end", false, "ru", 224., 308.), Some(308.));
        assert_eq!(divider_width("home", true, "ru", 224., 308.), Some(200.));
        assert_eq!(divider_width("delete", false, "ru", 224., 480.), None);
    }

    #[test]
    fn divider_mirrors_arrows_for_right_to_left_interface_scripts() {
        assert_eq!(divider_width("left", true, "he-IL", 224., 480.), Some(272.));
        assert_eq!(divider_width("right", false, "ar", 224., 480.), Some(208.));
        assert_eq!(
            divider_width("right", false, "ar-Latn", 224., 480.),
            Some(240.)
        );
        assert_eq!(divider_width("home", false, "fa", 224., 480.), Some(200.));
        assert_eq!(divider_width("end", false, "fa", 224., 480.), Some(480.));
    }

    #[test]
    fn tree_navigation_tracks_and_range_limits() {
        let folder = |page, depth| Row {
            page,
            depth,
            track: None,
            column: None,
            note: None,
        };
        let track = Row {
            track: Some(TrackKey { page: 1, grid: 2 }),
            ..folder(1, 2)
        };
        let stage = Row {
            column: Some(0),
            depth: 3,
            ..track
        };
        let note = Row {
            note: Some(0),
            depth: 4,
            ..stage
        };
        let rows = [folder(0, 0), folder(1, 1), track, stage, note, folder(2, 1)];
        assert_eq!(next_row(&rows, 4, "left", 3, false), 3);
        assert_eq!(next_row(&rows, 3, "left", 3, false), 2);
        assert_eq!(next_row(&rows, 5, "left", 3, false), 0);
        assert_eq!(next_row(&rows, 1, "right", 3, false), 2);
        assert_eq!(next_row(&rows, 4, "right", 3, false), 4);
        assert_eq!(next_row(&rows, 1, "down", 3, true), 4);
        assert_eq!(next_row(&rows, 4, "up", 3, true), 1);
        assert_eq!(next_row(&rows, 5, "home", 3, true), 1);
        assert_eq!(next_row(&rows, 5, "pagedown", 3, false), 5);
        assert_eq!(next_row(&rows, 0, "pageup", 3, false), 0);
    }
}
