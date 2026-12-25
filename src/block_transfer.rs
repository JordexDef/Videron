//! One publication and one autosave for a pair of notes. The inactive editor
//! may have been evicted or parked while another project was open.
use super::*;
use crate::{
    editor::{Editor, PairUndo},
    editor_doc::Doc,
};
use serde_json::Value;
use videron_map::storage::Store;

const STALE: &str = "Содержимое другой заметки изменилось. Обе заметки оставлены без изменений";
type Result<T = ()> = std::result::Result<T, &'static str>;

fn matches_record(view: &Editor, store: &Store) -> bool {
    let Some(note) = store.editor_note(&view.id) else {
        return false;
    };
    if !view.ordinary_tab()
        || note["type"] == "canvas"
        || note["type"] == "quick"
        || view.name != note["title"].as_str().unwrap_or_default()
    {
        return false;
    }
    match note["body"].as_array() {
        Some(body) if !body.is_empty() => body == &view.doc.body,
        _ => view.doc.body == Doc::new(Editor::ordinary_body(note)).body,
    }
}

enum Operation {
    Move {
        row: usize,
        at: usize,
        revision: u64,
    },
    Undo(bool),
}

impl MapView {
    pub(super) fn undo_block_move(
        &mut self,
        current: &Entity<Editor>,
        event: &PairUndo,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editors.current.as_ref() != Some(current) {
            return;
        }
        let Some(peer) = current.read(cx).doc.paired_peer(event.0).map(str::to_owned) else {
            return;
        };
        self.change_pair(&peer, Operation::Undo(event.0), w, cx);
    }

    pub(super) fn move_from_tab(
        &mut self,
        source: &str,
        row: usize,
        revision: u64,
        at: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_pair(source, Operation::Move { row, at, revision }, w, cx);
    }

    fn change_pair(
        &mut self,
        peer: &str,
        operation: Operation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.access.menu
            || self.archive.version.is_some()
        {
            return;
        }
        let Some(current) = self.editors.current.clone() else {
            return;
        };
        if self.preview_id() != Some(current.read(cx).id.as_str()) || current.read(cx).id == peer {
            return;
        }
        let result = self.apply_pair(current, peer, operation, w, cx);
        self.notice = result.err();
        if self.notice.is_none() {
            self.tasks = Default::default();
            self.search = Default::default();
            self.search_return = Default::default();
            self.schedule_save(cx);
        }
        cx.notify();
    }

    fn apply_pair(
        &mut self,
        current: Entity<Editor>,
        peer: &str,
        operation: Operation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result {
        let store = self.io.store.as_ref().ok_or(STALE)?;
        if !matches_record(current.read(cx), store) {
            return Err(STALE);
        }
        let other_note = store
            .editor_note(peer)
            .filter(|n| n["type"] != "canvas" && n["type"] != "quick")
            .ok_or(STALE)?;
        let cached = self
            .editors
            .recent
            .iter()
            .find(|ed| ed.read(cx).id == peer)
            .cloned();
        let temporary = cached.is_none();
        let other = if let Some(ed) = cached {
            if !matches_record(ed.read(cx), store) {
                return Err(STALE);
            }
            ed
        } else {
            if matches!(operation, Operation::Move { .. }) {
                return Err(STALE);
            }
            let saved = self
                .undo_sessions
                .take(store, peer, None, false)
                .ok_or(STALE)?;
            let active = current.read(cx);
            let (width, pal) = (active.width, active.pal);
            cx.new(|cx| {
                let mut ed = Editor::new(peer.to_owned(), other_note, false, width, pal, cx);
                editor_sessions::resume(&mut ed, saved, store, cx);
                ed
            })
        };
        let mut next = store.clone();
        let result: Result = current.update(cx, |front, cx| {
            other.update(cx, |back, cx| {
                let mut publish = |a: &[Value], b: &[Value]| {
                    let before = (next.public_tags(&front.id), next.public_tags(peer));
                    next.edit_note(&front.id, &front.name, a)?;
                    next.edit_note(peer, &back.name, b)?;
                    if before != (next.public_tags(&front.id), next.public_tags(peer)) {
                        next.refresh_connections(&mut self.board, &mut self.maps[FOLDERS..])?;
                    }
                    Ok(())
                };
                match operation {
                    Operation::Move { row, at, revision } => {
                        if back.doc.revision() != revision {
                            return Err(STALE);
                        }
                        back.doc.send_block(
                            peer,
                            row,
                            &mut front.doc,
                            &front.id,
                            at,
                            |src, dst| publish(dst, src),
                        )?;
                    }
                    Operation::Undo(redo) => {
                        front
                            .doc
                            .undo_pair(&front.id, &mut back.doc, peer, redo, publish)?
                    }
                }
                back.moved_block(false, cx);
                Ok(())
            })?;
            front.moved_block(true, cx);
            if let Operation::Move { at, .. } = operation {
                front.landed(at, cx);
            }
            Ok(())
        });
        if temporary {
            // Keep the unpacked peer for redo, with normal subscriptions so
            // that later edits still publish when its tab becomes active.
            Self::observe_editor(&other, w, cx);
            self.cache_editor(other, cx);
        }
        result?;
        let active = &current.read(cx).id;
        for node in self.maps[FOLDERS..]
            .iter_mut()
            .flat_map(|m| &mut m.scene.nodes)
        {
            if node.id == peer || &node.id == active {
                if let Some(record) = next.editor_note(&node.id) {
                    note_style::refresh_content(node, record);
                }
            }
        }
        self.io.store = Some(next);
        Ok(())
    }
}
