//! Direct map connections use stable note ids, never display labels or tag edges.
use super::*;

pub(super) struct Connect {
    pub source: Option<String>,
}

impl MapView {
    pub(super) fn can_connect(&self) -> bool {
        self.library.profile.is_some()
            && self.io.store.is_some()
            && self.idx >= FOLDERS
            && self.archive.version.is_none()
            && !self.shielded()
            && !self.io.blocked()
    }

    pub(super) fn begin_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.connect.take().is_some() || !self.can_connect() || self.preview.is_some() {
            return;
        }
        self.finish_board();
        self.drawing.close();
        self.hand = false;
        self.selected_grid = None;
        let s = self.scene();
        if self.maps[FOLDERS..]
            .iter()
            .map(|m| m.scene.nodes.len())
            .sum::<usize>()
            < 2
        {
            self.notice = Some("Для связи нужны две заметки");
            return;
        }
        let source = (s.count() == 1)
            .then(|| s.nodes.iter().find(|n| n.selected).map(|n| n.id.clone()))
            .flatten();
        if let Some(from) = source.as_ref()
            && (self.listing() || s.nodes.len() < 2)
        {
            self.link_picker(from.clone(), w, cx);
            return;
        }
        if s.nodes.is_empty() {
            self.notice = Some("Выберите заметку в дереве и нажмите на значок связи");
            return;
        }
        self.connect = Some(Connect { source });
    }

    pub(super) fn connect_at(
        &mut self,
        index: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut pending) = self.connect.take() else {
            return;
        };
        if !self.can_connect() {
            return;
        }
        let Some((index, id)) =
            index.and_then(|i| self.scene().nodes.get(i).map(|n| (i, n.id.clone())))
        else {
            cx.notify();
            return;
        };
        if let Some(from) = pending.source.as_ref() {
            if from == &id {
                self.notice = Some("Выберите другую заметку");
                self.connect = Some(pending);
            } else {
                self.change_connection(from, &id, true, w, cx);
            }
        } else {
            self.scene_mut().select_all(false);
            self.maps[self.idx].selected_ink.clear();
            self.scene_mut().nodes[index].selected = true;
            if self.scene().nodes.len() == 1 {
                self.link_picker(id, w, cx)
            } else {
                pending.source = Some(id);
                self.connect = Some(pending);
            }
        }
        cx.notify();
    }

    pub(super) fn change_connection(
        &mut self,
        from: &str,
        to: &str,
        add: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_connect() || session::pending(cx) || self.access.menu {
            return;
        }
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        if from == to {
            return;
        }
        if store.public_links(from).any(|s| s == to) == add {
            if add {
                self.notice = Some("Эти заметки уже связаны");
                cx.notify();
            }
            return;
        }
        if let Some(ed) = self
            .editors
            .current
            .clone()
            .filter(|e| e.read(cx).id == from && self.preview_id() == Some(from))
        {
            ed.update(cx, |v, cx| {
                v.finish_inline(cx);
                v.resume(w, cx);
                v.doc.note_link(to.to_owned(), add);
                v.changed(cx);
            });
            return;
        }
        if add && store.public_links(to).any(|s| s == from) {
            self.notice = Some("Эти заметки уже связаны");
        } else if let Some(page) = self.maps[FOLDERS..]
            .iter()
            .position(|m| m.scene.nodes.iter().any(|n| n.id == from))
        {
            self.finish_board();
            match self.apply_connection(from, to, add, cx) {
                Ok(true) => {
                    self.board.record_link(from, to, page, add);
                    for cached in &self.editors.recent {
                        if cached.read(cx).id == from {
                            cached.update(cx, |v, _| v.doc.forget_link(to));
                        }
                    }
                    self.notice = Some(if add {
                        "Связь добавлена"
                    } else {
                        "Связь удалена"
                    });
                }
                Ok(false) => {}
                Err(msg) => self.notice = Some(msg),
            }
        }
        cx.notify();
    }

    pub(super) fn record_link(
        &mut self,
        editor: Entity<editor::Editor>,
        change: &editor::LinkEdit,
        cx: &mut Context<Self>,
    ) {
        if self.editors.current.as_ref() != Some(&editor) || self.shielded() {
            return;
        }
        let from = editor.read(cx).id.clone();
        if self.preview_id() != Some(from.as_str()) {
            return;
        }
        self.notice = match self.apply_connection(&from, &change.0, change.1, cx) {
            Ok(true) => {
                self.board.forget_link(&from, &change.0);
                None
            }
            Ok(false) => None,
            Err(msg) => Some(msg),
        };
        cx.notify()
    }

    fn apply_connection(
        &mut self,
        from: &str,
        to: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Result<bool, &'static str> {
        let store = self.io.store.as_mut().ok_or("Пространство закрыто")?;
        // Stage just this edit, as a validation error must not leave the next
        // autosave carrying a connection that was rejected by the projection.
        let mut next = store.clone();
        if !next.set_link(from, to, enabled)? {
            return Ok(false);
        }
        next.refresh_connections(&mut self.board, &mut self.maps[FOLDERS..])?;
        *store = next;
        self.schedule_save(cx);
        Ok(true)
    }
}
