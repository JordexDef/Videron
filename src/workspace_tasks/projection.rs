//! A map or search may outlive the task list, including edits, deletions and
//! changes of folder. Retain only the scroll handle and a text-free bookmark.
use super::*;
use std::collections::HashMap;
use videron_map::full_text::Hit;

pub(crate) struct ReturnPoint {
    filter: Filter,
    cursor: usize,
    selected: Option<Bookmark>,
    new_selected: bool,
    scroll: UniformListScrollHandle,
}

impl MapView {
    pub(crate) fn suspend_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) -> ReturnPoint {
        let tasks = &mut self.tasks;
        let point = ReturnPoint {
            filter: tasks.filter,
            cursor: tasks.cursor,
            selected: tasks.row(tasks.cursor).map(Row::bookmark),
            new_selected: tasks.new_selected,
            scroll: std::mem::take(&mut tasks.scroll),
        };
        self.dismiss_tasks(w, cx);
        point
    }

    pub(crate) fn resume_tasks(
        &mut self,
        point: ReturnPoint,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shielded() || session::pending(cx) || self.io.store.is_none() {
            return;
        }
        let tasks = &mut self.tasks;
        tasks.cursor = point.cursor;
        tasks.filter = point.filter;
        tasks.scroll = point.scroll;
        // A wheel scroll need not move the cursor. Don't force it back into view.
        self.load_tasks(point.selected.as_ref(), false, w, cx);
        self.tasks.new_selected |= point.new_selected;
    }

    fn task_sources<'a>(&self, rows: impl Iterator<Item = &'a Row>) -> Vec<Hit> {
        let Some(store) = &self.io.store else {
            return Vec::new();
        };
        // Tab locations cover previously visited notes only. Join against
        // live pages in one pass, retaining the order of the first task per note.
        let mut wanted = HashMap::new();
        for row in rows {
            let id: &str = row.id.as_ref();
            let next = wanted.len();
            wanted.entry(id).or_insert(next);
        }
        let mut ordered = vec![None; wanted.len()];
        for (page, map) in self.maps.iter().enumerate().skip(FOLDERS) {
            if wanted.is_empty() {
                break;
            }
            if !self.explorer.index.contains(page - FOLDERS) {
                continue;
            }
            for (index, node) in map.scene.nodes.iter().enumerate() {
                if !node.locked
                    && let Some(slot) = wanted.remove(node.id.as_str())
                    && let Some(note) = store.public_note(&node.id)
                {
                    ordered[slot] = Hit::map_target(page, index, note);
                    if wanted.is_empty() {
                        break;
                    }
                }
            }
        }
        ordered.into_iter().flatten().collect()
    }

    pub(crate) fn refresh_task_sources(&self, filter: Filter) -> Vec<Hit> {
        let Some(store) = &self.io.store else {
            return Vec::new();
        };
        let rows = index::collect(store.public_notes(), |id| store.public_note(id));
        self.task_sources(rows.iter().filter(|row| filter.includes(row)))
    }

    pub(super) fn project_tasks_on_map(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tasks.open
            || self.idx < FOLDERS
            || self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.archive.version.is_some()
        {
            return;
        }
        let hits = self.task_sources(self.tasks.visible.iter().map(|&i| &self.tasks.rows[i]));
        if hits.is_empty() {
            return;
        }
        let point = self.suspend_tasks(w, cx);
        self.start_task_map(hits, point.filter, point, w, cx);
    }
}
