//! Workspace note deletion. The prompt captures stable IDs rather than row
//! numbers. Never retain a private editor, title, source or key in history.
use super::*;
use std::collections::HashSet;
use videron_map::{legacy_content::Source, storage::Store};

pub(super) const REMOVED: &str = "Заметки удалены";
pub(super) const STALE_UNDO: &str = "Карта изменилась. Этот шаг уже нельзя отменить.";
pub(super) const STALE_IMPORT: &str =
    "После импорта данные изменились. Автоматическая отмена недоступна";
const STALE: &str = "Выделение изменилось. Выберите заметки ещё раз";

#[derive(Clone)]
pub(super) struct Batch {
    ids: Vec<String>,
    ink_ids: Vec<u64>,
    revision: u64,
    // Some, even when empty, identifies an explicit explorer operation.
    folders: Option<Vec<usize>>,
    page: usize,
    protected: bool,
    redo: bool,
}
impl Batch {
    pub fn message(&self) -> (&'static str, String, &'static str) {
        let folder_count = self.folders.as_ref().map_or(0, Vec::len);
        if self.ids.is_empty() {
            return (
                if folder_count == 1 {
                    "Убрать папку?"
                } else {
                    "Убрать выбранные папки?"
                },
                crate::tr_format(
                    "Папок · {folder_count}. Содержимое перейдёт в ближайшую оставшуюся папку. Все заметки сохранятся.",
                    &[("folder_count", &folder_count.to_string())],
                ),
                "Убрать",
            );
        }
        let heading = if folder_count > 0 || !self.ink_ids.is_empty() {
            "Удалить выбранные элементы?"
        } else if self.ids.len() == 1 {
            "Удалить заметку?"
        } else {
            "Удалить выбранные заметки?"
        };
        let mut detail = if !self.ink_ids.is_empty() {
            crate::tr_format(
                "Будут удалены заметки ({count}) и рисунки ({drawings}). Ctrl+Z вернёт их вместе со связями.",
                &[
                    ("count", &self.ids.len().to_string()),
                    ("drawings", &self.ink_ids.len().to_string()),
                ],
            )
        } else if self.ids.len() == 1 {
            crate::tr_owned(
                "Заметка и её связи исчезнут из пространства. Ctrl+Z вернёт их на прежнее место.",
            )
        } else {
            crate::tr_format(
                "Выбрано заметок · {count}. Ctrl+Z вернёт их вместе со связями на прежние места.",
                &[("count", &self.ids.len().to_string())],
            )
        };
        if folder_count > 0 {
            detail = crate::tr_format(
                "Удалятся выбранные заметки ({count}) и папки ({folder_count}). Остальное содержимое папок поднимется уровнем выше. Ctrl+Z вернёт всё на место.",
                &[
                    ("count", &self.ids.len().to_string()),
                    ("folder_count", &folder_count.to_string()),
                ],
            );
        }
        if self.protected {
            detail.push_str(&crate::tr(" Устройство забудет сохранённые ключи выбранных заметок. После отмены потребуется пароль."));
        }
        (heading, detail, "Удалить")
    }
}

impl MapView {
    pub(super) fn can_delete_notes(&self) -> bool {
        self.idx >= FOLDERS
            && self.io.store.is_some()
            && self.preview.is_none()
            && self.editors.current.is_none()
            && self.selected_grid.is_none()
            && self.draft.is_none()
            && self.grid_drag.is_none()
            && self.connect.is_none()
            && !self.scene().active()
            && !self.drawing.active()
            && !self.drawing.editing()
            && (!self.explorer.selection.is_empty()
                || !self.listing() && self.scene().nodes.iter().any(|n| n.selected))
    }

    pub(super) fn ask_delete_notes(&mut self, redo: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        let (ids, folders) = if redo {
            let Some(ids) = self.board.history_deleted_ids(true) else {
                return;
            };
            (
                ids.to_vec(),
                self.board
                    .history_batch(true)
                    .map(|(_, pages, _)| pages.to_vec()),
            )
        } else if !self.can_delete_notes() {
            return;
        } else if !self.explorer.selection.is_empty() {
            let (notes, pages) = self.explorer.selection.ordered();
            (notes, Some(pages))
        } else {
            (
                self.scene()
                    .nodes
                    .iter()
                    .filter(|n| n.selected)
                    .map(|n| n.id.clone())
                    .collect(),
                None,
            )
        };
        let ink_ids = if redo {
            self.board.history_deleted_ink_ids(true).to_vec()
        } else if folders.is_none() {
            self.maps[self.idx].selected_ink.iter().copied().collect()
        } else {
            Vec::new()
        };
        let protected = ids.iter().any(|id| store.protected(id));
        let batch = Batch {
            ids,
            ink_ids,
            revision: self.board.revision(),
            folders,
            page: self.idx - FOLDERS,
            protected,
            redo,
        };
        self.confirm_delete(batch, w, cx);
    }

    fn deletion_current(&self, batch: &Batch) -> bool {
        if self.idx != FOLDERS + batch.page || self.board.revision() != batch.revision {
            return false;
        }
        if batch.redo {
            return self.board.history_deleted_ids(true) == Some(&batch.ids)
                && self.board.history_deleted_ink_ids(true) == batch.ink_ids;
        }
        if let Some(pages) = &batch.folders {
            let (notes, folders) = self.explorer.selection.ordered();
            return notes == batch.ids && folders == *pages;
        }
        let map = &self.maps[self.idx];
        map.selected_ink.len() == batch.ink_ids.len()
            && batch.ink_ids.iter().all(|id| map.selected_ink.contains(id))
            && map
                .scene
                .nodes
                .iter()
                .filter(|n| n.selected)
                .map(|n| &n.id)
                .eq(&batch.ids)
    }

    pub(super) fn commit_delete(&mut self, batch: Batch, w: &mut Window, cx: &mut Context<Self>) {
        if self.shielded() || session::pending(cx) || !self.deletion_current(&batch) {
            self.notice = Some(STALE);
            return;
        }
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        // A protected note can also have a persistent device key. Forget
        // access before removal, as in the original client's confirmation.
        if batch.protected
            && let Some(device) = session::device(cx)
        {
            let targets = batch
                .ids
                .iter()
                .filter(|id| store.protected(id))
                .map(|id| store.note_target(id))
                .collect::<Result<Vec<_>, _>>();
            let Ok(targets) = targets else {
                self.notice = Some(STALE);
                return;
            };
            let Some(handle) = w.window_handle().downcast::<MapView>() else {
                return;
            };
            let ticket = session::epoch(cx);
            self.io.busy = Some("Удаляю сохранённые ключи…");
            let work = cx.background_spawn(async move {
                targets.iter().try_for_each(|target| device.forget(target))
            });
            cx.spawn(async move |_, cx| {
                let result = work.await;
                let _ = handle.update(cx, |v, w, cx| {
                    if !session::valid(ticket, cx) {
                        return;
                    }
                    v.io.busy = None;
                    if let Err(msg) = result {
                        v.notice = Some(msg);
                    } else {
                        v.apply_delete(batch, w, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.apply_delete(batch, w, cx);
        }
    }

    fn apply_delete(&mut self, batch: Batch, w: &mut Window, cx: &mut Context<Self>) {
        if self.shielded() || session::pending(cx) || !self.deletion_current(&batch) {
            self.notice = Some(STALE);
            return;
        }
        let Some(store) = self.io.store.as_mut() else {
            return;
        };
        let maps = &mut self.maps[FOLDERS..];
        let result = if batch.redo {
            self.board.history_with_store(maps, true, store)
        } else if !batch.ink_ids.is_empty() {
            self.board
                .delete_map_items(maps, batch.page, &batch.ids, &batch.ink_ids, store)
        } else if let Some(pages) = &batch.folders {
            self.board
                .delete_batch(maps, batch.page, &batch.ids, pages, store)
        } else {
            self.board.delete_notes(maps, batch.page, &batch.ids, store)
        };
        if result.is_ok() {
            self.explorer.selection = Default::default();
        }
        self.result(result, w, false);
        if result.is_err() {
            return;
        }
        if let Some(store) = &self.io.store {
            self.undo_sessions.reconcile(store);
        }
        let removed: HashSet<_> = batch.ids.iter().map(String::as_str).collect();
        let cleanup_error = self.quick.remove_deleted(&removed).err();
        self.editors
            .recent
            .retain(|e| !removed.contains(e.read(cx).id.as_str()));
        self.access
            .leases
            .retain(|id, _| !removed.contains(id.as_str()));
        if self
            .io
            .private
            .as_ref()
            .is_some_and(|n| removed.contains(n.id()))
        {
            self.io.private = None;
        }
        for id in &batch.ids {
            self.reader.sources.remove(id);
        }
        self.after_membership_change();
        self.notice = cleanup_error.or(Some(if batch.ids.is_empty() {
            "Содержимое папок сохранено"
        } else if !batch.ink_ids.is_empty() || batch.folders.as_ref().is_some_and(|p| !p.is_empty())
        {
            "Выбранные элементы удалены"
        } else {
            REMOVED
        }));
        self.library.toast = None;
        // Forgetting a device key finishes asynchronously. A hidden or minimized
        // window may never render the next frame, so stage the new layout now.
        self.sync_autosave(w, cx);
        cx.notify();
    }

    pub(super) fn map_history(&mut self, redo: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.finish_board();
        if !redo
            && !self.board.can_undo()
            && let Some(undo) = self.library.import_undo.clone()
        {
            // A receipt still exists after an editor save. Ctrl+Z should
            // explain why the import is protected, not report empty history.
            if self.can_undo_import() {
                self.switch_to(session::Target::UndoImport(undo), cx);
            } else {
                self.notice = Some(if undo.pasted_into().is_some() {
                    "После вставки данные изменились. Копии сохранены"
                } else {
                    STALE_IMPORT
                });
                self.library.toast = None;
                cx.notify();
            }
            return;
        }
        if redo && self.board.history_deleted_ids(true).is_some() {
            self.ask_delete_notes(true, w, cx);
            return;
        }
        let restoring = !redo && self.board.history_deleted_ids(false).is_some();
        let grouped = self.board.history_batch(redo).is_some();
        let arranged = self.board.history_arrangement(redo);
        let maps = &mut self.maps[FOLDERS..];
        let result = if let Some(store) = &mut self.io.store {
            self.board.history_with_store(maps, redo, store)
        } else {
            self.board.history(maps, redo)
        };
        if result.is_ok() {
            self.explorer.selection = Default::default();
        }
        self.result(result, w, false);
        if result.is_err() && self.board.undo_conflict().is_some() {
            self.notice = Some(STALE_UNDO);
        }
        if arranged && result.is_ok() {
            self.fit_arrangement(w);
        }
        if result.is_ok() && grouped {
            self.after_membership_change();
            if !redo && let Some((ids, pages, _)) = self.board.history_batch(true) {
                let (ids, pages) = (ids.to_vec(), pages.to_vec());
                self.restore_batch_selection(&ids, &pages);
            }
        }
        if result.is_ok() && restoring {
            if let (Some(store), Some(ids)) = (&self.io.store, self.board.history_deleted_ids(true))
            {
                restore_sources(&mut self.reader, store, ids);
            }
            if !grouped {
                self.after_membership_change();
            }
            self.notice = Some("Заметки и связи восстановлены");
            self.sync_autosave(w, cx);
        }
    }

    pub(super) fn after_membership_change(&mut self) {
        // These caches refer to indices in the old scene.
        // result() already rebuilt the trail from the new folder hierarchy.
        self.links_panel = false;
        self.grid_hover = None;
        self.tasks = Default::default();
        self.search = Default::default();
        self.search_return = Default::default();
        self.explorer.focused_tab = None;
        self.explorer.transfer = Default::default();
        self.last_frame = None;
    }
}

fn restore_sources(reader: &mut document_view::Reader, store: &Store, ids: &[String]) {
    for id in ids {
        if let Some(source) = store.public_note(id).and_then(Source::from_record) {
            reader.sources.insert(id.clone(), source);
        }
    }
}
