//! Selection belongs to the visible explorer, independent of the current
//! map. Folder slots last for the lifetime of a workspace. Note indices can
//! change after every move, so keep IDs only and resolve against live rows.
use super::*;
use std::collections::HashSet;
use videron_map::directory::Item as Row;

#[derive(Default, Clone)]
pub(super) struct Members {
    pub notes: HashSet<String>,
    pub folders: HashSet<usize>,
}

#[derive(Default)]
pub(super) struct Selection {
    pub members: Members,
    // Preserve only a local folder batch across Ctrl-clicks on the map.
    pub from_map: bool,
    // Existing stage commands work on one source map. Only expose them
    // when the entire batch is projected onto that map.
    pub stage_source: Option<usize>,
    anchor: Option<Tab>,
    cursor: Option<Tab>,
    tree: bool,
    base: Option<Members>,
    pub choosing: bool,
    pub picker: crate::batch_bar::FolderPicker,
}

impl std::ops::Deref for Selection {
    type Target = Members;
    fn deref(&self) -> &Members {
        &self.members
    }
}

pub(super) fn selectable(row: Row) -> bool {
    row.note.is_some() || row.page != 0 && row.is_folder()
}

fn key(row: Row, maps: &[FolderMap]) -> Tab {
    match row.note {
        Some(i) => Tab::Note(maps[row.page].scene.nodes[i].id.clone().into()),
        None => Tab::Folder(row.page),
    }
}

fn find(rows: &[Row], maps: &[FolderMap], target: &Tab) -> Option<usize> {
    rows.iter().position(|row| match target {
        Tab::Folder(p) => row.page == *p && row.is_folder(),
        Tab::Note(id) => row
            .note
            .is_some_and(|i| maps[row.page].scene.nodes[i].id == id.as_ref()),
    })
}

impl Members {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.folders.is_empty()
    }

    pub fn contains(&self, row: Row, maps: &[FolderMap]) -> bool {
        match row.note {
            Some(i) => self.notes.contains(&maps[row.page].scene.nodes[i].id),
            None => row.is_folder() && self.folders.contains(&row.page),
        }
    }

    fn set(&mut self, row: Row, maps: &[FolderMap], toggle: bool) {
        if let Some(i) = row.note {
            let id = &maps[row.page].scene.nodes[i].id;
            if !toggle || !self.notes.remove(id) {
                self.notes.insert(id.clone());
            }
        } else if selectable(row) && (!toggle || !self.folders.remove(&row.page)) {
            self.folders.insert(row.page);
        }
    }

    pub fn ordered(&self) -> (Vec<String>, Vec<usize>) {
        let mut ids: Vec<_> = self.notes.iter().cloned().collect();
        let mut pages: Vec<_> = self.folders.iter().copied().collect();
        ids.sort_unstable();
        pages.sort_unstable();
        (ids, pages)
    }
}

impl Selection {
    pub(super) fn tile_cursor(&self, entries: &[Row], maps: &[FolderMap]) -> Option<usize> {
        self.cursor.as_ref().and_then(|t| find(entries, maps, t))
    }
    // Search is allowed to visit other maps. Save the list cursor by stable
    // identity, never an index into a result list which can change during sync.
    pub(super) fn list_focus(&self) -> Option<Tab> {
        if self.tree || self.from_map || self.notes.len() + self.folders.len() != 1 {
            return None;
        }
        match self.cursor.as_ref()? {
            Tab::Note(id) if self.notes.contains::<str>(id.as_ref()) => self.cursor.clone(),
            Tab::Folder(page) if self.folders.contains(page) => self.cursor.clone(),
            _ => None,
        }
    }
    pub(super) fn restore_list_focus(&mut self, target: Tab, rows: &[Row], maps: &[FolderMap]) {
        if let Some(i) = find(rows, maps, &target) {
            self.choose(rows, maps, rows[i], false, false, false);
        }
    }

    pub(super) fn tree_active(&self) -> bool {
        self.tree && !self.is_empty()
    }
    pub fn open_anchor(&mut self, row: Row, tree: bool, maps: &[FolderMap]) {
        self.anchor = selectable(row).then(|| key(row, maps));
        self.tree = tree;
    }

    fn choose(
        &mut self,
        rows: &[Row],
        maps: &[FolderMap],
        row: Row,
        tree: bool,
        shift: bool,
        add: bool,
    ) {
        if !selectable(row) {
            return;
        }
        self.from_map = false;
        self.choosing = false;
        let here = key(row, maps);
        let start = shift
            .then(|| find(rows, maps, self.anchor.as_ref()?))
            .flatten();
        if let Some(i) = start
            && let Some(j) = find(rows, maps, &here)
        {
            // Ctrl+Shift extends the selection that preceded the range.
            // Backtracking must remove its previous tail, not other branches.
            self.members = if add {
                self.base
                    .get_or_insert_with(|| self.members.clone())
                    .clone()
            } else {
                self.base = None;
                Members::default()
            };
            for &r in &rows[i.min(j)..=i.max(j)] {
                self.members.set(r, maps, false);
            }
        } else {
            if !add {
                self.members = Members::default();
            }
            self.base = None;
            self.members.set(row, maps, add && !shift);
            self.anchor = Some(here.clone());
        }
        self.tree = tree;
        self.cursor = Some(here);
    }

    pub fn prune_collapsed(&mut self, rows: &[Row], list: &[Row], maps: &[FolderMap]) {
        self.base = None;
        self.choosing = false;
        if self
            .anchor
            .as_ref()
            .is_some_and(|k| find(rows, maps, k).is_none())
        {
            self.anchor = None;
        }
        if self
            .cursor
            .as_ref()
            .is_some_and(|k| find(rows, maps, k).is_none())
        {
            self.cursor = None;
        }
        if self.is_empty() {
            return;
        }
        let mut visible = Members::default();
        // Keep list-only rows when a range was extended from the list.
        let list = if self.tree { &[][..] } else { list };
        for &row in rows.iter().chain(list) {
            if self.contains(row, maps) {
                visible.set(row, maps, false);
            }
        }
        self.members = visible;
    }
}

impl MapView {
    // Mirror only the current page. Other maps may have their own active
    // nodes, but they must never enter a destructive operation implicitly.
    pub(super) fn project_selection(&mut self) {
        let selected = &mut self.explorer.selection;
        let map = &mut self.maps[self.idx];
        map.selected_ink.clear();
        let mut count = 0;
        for n in &mut map.scene.nodes {
            n.selected = selected.notes.contains(&n.id);
            count += usize::from(n.selected);
        }
        selected.stage_source =
            (count != 0 && count == selected.notes.len() && selected.folders.is_empty())
                .then(|| self.idx - FOLDERS);
    }

    pub(super) fn clear_selection(&mut self) {
        let sel = &self.explorer.selection;
        if sel.is_empty() && sel.anchor.is_none() && sel.cursor.is_none() {
            return;
        }
        if !sel.is_empty() {
            self.scene_mut().select_all(false);
        }
        self.explorer.selection = Selection::default();
    }

    pub(super) fn prepare_row_selection(&mut self) {
        self.preview = None;
        self.links_panel = false;
        self.connect = None;
        self.tools = None;
        self.selected_grid = None;
        self.drawing.close();
        self.notice = None;
    }

    pub(super) fn choose_row(&mut self, row: Row, tree: bool, shift: bool, add: bool) {
        if !selectable(row) {
            return;
        }
        self.prepare_row_selection();
        let nav = &mut self.explorer;
        let rows = if tree { &nav.rows } else { &nav.entries };
        nav.selection
            .choose(rows, &self.maps[FOLDERS..], row, tree, shift, add);
        self.project_selection();
    }

    pub(super) fn valid_batch_target(&self, page: usize) -> bool {
        let nav = &self.explorer;
        let sel = &nav.selection;
        if sel.is_empty() || !nav.index.contains(page) {
            return false;
        }
        // Every selected folder and its descendants are forbidden. A mixed
        // move can include objects already at the destination.
        let map = &self.maps[FOLDERS + page];
        if !sel.folders.is_empty() && nav.index.ancestors(page).any(|p| sel.folders.contains(&p)) {
            return false;
        }
        if sel.notes.len() > map.scene.nodes.len() || sel.folders.len() > map.markers.len() {
            return true;
        }
        map.scene
            .nodes
            .iter()
            .filter(|n| sel.notes.contains(&n.id))
            .count()
            != sel.notes.len()
            || map
                .markers
                .iter()
                .filter(|m| sel.folders.contains(&m.target))
                .count()
                != sel.folders.len()
    }

    pub(super) fn move_selection(&mut self, target: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.file_selection(target, None, w, cx);
    }

    pub(super) fn file_selection(
        &mut self,
        target: usize,
        grid: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.idx < FOLDERS
            || (grid.is_none() && !self.valid_batch_target(target))
        {
            return;
        }
        self.finish_board();
        self.focus.focus(w, cx);
        let (notes, folders) = self.explorer.selection.ordered();
        let stay = self.show_tiles() && !self.explorer.selection.tree_active();
        let moved = self.board.move_batch_to(
            &mut self.maps[FOLDERS..],
            self.idx - FOLDERS,
            &notes,
            &folders,
            (target, grid),
            stay,
        );
        if moved.is_ok() {
            self.explorer.selection = Selection::default();
            self.selected_grid = None;
        }
        self.result(moved, w, false);
        if moved.is_ok() {
            self.after_membership_change();
            self.notice = Some("Выделение перемещено");
            self.sync_autosave(w, cx);
        }
        cx.notify();
    }

    pub(super) fn restore_batch_selection(&mut self, ids: &[String], pages: &[usize]) {
        let nav = &mut self.explorer;
        let maps = &self.maps[FOLDERS..];
        let mut members = Members {
            notes: ids.iter().cloned().collect(),
            folders: pages.iter().copied().collect(),
        };
        // An undo from the pinned list may itself unpin the target.
        // Do not turn hidden rows into a destructive keyboard selection.
        if nav.list && nav.scope == collection::Scope::Pinned && pages.is_empty() {
            members.notes = nav
                .entries
                .iter()
                .filter_map(|row| {
                    let id = &maps[row.page].scene.nodes[row.note?].id;
                    members.notes.contains(id).then(|| id.clone())
                })
                .collect();
            if members.is_empty() {
                self.explorer.selection = Selection::default();
                self.project_selection();
                return;
            }
        }
        let tree = !(nav.list || nav.tiles.active())
            || nav
                .entries
                .iter()
                .filter(|r| members.contains(**r, maps))
                .count()
                != members.notes.len() + members.folders.len();
        if tree {
            // Undo may be invoked after hiding the sidebar or closing a
            // branch. Reveal returned rows without opening unrelated ones.
            let mut rebuild = !nav.tree;
            nav.tree = true;
            let mut visited = HashSet::new();
            for (p, map) in maps.iter().enumerate() {
                let has_notes = map
                    .scene
                    .nodes
                    .iter()
                    .any(|n| members.notes.contains(&n.id));
                if !has_notes
                    && !map
                        .markers
                        .iter()
                        .any(|m| members.folders.contains(&m.target))
                {
                    continue;
                }
                for ancestor in nav.index.ancestors(p) {
                    if !visited.insert(ancestor) {
                        break;
                    }
                    rebuild |= nav.collapsed.remove(&ancestor);
                }
                if has_notes && !(nav.closed_tracks.is_empty() && nav.closed_stages.is_empty()) {
                    for row in nav.index.list_items(maps, p) {
                        if let Some(stage) = row.stage()
                            && members.contains(row, maps)
                        {
                            rebuild |= nav.closed_tracks.remove(&stage.track);
                            rebuild |= nav.closed_stages.remove(&stage);
                        }
                    }
                }
            }
            if rebuild {
                nav.rows = nav.index.tree_items(
                    maps,
                    &nav.collapsed,
                    &nav.closed_tracks,
                    &nav.closed_stages,
                );
            }
        }
        let rows = if tree { &nav.rows } else { &nav.entries };
        let first = rows.iter().position(|r| members.contains(*r, maps));
        let anchor = first.map(|i| key(rows[i], maps));
        if let Some(index) = first {
            let scroll = if tree { &nav.scroll } else { &nav.list_scroll };
            scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
        nav.selection = Selection {
            members,
            tree,
            cursor: anchor.clone(),
            anchor,
            ..Default::default()
        };
        self.project_selection();
    }
}

impl MapView {
    pub(super) fn select_all_rows(&mut self, tree: bool) {
        let rows = if tree {
            &self.explorer.rows
        } else {
            &self.explorer.entries
        };
        let maps = &self.maps[FOLDERS..];
        let mut selection = Selection {
            tree,
            ..Default::default()
        };
        for &r in rows.iter().filter(|r| selectable(**r)) {
            selection.members.set(r, maps, false);
            if selection.anchor.is_none() {
                selection.anchor = Some(key(r, maps));
            }
        }
        selection.cursor = selection.anchor.clone();
        self.explorer.selection = selection;
        self.selected_grid = None;
        self.project_selection();
    }

    pub(super) fn selection_key(
        &mut self,
        k: &Keystroke,
        cmd: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.explorer.press.is_some()
            || self.explorer.resizing.is_some()
            || self.preview.is_some()
        {
            return false;
        }
        let sel = &self.explorer.selection;
        let active = !sel.is_empty();
        let tree = if active {
            sel.tree && self.explorer.tree
        } else {
            !self.listing() && !self.show_tiles()
        };
        match (crate::shortcuts::physical(k), cmd) {
            ("escape", false) if active => {
                self.clear_selection();
                self.notice = None;
            }
            ("p", false) if active && k.modifiers == Modifiers::default() => {
                self.pin_selected_rows(w, cx);
            }
            ("delete", false) if active => {
                self.act(Action::DeleteNotes, w, cx);
            }
            ("a", true) if sel.from_map && !self.listing() && !self.show_tiles() => {
                self.clear_selection();
                return false;
            }
            ("a", true) if active || self.listing() || self.show_tiles() => {
                let tree = tree && !self.show_tiles();
                self.select_all_rows(tree);
            }
            ("up" | "down" | "home" | "end", _) if active || self.listing() => {
                let rows = if tree {
                    &self.explorer.rows
                } else {
                    &self.explorer.entries
                };
                let maps = &self.maps[FOLDERS..];
                let cursor = sel.cursor.as_ref().and_then(|t| find(rows, maps, t));
                let next = match crate::shortcuts::key(k) {
                    "up" => (0..cursor.unwrap_or(rows.len()))
                        .rev()
                        .find(|&i| selectable(rows[i])),
                    "down" => {
                        (cursor.map_or(0, |i| i + 1)..rows.len()).find(|&i| selectable(rows[i]))
                    }
                    "home" => rows.iter().position(|&r| selectable(r)),
                    _ => rows.iter().rposition(|&r| selectable(r)),
                };
                if let Some(i) = next {
                    let row = rows[i];
                    let scroll = if tree {
                        &self.explorer.scroll
                    } else {
                        &self.explorer.list_scroll
                    };
                    scroll.scroll_to_item(i, ScrollStrategy::Nearest);
                    self.choose_row(row, tree, k.modifiers.shift, cmd && k.modifiers.shift);
                }
            }
            ("enter", false) if active => {
                let rows = if tree {
                    &self.explorer.rows
                } else {
                    &self.explorer.entries
                };
                if sel.notes.len() + sel.folders.len() == 1
                    && let Some(r) = rows
                        .iter()
                        .find(|r| sel.contains(**r, &self.maps[FOLDERS..]))
                {
                    let b = r
                        .note
                        .map_or(Browse::Jump(r.page), |i| Browse::Note(r.page, i));
                    self.act(Action::Browse(b), w, cx);
                } else {
                    self.toggle_batch_picker(w, cx);
                }
            }
            _ => return false,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }
}
