//! File and note password prompts. Switching and locking also flush pending changes.
//! No private title or decoded body enters the map, tree, or undo journal.
use super::*;
#[cfg(feature = "screenshots")]
mod checks;
#[cfg(feature = "screenshots")]
pub(super) use checks::check_editor_focus;
mod close;
mod passwords;
use ink_text::CaptionInput;
use passwords::{Operation, PasswordEdit};
use session_panel::time_picker::{Choices, TimePicker};
use std::path::PathBuf;
use videron_map::{
    idle::{NOTE_CHOICES, NoteTerm},
    save_layout::Layout,
    storage::{PrivateNote, Store},
};

#[derive(Default)]
pub(super) struct Session {
    pub auto: autosave::Queue,
    pub shared: folder_sync::Watch,
    pub device: device_ui::Access,
    pub store: Option<Store>,
    pub private: Option<PrivateNote>,
    // Only an explicit open requests a password. A background refresh,
    // a history preview or an expired lease must never prompt on its own.
    open_locked: Option<NoteOpen>,
    pub dialog: Option<Dialog>,
    pub busy: Option<&'static str>,
    pub pending_path: Option<PathBuf>,
    pub error: Option<&'static str>,
    pub refocus: bool,
    // A write can outlive a workspace switch or a lock. Never retain the
    // editor, its text, or a strong reference to an input across the write.
    editor_focus: Option<(EntityId, WeakFocusHandle)>,
    pub closing: bool,
    close_wait: Option<Task<()>>,
    saving: Option<SaveIntent>,
}

struct NoteOpen {
    id: String,
    epoch: u64,
    term: NoteTerm,
}

enum SaveIntent {
    Manual,
    // A close arrived during Ctrl+S. Run the draft checks after it finishes.
    CheckClose,
    Close,
}

#[derive(Clone)]
enum Mode {
    Open(PathBuf),
    Unlock(String),
    Rename(String),
    Password(PasswordEdit),
    Copy(PathBuf),
    ConfirmClose,
    Delete(note_delete::Batch),
}

pub(super) struct Dialog {
    mode: Mode,
    pub remember: bool,
    pub touch_id: Option<bool>,
    pub term: NoteTerm,
    term_picker: Option<TimePicker>,
    pub input: Option<Entity<CaptionInput>>,
    pub again: Option<Entity<CaptionInput>>,
    pub current: Option<Entity<CaptionInput>>,
}

impl Session {
    pub(super) fn enrollment_device(&self, cx: &App) -> Option<videron_map::device::Device> {
        let biometric = self
            .dialog
            .as_ref()
            .is_some_and(|d| d.remember && d.touch_id == Some(true));
        session::device(cx).map(|d| d.with_touch_id(biometric))
    }
    pub fn remember(&self) -> bool {
        self.dialog.as_ref().is_some_and(|d| d.remember)
    }
    pub(super) fn confirming_close(&self) -> bool {
        self.dialog
            .as_ref()
            .is_some_and(|d| matches!(d.mode, Mode::ConfirmClose))
    }
    pub fn blocked(&self) -> bool {
        self.dialog.is_some() || self.busy.is_some() || self.pending_path.is_some()
    }
    pub(super) fn opening_locked_note(&self) -> bool {
        self.open_locked.is_some()
    }
    pub(super) fn note_term(&self, id: &str, cx: &App) -> NoteTerm {
        self.open_locked
            .as_ref()
            .filter(|o| o.id == id && session::valid(o.epoch, cx))
            .map(|o| o.term)
            .unwrap_or_else(|| session::preferences(cx).note)
    }
    pub fn dismiss(&mut self) {
        self.open_locked = None;
        self.dialog = None;
        self.error = None;
        self.refocus = true;
    }
}

impl MapView {
    pub(super) fn guard_close(&self, w: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(w, |v, w, cx| {
            v.folder_focus_changed(w.is_window_active(), cx);
        })
        .detach();
        if !session::smoke(cx) {
            cx.on_app_quit(|v, cx| v.shutdown_checkpoint(cx)).detach();
        }
        let weak = cx.weak_entity();
        w.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |v, cx| v.request_close(w, cx))
                .unwrap_or(true)
        })
    }

    pub(super) fn request_close(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let approved = self.approve_close(w, cx);
        #[cfg(windows)]
        if approved {
            if !self.install_before_exit(cx) {
                return false;
            }
        } else if self.io.close_wait.is_none()
            && self.io.saving.is_none()
            && !matches!(
                self.io.auto.after,
                Some(autosave::AfterWrite::Save(true) | autosave::AfterWrite::RequestClose)
            )
        {
            self.updates.cancel_restart();
        }
        if approved {
            self.remember_window(w, cx);
        }
        approved
    }

    pub(super) fn commit_map_inputs(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.drawing.editing() {
            self.end_caption(true, w, cx);
        }
        if self.explorer.naming.is_some() {
            self.browse(Browse::NameEnd(true), w, cx);
        }
        let editing_stage = |v: &Self| v.stage_popup.as_ref().is_some_and(|p| p.input.is_some());
        if editing_stage(self) {
            self.submit_stage(w, cx);
        }
        self.explorer.naming.is_none() && !editing_stage(self)
    }

    pub(super) fn resume_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.request_close(w, cx) {
            w.remove_window();
        }
    }

    fn finish_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // A minimized window need not receive another frame. Complete the
        // close from the write callback, only after any pending lock wins.
        if !self.shielded() && !session::pending(cx) {
            #[cfg(windows)]
            if !self.install_before_exit(cx) {
                return;
            }
            self.io.closing = true;
            self.remember_window(w, cx);
            w.remove_window();
        }
    }

    fn approve_close(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.io.close_wait.is_some() || session::pending(cx) {
            return false;
        }
        if let Some(intent) = &mut self.io.saving {
            if matches!(intent, SaveIntent::Manual) {
                *intent = SaveIntent::CheckClose;
            }
            return false;
        }
        if matches!(self.io.auto.after, Some(autosave::AfterWrite::Save(false))) {
            self.io.auto.after = Some(autosave::AfterWrite::RequestClose);
            return false;
        }
        if self.io.confirming_close() {
            return false;
        }
        // A window can receive Close before mouse-up. Let the normal Changed
        // subscription publish the last sample, then close against that revision.
        // Never resume an old close after switching notes or locking the session.
        if let Some(editor) = self.editors.current.clone()
            && self.preview_id() == Some(editor.read(cx).id.as_str())
            && !self.shielded()
        {
            if editor.read(cx).sketch_pending() {
                let changed = editor.update(cx, |ed, cx| ed.finish_sketch(None, cx));
                if changed {
                    let epoch = session::epoch(cx);
                    cx.defer_in(w, move |v, w, cx| {
                        if session::valid(epoch, cx)
                            && !v.shielded()
                            && v.editors.current.as_ref() == Some(&editor)
                            && v.preview_id() == Some(editor.read(cx).id.as_str())
                            && !editor.read(cx).widgets.sketch_unwritten.get()
                        {
                            v.resume_close(w, cx);
                        }
                    });
                    return false;
                }
                if editor.read(cx).widgets.notice.is_some() {
                    return false;
                }
            }
            if editor.read(cx).widgets.sketch_unwritten.get()
                && let Err(message) = self.persist_editor(&editor, None, cx)
            {
                self.notice = Some(message);
                cx.notify();
                return false;
            }
        }
        self.commit_data_cell(cx);
        if self.library.voice.take().is_some() {
            self.library.page = library_ui::Page::Security;
            cx.notify();
        }
        if self.defer_busy_close(w, cx)
            || self.library.paused.is_some()
            || self
                .access
                .frozen
                .as_ref()
                .is_some_and(|s| s.pending.is_some())
        {
            return false;
        }
        if self.pending_note(cx).is_some() {
            self.io.error =
                Some("Сначала сохраните заметку или нажмите «Отмена» для выхода без сохранения.");
            cx.notify();
            return false;
        }
        if self.should_confirm_quick_exit(w, cx) {
            return false;
        }
        if self.explorer.routes.pending_exit(cx) || !self.commit_map_inputs(w, cx) {
            cx.notify();
            return false;
        }
        self.stop_mcp();
        self.flush_current_view(cx);
        if self.io.closing || self.io.store.is_none() {
            return true;
        }
        if self
            .io
            .dialog
            .as_ref()
            .is_some_and(|d| matches!(d.mode, Mode::Rename(_)))
        {
            self.dialog_action(Action::DialogOk, w, cx);
            if self.io.dialog.is_some() {
                return false;
            }
        }
        self.cancel_drag();
        self.finish_board();
        if !self.io.auto.dirty()
            && self
                .io
                .store
                .as_ref()
                .is_none_or(|s| !s.changed(&Layout::capture(&self.maps[FOLDERS..])))
        {
            return self.ready_to_exit(w, cx);
        }
        self.ask(Mode::ConfirmClose, w, cx);
        if self.io.auto.error.is_none() {
            self.save_file(true, cx);
        } else {
            self.io.error = self.io.auto.error;
        }
        false
    }
    pub(super) fn preview_id(&self) -> Option<&str> {
        self.preview
            .and_then(|i| self.scene().nodes.get(i))
            .map(|n| n.id.as_str())
    }

    pub(super) fn remember_io_focus(&mut self, w: &Window, cx: &App) {
        self.io.editor_focus = self.editors.current.as_ref().and_then(|editor| {
            let ed = editor.read(cx);
            let target = w.focused(cx)?;
            let inside = ed.title.read(cx).focus_handle(cx) == target
                || ed.focus.contains(&target, w)
                || ed
                    .expanded_board()
                    .is_some_and(|board| board.read(cx).focus.contains(&target, w));
            inside.then(|| (editor.entity_id(), target.downgrade()))
        });
    }

    fn take_io_focus(&mut self, w: &Window, cx: &App) -> Option<FocusHandle> {
        let (owner, target) = self.io.editor_focus.take()?;
        if self.io.closing || self.shielded() || self.access.menu || self.quick.showing() {
            return None;
        }
        let editor = self.editors.current.as_ref()?;
        if editor.entity_id() != owner || self.preview_id() != Some(editor.read(cx).id.as_str()) {
            return None;
        }
        // A cell editor, for example, disappears once its value is saved.
        target.upgrade().filter(|target| target.is_rendered(w))
    }

    pub(super) fn request_note_open(&mut self, cx: &App) {
        if self.io.blocked() || self.shielded() || self.archive.version.is_some() {
            return;
        }
        self.io.open_locked = self
            .preview_id()
            .filter(|id| self.io.store.as_ref().is_some_and(|s| s.protected(id)))
            .map(|id| NoteOpen {
                id: id.to_owned(),
                epoch: session::epoch(cx),
                term: session::preferences(cx).note,
            });
    }

    pub(super) fn sync_access(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(note) = self.io.private.as_ref()
            && self.preview_id() != Some(note.id())
        {
            let old = note.id().to_owned();
            self.park_private(cx);
            self.reader.sources.remove(&old);
            self.io.private = None;
        }
        if !self.shielded() {
            self.resume_note(cx);
            self.device_note(cx);
        }
        // Give the existing lease and the device key their normal chance to
        // open the note. Both may finish on a later frame.
        if let Some(NoteOpen { id, epoch, .. }) = &self.io.open_locked {
            if self.preview_id() != Some(id)
                || self.io.private.is_some()
                || self.shielded()
                || !session::valid(*epoch, cx)
                || self.io.pending_path.is_some()
                || self.archive.version.is_some()
                || !self.io.store.as_ref().is_some_and(|s| s.protected(id))
            {
                self.io.open_locked = None;
            } else if !self.io.blocked() {
                self.ask_note(true, w, cx);
            }
        }
        if let Some(path) = self.io.pending_path.take() {
            self.ask(Mode::Open(path), w, cx)
        }
        if !self.io.blocked()
            && let Some(target) = self.take_io_focus(w, cx)
        {
            self.io.refocus = false;
            target.focus(w, cx);
        } else if self.io.refocus {
            self.io.refocus = false;
            if let Some(input) = self
                .io
                .dialog
                .as_ref()
                .and_then(|d| d.current.as_ref().or(d.input.as_ref()))
                .or(self.library.body.as_ref())
            {
                input.read(cx).focus_handle(cx).focus(w, cx)
            } else {
                self.focus.focus(w, cx)
            }
        }
    }

    pub(super) fn confirm_delete(
        &mut self,
        batch: note_delete::Batch,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask(Mode::Delete(batch), w, cx)
    }
    fn ask(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        // Some dialogs originate inside the editor without going through act().
        if !self.focus.is_focused(w) && !self.io.blocked() {
            self.remember_io_focus(w, cx);
        }
        let dark = self.dark(w);
        let mut field = |name: Option<String>| {
            cx.new(|cx| {
                let mut input = if let Some(value) = name {
                    CaptionInput::single_line(value, cx)
                } else {
                    CaptionInput::password(cx)
                };
                input.dark = dark;
                input.fill_width()
            })
        };
        let input = match &mode {
            Mode::ConfirmClose | Mode::Delete(_) => None,
            Mode::Rename(id) => {
                let text = self
                    .io
                    .private
                    .as_ref()
                    .filter(|n| n.id() == id)
                    .map(|n| n.title().to_string())
                    .or_else(|| self.io.store.as_ref()?.public_title(id).map(str::to_owned));
                let Some(text) = text else { return };
                Some(field(Some(text)))
            }
            _ => Some(field(None)),
        };
        let current =
            matches!(&mode, Mode::Password(e) if e.op == Operation::Change).then(|| field(None));
        let again = (matches!(mode, Mode::Copy(_))
            || matches!(&mode, Mode::Password(e) if e.op != Operation::Remove))
        .then(|| field(None));
        if matches!(mode, Mode::Rename(_))
            && let Some(field) = &input
        {
            let mut last = zeroize::Zeroizing::new(field.read(cx).value());
            cx.observe(field, move |v, field, cx| {
                if !v
                    .io
                    .dialog
                    .as_ref()
                    .is_some_and(|d| d.input.as_ref() == Some(&field))
                {
                    return;
                }
                let text = zeroize::Zeroizing::new(field.read(cx).value());
                if last != text {
                    last = text;
                    v.schedule_save(cx);
                }
            })
            .detach();
        }
        self.io.error = None;
        let touch_id = (matches!(&mode, Mode::Open(_) | Mode::Unlock(_) | Mode::Password(_))
            && session::device(cx).is_some()
            && videron_map::device::Device::touch_id_available())
        .then_some(false);
        self.io.dialog = Some(Dialog {
            term_picker: matches!(mode, Mode::Unlock(_)).then(|| TimePicker::new(cx)),
            touch_id,
            term: match &mode {
                Mode::Unlock(id) => self.io.note_term(id, cx),
                _ => session::preferences(cx).note,
            },
            mode,
            current,
            input,
            again,
            remember: false,
        });
        self.io.refocus = true;
        self.cancel_drag();
        self.space = false;
        self.notice = None;
        cx.notify();
    }
    fn retry_touch_id(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog {
            mode: Mode::Unlock(id),
            term,
            ..
        }) = &self.io.dialog
        else {
            return;
        };
        if self.io.busy.is_some()
            || self.io.pending_path.is_some()
            || self.io.private.is_some()
            || self.shielded()
            || session::pending(cx)
            || self.archive.version.is_some()
            || self.preview_id() != Some(id)
            || !self.io.device.note.can_retry_touch_id(cx)
            || self
                .io
                .store
                .as_ref()
                .and_then(|store| store.note_target(id).ok())
                .as_ref()
                != self.io.device.note.target.as_ref()
        {
            return;
        }
        // Drop the password field before invoking the OS. Reuse the normal
        // guarded open path, with just one fresh attempt for this click.
        let open = NoteOpen {
            id: id.clone(),
            epoch: session::epoch(cx),
            term: *term,
        };
        self.io.dismiss();
        self.io.device.preview = None;
        self.io.open_locked = Some(open);
        cx.notify();
    }

    pub(super) fn ask_note(&mut self, unlock: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.preview_id().map(str::to_owned) {
            self.ask(
                if unlock {
                    Mode::Unlock(id)
                } else {
                    Mode::Rename(id)
                },
                w,
                cx,
            )
        }
    }
    // Only the title editor participates. Password fields (including the
    // confirmation field) are never copied into a recovery job.
    pub(super) fn rename_draft(
        &self,
        cx: &App,
    ) -> Option<(String, Option<PrivateNote>, zeroize::Zeroizing<String>)> {
        let dialog = self.io.dialog.as_ref()?;
        let Mode::Rename(id) = &dialog.mode else {
            return None;
        };
        let title = zeroize::Zeroizing::new(dialog.input.as_ref()?.read(cx).value());
        let private = self.io.private.as_ref().filter(|n| n.id() == id);
        let current = private
            .map(PrivateNote::title)
            .or_else(|| self.io.store.as_ref()?.public_title(id))?;
        (title.as_str() != current).then(|| (id.clone(), private.cloned(), title))
    }

    pub(super) fn commit_rename(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .io
            .dialog
            .as_ref()
            .is_some_and(|d| matches!(d.mode, Mode::Rename(_)))
        {
            self.dialog_action(Action::DialogOk, w, cx);
            self.io.dismiss();
        }
    }
    pub(super) fn install_file(
        &mut self,
        opened: videron_map::storage::OpenFile,
        id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.library.import_undo = None;
        self.io.editor_focus = None;
        // Replace the entire projection so private names, attachment caches,
        // tags and old undo entries cannot resurface when navigating.
        let camera = self.scene().camera;
        self.flush_quick_draft(cx);
        self.park_editors(cx);
        self.flush_cameras(cx);
        self.undo_sessions.reconcile(&opened.store);
        self.clear_projection(cx);
        self.library.reveal = Some(Instant::now());
        if let Err(message) = self.quick.install(
            &opened.store,
            &opened.file.maps,
            self.library.profile.as_ref(),
        ) {
            self.notice = Some(message);
        }
        self.reader.reset_for_document(opened.file.documents);
        self.io.store = Some(opened.store);
        self.restore_language(cx);
        self.io.private = None;
        self.archive.reset_for_document(opened.history);
        self.maps.truncate(FOLDERS);
        self.maps.extend(opened.file.maps);
        self.translate_node_labels(None);
        self.board = opened.file.board;
        self.idx = FOLDERS;
        self.seen = vec![false; self.maps.len()];
        self.explorer = Explorer::new(&self.maps[FOLDERS..]);
        self.explorer.tree = true;
        self.trail.clear();
        self.preview = None;
        self.layers = Rc::default();
        self.restore_views();
        if let Some(id) = id {
            self.show_revision_note(id);
            self.scene_mut().camera = camera;
            self.seen[self.idx] = true;
            self.notice = Some("Заметка защищена · Файл сохранён");
        }
        self.loaded_for_saving(cx);
    }

    pub(super) fn choose_copy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = &self.io.store else { return };
        let Some(dir) = store.path().parent() else {
            return;
        };
        let prompt = cx.prompt_for_new_path(
            dir,
            Some(if store.library() {
                "library-protected.json"
            } else {
                "Videron.space"
            }),
        );
        self.io.busy = Some("Выберите место для копии…");
        let ticket = session::epoch(cx);
        let window = w.window_handle();
        cx.spawn(async move |view, cx| {
            let result = prompt.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| {
                    if !session::valid(ticket, cx) {
                        return;
                    }
                    v.io.busy = None;
                    match result {
                        Ok(Ok(Some(path))) => v.ask(Mode::Copy(path), w, cx),
                        Ok(Ok(None)) => {}
                        _ => v.notice = Some("Не удалось выбрать место для копии"),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    pub(super) fn save_file(&mut self, close: bool, cx: &mut Context<Self>) {
        self.commit_data_cell(cx);
        if self.io.auto.running {
            self.after_write(autosave::AfterWrite::Save(close), cx);
            return;
        }
        let Some(mut store) = self.io.store.clone() else {
            return;
        };
        let layout = Layout::capture(&self.maps[FOLDERS..]);
        self.access.writing = true;
        self.io.saving = Some(if close {
            SaveIntent::Close
        } else {
            SaveIntent::Manual
        });
        let version = (self.io.auto.seq, self.board.revision());
        let window = self.access.window.expect("file window");
        self.io.busy = Some("Сохраняю изменения…");
        let task = cx.background_spawn(async move {
            let changed = store.changed(&layout);
            let history = store.flush(&layout)?;
            Ok::<_, &'static str>((store, history, changed))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| {
                    let intent = v.io.saving.take().expect("pending save");
                    v.io.busy = None;
                    let newer = version != (v.io.auto.seq, v.board.revision());
                    let result = result.and_then(|(store, history, changed)| {
                        if newer {
                            // A deferred editor notification or board change
                            // can still arrive after the snapshot was taken.
                            v.io.store
                                .as_mut()
                                .expect("file window")
                                .acknowledge(store)?;
                        } else {
                            v.io.auto.reset(v.board.revision(), true);
                            v.io.store = Some(store);
                        }
                        if changed {
                            v.archive.source = history;
                            v.archive.list = None;
                        }
                        Ok(())
                    });
                    v.wrote(cx);
                    if v.shielded() || session::pending(cx) {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            v.io.dismiss();
                            v.notice =
                                v.io.store
                                    .as_ref()
                                    .and_then(Store::recovery_warning)
                                    .or(Some("Файл сохранён"));
                            match intent {
                                SaveIntent::Close if !newer => {
                                    if v.ready_to_exit(w, cx) {
                                        v.finish_close(w, cx);
                                    }
                                }
                                SaveIntent::Close | SaveIntent::CheckClose => v.resume_close(w, cx),
                                SaveIntent::Manual => v.sync_autosave(w, cx),
                            }
                        }
                        Err(e) => {
                            if matches!(intent, SaveIntent::CheckClose) {
                                v.ask(Mode::ConfirmClose, w, cx);
                            }
                            v.io.auto.error = Some(e);
                            v.io.error = Some(e);
                            v.notice = Some(e);
                        }
                    }
                });
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn dialog_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        if self.io.busy.is_some() {
            if k.key == "escape"
                && let Some(job) = &self.access.relocating
            {
                job.stop();
                cx.notify();
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        match crate::shortcuts::key(k) {
            "s" if crate::shortcuts::command(k)
                && !k.modifiers.shift
                && self
                    .io
                    .dialog
                    .as_ref()
                    .is_some_and(|d| matches!(d.mode, Mode::Rename(_))) =>
            {
                self.dialog_action(Action::DialogOk, w, cx);
                if self.io.dialog.is_none() {
                    self.save_file(false, cx);
                }
            }
            "enter"
                if k.modifiers != Modifiers::default()
                    && self
                        .io
                        .dialog
                        .as_ref()
                        .is_some_and(|d| matches!(d.mode, Mode::Delete(_))) => {}
            "enter" => self.dialog_action(Action::DialogOk, w, cx),
            "escape" => self.dialog_action(Action::DialogCancel, w, cx),
            "tab" => {
                if let Some(d) = &self.io.dialog {
                    let fields: Vec<_> = d
                        .current
                        .iter()
                        .chain(&d.input)
                        .chain(&d.again)
                        .map(|field| field.read(cx).focus_handle(cx))
                        .chain(d.term_picker.iter().map(|picker| picker.focus.clone()))
                        .collect();
                    if !fields.is_empty() {
                        let i = fields
                            .iter()
                            .position(|f| f.is_focused(w))
                            .unwrap_or_default();
                        let offset = if k.modifiers.shift {
                            fields.len() - 1
                        } else {
                            1
                        };
                        fields[(i + offset) % fields.len()].focus(w, cx);
                    }
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
    pub(super) fn dialog_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.io.busy.is_some() {
            return;
        }
        let Some(d) = &self.io.dialog else { return };
        #[cfg(windows)]
        if matches!(action, Action::DialogCancel | Action::Discard) {
            self.updates.cancel_restart();
        }
        cx.notify();
        if matches!(action, Action::DialogCancel) {
            let cancelled = matches!(d.mode, Mode::Rename(_)) && self.io.auto.dirty();
            let cancelled_close = matches!(d.mode, Mode::ConfirmClose);
            if self.io.opening_locked_note() && matches!(d.mode, Mode::Unlock(_)) {
                self.preview = None;
            }
            self.access.switching = None;
            self.library.server.unlock_visit = None;
            self.library.detach = None;
            self.io.dismiss();
            if cancelled {
                self.schedule_save(cx);
            }
            if cancelled_close {
                self.resume_manual_sync(cx);
            }
            self.focus.focus(w, cx);
            return;
        }
        if self.io.auto.running && matches!(d.mode, Mode::Password(_) | Mode::ConfirmClose) {
            self.io.error = None;
            self.after_write(
                if matches!(action, Action::Discard) {
                    autosave::AfterWrite::Discard
                } else {
                    autosave::AfterWrite::Confirm
                },
                cx,
            );
            return;
        }
        if matches!(d.mode, Mode::ConfirmClose) {
            if matches!(action, Action::Discard) {
                let Some(store) = self.io.store.clone() else {
                    return;
                };
                self.io.busy = Some("Убираю черновик…");
                self.access.writing = true;
                let window = w.window_handle();
                let work = cx.background_spawn(async move { store.discard_checkpoint() });
                cx.spawn(async move |view, cx| {
                    let result = work.await;
                    let _ = window.update(cx, |_, w, cx| {
                        let _ = view.update(cx, |v, cx| {
                            v.io.busy = None;
                            v.wrote(cx);
                            match result {
                                Ok(()) => {
                                    v.io.auto = Default::default();
                                    v.finish_close(w, cx);
                                }
                                Err(e) => v.io.error = Some(e),
                            }
                        });
                    });
                })
                .detach();
            } else {
                self.save_file(true, cx)
            }
            return;
        }
        if let Mode::Delete(batch) = &d.mode {
            if !matches!(action, Action::DialogOk) {
                return;
            }
            let batch = batch.clone();
            self.io.dismiss();
            self.focus.focus(w, cx);
            self.commit_delete(batch, w, cx);
            return;
        }
        let term = d.term;
        let remember = d.remember;
        let device = self.io.enrollment_device(cx);
        let mode = d.mode.clone();
        let input = d.input.as_ref().unwrap();
        if let Mode::Rename(id) = mode {
            let title = input.read(cx).value();
            if let Some(store) = self.io.store.as_mut() {
                let tags = store.public_tags(&id);
                if let Err(e) = store.rename(&id, self.io.private.as_mut(), &title) {
                    self.io.error = Some(e);
                    return;
                }
                self.notice = (tags != store.public_tags(&id))
                    .then(|| {
                        store
                            .refresh_connections(&mut self.board, &mut self.maps[FOLDERS..])
                            .err()
                    })
                    .flatten();
                self.explorer.tiles.invalidate();
                if !store.protected(&id)
                    && let Some(i) = self.preview
                {
                    self.scene_mut().nodes[i].title = if title.trim().is_empty() {
                        crate::tr_owned("Без названия")
                    } else {
                        title
                    };
                }
                self.refresh_note_key();
            }
            self.io.dismiss();
            self.schedule_save(cx);
            return;
        }
        if let Mode::Password(edit) = mode {
            self.apply_password(edit, w, cx);
            return;
        }
        let pass = input.update(cx, |f, cx| {
            cx.notify();
            f.take_password()
        });
        let confirmation = d.again.as_ref().map(|b| {
            b.update(cx, |f, cx| {
                cx.notify();
                f.take_password()
            })
        });
        self.io.error = None;
        self.io.refocus = true;
        if pass.is_empty() {
            self.io.error = Some("Введите пароль");
            return;
        }
        if confirmation.is_some_and(|s| s != pass) {
            self.io.error = Some("Пароли не совпадают");
            return;
        }
        if let Mode::Open(path) = mode {
            if self.access.frozen.is_some() {
                self.reopen_locked(path, Some(pass), cx);
            } else if self.io.store.is_none() && self.library.profile.is_some() {
                self.open_first(path, Some(pass), cx);
            } else if self.access.switching.as_ref() == Some(&path) {
                self.switch_file(path, Some(pass), cx);
            } else {
                self.load_path(path, Some(pass), cx);
            }
            return;
        }
        let Some(store) = self.io.store.clone() else {
            return;
        };
        let ticket = session::epoch(cx);
        let task = match mode {
            Mode::Unlock(id) => {
                self.io.busy = Some("Открываю заметку…");
                cx.background_spawn(async move {
                    let note = store.unlock(&id, &pass)?;
                    let mut status = device
                        .as_ref()
                        .map(|d| device_ui::Status::note(d, &store, &id))
                        .unwrap_or_default();
                    if remember && let Some(d) = device.as_ref() {
                        status.stored(store.remember_note(&note, d));
                    }
                    let source = note.source();
                    Ok(Some((note, source, status)))
                })
            }
            Mode::Copy(path) => {
                self.io.busy = Some("Шифрую копию…");
                let layout = Layout::capture(&self.maps[FOLDERS..]);
                cx.background_spawn(async move {
                    store.encrypted_copy(&layout, &path, Some(&pass))?;
                    Ok(None)
                })
            }
            _ => return,
        };
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) {
                    return;
                }
                v.io.busy = None;
                match result {
                    Ok(result) => {
                        v.io.dismiss();
                        if let Some((note, src, status)) = result {
                            if v.preview_id() == Some(note.id()) {
                                if let Some(src) = src {
                                    v.reader.sources.insert(note.id().to_owned(), src);
                                }
                                status.verify(cx);
                                if let Some(message) = status.message {
                                    v.notice = Some(message);
                                }
                                v.io.device.preview = Some(note.id().to_owned());
                                v.io.device.note = status;
                                v.remember_note(&note, term, cx);
                                v.io.private = Some(note)
                            }
                        } else {
                            v.notice = Some("Зашифрованная копия сохранена")
                        }
                    }
                    Err(e) => {
                        v.io.error = Some(e);
                        v.io.refocus = true
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
    pub(super) fn io_panel(&self, w: &Window, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let overlay = div()
            .absolute()
            .inset_0()
            .occlude()
            .when(!self.io.device.checking, |d| d.bg(rgba(0x00000055)))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_move(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if self.io.device.checking {
            return overlay.into_any_element();
        }
        let card = div()
            .rounded_lg()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .shadow_md()
            .p_4()
            .flex()
            .flex_col()
            .gap_3();
        if let Some(busy) = self.io.busy {
            let card = if let Some(job) = &self.access.relocating {
                let (done, total) = job.progress();
                let job = job.clone();
                card.w(px(318.))
                    .when(total > 0, |d| {
                        d.child(crate::activity::transfer_progress(
                            pal,
                            pal.outline[1],
                            done,
                            total,
                            "Шаги переноса истории",
                            crate::tr("Каждый файл истории сначала копируется, затем проверяется."),
                        ))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_size(px(12.))
                            .text_color(rgb(pal.muted))
                            .map(|r| {
                                if job.stopped() {
                                    r.child(crate::tr("Останавливаю перенос…"))
                                } else {
                                    r.child(
                                        session_panel::control("cancel-relocation", pal, false)
                                            .child(crate::tr("Отмена"))
                                            .child("Esc")
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                job.stop();
                                                cx.notify();
                                            })),
                                    )
                                }
                            }),
                    )
            } else {
                card
            };
            return overlay
                .child(
                    card.text_size(px(14.))
                        .max_w(px((f32::from(w.viewport_size().width) - 32.).max(156.)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(crate::activity::opening("io-progress", pal))
                                .child(crate::activity::status(busy)),
                        ),
                )
                .into_any_element();
        }
        let Some(d) = &self.io.dialog else {
            return overlay.into_any_element();
        };
        let (heading, info, confirm) = match &d.mode {
            Mode::Open(_)
                if self
                    .library
                    .detach
                    .as_ref()
                    .is_some_and(|d| d.removal.is_some()) =>
            {
                (
                    "Пароль личной библиотеки",
                    crate::tr_owned(
                        "После входа в библиотеку рабочая копия будет удалена с диска.",
                    ),
                    "Войти и удалить копию",
                )
            }
            Mode::Open(path) => (
                "Пароль файла",
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
                "Открыть",
            ),
            Mode::Unlock(_) => ("Пароль заметки", String::new(), "Разблокировать"),
            Mode::Rename(_) => (
                "Название заметки",
                crate::tr_owned(if self.io.private.is_some() {
                    "Название останется внутри зашифрованной заметки."
                } else {
                    "После подтверждения название сохранится автоматически."
                }),
                "Применить",
            ),
            Mode::Copy(path) => (
                "Зашифрованная копия",
                crate::tr_format(
                    "{name} · Новый пароль от 8 символов. Копия без истории. Исходный файл останется прежним.",
                    &[(
                        "name",
                        &path.file_name().unwrap_or_default().to_string_lossy(),
                    )],
                ),
                "Создать копию",
            ),
            Mode::Password(edit) => edit.labels(),
            Mode::Delete(batch) => batch.message(),
            Mode::ConfirmClose => (
                "Не удалось сохранить",
                crate::tr_owned(
                    "Повторите сохранение или вернитесь к работе. При выходе без сохранения последние правки пропадут.",
                ),
                "Повторить попытку",
            ),
        };
        let status = match &d.mode {
            Mode::Open(_) if self.shielded() => Some(&self.io.device.file),
            Mode::Open(_) => Some(&self.io.device.prompt),
            Mode::Unlock(_) => Some(&self.io.device.note),
            Mode::Password(edit) if edit.op == Operation::Change => Some(if edit.id.is_some() {
                &self.io.device.note
            } else {
                &self.io.device.file
            }),
            _ => None,
        };
        let saved = status.is_some_and(|state| state.saved);
        let note_touch = matches!(d.mode, Mode::Unlock(_)) && d.touch_id.is_some();
        let touch_failed =
            status.is_some_and(|s| s.message == Some(videron_map::device::TOUCH_ID_RETRY));
        let retry_touch = note_touch && !d.remember && self.io.device.note.can_retry_touch_id(cx);
        let status_message = if touch_failed && note_touch {
            None // The action and password field already offer both choices.
        } else if touch_failed && d.touch_id.is_none() {
            Some("Touch ID сейчас недоступен. Введите пароль.")
        } else {
            status.and_then(|s| s.message)
        };
        let field = |e: &Entity<CaptionInput>| {
            div()
                .rounded_md()
                .border_1()
                .border_color(rgb(if e.read(cx).focus_handle(cx).is_focused(w) {
                    pal.highlight
                } else {
                    pal.line
                }))
                .bg(rgb(pal.bg))
                .px_2()
                .py_1()
                .child(e.clone())
        };
        let unlock = d.term_picker.is_some();
        let available = (f32::from(w.viewport_size().width) - 32.).max(156.);
        let description = div()
            .text_size(px(13.))
            .text_color(rgb(pal.muted))
            .child(info);
        let card = card
            .id("io-dialog")
            .role(accesskit::Role::Dialog)
            .accessibility_id("io-dialog")
            .aria_label(crate::tr(heading))
            .max_h(px((f32::from(w.viewport_size().height) - 24.).max(1.)))
            .overflow_y_scroll()
            .w(px(if unlock { 408. } else { 392. }))
            .max_w(px(available))
            .when(unlock, |s| s.p_5())
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::tr(heading)),
            )
            .map(|s| {
                let Some(picker) = &d.term_picker else { return s.child(description) };
                let choices = Choices {
                    id: "note-unlock-time",
                    label: "Срок разблокировки",
                    selected: NOTE_CHOICES.iter().position(|&t| t == d.term).unwrap_or(0),
                    options: NOTE_CHOICES.map(|term| crate::tr(session::term_label(term))).into(),
                };
                s.when(retry_touch, |s| {
                    s.child(crate::session_panel::password_control("retry-note-touch-id", pal)
                        .filled(pal)
                        .h(px(34.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(library_sidebar::icon(library_sidebar::Icon::Lock, 15., pal.text))
                        .child(crate::tr("Повторить Touch ID"))
                        .on_click(cx.listener(|v, _, _, cx| v.retry_touch_id(cx))))
                })
                    .when_some(d.input.as_ref(), |s, e| s.child(field(e)))
                    .child(picker.row(
                        choices,
                        pal,
                        cx,
                        |v| v.io.dialog.as_mut()?.term_picker.as_mut(),
                        |v, index, _, _| {
                            if let Some(dialog) = &mut v.io.dialog {
                                dialog.term = NOTE_CHOICES[index];
                                v.io.refocus = true;
                            }
                        },
                    ))
            })
            .when_some(d.current.as_ref(), |s, e| {
                s.child(div().text_color(rgb(pal.muted)).child(crate::tr("Текущий пароль"))).child(field(e))
            })
            .when(d.again.is_some(), |s| {
                s.child(div().text_color(rgb(pal.muted)).child(crate::tr("Новый пароль")))
            })
            .when_some(d.input.as_ref().filter(|_| !unlock), |s, e| s.child(field(e)))
            .when(matches!(d.mode,Mode::Rename(_)),|s|{
                let status=if self.io.auto.error.is_some(){"Не удалось сохранить черновик"}
                    else if self.io.auto.staged(){"Черновик сохранён · Esc отменит правку"}
                    else if self.io.auto.running{"Сохраняю черновик…"}
                    else {"Enter применит название · Esc отменит правку"};
                s.child(div().text_size(px(12.)).text_color(rgb(pal.muted)).child(crate::tr(status)))
            })
            .when_some(d.again.as_ref(), |s, e| {
                s.child(div().text_color(rgb(pal.muted)).child(crate::tr("Повторите пароль")))
                    .child(field(e))
            })
            .when(matches!(d.mode,Mode::Open(_)|Mode::Unlock(_)) || matches!(&d.mode,Mode::Password(edit) if edit.op != Operation::Remove),|s|{
                let mut options=div().flex().flex_col().gap_1();
                if let Some(state)=status.filter(|state|state.saved) {
                    options=options.child(div().flex().items_center().justify_between()
                        .child(crate::tr("Ключ сохранён на устройстве"))
                        .child(self.forget_button("forget-key","Забыть",state,pal,cx)));
                }
                let changing = matches!(&d.mode,Mode::Password(e) if e.op == Operation::Change);
                let mut touch_toggle = None;
                if let Some(checked) = d.touch_id.filter(|_| d.remember || note_touch) {
                        let label = crate::tr(if note_touch && saved {
                            "Настроить Touch ID заново"
                        } else if note_touch {
                            "Включить Touch ID на этом Mac"
                        } else {
                            "Требовать Touch ID"
                        });
                        let toggle=div().id("require-touch-id").cursor_pointer().flex().items_center().gap_2()
                            .role(accesskit::Role::CheckBox)
                            .aria_label(label.clone())
                            .aria_toggled(checked.into())
                            .py_1().text_size(px(13.)).hover(move|e|e.text_color(rgb(pal.highlight)))
                            .on_click(cx.listener(move |v,_,_,cx|{
                                if let Some(d)=v.io.dialog.as_mut() && (d.remember || note_touch) {
                                    d.touch_id=d.touch_id.map(|x|!x);
                                    // A note's biometric choice implies consent to store a
                                    // wrapped key. Turning it off must not enable auto-open.
                                    if note_touch { d.remember=d.touch_id==Some(true); }
                                    v.io.refocus=true;
                                    cx.notify();
                                }
                            }))
                            .child(div().size(px(16.)).flex().items_center().justify_center().rounded_sm().border_1()
                                .border_color(rgb(if checked{pal.highlight}else{pal.muted})).when(checked,|c|c.bg(rgb(pal.active)).text_color(rgb(pal.highlight)).child("✓")))
                            .child(label);
                        #[cfg(feature="screenshots")]
                        let toggle=crate::library_checks::watch_filter(toggle.relative(), "require-touch-id");
                        if note_touch {
                            options=options.child(toggle);
                        } else {
                            touch_toggle=Some(toggle);
                        }
                }
                let allow_plain = if note_touch {
                    !saved && d.touch_id != Some(true)
                } else {
                    changing || !saved || (!touch_failed && status_message.is_some())
                };
                if allow_plain {
                    let checked=d.remember;
                    let label = crate::tr(if note_touch {
                        "Открывать без пароля и Touch ID"
                    } else if changing {
                        "Запомнить новый ключ на устройстве"
                    } else if saved {
                        "Обновить ключ при входе"
                    } else {
                        "Запомнить на этом устройстве"
                    });
                    let remember=div().id("remember-device").cursor_pointer().flex().items_center().gap_2()
                        .role(accesskit::Role::CheckBox)
                        .aria_label(label.clone())
                        .aria_toggled(checked.into())
                        .py_1().text_size(px(13.)).hover(move|e|e.text_color(rgb(pal.highlight)))
                        .on_click(cx.listener(|v,_,_,cx|{
                            if let Some(d)=v.io.dialog.as_mut(){d.remember=!d.remember;v.io.refocus=true;cx.notify();}
                        }))
                        .child(div().size(px(16.)).flex().items_center().justify_center().rounded_sm().border_1()
                            .border_color(rgb(if checked{pal.highlight}else{pal.muted})).when(checked,|c|c.bg(rgb(pal.active)).text_color(rgb(pal.highlight)).child("✓")))
                        .child(label);
                    #[cfg(feature="screenshots")]
                    let remember=crate::library_checks::watch_filter(remember.relative(), "remember-device");
                    options=options.child(remember);
                }
                if let Some(toggle) = touch_toggle {
                    options=options.child(toggle);
                }
                if d.remember {
                    options=options.child(div().text_size(px(12.)).text_color(rgb(pal.muted))
                        .child(crate::tr(if d.touch_id==Some(true) {
                            "При следующем открытии понадобится отпечаток пальца или пароль."
                        } else {
                            "При следующем открытии пароль не понадобится. Доступ получит любой, кто работает под вашей учётной записью."
                        })));
                }
                s.child(options)
            })
            .when(matches!(&d.mode,Mode::Password(e) if e.op == Operation::Change && e.id.is_some()),|s|{
                if self.io.private.as_ref().is_some_and(PrivateNote::can_remove_password) {
                    s.child(crate::session_panel::password_control("remove-note-password", pal)
                        .child(crate::tr("Снять пароль заметки…"))
                        .on_click(cx.listener(|v,_,w,cx|v.remove_note_password(w,cx))))
                } else {
                    let hint = div().text_size(px(12.)).text_color(rgb(pal.muted))
                        .child(crate::tr("Чтобы снять пароль, удалите все блоки „Логины и пароли“, включая пустые."));
                    #[cfg(feature = "screenshots")]
                    let hint = crate::library_checks::watch_filter(hint.relative(), "remove-note-password-hint");
                    s.child(hint)
                }
            })
            .when(unlock && saved && !self.io.device.note.allowed(cx), |s| {
                s.child(div().text_size(px(12.)).text_color(rgb(pal.muted))
                    .child(crate::tr("После блокировки нужен пароль заметки.")))
            })
            .when_some(self.io.error.or(status_message), |s, e| {
                s.child(
                    div()
                        .text_color(rgb(if self.dark(w) { 0xffb09c } else { 0xb63420 }))
                        .child(crate::tr(e)),
                )
            });
        overlay
            .child(
                card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .items_center()
                        .when(matches!(d.mode, Mode::ConfirmClose), |r| {
                            r.child(button(
                                "discard",
                                "Не сохранять",
                                Action::Discard,
                                false,
                                pal,
                                cx,
                            ))
                        })
                        .child(div().flex_1())
                        .child(button(
                            "cancel-io",
                            "Отмена",
                            Action::DialogCancel,
                            false,
                            pal,
                            cx,
                        ))
                        .child(if unlock {
                            button_frame("ok-io", confirm, Action::DialogOk, true, pal, cx)
                                .h(px(32.))
                                .px_4()
                                .font_weight(FontWeight::SEMIBOLD)
                                .bg(rgb(pal.text))
                                .text_color(rgb(pal.bg))
                                .hover(move |b| b.bg(rgb(pal.highlight)))
                                .active(move |b| b.bg(rgb(pal.text)))
                        } else {
                            button("ok-io", confirm, Action::DialogOk, true, pal, cx)
                        }),
                ),
            )
            .into_any_element()
    }
}
