//! Workspace-wide task inbox. The virtual list displays public notes in file
//! order and hands actual edits to the source editor, including undo and save.
use super::*;
use crate::{
    library_sidebar::{Icon, icon},
    session_panel::control,
};

mod filters;
mod index;
mod panel;
mod projection;
mod sources;
pub(crate) use filters::Filter;
use index::{Bookmark, Row};
use panel::{header_height, panel_height};
pub(crate) use projection::ReturnPoint;

#[derive(Default)]
pub(super) struct Tasks {
    pub open: bool,
    rows: Vec<Row>,
    visible: Vec<usize>,
    counts: [usize; 4],
    filter: Filter,
    pub cursor: usize,
    new_selected: bool,
    scroll: UniformListScrollHandle,
    bookmark: Option<Bookmark>,
    pub canvas: Option<document_paint::TaskLine>,
}

impl Tasks {
    pub fn len(&self) -> usize {
        self.visible.len()
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_list(&self) -> (Filter, &str, UniformListScrollHandle) {
        (
            self.filter,
            self.row(self.cursor).map_or("", |row| row.id.as_ref()),
            self.scroll.clone(),
        )
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_new_selected(&self) -> bool {
        self.new_selected
    }

    pub fn note_created(&mut self, id: &str) {
        self.bookmark = Some(Bookmark::new_checklist(id));
        self.canvas = None;
    }

    pub(super) fn clear_stale_target(&mut self, preview: Option<&str>) {
        if !self.open
            && self
                .bookmark
                .as_ref()
                .is_some_and(|b| Some(b.id.as_ref()) != preview)
        {
            self.bookmark = None;
            self.canvas = None;
        }
    }

    fn reveal(&self) {
        if self.cursor < self.len() {
            self.scroll
                .scroll_to_item(self.cursor, ScrollStrategy::Nearest);
        }
    }
}

impl MapView {
    pub(super) fn from_tasks(&self) -> bool {
        !self.tasks.open
            && self
                .tasks
                .bookmark
                .as_ref()
                .is_some_and(|mark| Some(mark.id.as_ref()) == self.preview_id())
    }

    pub(super) fn return_to_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.from_tasks() {
            return false;
        }
        self.open_tasks(w, cx);
        if self.tasks.open {
            self.preview = None;
            self.tasks.bookmark = None;
            self.tasks.canvas = None;
        }
        self.tasks.open
    }

    pub(super) fn open_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tasks.open
            || self.io.blocked()
            || self.access.menu
            || self.shielded()
            || session::pending(cx)
            || self.explorer.naming.is_some()
            || self.drawing.editing()
            || self.archive.open
            || self.archive.version.is_some()
            || self.search.open
            || self.scene().active()
            || self.drawing.active()
            || self.draft.is_some()
            || self.grid_drag.is_some()
            || self.explorer.pane.drag.is_some()
        {
            return;
        }
        if self.preview.is_none() && self.map_returns_to_tasks() {
            self.end_map_search(w, cx);
            return;
        }
        let bookmark = self.tasks.bookmark.take();
        self.load_tasks(bookmark.as_ref(), true, w, cx);
        self.tasks.bookmark = bookmark;
    }

    fn load_tasks(
        &mut self,
        mark: Option<&Bookmark>,
        reveal: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        let rows = index::collect(store.public_notes(), |id| store.public_note(id));
        let tasks = &mut self.tasks;
        tasks.replace_rows(rows, mark, store);
        tasks.open = true;
        if reveal {
            tasks.reveal();
        }
        self.links_panel = false;
        self.connect = None;
        self.tools = None;
        self.explorer.picker = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn refresh_open_tasks(&mut self) {
        if self.tasks.open
            && let Some(store) = &self.io.store
        {
            let rows = index::collect(store.public_notes(), |id| store.public_note(id));
            let mark = self.tasks.row(self.tasks.cursor).map(Row::bookmark);
            self.tasks.replace_rows(rows, mark.as_ref(), store);
        }
    }

    fn dismiss_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tasks.open = false;
        self.tasks.rows.clear();
        self.tasks.visible.clear();
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn new_checklist(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tasks.open || self.shielded() || session::pending(cx) || self.io.blocked() {
            return;
        }
        self.dismiss_tasks(w, cx);
        // The new item is always a plain checklist, regardless of the previous filter.
        self.tasks.filter = Filter::All;
        self.create_checklist(w, cx);
    }

    fn pick_task(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tasks.open || self.shielded() || session::pending(cx) || self.io.blocked() {
            return;
        }
        let Some(row) = self.tasks.row(i) else {
            return;
        };
        let id = row.id.clone();
        let block = row.block();
        let Some(note) = self.io.store.as_ref().and_then(|s| s.public_note(&id)) else {
            self.dismiss_tasks(w, cx);
            return;
        };
        let target = row.canvas_line(note);
        self.tasks.bookmark = Some(row.bookmark());
        self.tasks.cursor = i;
        self.dismiss_tasks(w, cx);
        self.tasks.canvas = target.clone().filter(|_| block.is_none());
        self.open_task_note(&id, block, w, cx);
        if let (Some(task), Some(row), Some(editor)) =
            (target, block, self.editors.current.as_ref())
            && editor.read(cx).id == id.as_ref()
        {
            editor.update(cx, |ed, _| ed.mark_canvas_task(row, task));
        } else if self.tasks.canvas.is_some() {
            self.reader.actual = false;
            if let Some(editor) = &self.editors.current
                && let Some(task) = self.tasks.canvas.clone()
            {
                editor.update(cx, |v, cx| v.focus_board_task(task, w, cx));
            }
        }
    }

    pub(super) fn task_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let tasks = &mut self.tasks;
        let cmd = shortcuts::command(k);
        match crate::shortcuts::key(k) {
            "escape" => self.dismiss_tasks(w, cx),
            "k" if cmd && !k.modifiers.shift => self.open_search(w, cx),
            "f" if cmd && k.modifiers.shift => self.open_search(w, cx),
            "enter" if cmd => self.project_tasks_on_map(w, cx),
            "left" | "right" if !cmd => tasks.step_filter(k.key == "left"),
            "n" if cmd => self.new_checklist(w, cx),
            "enter" | "space" if tasks.new_selected => self.new_checklist(w, cx),
            "enter" | "space" => self.pick_task(self.tasks.cursor, w, cx),
            "tab" if tasks.len() > 0 => tasks.new_selected = !tasks.new_selected,
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" if tasks.len() > 0 => {
                let last = tasks.len() - 1;
                let step = if k.key.starts_with("page") {
                    ((panel_height(w, tasks) - header_height(tasks)) / 60.)
                        .floor()
                        .max(1.) as usize
                } else {
                    1
                };
                tasks.cursor = match crate::shortcuts::key(k) {
                    "home" => 0,
                    "end" => last,
                    _ if tasks.new_selected => tasks.cursor,
                    "up" | "pageup" => tasks.cursor.saturating_sub(step),
                    _ => (tasks.cursor + step).min(last),
                };
                tasks.new_selected = false;
                tasks.reveal();
            }
            _ => {}
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}
