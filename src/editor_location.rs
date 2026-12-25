//! Keep an open editor attached to its note while its map membership changes.
use super::*;
use crate::{
    explorer::{icon, page_title},
    session_panel::control,
};
use videron_map::{board::Command, storage::UndoSpace};

mod picker;
pub(crate) use picker::detail;

use crate::{grid_picker as cells, library_tools::tracked};

// A move lives on the board, never inside a saved text undo step. Mark the
// gap between two edits. Only the matching board token may consume that gap.
#[derive(Clone, Default)]
pub(crate) struct Marks {
    boundaries: Vec<Boundary>,
    heads: [Option<u64>; 2],
}
#[derive(Clone, Copy)]
pub(crate) struct Replay(pub bool, pub u64);
impl EventEmitter<Replay> for editor::Editor {}
impl EventEmitter<Replay> for data_editor::Pane {}
#[derive(Clone)]
struct Boundary {
    token: u64,
    depth: usize,
    undone: bool,
}
impl Marks {
    pub(crate) fn sync(&mut self, heads: [Option<u64>; 2]) -> bool {
        if self.heads == heads {
            return false;
        }
        self.heads = heads;
        true
    }
    pub(crate) fn replay(&self, depth: usize, redo: bool) -> Option<Replay> {
        let token = self.heads[usize::from(redo)]?;
        self.at(depth, token).then_some(Replay(redo, token))
    }
    pub(crate) fn at(&self, depth: usize, token: u64) -> bool {
        self.boundaries
            .iter()
            .any(|m| m.token == token && m.depth == depth)
    }
    pub(crate) fn record(&mut self, depth: usize, token: u64) {
        self.edit(depth);
        if self.boundaries.len() >= videron_map::board::HISTORY_LIMIT {
            self.boundaries.remove(0);
        }
        self.boundaries.push(Boundary {
            token,
            depth,
            undone: false,
        });
    }
    pub(crate) fn edit(&mut self, depth: usize) {
        self.boundaries.retain(|m| !m.undone && m.depth <= depth);
    }
    pub(crate) fn trim(&mut self) {
        self.boundaries.retain_mut(|m| {
            if m.depth == 0 {
                return false;
            }
            m.depth -= 1;
            true
        });
    }
    pub(crate) fn replayed(&mut self, token: u64, redo: bool) {
        if let Some(item) = self.boundaries.iter_mut().find(|m| m.token == token) {
            item.undone = !redo;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Folder(usize),
    Grid(usize, usize),
}
pub(super) struct Picker {
    source: String,
    space: Option<UndoSpace>,
    revision: u64,
    entries: Vec<(Target, usize)>,
    cursor: Option<usize>,
    folder_scroll: UniformListScrollHandle,
    target: Option<Target>,
    cells: cells::Choice,
    grouped: bool,
    error: Option<&'static str>,
}

impl MapView {
    fn prepare_location_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        if !self.links_panel || !self.can_connect() || session::pending(cx) || self.idx < FOLDERS {
            return None;
        }
        let editor = self.editors.current.clone()?;
        if editor.read(cx).composing_text(cx) {
            return None;
        }
        self.commit_data_cell(cx);
        self.finish_board();
        let id = self.preview_id()?.to_owned();
        if editor.read(cx).id != id {
            return None;
        }
        editor.update(cx, |ed, cx| {
            ed.finish_inline(cx);
            ed.resume(w, cx);
        });
        Some(id)
    }

    fn set_open_pin(&mut self, pinned: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.prepare_location_edit(w, cx) else {
            return;
        };
        let page = self.idx - FOLDERS;
        match self
            .board
            .set_editor_pin(&mut self.maps[FOLDERS..], page, &id, pinned)
        {
            Ok(true) => {
                self.record_placement(&id, cx);
                self.follow_placement(&id, page, w, cx);
            }
            Ok(false) => {}
            Err(reason) => {
                self.notice = Some(reason);
                cx.notify();
            }
        }
    }

    fn begin_location(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.prepare_location_edit(w, cx) else {
            return;
        };
        let maps = &self.maps[FOLDERS..];
        let grouped = self.maps[self.idx].frames.iter().any(|f| f.contains(&id));
        let mut entries = Vec::new();
        // Preorder over reachable folders only. A 100x100 grid costs one row.
        let mut stack = vec![(0, 0)];
        let mut seen = vec![false; maps.len()];
        while let Some((page, depth)) = stack.pop() {
            if !self.explorer.index.contains(page) || seen[page] {
                continue;
            }
            seen[page] = true;
            entries.push((Target::Folder(page), depth));
            if !grouped {
                entries.extend(
                    (0..maps[page].grids.len()).map(|i| (Target::Grid(page, i), depth + 1)),
                );
            }
            stack.extend(
                maps[page]
                    .markers
                    .iter()
                    .rev()
                    .map(|m| (m.target, depth + 1)),
            );
        }
        self.location = Some(Picker {
            source: id,
            space: self.io.store.as_ref().and_then(|s| s.undo_space()),
            revision: self.board.revision(),
            entries,
            cursor: None,
            folder_scroll: Default::default(),
            grouped,
            target: None,
            cells: Default::default(),
            error: None,
        });
        cx.notify();
    }

    fn apply_location(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.move_open_note(w, cx) {
            if let Some(p) = &mut self.location {
                p.error = Some(e);
            }
            cx.notify();
        }
    }

    fn move_open_note(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        const STALE: &str = "Расположение изменилось. Повторите выбор";
        let picker = self.location.as_ref().ok_or(STALE)?;
        if !self.links_panel
            || !self.can_connect()
            || session::pending(cx)
            || self.board.revision() != picker.revision
            || self.preview_id() != Some(picker.source.as_str())
            || self.io.store.as_ref().and_then(|s| s.undo_space()) != picker.space
        {
            return Err(STALE);
        }
        let id = picker.source.clone();
        let editor = self.editors.current.clone().ok_or(STALE)?;
        {
            let ed = editor.read(cx);
            if ed.id != id || ed.private && !self.io.private.as_ref().is_some_and(|p| p.id() == id)
            {
                return Err(STALE);
            }
            if ed.composing_text(cx) || ed.data.as_ref().is_some_and(|p| p.read(cx).has_pending()) {
                return Err("Завершите редактирование поля");
            }
        }
        let (page, seat) = match picker.target.ok_or(STALE)? {
            Target::Folder(page) => (page, None),
            Target::Grid(page, i) => {
                let g = self
                    .maps
                    .get(FOLDERS + page)
                    .and_then(|m| m.grids.get(i))
                    .ok_or(STALE)?;
                let slot = picker.cells.selected.ok_or(STALE)?;
                if !g.slots.get(slot).is_some_and(Option::is_none) {
                    return Err("Эта ячейка уже занята. Выберите свободную");
                }
                (page, Some((g.id, slot)))
            }
        };
        if !self.explorer.index.contains(page) {
            return Err(STALE);
        }
        let before = self.board.revision();
        let dest = self.board.run(
            &mut self.maps[FOLDERS..],
            self.idx - FOLDERS,
            Command::PlaceNote {
                id: id.clone(),
                page,
                seat,
            },
        )?;
        if self.board.revision() != before {
            self.record_placement(&id, cx);
        }
        self.follow_placement(&id, dest.page, w, cx);
        Ok(())
    }

    fn record_placement(&self, id: &str, cx: &mut Context<Self>) {
        if let Some((note, token)) = self.board.history_placement(false)
            && note == id
            && let Some(editor) = &self.editors.current
        {
            editor.update(cx, |ed, cx| {
                if let Some(data) = &ed.data {
                    data.update(cx, |v, _| v.placement_boundary(token));
                } else {
                    ed.doc.placement_boundary(token);
                }
                cx.notify();
            });
        }
    }

    fn follow_placement(&mut self, id: &str, page: usize, w: &mut Window, cx: &mut Context<Self>) {
        let page = FOLDERS + page;
        let index = self.maps[page].scene.nodes.iter().position(|n| n.id == id);
        debug_assert!(index.is_some());
        // Do not navigate through a closed preview: this would tear down
        // the private capability, focus, selection and live draft.
        let panel = self.links_panel;
        self.location = None;
        self.after_membership_change();
        self.transition.clear();
        self.explorer.pane.open &= page == self.idx;
        self.explorer.selection = Default::default();
        self.selected_grid = None;
        self.idx = page;
        self.preview = index;
        self.links_panel = panel;
        self.notice = None;
        *self.label_hits.borrow_mut() = Default::default();
        self.sync_explorer(true);
        self.rebuild_path();
        self.sync_tiles();
        self.sync_autosave(w, cx);
        cx.notify();
    }

    pub(super) fn location_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if self.editors.current.is_none()
            || self.io.blocked()
            || self.access.menu
            || self.search.open
            || self.archive.open
            || self.tasks.open
            || self.shielded()
            || session::pending(cx)
        {
            return false;
        }
        if self.links_panel
            && let Some(picker) = &self.location
        {
            match k.key.as_str() {
                "escape" => {
                    self.location = None;
                    cx.notify();
                }
                "enter" if picker.can_apply(self) => self.apply_location(w, cx),
                _ if picker.revision == self.board.revision()
                    && self.preview_id() == Some(picker.source.as_str()) =>
                {
                    self.location
                        .as_mut()
                        .unwrap()
                        .key(&k.key, &self.maps[FOLDERS..]);
                    cx.notify();
                }
                _ => {}
            }
            return true;
        }
        // The details panel covers the document. Handle Esc in capture,
        // before a selected canvas shape or data cell can consume the key.
        if self.links_panel && k.key == "escape" {
            self.close_details();
            cx.notify();
            return true;
        }
        let key = shortcuts::key(k);
        if !shortcuts::command(k) || !matches!(key, "z" | "y") {
            return false;
        }
        let redo = key == "y" || k.modifiers.shift;
        self.replay_location(redo, None, w, cx)
    }

    pub(super) fn replay_location(
        &mut self,
        redo: bool,
        requested: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_connect() || session::pending(cx) || self.location.is_some() {
            return false;
        }
        let Some((id, token)) = self.board.history_placement(redo) else {
            return false;
        };
        if requested.is_some_and(|expected| token != expected) {
            return false;
        }
        let Some(editor) = self.editors.current.clone() else {
            return false;
        };
        let ed = editor.read(cx);
        if self.preview_id() != Some(id)
            || ed.id != id
            || (requested.is_none() && (!ed.focus.is_focused(w) || ed.local_escape(cx)))
            || ed.expanded_board().is_some()
        {
            return false;
        }
        let at = ed.data.as_ref().map_or_else(
            || ed.doc.placement_at(token),
            |pane| pane.read(cx).placement_at(token),
        );
        if !at {
            return false;
        }
        let id = id.to_owned();
        match self.board.history(&mut self.maps[FOLDERS..], redo) {
            Ok(outcome) => {
                editor.update(cx, |ed, cx| {
                    if let Some(pane) = &ed.data {
                        pane.update(cx, |pane, _| pane.placement_replayed(token, redo));
                    } else {
                        ed.doc.placements.replayed(token, redo);
                    }
                });
                self.follow_placement(&id, outcome.page, w, cx);
            }
            Err(message) => {
                self.notice = Some(message);
                cx.notify();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Marks;
    #[test]
    fn moves_obey_edits_undo_and_new_branches() {
        let mut timeline = Marks::default();
        timeline.record(1, 10);
        timeline.edit(1);
        assert!(!timeline.at(2, 10));
        assert!(timeline.at(1, 10));
        timeline.replayed(10, false);
        assert!(timeline.at(1, 10));
        timeline.edit(1);
        assert!(!timeline.at(1, 10));
        timeline.record(2, 11);
        timeline.record(2, 12);
        timeline.trim();
        assert!(timeline.at(1, 11) && timeline.at(1, 12));
        timeline.trim();
        timeline.trim();
        assert!(!timeline.at(0, 11));
    }
}
