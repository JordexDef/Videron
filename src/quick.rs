//! Quick entries are independent of the full editor. Only an explicit submit
//! mutates the Store. Crash checkpoints stay in the local profile.
use super::*;
use ink_text::CaptionInput;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use videron_map::storage::{Store, UndoSpace};
use zeroize::Zeroizing;
mod dictation;
mod panel;
mod recovery;

struct Capture {
    id: String,
    page: usize,
    index: usize,
    input: Entity<CaptionInput>,
    saved: Zeroizing<String>,
    timer: bool,
    ready: bool,
    in_editor: bool,
    private: bool,
    speech: Option<dictation::Dictation>,
    speech_error: Option<&'static str>,
    discard_prompt: bool,
    error: Option<&'static str>,
    _watch: Subscription,
}

struct Draft {
    id: String,
    text: Zeroizing<String>,
}

#[derive(Default)]
pub(super) struct QuickCapture {
    active: Option<Capture>,
    recovery: recovery::Recovery,
    pending: Option<String>,
    menu: bool,
    confirm_exit: bool,
    return_focus: Option<FocusHandle>,
    has_notes: bool,
    scope: Option<UndoSpace>,
    encrypted: bool,
    drafts: Vec<Draft>,
    other: HashMap<UndoSpace, Vec<Draft>>,
}

impl QuickCapture {
    pub fn open(&self) -> bool {
        self.active.is_some()
    }
    pub fn showing(&self) -> bool {
        self.open() || self.menu || self.confirm_exit
    }
    pub fn has_notes(&self) -> bool {
        self.has_notes
    }
    pub fn has_draft(&self, id: &str) -> bool {
        self.drafts.iter().any(|d| d.id == id)
    }
    pub fn drafts_for_file(&self, path: &Path) -> bool {
        (!self.drafts.is_empty() && self.scope.as_ref().is_some_and(|s| s.for_file(path)))
            || self
                .other
                .iter()
                .any(|(s, drafts)| s.for_file(path) && !drafts.is_empty())
    }
    pub fn draft_count(&self) -> usize {
        self.drafts.len()
    }
    fn total(&self) -> usize {
        self.drafts.len() + self.other.values().map(Vec::len).sum::<usize>()
    }
    #[cfg(feature = "screenshots")]
    pub fn input(&self) -> Option<Entity<CaptionInput>> {
        self.active.as_ref().map(|a| a.input.clone())
    }

    pub fn start_on_map(&mut self, id: String) {
        self.pending = Some(id);
    }

    pub fn install(
        &mut self,
        store: &Store,
        maps: &[FolderMap],
        profile: Option<&videron_map::profile::Profile>,
    ) -> Result<(), &'static str> {
        let next = store.undo_space();
        if self.scope != next || next.is_none() || self.encrypted != store.encrypted() {
            if !self.encrypted
                && !self.drafts.is_empty()
                && let Some(key) = self.scope.take()
            {
                self.park_log(&key);
                self.other.insert(key, std::mem::take(&mut self.drafts));
            }
            self.drafts = next
                .as_ref()
                .and_then(|k| self.other.remove(k))
                .filter(|_| !store.encrypted())
                .unwrap_or_default();
        }
        self.scope = next;
        self.encrypted = store.encrypted();
        self.active = None;
        self.pending = None;
        self.menu = false;
        self.confirm_exit = false;
        self.drafts.retain(|d| store.can_add_quick_entry(&d.id));
        self.has_notes = maps.iter().any(|m| {
            m.scene
                .nodes
                .iter()
                .any(|n| store.can_add_quick_entry(&n.id))
        });
        self.restore_drafts(profile, store)
    }

    pub fn forget_file(&mut self, path: &Path) {
        self.forget_parked(|key| key.for_file(path));
    }
    pub fn unregister_file(&mut self, path: &Path) {
        self.forget_file(path);
        if self.scope.as_ref().is_some_and(|key| key.for_file(path)) {
            // Called before install() switches to the personal library. An
            // unregistered file must not be parked again by that switch.
            self.clear_unregistered_capture();
        }
    }
    pub fn forget_project(&mut self, store: &Store, id: &str) {
        if let Some(key) = store.undo_space() {
            self.forget_parked(|k| k.same_library_space(&key, id));
            if key.same_library_space(&key, id) {
                self.drafts.clear();
            }
        }
    }
    pub fn remove_deleted(&mut self, removed: &HashSet<&str>) -> Result<(), &'static str> {
        self.drafts.retain(|d| !removed.contains(d.id.as_str()));
        if self.drafts.is_empty() {
            self.menu = false;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|a| removed.contains(a.id.as_str()))
        {
            self.active = None;
        }
        self.forget_deleted(removed)
    }
    fn park(&mut self, cx: &App) {
        self.menu = false;
        if let Some(c) = self.active.take() {
            let text = c.input.read(cx).as_str();
            if !c.private && !text.trim().is_empty() {
                self.drafts.insert(
                    0,
                    Draft {
                        id: c.id,
                        text: Zeroizing::new(text.to_owned()),
                    },
                );
            }
        }
    }
}

impl MapView {
    fn quick_target(&self, id: &str) -> Option<(usize, usize)> {
        if !self.io.store.as_ref()?.can_add_quick_entry(id) {
            return None;
        }
        // The tab index only knows visited notes. Resolve a fresh capture on
        // the map, then verify its cached address instead of scanning per frame.
        if let Some(a) = self.quick.active.as_ref().filter(|a| a.id == id)
            && self.explorer.index.contains(a.page - FOLDERS)
            && self
                .maps
                .get(a.page)?
                .scene
                .nodes
                .get(a.index)
                .is_some_and(|n| n.id == id && !n.locked)
        {
            return Some((a.page, a.index));
        }
        let in_page = |page: usize| {
            if page < FOLDERS || !self.explorer.index.contains(page - FOLDERS) {
                return None;
            }
            self.maps
                .get(page)?
                .scene
                .nodes
                .iter()
                .position(|n| n.id == id && !n.locked)
                .map(|i| (page, i))
        };
        in_page(self.idx).or_else(|| {
            (FOLDERS..self.maps.len())
                .filter(|&p| p != self.idx)
                .find_map(in_page)
        })
    }

    pub(super) fn start_quick(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect() || session::pending(cx) {
            return;
        }
        let in_editor = self.preview_id() == Some(id.as_str())
            && self
                .editors
                .current
                .as_ref()
                .is_some_and(|ed| ed.read(cx).id == id && ed.read(cx).is_quick());
        let private = in_editor && self.io.private.as_ref().is_some_and(|n| n.id() == id);
        let (page, index) = if private {
            (self.idx, self.preview.unwrap())
        } else if let Some(target) = self.quick_target(&id) {
            target
        } else {
            return;
        };
        self.flush_quick_draft(cx);
        self.quick.park(cx);
        self.tools = None;
        self.connect = None;
        self.notice = None;
        self.hand = false;
        self.space = false;
        self.clear_hover(cx);
        self.explorer.reading.reset();
        let text = if private {
            match self.open_private_draft(&id) {
                Ok(text) => text,
                Err(message) => {
                    self.notice = Some(message);
                    cx.notify();
                    return;
                }
            }
        } else {
            self.quick
                .drafts
                .iter()
                .position(|d| d.id == id)
                .map(|at| std::mem::take(&mut *self.quick.drafts.remove(at).text))
                .unwrap_or_default()
        };
        let saved = Zeroizing::new(text.clone());
        let ready = !text.trim().is_empty();
        let dark = self.dark(w);
        let input = cx.new(|cx| {
            let mut field = CaptionInput::new(text, cx).placeholder("Что нужно записать?");
            field.dark = dark;
            field
        });
        let watch = cx.observe(&input, |v, field, cx| {
            if let Some(a) = v.quick.active.as_mut().filter(|a| a.input == field) {
                let ready = !field.read(cx).as_str().trim().is_empty();
                if a.ready != ready {
                    a.ready = ready;
                    cx.notify();
                }
                v.schedule_quick_draft(cx);
            }
        });
        input.read(cx).focus_handle(cx).focus(w, cx);
        self.quick.active = Some(Capture {
            id,
            page,
            index,
            input,
            saved,
            timer: false,
            ready,
            in_editor,
            private,
            speech: None,
            speech_error: None,
            discard_prompt: false,
            error: None,
            _watch: watch,
        });
        cx.notify();
    }

    pub(super) fn sync_quick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.quick.pending.take() {
            self.start_quick(id, w, cx);
        }
        if !self.quick.open() && !self.quick.menu {
            return;
        }
        if self.archive.open
            || self.archive.version.is_some()
            || self.io.blocked()
            || self.search.open
            || self.access.menu
            || self.tasks.open
        {
            self.flush_quick_draft(cx);
            self.quick.park(cx);
            return;
        }
        if let Some(a) = &self.quick.active {
            if a.in_editor
                && (self.preview_id() != Some(a.id.as_str())
                    || self.io.private.as_ref().is_some_and(|n| n.id() == a.id) != a.private)
            {
                self.flush_quick_draft(cx);
                self.quick.park(cx);
                return;
            }
            if !a.private && self.quick_target(&a.id).is_none() {
                self.quick.active = None;
                return;
            }
            let size = self.capture_rect(w).1;
            let dark = self.dark(w);
            let input = &a.input;
            let width = (size.x - 38.).max(20.);
            let height =
                (size.y - 76. - a.speech_space() - if a.private { 26. } else { 0. }).max(22.);
            if input.read(cx).needs_area(width, height, dark) {
                input.update(cx, |field, cx| field.set_area(width, height, dark, cx));
            }
        }
    }

    fn hide_quick(&mut self, discard: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !discard && self.keep_live_dictation(cx) {
            return;
        }
        self.cancel_speech(cx);
        if !discard
            && let Some(a) = self.quick.active.as_mut()
            && a.private
            && !a.input.read(cx).as_str().trim().is_empty()
        {
            a.discard_prompt = true;
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        if discard {
            if let Err(message) = self.discard_quick_draft() {
                if let Some(a) = self.quick.active.as_mut() {
                    a.discard_prompt = false;
                    a.error = Some(message);
                }
                cx.notify();
                return;
            }
            self.quick.active = None;
        } else {
            self.flush_quick_draft(cx);
        }
        self.quick.park(cx);
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn save_quick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect() || session::pending(cx) {
            return;
        }
        if self.finish_speech(true, cx) {
            return;
        }
        let Some(a) = self.quick.active.as_ref() else {
            return;
        };
        let id = a.id.clone();
        let input = a.input.clone();
        let field = input.read(cx);
        if field.composing() || field.as_str().trim().is_empty() {
            return;
        }
        if a.in_editor {
            let Some(ed) = self.editors.current.clone().filter(|e| {
                let v = e.read(cx);
                v.id == id && v.is_quick() && v.private == a.private
            }) else {
                return;
            };
            let block = videron_map::storage::new_quick_entry(field.as_str());
            match block.and_then(|block| self.persist_editor(&ed, Some(block), cx)) {
                Ok(()) => self.quick_submitted(w, cx),
                Err(message) => {
                    self.quick.active.as_mut().unwrap().error = Some(message);
                    input.read(cx).focus_handle(cx).focus(w, cx);
                    cx.notify();
                }
            }
            return;
        }
        let Some((page, index)) = self.quick_target(&id) else {
            return;
        };
        let Some(store) = self.io.store.as_mut() else {
            return;
        };
        let tags = store.public_tags(&id);
        if let Err(message) = store.add_quick_entry(&id, field.as_str()) {
            self.quick.active.as_mut().unwrap().error = Some(message);
            field.focus_handle(cx).focus(w, cx);
            cx.notify();
            return;
        }
        if let Some(note) = store.public_note(&id) {
            if let Some(cached) = self.editors.recent.iter().find(|e| {
                let v = e.read(cx);
                v.is_quick() && !v.private && v.id == id
            }) && let Some(block) = note["body"].get(0)
            {
                cached.update(cx, |v, cx| v.accept_map_entry(block.clone(), cx));
            }
            note_style::refresh_content(&mut self.maps[page].scene.nodes[index], note);
            if self.reader.sources.contains_key(&id)
                && let Some(src) = videron_map::legacy_content::Source::from_record(note)
            {
                self.reader.sources.insert(id.clone(), src);
            }
        }
        let warning = if tags != store.public_tags(&id) {
            store
                .refresh_connections(&mut self.board, &mut self.maps[FOLDERS..])
                .err()
        } else {
            None
        };
        self.explorer.tiles.invalidate();
        self.notice = warning.or(Some("Запись добавлена"));
        self.quick_submitted(w, cx);
        self.schedule_save(cx);
    }

    fn resume_secret_entry(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(a) = self.quick.active.as_mut() {
            a.discard_prompt = false;
            a.input.read(cx).focus_handle(cx).focus(w, cx);
            cx.notify();
        }
    }

    pub(super) fn quick_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if crate::shortcuts::prefers_text(e) || crate::shortcuts::shell_key(e) {
            return;
        }
        let k = &e.keystroke;
        if self.quick.confirm_exit {
            if k.key == "escape" {
                self.resume_quick_exit(w, cx);
            }
        } else if self.quick.active.as_ref().is_some_and(|a| a.discard_prompt) {
            if matches!(k.key.as_str(), "escape" | "enter") {
                self.resume_secret_entry(w, cx);
            }
        } else if self
            .quick
            .active
            .as_ref()
            .is_some_and(|a| a.input.read(cx).composing())
        {
            return;
        } else if k.key == "escape" {
            if !self.cancel_speech(cx) {
                self.hide_quick(false, w, cx);
            }
        } else if self.quick.open()
            && crate::shortcuts::command(k)
            && matches!(crate::shortcuts::key(k), "enter" | "s")
        {
            if !e.is_held {
                self.save_quick(w, cx);
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn resume_quick_exit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.quick.confirm_exit = false;
        if let Some(f) = self.quick.return_focus.take() {
            f.focus(w, cx);
        }
        cx.notify();
    }
    pub(super) fn should_confirm_quick_exit(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.quick.confirm_exit || self.keep_live_dictation(cx) {
            return true;
        }
        self.cancel_speech(cx);
        if self.quick.total() == 0
            && self
                .quick
                .active
                .as_ref()
                .is_none_or(|a| a.input.read(cx).as_str().trim().is_empty())
        {
            return false;
        }
        self.quick.return_focus = w.focused(cx);
        self.quick.confirm_exit = true;
        self.focus.focus(w, cx);
        cx.notify();
        true
    }
}
