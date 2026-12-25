//! Session undo and reading positions live outside the GPUI editor cache. A project can be
//! unloaded without retaining its window, password, editor or unlock lease.
use super::*;
use crate::{
    editor::{Editor, ReadingPosition},
    editor_doc::Doc,
    ink_text::TitleHistory,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use videron_map::storage::{PrivateNote, Store, UndoBuffer, UndoSpace};

type SavedEditor = (
    Option<Doc>,
    Option<TitleHistory>,
    Option<ReadingPosition>,
    Option<crate::data_editor::Saved>,
);

#[derive(Default)]
pub(super) struct Sessions(HashMap<UndoSpace, HashMap<String, UndoBuffer>>);

impl Sessions {
    pub(super) fn forget_file(&mut self, path: &Path) {
        self.0.retain(|space, _| !space.for_file(path));
    }
    pub(super) fn protect_folder(&mut self, old: &Store, protected: &Store) {
        let saved = old.undo_space().and_then(|space| self.0.remove(&space));
        // The destination has the same path. Retire the old generations
        // before publishing any buffers under the new lineage.
        self.forget_file(old.path());
        let (Some(saved), Some(space)) = (saved, protected.undo_space()) else {
            return;
        };
        for (id, buffer) in saved {
            if let Some(buffer) = protected.protect_undo(old, buffer) {
                self.0.entry(space.clone()).or_default().insert(id, buffer);
            }
        }
    }
    pub(super) fn forget_project(&mut self, store: &Store, id: &str) {
        if let Some(other) = store.undo_space() {
            self.0
                .retain(|space, _| !space.same_library_space(&other, id));
        }
    }
    pub(super) fn reconcile(&mut self, store: &Store) {
        let Some(space) = store.undo_space() else {
            return;
        };
        // Drop disconnected/replaced workspaces and changed protection modes
        // before any editor can consume a stale checkpoint.
        self.0.retain(|key, notes| {
            if *key == space {
                notes.retain(|id, buffer| buffer.matches(store, id));
            } else if key.for_file(store.path()) && !store.library() {
                return false;
            }
            !notes.is_empty()
        });
    }

    pub(super) fn park(
        &mut self,
        ed: &Editor,
        store: &Store,
        private: Option<&PrivateNote>,
        cx: &App,
    ) {
        let title = ed.title.read(cx).title_history();
        let body = (ed.doc.can_undo(false) || ed.doc.can_undo(true)).then_some(&ed.doc);
        let position = if ed.data.is_none() {
            ed.reading_position()
        } else {
            None
        };
        let data = ed.data.as_ref().map(|d| d.read(cx).snapshot());
        if body.is_none() && title.is_none() && position.is_none() && data.is_none() {
            return;
        }
        let Some(space) = store.undo_space() else {
            return;
        };
        let private = private.filter(|p| ed.private && p.id() == ed.id);
        if ed.private != private.is_some() {
            return;
        }
        let notes = self.0.entry(space).or_default();
        if let Some(buffer) = store.pack_undo(
            &ed.id,
            private,
            ed.is_canvas(),
            &(body, title, position, data),
        ) {
            notes.insert(ed.id.clone(), buffer);
        } else {
            notes.remove(&ed.id);
        }
    }

    /// Take ownership once, after successful authentication. A new editor
    /// starts from the live note even if its old history cannot be restored.
    pub(super) fn take(
        &mut self,
        store: &Store,
        id: &str,
        private: Option<&PrivateNote>,
        canvas: bool,
    ) -> Option<SavedEditor> {
        let buffer = self.0.get_mut(&store.undo_space()?)?.remove(id)?;
        store.unpack_undo(id, private, canvas, buffer)
    }
}

impl MapView {
    // Deactivate before serializing: an expanded table or drawing may still
    // have a final inverse edit to contribute to its parent document.
    fn park_current(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.editors.current.take() {
            editor.update(cx, |v, cx| v.deactivate(cx));
            if let Some(store) = &self.io.store {
                self.undo_sessions
                    .park(editor.read(cx), store, self.io.private.as_ref(), cx);
            }
            self.links_panel = false;
        }
    }
    pub(super) fn park_private(&mut self, cx: &mut Context<Self>) {
        self.suspend_private_capture(cx);
        if self
            .editors
            .current
            .as_ref()
            .is_some_and(|e| e.read(cx).private)
        {
            self.park_current(cx);
        }
    }
    pub(super) fn park_editors(&mut self, cx: &mut Context<Self>) {
        self.park_current(cx);
        if let Some(store) = &self.io.store {
            for e in self.editors.recent.drain(..) {
                self.undo_sessions.park(e.read(cx), store, None, cx);
            }
        }
    }
}

pub(super) fn resume(
    ed: &mut Editor,
    saved: SavedEditor,
    store: &Store,
    cx: &mut Context<Editor>,
) -> bool {
    let (body, title, position, data) = saved;
    if let Some(pane) = &ed.data
        && let Some(data) = data
        && !pane.update(cx, |v, _| v.restore(data))
    {
        return false;
    }
    if let Some(title) = title {
        ed.title.update(cx, |field, _| field.restore_title(title));
    }
    let complete = body.is_none_or(|body| {
        let links: HashSet<_> = store.public_links(&ed.id).collect();
        ed.doc.resume_history(body, |to| {
            (store.public_note(to).is_some() || store.protected(to)).then(|| links.contains(to))
        })
    });
    if let Some(position) = position {
        ed.restore_reading_position(position);
    }
    complete
}
