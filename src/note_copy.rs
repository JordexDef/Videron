//! Object shortcuts on the map and in the explorer. Text controls, canvas
//! selections and the operating system clipboard keep their own semantics.
use super::*;
use std::sync::Arc;
use videron_map::{Node, directory::Item, storage::NoteCopies};

impl MapView {
    fn capture_notes(&self, row: Option<Item>) -> Result<Arc<NoteCopies>, &'static str> {
        let store = self.io.store.as_ref().ok_or("Пространство недоступно")?;
        let selection = &self.explorer.selection;
        let nodes: Vec<&Node> = if !selection.notes.is_empty()
            && row.is_none_or(|r| selection.contains(r, &self.maps[FOLDERS..]))
        {
            self.maps[FOLDERS..]
                .iter()
                .flat_map(|map| &map.scene.nodes)
                .filter(|node| selection.notes.contains(&node.id))
                .collect()
        } else if let Some(item) = row {
            item.note
                .and_then(|i| self.maps[FOLDERS + item.page].scene.nodes.get(i))
                .into_iter()
                .collect()
        } else {
            self.scene().nodes.iter().filter(|n| n.selected).collect()
        };
        store.copy_notes(nodes, |id| self.copy_access(id))
    }

    fn paste_copies(
        &mut self,
        copies: Arc<NoteCopies>,
        row: Option<Item>,
        duplicate: bool,
        point: Option<Pos>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let mut page = row.map_or(self.idx, |item| FOLDERS + item.page);
        if row.is_none()
            && !duplicate
            && self.explorer.selection.notes.is_empty()
            && self.explorer.selection.folders.len() == 1
            && let Some(folder) = self.explorer.selection.folders.iter().next()
        {
            page = FOLDERS + *folder;
        }
        let map = self.maps.get(page).ok_or("Папка недоступна")?;
        let camera = map.scene.camera;
        let extent = self.extent(w) * 0.5;
        let pointer = self.relative(w.mouse_position(), w);
        let mut center = camera.center;
        if duplicate && page == self.idx {
            if let Some(source) = map.scene.nodes.iter().find(|n| n.selected) {
                center = source.pos + p(source.r + copies.half_size().x + 24., 0.);
            }
        } else if row.is_none()
            && page == self.idx
            && !self.listing()
            && !self.show_tiles()
            && pointer.x.abs() < extent.x - 64.
            && pointer.y.abs() < extent.y - 72.
        {
            center = camera.world(pointer);
        }
        // Preserve an explicit context-menu location. Keyboard paste and
        // duplicate prefer a visible group without changing the camera.
        let viewport =
            (point.is_none() && page == self.idx && !self.listing() && !self.show_tiles())
                .then_some(extent);
        let at = creation::copy_vacancy(map, point.unwrap_or(center), copies.half_size(), viewport);
        let store = self.io.store.as_ref().ok_or("Пространство недоступно")?;
        let paste = store.prepare_paste(copies, map.id.clone(), at, |id| self.copy_access(id))?;
        self.switch_to(session::Target::Paste(Box::new(paste)), cx);
        Ok(())
    }

    pub(super) fn note_copy_key(
        &mut self,
        e: &KeyDownEvent,
        row: Option<Item>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        let key = shortcuts::key(k);
        if !shortcuts::command(k)
            || k.modifiers.shift
            || !matches!(key, "c" | "v" | "d")
            || !self.focus.is_focused(w)
            || !self.can_offer_note()
            || self.scene().active()
            || self.drawing.active()
            || self.explorer.press.is_some()
            || self.explorer.resizing.is_some()
            || self.explorer.selection.choosing
            || self.explorer.row_menu.is_some()
            || self.tools.is_some()
            || self.connect.is_some()
            || session::pending(cx)
            || self.preview.is_some()
            || self.editors.current.is_some()
        {
            return false;
        }
        if e.is_held {
            return true;
        }
        self.copy_command(key, row, None, w, cx);
        true
    }

    pub(crate) fn copy_command(
        &mut self,
        key: &str,
        row: Option<Item>,
        point: Option<Pos>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.shielded()
            || session::pending(cx)
            || self.io.blocked()
            || self.editors.current.is_some()
            || self.preview.is_some()
            || !self.can_offer_note()
        {
            return;
        }
        self.finish_board();
        let result = if key == "v" {
            self.access
                .copied_notes
                .clone()
                .ok_or("Сначала скопируйте заметки на карте")
                .and_then(|copies| self.paste_copies(copies, row, false, point, w, cx))
        } else {
            if key == "c" {
                self.access.copied_notes = None;
            }
            self.capture_notes(row).and_then(|copies| {
                if key == "d" {
                    self.paste_copies(copies, row, true, None, w, cx)
                } else {
                    self.notice = Some(if copies.count() == 1 {
                        "Заметка скопирована · Ctrl+V для вставки"
                    } else {
                        "Заметки скопированы · Ctrl+V для вставки"
                    });
                    self.access.copied_notes = Some(copies);
                    Ok(())
                }
            })
        };
        if let Err(message) = result {
            self.notice = Some(message);
        }
        self.library.toast = None;
        cx.notify();
    }

    pub(super) fn select_pasted_notes(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        // Projection keeps the document order within each destination page.
        let scene = self.scene_mut();
        let first = scene.nodes.len().saturating_sub(count);
        for (index, node) in scene.nodes.iter_mut().enumerate() {
            node.selected = index >= first;
        }
        if self.listing() || self.show_tiles() {
            let ids = self.selected_map_ids();
            self.restore_batch_selection(&ids, &[]);
        }
    }
}
