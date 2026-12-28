//! Workspace-local navigation. Paths and titles are derived from the live map.
//! History holds identities only, never editor buffers, keys or secret titles.
use super::*;
use std::collections::{HashMap, HashSet};
use videron_map::{storage::Store, tab_titles};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Visit {
    tab: Tab,
    listing: bool,
    scope: collection::Scope,
    floating: bool,
}

#[derive(Default)]
pub(super) struct Visits {
    entries: Vec<Visit>,
    cursor: usize,
}

impl Visits {
    fn record(&mut self, here: Visit) {
        if self.entries.get(self.cursor) == Some(&here) {
            return;
        }
        self.entries.truncate(self.cursor + 1);
        self.entries.push(here);
        if self.entries.len() > 100 {
            self.entries.remove(0);
        }
        self.cursor = self.entries.len() - 1;
    }
    pub fn can_step(&self, forward: bool) -> bool {
        if forward {
            self.cursor + 1 < self.entries.len()
        } else {
            self.cursor > 0
        }
    }
}

impl Explorer {
    // Rebuild only when the map structure changes. Dragging, renaming or
    // undoing a move must not make a tab point to another note at the old index.
    pub(super) fn refresh_locations(&mut self, maps: &[FolderMap]) {
        self.locations.clear();
        let wanted: HashSet<_> = self
            .tabs
            .iter()
            .chain(self.closed.iter().map(|(tab, _)| tab))
            .chain(self.visits.entries.iter().map(|v| &v.tab))
            .filter_map(|tab| match tab {
                Tab::Note(id) => Some(id.as_ref()),
                _ => None,
            })
            .collect();
        if !wanted.is_empty() {
            for (p, map) in maps
                .iter()
                .enumerate()
                .filter(|(p, _)| self.index.contains(*p))
            {
                for (i, n) in map.scene.nodes.iter().enumerate() {
                    if wanted.contains(n.id.as_str()) {
                        self.locations.insert(n.id.clone().into(), (p, i));
                    }
                }
            }
        }
        let valid = |t: &Tab| match t {
            Tab::Folder(p) => self.index.contains(*p),
            Tab::Note(id) => self.locations.contains_key(id),
        };
        self.tabs.retain(valid);
        self.closed
            .retain(|(t, _)| valid(t) && !self.tabs.contains(t));
    }

    pub(super) fn refresh_names(&mut self, maps: &[FolderMap], store: Option<&Store>) {
        let entries: Vec<_> = self
            .tabs
            .iter()
            .map(|t| match t {
                Tab::Folder(page) => tab_titles::Entry::folder(maps, *page),
                Tab::Note(id) => {
                    let (page, index) = self.locations[id];
                    let note = &maps[page].scene.nodes[index];
                    tab_titles::Entry {
                        name: &note.title,
                        id: &note.id,
                        page,
                        folder: false,
                        locked: note.locked || store.is_some_and(|s| s.protected(id)),
                    }
                }
            })
            .collect();
        self.tab_names = tab_titles::mixed_with_labels(
            maps,
            &self.index,
            &entries,
            tab_titles::Labels {
                home: &crate::tr("Главная"),
                untitled: &crate::tr("Без названия"),
                locked: &crate::tr("Зашифрованная заметка"),
            },
        );
    }
    pub(super) fn page_of(&self, t: &Tab) -> Option<usize> {
        match t {
            Tab::Folder(p) => self.index.contains(*p).then_some(*p),
            Tab::Note(id) => self.locations.get(id).map(|p| p.0),
        }
    }
}

pub(super) struct TabSnapshot {
    folders: Vec<String>,
    tabs: Vec<Tab>,
    closed: Vec<(Tab, usize)>,
    visits: Visits,
}

impl MapView {
    // Only for reloading the same committed workspace after a local change.
    pub(super) fn take_tab_state(&mut self) -> TabSnapshot {
        TabSnapshot {
            folders: self.maps[FOLDERS..].iter().map(|m| m.id.clone()).collect(),
            tabs: std::mem::take(&mut self.explorer.tabs),
            closed: std::mem::take(&mut self.explorer.closed),
            visits: std::mem::take(&mut self.explorer.visits),
        }
    }
    pub(super) fn restore_tab_state(&mut self, snapshot: TabSnapshot) {
        let maps = &self.maps[FOLDERS..];
        let by_id: HashMap<_, _> = maps
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id.as_str(), i))
            .collect();
        let remap = |t: Tab| match t {
            Tab::Folder(p) => by_id
                .get(snapshot.folders.get(p)?.as_str())
                .copied()
                .map(Tab::Folder),
            _ => Some(t),
        };
        let nav = &mut self.explorer;
        nav.tabs = snapshot.tabs.into_iter().filter_map(remap).collect();
        nav.closed = snapshot
            .closed
            .into_iter()
            .filter_map(|(t, i)| Some((remap(t)?, i)))
            .collect();
        for (i, v) in snapshot.visits.entries.into_iter().enumerate() {
            if let Some(tab) = remap(v.tab) {
                if i <= snapshot.visits.cursor {
                    nav.visits.cursor = nav.visits.entries.len();
                }
                nav.visits.entries.push(Visit { tab, ..v });
            }
        }
        nav.refresh_locations(maps);
        nav.refresh_names(maps, self.io.store.as_ref());
    }
    pub(super) fn tab_hidden(&self, t: &Tab) -> bool {
        let Tab::Note(id) = t else {
            return false;
        };
        self.explorer
            .locations
            .get(id)
            .and_then(|&(page, i)| self.maps.get(FOLDERS + page)?.scene.nodes.get(i))
            .is_none_or(|n| n.locked || n.id != id.as_str())
            || self.io.store.as_ref().is_some_and(|s| s.protected(id))
    }
    pub(super) fn tab_active(&self, t: &Tab) -> bool {
        match t {
            Tab::Folder(page) => {
                self.preview.is_none()
                    && self.idx == FOLDERS + *page
                    && !self.explorer.pane.open
                    && !(self.listing() && self.explorer.scope.global())
            }
            Tab::Note(id) => self.preview_id() == Some(id.as_ref()),
        }
    }
    pub(super) fn tab_icon(&self, tab: &Tab, current: bool, pal: Palette) -> AnyElement {
        if let Tab::Note(id) = tab {
            let (page, i) = self.explorer.locations[id];
            let node = &self.maps[FOLDERS + page].scene.nodes[i];
            let style = self.style_preview();
            // The scene already includes pending edits and map undo. The stored
            // record may still carry the previous appearance until checkpoint.
            if node.locked {
                let tint = style.icon_tint(node, pal);
                return library_sidebar::icon(library_sidebar::Icon::Lock, 16., tint)
                    .into_any_element();
            }
            if let Some(store) = &self.io.store {
                let kind = store.tab_symbol(id).0;
                return tab_icon::note_with_icon(
                    kind,
                    style.appearance(node).icon,
                    style.symbol_tint(node, kind, pal),
                );
            }
            let tint = style.icon_tint(node, pal);
            if let Some(icon) = style.appearance(node).icon {
                return tab_icon::icon(icon, tint, 14.);
            }
            return explorer::icon(false, tint).into_any_element();
        }
        explorer::icon(true, if current { pal.highlight } else { pal.muted }).into_any_element()
    }
    pub(super) fn close_tab_click(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.io.blocked()
            || self.shielded()
            || self.access.menu
            || session::pending(cx)
            || self.explorer.naming.is_some()
        {
            return;
        }
        if self.active_index() == Some(i) {
            self.act(Action::Browse(Browse::CloseTab(i)), w, cx);
        } else {
            self.close_tab(i, w, cx);
            cx.notify();
        }
    }
    pub(super) fn active_index(&self) -> Option<usize> {
        self.explorer.tabs.iter().position(|t| self.tab_active(t))
    }
    pub(super) fn sync_note_tabs(&mut self) {
        if self.library.profile.is_none()
            || self.idx < FOLDERS
            || self.archive.version.is_some()
            || self.io.store.is_none()
        {
            return;
        }
        let page = self.idx - FOLDERS;
        let nav = &mut self.explorer;
        let current = nav.visits.entries.get(nav.visits.cursor);
        let tab = if let Some((i, n)) = self
            .preview
            .and_then(|i| self.maps[self.idx].scene.nodes.get(i).map(|n| (i, n)))
        {
            if let Some(Visit {
                tab: Tab::Note(id), ..
            }) = current
                && n.id == id.as_ref()
                && nav.locations.get(id) == Some(&(page, i))
                && nav
                    .tabs
                    .iter()
                    .any(|t| matches!(t,Tab::Note(key) if key==id))
            {
                return;
            }
            let id: SharedString = n.id.clone().into();
            nav.locations.insert(id.clone(), (page, i));
            let tab = Tab::Note(id);
            let slot = if let Some(slot) = nav.tabs.iter().position(|t| t == &tab) {
                slot
            } else {
                nav.closed.retain(|(t, _)| t != &tab);
                nav.tabs.push(tab.clone());
                nav.refresh_names(&self.maps[FOLDERS..], self.io.store.as_ref());
                nav.tabs.len() - 1
            };
            nav.tab_scroll.scroll_to_item(slot);
            tab
        } else {
            Tab::Folder(page)
        };
        nav.visits.record(Visit {
            tab,
            listing: nav.list,
            scope: nav.scope,
            floating: nav.pane.open,
        });
    }
    pub(super) fn activate_tab(&mut self, t: &Tab, w: &mut Window, cx: &mut Context<Self>) {
        self.commit_data_cell(cx);
        let action = match t {
            Tab::Folder(p) => Browse::Jump(*p),
            Tab::Note(id) => {
                let Some(&(page, i)) = self.explorer.locations.get(id) else {
                    return;
                };
                if self
                    .maps
                    .get(page + FOLDERS)
                    .and_then(|m| m.scene.nodes.get(i))
                    .is_none_or(|n| n.id != id.as_ref())
                {
                    return;
                }
                Browse::Note(page, i)
            }
        };
        self.browse(action, w, cx);
    }
    pub(super) fn close_tab(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.commit_data_cell(cx);
        let Some(tab) = self.explorer.tabs.get(i) else {
            return;
        };
        let active = self.tab_active(tab);
        let old = self.explorer.tabs.remove(i);
        if self.explorer.closed.len() == 20 {
            self.explorer.closed.remove(0);
        }
        self.explorer.closed.push((old, i));
        self.explorer
            .refresh_names(&self.maps[FOLDERS..], self.io.store.as_ref());
        if active {
            let tabs = &self.explorer.tabs;
            let neighbor = if self.library.profile.is_some() {
                tabs.get(i).or_else(|| tabs.last())
            } else {
                tabs.get(i.saturating_sub(1))
            };
            if let Some(next) = neighbor.cloned() {
                self.activate_tab(&next, w, cx);
            } else if matches!(self.explorer.closed.last(), Some((Tab::Note(_), _))) {
                self.transition.back();
                self.preview = None;
            } else {
                self.browse(Browse::Jump(0), w, cx);
            }
        }
    }
    pub(super) fn reopen_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        while let Some((tab, at)) = self.explorer.closed.pop() {
            if self.explorer.page_of(&tab).is_none() || self.explorer.tabs.contains(&tab) {
                continue;
            }
            let i = at.min(self.explorer.tabs.len());
            self.explorer.tabs.insert(i, tab.clone());
            self.activate_tab(&tab, w, cx);
            break;
        }
    }
    pub(super) fn visit(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        while self.explorer.visits.can_step(forward) {
            let h = &mut self.explorer.visits;
            h.cursor = if forward { h.cursor + 1 } else { h.cursor - 1 };
            let dest = h.entries[h.cursor].clone();
            let Some(page) = self.explorer.page_of(&dest.tab) else {
                continue;
            };
            self.explorer.list = dest.listing;
            self.explorer.pane.open =
                dest.floating && page > 0 && !self.explorer.tabs.contains(&Tab::Folder(page));
            self.explorer.visits.entries[self.explorer.visits.cursor].floating =
                self.explorer.pane.open;
            self.explorer.scope = dest.scope;
            if dest.listing && dest.scope.global() && matches!(dest.tab, Tab::Folder(_)) {
                self.navigate(page + FOLDERS, None);
                self.rebuild_path();
            } else {
                self.activate_tab(&dest.tab, w, cx);
            }
            break;
        }
    }
    // Capture before the editor, title, spreadsheet or search field can
    // interpret Ctrl+Tab as indentation or a focus change.
    pub(super) fn capture_tab_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.idx < FOLDERS
            || self.io.blocked()
            || self.access.menu
            || self.shielded()
            || session::pending(cx)
            || self.archive.open
            || self.archive.version.is_some()
            || self.explorer.routes.open()
            || self.search.open
            || self.tasks.open
            || self.explorer.naming.is_some()
            || self.assignment.is_some()
            || self.note_style.is_some()
            || self.stage_popup.is_some()
            || self.color_edit.is_some()
            || self.drawing.editing()
            || self.grid_drag.is_some()
            || self.draft.is_some()
        {
            return;
        }
        let k = &e.keystroke;
        let key = shortcuts::key(k);
        let m = k.modifiers;
        let cmd = shortcuts::command(k);
        let focused = self.tab_focus.is_focused(w);
        if self.focus_mode.active
            && cmd
            && m.shift
            && key == "e"
            && self.explorer.picker.is_none()
            && !e.is_held
        {
            self.toggle_focus_mode(w, cx);
        }
        if self.row_menu_key(e, w, cx)
            || self.focus_key(e, w, cx)
            || self.tools_key(e, w, cx)
            || self.tree_key(e, w, cx)
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if (self.explorer.tree_cursor.is_some() || focused)
            && cmd
            && matches!((key, m.shift), ("k", false) | ("f", true))
            && self.explorer.picker.is_none()
            && !self.explorer.selection.choosing
        {
            if !e.is_held {
                self.open_search(w, cx);
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if key == "f6"
            && !cmd
            && !m.alt
            && self.explorer.picker.is_none()
            && !self.explorer.tabs.is_empty()
        {
            if !e.is_held {
                if focused {
                    self.leave_tabs(w, cx);
                } else {
                    self.explorer.tree_cursor = None;
                    self.focus_tab(self.active_index().unwrap_or(0), w, cx);
                }
            }
        } else if self.explorer.transfer.active() {
            self.cancel_tab_copy(cx);
            if key != "escape" {
                return;
            }
        } else if self.explorer.pane.drag.is_some() {
            if key != "escape" {
                return;
            }
            self.cancel_drag();
            cx.notify();
        } else if self.explorer.picker.is_some() || (focused && !cmd) {
            if e.is_held && matches!(key, "delete" | "space" | "enter" | "escape" | "tab") {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            if !self.tabs_key(k, w, cx) {
                return;
            }
        } else if focused
            && self.library.profile.is_none()
            && cmd
            && matches!((key, m.shift), ("t", true) | ("w", false) | ("tab", _))
        {
            // Standalone maps cycle through the root as well as folder tabs.
            // Keep their tab commands local even when the tab strip has focus.
            if !e.is_held || key == "tab" {
                self.browse_key(k, true, w, cx);
            }
        } else if self.library.profile.is_some() {
            let nav = &self.explorer;
            let a = match key {
                "n" if cmd && !m.shift && !m.alt => Action::NewNote,
                "n" if cmd && m.shift && !m.alt => Action::NewCanvas,
                "w" if cmd && !m.shift && !m.alt => {
                    if let Some(i) = self.active_index() {
                        Action::Browse(Browse::CloseTab(i))
                    } else if nav.pane.open {
                        Action::Browse(Browse::Dismiss)
                    } else {
                        return;
                    }
                }
                "t" if cmd && m.shift && !m.alt => Action::Browse(Browse::Reopen),
                "tab" if cmd && !m.alt && !nav.tabs.is_empty() => {
                    let len = nav.tabs.len();
                    let i = match self.active_index() {
                        None => {
                            if m.shift {
                                len - 1
                            } else {
                                0
                            }
                        }
                        Some(i) => {
                            if m.shift {
                                (i + len - 1) % len
                            } else {
                                (i + 1) % len
                            }
                        }
                    };
                    Action::Browse(Browse::OpenTab(i))
                }
                "left" | "right" if m.alt && !cmd && !m.shift => {
                    Action::Browse(Browse::Visit(key == "right"))
                }
                "[" | "]" if m.platform && !m.shift => Action::Browse(Browse::Visit(key == "]")),
                _ => return,
            };
            if !e.is_held || key == "tab" {
                self.explorer.tree_cursor = None;
                self.act(a, w, cx);
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::{Tab, Visit, Visits};
    #[test]
    fn visits_deduplicate_limit_and_branch() {
        let mut h = Visits::default();
        let place = |i| Visit {
            tab: Tab::Folder(i),
            listing: false,
            scope: Default::default(),
            floating: false,
        };
        for i in 0..110 {
            h.record(place(i));
            h.record(place(i));
        }
        assert_eq!(h.entries.len(), 100);
        assert_eq!(h.entries[0], place(10));
        h.cursor = 1;
        h.record(place(11));
        assert!(h.can_step(true));
        h.record(place(42));
        assert_eq!(h.entries, [place(10), place(11), place(42)]);
        assert!(!h.can_step(true));
    }
}
