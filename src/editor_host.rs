//! Bridge between the selected note, the native editor and the autosave queue.
use super::*;
use crate::{editor::Editor, language_ui::grouped_count};

mod drawing;
mod header;

// Match Go frontend/editor.js indicators(): one group of non-whitespace
// characters is one word. JS includes the BOM, unlike Rust's is_whitespace,
// and treats U+0085 as part of the word.
fn words(plain: &str) -> usize {
    plain
        .split(|ch: char| ch == '\u{feff}' || ch != '\u{85}' && ch.is_whitespace())
        .filter(|s| !s.is_empty())
        .count()
}

impl Editor {
    fn header_tasks(&self, width: f32) -> [usize; 3] {
        if width > 820. {
            self.task_counts()
        } else {
            [0; 3]
        }
    }

    // Successful edits already produce the searchable text, including media
    // and excluding credentials. Reuse it instead of rebuilding a second copy.
    fn remember_words(&self, note: &serde_json::Value) {
        if self
            .words
            .get()
            .is_none_or(|(revision, _)| revision != self.doc.revision())
            && let Some(text) = note["plain"].as_str()
        {
            self.words.set(Some((self.doc.revision(), words(text))));
        }
    }

    pub(crate) fn word_count(&self) -> usize {
        let version = self.doc.revision();
        if let Some((revision, count)) = self.words.get()
            && revision == version
        {
            return count;
        }
        // Opening an older note may give us no plain text, or a stale projection.
        let count = words(&videron_map::storage::editor_plain(&self.doc.body));
        self.words.set(Some((version, count)));
        count
    }

    pub(crate) fn word_label(&self, locale: &str) -> SharedString {
        match self.word_count() {
            1 => crate::tr("1 сл."),
            count => {
                crate::tr_format("{count} сл.", &[("count", &grouped_count(count, locale))]).into()
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Editors {
    pub current: Option<Entity<Editor>>,
    // The projected drawing belongs to this visit, never to the saved document.
    drawing: Option<drawing::View>,
    // Track identity only, never retain a closed or locked document.
    pub(super) click_origin: Option<EntityId>,
    pub(super) refresh_demo: bool,
    details_open: Option<bool>,
    // Keep carets, scroll offsets and undo while visiting other public notes.
    // Never retain an unlocked private view after closing it or changing files.
    pub(super) recent: Vec<Entity<Editor>>,
}

impl MapView {
    // Closing a document or switching tabs hides the current panel without
    // changing the user's preference. The toggle, close button and Esc save it.
    fn set_details(&mut self, open: bool) {
        self.links_panel = open;
        if !open {
            self.location = None;
        }
        if self.editors.current.is_none() || self.editors.details_open == Some(open) {
            return;
        }
        self.editors.details_open = Some(open);
        if let Some(profile) = &self.library.profile
            && let Err(error) = profile.save_note_details(open)
        {
            self.notice = Some(error);
        }
    }

    pub(super) fn close_details(&mut self) {
        self.set_details(false);
    }

    pub(super) fn observe_editor(e: &Entity<Editor>, w: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe(e, Self::record_edit).detach();
        cx.subscribe_in(e, w, |v, sender, _: &editor::StartEntry, w, cx| {
            if v.editors.current.as_ref() == Some(sender) && sender.read(cx).is_quick() {
                let id = sender.read(cx).id.clone();
                v.start_quick(id, w, cx);
            }
        })
        .detach();
        cx.subscribe_in(e, w, |v, sender, _: &editor::ProtectCredentials, w, cx| {
            if v.editors.current.as_ref() == Some(sender) && !sender.read(cx).private {
                v.ask_credentials(sender.read(cx).doc.caret, w, cx);
            }
        })
        .detach();
        cx.subscribe_in(e, w, Self::undo_block_move).detach();
        cx.subscribe_in(e, w, |v, sender, event: &editor_location::Replay, w, cx| {
            if v.editors.current.as_ref() == Some(sender) {
                v.replay_location(event.0, Some(event.1), w, cx);
            }
        })
        .detach();
        cx.subscribe(e, |_, _, _: &editor::DrawingMode, cx| cx.notify())
            .detach();
        cx.subscribe(e, Self::record_link).detach();
        cx.subscribe_in(e, w, |v, sender, event: &editor::OpenTag, w, cx| {
            if v.editors.current.as_ref() == Some(sender) {
                v.open_tag(event.0.clone(), Some(event.1), w, cx);
            }
        })
        .detach();
    }

    pub(super) fn cache_editor(&mut self, old: Entity<Editor>, cx: &App) {
        debug_assert!(!old.read(cx).private);
        self.editors.recent.push(old);
        if self.editors.recent.len() > 12 {
            let evicted = self.editors.recent.remove(0);
            if let Some(store) = &self.io.store {
                self.undo_sessions.park(evicted.read(cx), store, None, cx);
            }
        }
    }

    // Resolve against the live map, including a note already open in a tab.
    pub(super) fn open_target(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Editor>> {
        if self.shielded() || self.io.blocked() || self.access.menu || session::pending(cx) {
            return None;
        }
        let (page, index) = self.maps[FOLDERS..]
            .iter()
            .enumerate()
            .find_map(|(page, map)| {
                map.scene
                    .nodes
                    .iter()
                    .position(|n| n.id == id)
                    .map(|i| (page, i))
            })?;
        self.act(Action::Browse(Browse::Note(page, index)), w, cx);
        self.sync_editor(w, if self.dark(w) { DARK } else { LIGHT }, cx);
        self.editors.current.clone().filter(|e| e.read(cx).id == id)
    }
    pub(super) fn open_task_note(
        &mut self,
        id: &str,
        block: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ed) = self.open_target(id, w, cx)
            && let Some(row) = block
        {
            ed.update(cx, |v, cx| v.jump_to_block(row, w, cx));
        }
    }
    pub(super) fn open_tag_note(
        &mut self,
        id: &str,
        tag: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ed) = self.open_target(id, w, cx) {
            ed.update(cx, |v, cx| v.jump_to_tag(tag, w, cx));
        }
    }
    // Blur is deferred by GPUI. Finish the cell against the current note
    // before navigation changes its id, a store snapshot or a private key.
    pub(super) fn commit_data_cell(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.editors.current.clone() else {
            return;
        };
        let Some(data) = editor.read(cx).data.clone() else {
            return;
        };
        if self.preview_id() != Some(&editor.read(cx).id) || self.shielded() {
            return;
        }
        data.update(cx, |pane, cx| pane.save_cell(cx));
        if data.read(cx).has_pending() {
            self.record_edit(editor, &editor::Changed, cx);
        }
    }

    fn record_edit(&mut self, editor: Entity<Editor>, _: &editor::Changed, cx: &mut Context<Self>) {
        if let Err(message) = self.persist_editor(&editor, None, cx) {
            self.notice = Some(message);
            cx.notify();
        }
    }

    pub(super) fn persist_editor(
        &mut self,
        editor: &Entity<Editor>,
        entry: Option<serde_json::Value>,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let unavailable = "Заметка недоступна";
        if self.editors.current.as_ref() != Some(editor) || self.shielded() {
            return Err(unavailable);
        }
        let ed = editor.read(cx);
        if self.preview_id() != Some(ed.id.as_str()) {
            return Err(unavailable);
        }
        let store = self.io.store.as_mut().ok_or(unavailable)?;
        let tags = store.public_tags(&ed.id);
        if let Some(data) = ed.data.clone() {
            let pane = data.read(cx);
            let private = if ed.private {
                Some(
                    self.io
                        .private
                        .as_mut()
                        .filter(|n| n.id() == ed.id)
                        .ok_or(unavailable)?,
                )
            } else {
                None
            };
            let proposed = pane
                .proposed_title
                .as_ref()
                .filter(|(expected, _)| &ed.name == expected && !ed.title.read(cx).composing())
                .map(|(_, value)| value.clone());
            if let Err(e) = store.edit_data_with_header(
                &ed.id,
                private,
                proposed.as_deref().unwrap_or(&ed.name),
                &pane.language,
                pane.buffer.text(),
                pane.grid.header,
            ) {
                data.update(cx, |v, cx| v.rejected(e, cx));
                return Err(e);
            }
            data.update(cx, |v, _| v.accepted(proposed.is_some()));
            if let Some(name) = proposed {
                editor.update(cx, |v, cx| {
                    v.title
                        .update(cx, |field, cx| field.set_import_title(&name, cx));
                    v.name = name;
                    cx.notify();
                });
            }
        } else {
            let mut write = |id: &str, title: &str, private: bool, body: &[serde_json::Value]| {
                if private {
                    let note = self
                        .io
                        .private
                        .as_mut()
                        .filter(|n| n.id() == id)
                        .ok_or(unavailable)?;
                    store.edit_private_note(note, title, body)
                } else {
                    store.edit_note(id, title, body)
                }
            };
            if let Some(block) = entry {
                let (id, name, private) = (ed.id.clone(), ed.name.clone(), ed.private);
                editor.update(cx, |ed, cx| {
                    ed.submit_entry(block, |body| write(&id, &name, private, body), cx)
                })?;
            } else {
                write(&ed.id, &ed.name, ed.private, ed.body_for_save())?;
            }
        }
        let ed = editor.read(cx);
        ed.widgets.sketch_unwritten.set(false);
        self.notice = None;
        if !ed.private && tags != store.public_tags(&ed.id) {
            self.notice = store
                .refresh_connections(&mut self.board, &mut self.maps[FOLDERS..])
                .err();
        }
        let ordinary = ed.data.is_none() && !ed.is_canvas() && !ed.is_quick();
        if ordinary
            && ed.private
            && let Some(note) = self.io.private.as_ref().filter(|n| n.id() == ed.id)
            && let Some(record) = note.editor_note()
        {
            ed.remember_words(record);
        }
        if !ed.private
            && let Some(i) = self.preview
        {
            let n = &mut self.maps[self.idx].scene.nodes[i];
            if let Some(record) = store
                .editor_note(&ed.id)
                .or_else(|| store.data_note(&ed.id))
            {
                note_style::refresh_content(n, record);
                if ordinary {
                    ed.remember_words(record);
                }
            }
            let untitled;
            let name = if ed.name.trim().is_empty() {
                untitled = crate::tr("Без названия");
                untitled.as_ref()
            } else {
                ed.name.as_str()
            };
            if n.title != name {
                n.title = name.to_owned();
                self.explorer
                    .refresh_names(&self.maps[FOLDERS..], self.io.store.as_ref());
            }
        }
        if ed.is_quick() || ed.data.is_some() {
            self.explorer.tiles.invalidate();
            if !ed.private
                && self.reader.sources.contains_key(&ed.id)
                && let Some(src) = self
                    .io
                    .store
                    .as_ref()
                    .and_then(|s| s.public_note(&ed.id))
                    .and_then(videron_map::legacy_content::Source::from_record)
            {
                self.reader.sources.insert(ed.id.clone(), src);
            }
        }
        self.refresh_note_key();
        self.schedule_save(cx);
        cx.notify();
        Ok(())
    }

    // Replace a pristine sample with a fresh view, without emitting Changed
    // or recording a language switch as an undoable edit. The store check
    // excludes persisted and pending edits, the view check also protects
    // drafts which have not reached the store yet.
    fn refresh_demo_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = &self.editors.current else {
            return;
        };
        let ed = current.read(cx);
        if ed.private || self.preview_id() != Some(ed.id.as_str()) {
            return;
        }
        if ed.delay_sync(cx) {
            self.editors.refresh_demo = true;
            return;
        }
        let Some(store) = &self.io.store else { return };
        let locale = self.library.language.locale();
        let previous = if locale == "ru" { "en" } else { "ru" };
        let (Some(before), Some(next)) = (
            store.demo_content(&ed.id, previous),
            store.demo_content(&ed.id, locale),
        ) else {
            return;
        };
        if ed.name != before["title"].as_str().unwrap_or_default()
            || ed.title.read(cx).value() != ed.name
            || before["body"].as_array().map(Vec::as_slice) != Some(ed.body_for_save())
            || ed.widgets.sketch_unwritten.get()
            || ed.doc.can_undo(false)
            || ed.doc.can_undo(true)
        {
            return;
        }
        let title_focused = ed.title.read(cx).focus_handle(cx).is_focused(w);
        let (id, width, pal, chrome, focus) =
            (ed.id.clone(), ed.width, ed.pal, ed.chrome, ed.focus.clone());
        let localized = cx.new(|cx| {
            let mut view = Editor::new(id, next, false, width, pal, cx);
            view.attach_profile(self.library.profile.clone());
            view.chrome = chrome;
            view.focus = focus;
            view
        });
        Self::observe_editor(&localized, w, cx);
        if title_focused {
            localized
                .read(cx)
                .title
                .read(cx)
                .focus_handle(cx)
                .focus(w, cx);
        }
        self.editors.current = Some(localized);
    }

    pub(super) fn sync_editor(&mut self, w: &mut Window, pal: Palette, cx: &mut Context<Self>) {
        // Keep parked editors out of the open view until folder protection
        // has either committed or returned to the original store.
        if self.library.profile.is_none()
            || self.archive.version.is_some()
            || self.access.writing && self.library.protection.is_some()
        {
            return;
        }
        if self.editors.current.is_none() {
            self.editors.drawing = None;
        }
        if !self.links_panel {
            self.location = None;
        }
        if std::mem::take(&mut self.editors.refresh_demo) {
            self.refresh_demo_editor(w, cx);
        }
        let id = self.preview_id();
        let private = self.io.private.as_ref().is_some_and(|p| Some(p.id()) == id);
        if self.editors.current.as_ref().is_some_and(|e| {
            let e = e.read(cx);
            Some(e.id.as_str()) != id || e.private != private
        }) && let Some(old) = self.editors.current.take()
        {
            self.editors.drawing = None;
            self.links_panel = false;
            self.location = None;
            old.update(cx, |v, cx| v.deactivate(cx));
            if old.read(cx).private {
                if let Some(store) = &self.io.store {
                    self.undo_sessions
                        .park(old.read(cx), store, self.io.private.as_ref(), cx);
                }
            } else {
                self.cache_editor(old, cx);
            }
            if self.preview.is_none() && self.listing() && self.explorer.scope.global() {
                self.refresh_collection();
            }
            // The new note may already own a password prompt in this frame.
            if !self.io.blocked() {
                self.focus.focus(w, cx);
            }
        }
        let focus_title = std::mem::take(&mut self.access.focus_title);
        let Some(id) = self.preview_id() else { return };
        let width = viewport(w).x
            - if self.focus_mode.active {
                0.
            } else {
                self.sidebar(w)
            };
        let dark = self.dark(w);
        let opening = self.editors.current.is_none();
        if opening {
            let Some(store) = self.io.store.as_ref() else {
                return;
            };
            let unlocked = self.io.private.as_ref().filter(|n| n.id() == id);
            let Some(note) = (if let Some(n) = unlocked {
                n.editor_note().or_else(|| n.data_note())
            } else {
                store.editor_note(id).or_else(|| store.data_note(id))
            }) else {
                return;
            };
            // Only untouched, public demo documents have a translation.
            let note = if unlocked.is_some() {
                note
            } else {
                store
                    .demo_content(id, self.library.language.locale())
                    .unwrap_or(note)
            };
            let scene = if private {
                None
            } else {
                tile_preview::legacy_scene(note)
            };
            let id = id.to_owned();
            let cached = self.editors.recent.iter().position(|e| e.read(cx).id == id);
            let cached = cached.map(|i| self.editors.recent.remove(i));
            let reuse = cached.as_ref().filter(|e| {
                let v = e.read(cx);
                !private
                    && v.name == note["title"].as_str().unwrap_or_default()
                    && if let Some(data) = &v.data {
                        data.read(cx).matches(note)
                    } else if note["type"] == "data" {
                        false
                    } else if v.is_canvas() {
                        note["type"] == "canvas" && v.doc.body[0]["board"] == note["board"]
                    } else if v.is_quick() {
                        note["type"] == "quick"
                            && (note["body"].as_array().is_some_and(|b| {
                                b.as_slice() == v.body_for_save()
                                    && (!b.is_empty()
                                        || note["plain"].as_str().is_none_or(str::is_empty))
                            }) || videron_map::storage::quick_editor_body(note)
                                == v.body_for_save())
                    } else {
                        note["type"] != "canvas"
                            && note["type"] != "quick"
                            && note["body"]
                                .as_array()
                                .is_some_and(|body| body == &v.doc.body)
                    }
            });
            let mut complete = true;
            let ed = reuse.cloned().unwrap_or_else(|| {
                if let Some(stale) = &cached {
                    self.undo_sessions.park(stale.read(cx), store, None, cx);
                }
                let saved = self
                    .undo_sessions
                    .take(store, &id, unlocked, note["type"] == "canvas");
                let e = cx.new(|cx| {
                    let mut view = Editor::new(id, note, private, width, pal, cx);
                    if let Some(saved) = saved {
                        complete = editor_sessions::resume(&mut view, saved, store, cx);
                    }
                    view
                });
                Self::observe_editor(&e, w, cx);
                e
            });
            ed.update(cx, |v, _| v.attach_profile(self.library.profile.clone()));
            self.editors.drawing = scene.map(|scene| drawing::View::new(scene, &ed, cx));
            self.editors.current = Some(ed);
            if !self.focus_mode.active {
                let profile = self.library.profile.as_ref();
                self.links_panel = *self
                    .editors
                    .details_open
                    .get_or_insert_with(|| profile.is_some_and(|p| p.note_details_open()));
            }
            self.tools = None;
            self.notice =
                (!complete).then_some("Заметка изменилась. Часть действий уже нельзя отменить");
        }
        let chrome = self.focus_chrome(w, cx);
        let ed = self.editors.current.as_ref().unwrap();
        // Never show a stale projection after editing the original source.
        if self
            .editors
            .drawing
            .as_ref()
            .is_some_and(|view| !view.current(ed, cx))
        {
            self.editors.drawing = None;
        }
        let viewing_drawing = self
            .editors
            .drawing
            .as_ref()
            .is_some_and(|view| !view.source);
        let blocked = self.quick.showing()
            || self.note_style.is_some()
            || self.access.menu
            || self.io.blocked()
            || self.search.open
            || self.tasks.open
            || self.archive.open
            || self.explorer.picker.is_some()
            || self.explorer.tree_cursor.is_some()
            || self.tab_focus.is_focused(w);
        let placement_heads = [false, true].map(|redo| {
            self.board
                .history_placement(redo)
                .and_then(|(id, token)| (self.preview_id() == Some(id)).then_some(token))
        });
        ed.update(cx, |v, cx| {
            if let Some(data) = &v.data {
                data.update(cx, |v, cx| v.sync_placements(placement_heads, cx));
            } else if v.doc.placements.sync(placement_heads) {
                cx.notify();
            }
            // The title lays itself out inside the remaining header space.
            v.title.update(cx, |f, cx| f.resize(width, dark, cx));
            if v.is_quick() {
                let pending = if v.private {
                    self.quick.private_draft(&v.id)
                } else {
                    self.quick.has_draft(&v.id)
                };
                if pending != v.quick_draft {
                    v.quick_draft = pending;
                    cx.notify();
                }
            }
            let chrome = if opening && focus_title && !blocked && self.focus_mode.active {
                focus_mode::Chrome::Floating(self.tab_height() + 58.)
            } else {
                chrome
            };
            if v.pal.bg != pal.bg || v.width != width || v.chrome != chrome {
                if v.chrome.active() != chrome.active() && v.data.is_none() {
                    v.remember_scroll();
                }
                v.chrome = chrome;
                v.pal = pal;
                v.width = width;
                cx.notify();
            }
            if !blocked && opening && focus_title {
                v.title.update(cx, |title, cx| title.resume_title(w, cx));
            } else if !blocked && !viewing_drawing && (opening || self.focus.is_focused(w)) {
                v.resume(w, cx);
            }
        });
    }

    fn back_to_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editors.current {
            editor.update(cx, |v, cx| v.back_to_note(w, cx));
        }
    }

    pub(super) fn editor_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editors.current.clone() else {
            return;
        };
        let cmd = crate::shortcuts::command(k);
        let key = crate::shortcuts::key(k);
        if self
            .editors
            .drawing
            .as_ref()
            .is_some_and(|view| !view.source)
        {
            if crate::shortcuts::find_mode(k).is_some() {
                self.toggle_drawing_source(w, cx);
            } else if self.focus.is_focused(w) && self.drawing_key(key, cmd, cx) {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
        }
        match key {
            "escape" if self.idea.dismiss_picker() => cx.notify(),
            "escape" if self.links_panel => {
                self.close_details();
                cx.notify();
            }
            "escape" if self.focus_mode.active => self.toggle_focus_mode(w, cx),
            "escape" if ed.read(cx).expanded_board().is_some() => self.back_to_note(w, cx),
            "escape" => self.act(Action::Close, w, cx),
            "s" if cmd => self.act(Action::SaveFile, w, cx),
            _ if crate::shortcuts::find_mode(k).is_some()
                && ed.read(cx).title.read(cx).focus_handle(cx).is_focused(w) =>
            {
                let replace = crate::shortcuts::find_mode(k) == Some(true);
                if let Some(data) = ed.read(cx).data.clone() {
                    data.update(cx, |v, cx| v.find(replace, w, cx));
                    w.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                let board = ed.read(cx).expanded_board().unwrap_or_else(|| ed.clone());
                board.update(cx, |v, cx| {
                    if v.is_canvas() {
                        v.open_canvas_find(replace, w, cx);
                    } else {
                        v.focus_find(replace, w, cx);
                    }
                });
            }
            "enter" | "down" | "tab"
                if ed.read(cx).title.read(cx).focus_handle(cx).is_focused(w) =>
            {
                // Let the IME handle its confirmation. Consuming Enter here can
                // prevent the platform from committing the preedit text.
                if ed.read(cx).title.read(cx).composing() {
                    return;
                }
                ed.update(cx, |v, cx| {
                    if key == "tab"
                        && !v.chrome.active()
                        && !v.is_canvas()
                        && v.data.is_none()
                        && !v.is_quick()
                        && v.expanded_board().is_none()
                    {
                        if k.modifiers.shift {
                            v.focus_body(true, w, cx);
                        } else {
                            v.focus_toolbar(false, w, cx);
                        }
                    } else {
                        v.doc.select(Default::default(), Default::default());
                        v.resume(w, cx);
                    }
                });
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::{grouped_count, words};

    use serde_json::json;

    #[test]
    fn counts_match_the_javascript_editor_including_code_and_hidden_logins() {
        let note = vec![
            json!({"type":"paragraph","runs":[{"text":"Сло"},{"bold":true,"text":"во\u{a0}✨"}]}),
            json!({"type":"code","text":"x = 21\n"}),
            json!({"type":"credentials","entries":[{"login":"hidden","password":"one two"}]}),
            json!({"type":"drawing","board":{"elements":[{"type":"text","text":"На плане"}]}}),
        ];
        assert_eq!(words(&videron_map::storage::editor_plain(&note)), 7);
        assert_eq!(words(" \t\r\n\u{feff} "), 0);
        assert_eq!(words("один-два  !\t🙂\u{85}🎈\u{feff}x"), 4);
    }

    #[test]
    fn word_count_grouping_respects_the_interface_language() {
        assert_eq!(grouped_count(0, "ru"), "0");
        assert_eq!(grouped_count(345, "en"), "345");
        assert_eq!(grouped_count(1035, "ru"), "1\u{a0}035");
        assert_eq!(grouped_count(2_345_678, "ru-RU"), "2\u{a0}345\u{a0}678");
        assert_eq!(grouped_count(2_345_678, "en"), "2,345,678");
    }
}
