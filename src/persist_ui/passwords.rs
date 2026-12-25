//! Password changes share the save queue and the ordinary session lock.
//! No current credential is accepted in lieu of authenticating the old password.
use super::*;
use crate::editor_doc::Pos;
use videron_map::{
    device::{Device, Target},
    profile::Profile,
    storage::OpenFile,
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Operation {
    Set,
    Change,
    Remove,
}

#[derive(Clone)]
pub(super) struct PasswordEdit {
    pub id: Option<String>,
    pub op: Operation,
    credentials: Option<Pos>,
}

impl PasswordEdit {
    pub(super) fn labels(&self) -> (&'static str, String, &'static str) {
        use Operation::*;
        let (heading, info, button) = match (self.id.is_some(), self.op) {
            (true, Set) if self.credentials.is_some() => (
                "Защитить заметку",
                "Для учётных данных нужен отдельный пароль от 8 символов. После защиты откроется новая запись. Старые копии останутся как прежде.",
                "Защитить и добавить",
            ),
            (true, Set) => (
                "Пароль заметки",
                "Минимум 8 символов. Сохранятся все изменения файла. Старые версии и резервные копии останутся доступны как прежде.",
                "Защитить и сохранить",
            ),
            (true, Change) => (
                "Сменить пароль заметки",
                "Новый пароль от 8 символов. Сохранённый ключ будет сброшен. Ранее созданные копии сохранят прежнюю защиту.",
                "Сменить пароль",
            ),
            (true, Remove) => (
                "Снять пароль заметки?",
                "Заметка станет доступна всем, кто открыл пространство. Для подтверждения введите текущий пароль заметки.",
                "Снять пароль",
            ),
            (false, Set) => (
                "Пароль личной библиотеки",
                "Защищает все пространства внутри библиотеки. Внешние файлы и список путей на устройстве хранятся отдельно. Минимум 8 символов. Восстановить пароль нельзя.",
                "Защитить библиотеку",
            ),
            (false, Change) => (
                "Сменить пароль библиотеки",
                "Новый пароль от 8 символов. Старый ключ на устройстве будет удалён. Отдельные пароли заметок не изменятся.",
                "Сменить пароль",
            ),
            (false, Remove) => (
                "Снять пароль библиотеки?",
                "Все её пространства будут храниться без шифрования библиотеки. Заметки с отдельным паролем останутся защищёнными. Введите текущий пароль библиотеки.",
                "Снять пароль",
            ),
        };
        (heading, crate::tr_owned(info), button)
    }
}

struct Secrets {
    current: Option<Zeroizing<String>>,
    new: Option<Zeroizing<String>>,
}

impl Dialog {
    fn passwords(
        &self,
        op: Operation,
        cx: &mut App,
    ) -> Result<Secrets, (Entity<CaptionInput>, &'static str)> {
        let input = self.input.as_ref().unwrap();
        let old_field = if op == Operation::Remove {
            Some(input)
        } else {
            self.current.as_ref()
        };
        if let Some(old) = old_field
            && old.read(cx).secret().unwrap_or_default().is_empty()
        {
            return Err((old.clone(), "Введите текущий пароль"));
        }
        if let Some(again) = self.again.as_ref() {
            let new = input.read(cx).secret().unwrap_or_default();
            if new.chars().take(8).count() < 8 {
                return Err((input.clone(), videron_map::vault::WEAK));
            }
            if again.read(cx).secret() != Some(new) {
                return Err((again.clone(), "Пароли не совпадают"));
            }
            if old_field.is_some_and(|field| field.read(cx).secret() == Some(new)) {
                return Err((input.clone(), "Новый пароль должен отличаться от текущего"));
            }
        }
        let mut take = |field: &Entity<CaptionInput>| {
            field.update(cx, |field, cx| {
                cx.notify();
                field.take_password()
            })
        };
        if let Some(again) = &self.again {
            drop(take(again));
        }
        Ok(Secrets {
            current: old_field.map(&mut take),
            new: self.again.is_some().then(|| take(input)),
        })
    }
}

struct Applied {
    opened: OpenFile,
    private: Option<PrivateNote>,
    status: device_ui::Status,
    revoked: Option<Target>,
    warning: Option<&'static str>,
}

impl PasswordEdit {
    fn run(
        &self,
        store: Store,
        layout: Layout,
        passwords: Secrets,
        profile: Option<&mut Profile>,
        device: Option<&Device>,
        remember: bool,
    ) -> Result<Applied, &'static str> {
        let current = passwords.current.as_ref().map(|p| p.as_str());
        let next = passwords.new.as_ref().map(|p| p.as_str());
        let target = |s: &Store| match &self.id {
            Some(id) => s.note_target(id),
            None => s.current_file_target(),
        };
        let opened = match &self.id {
            Some(id) => match current {
                Some(password) => store.change_note_password(id, password, next, &layout)?,
                None => store.protect_note(id, next.ok_or("Введите пароль")?, &layout)?,
            },
            None => match profile {
                Some(p) => store.change_profile_password(current, next, &layout, p)?,
                None => store.change_library_password(current, next, &layout)?,
            },
        };
        // This is the commit boundary. Errors from the OS key store must
        // never cause an old in-memory file to be published again.
        let mut warning = opened.store.recovery_warning();
        let mut status = device_ui::Status::default();
        let revoked = target(&store).or_else(|_| target(&opened.store)).ok();
        if let (Some(d), Some(t)) = (device, &revoked) {
            if d.forget(t).is_err() {
                warning = Some("Пароль изменён. Не удалось удалить старый ключ с устройства.");
            }
            if next.is_some() {
                status = device_ui::Status::lookup(d, t.clone());
            }
        }
        let resume = self.credentials.is_some() || self.op == Operation::Change;
        let mut private = None;
        if let Some(password) = next {
            if let Some(id) = &self.id {
                if resume || remember {
                    match opened.store.unlock(id, password) {
                        Ok(note) => {
                            if let Some(d) = device
                                && remember
                            {
                                status.stored(opened.store.remember_note(&note, d));
                            }
                            if resume {
                                private = Some(note);
                            }
                        }
                        Err(_) => {
                            warning = Some("Защита сохранена. Откройте заметку с новым паролем.")
                        }
                    }
                }
            } else if let Some(d) = device
                && remember
            {
                status.stored(opened.store.remember_file(d));
            }
        }
        Ok(Applied {
            opened,
            private,
            status,
            revoked,
            warning,
        })
    }
}

impl MapView {
    pub(crate) fn library_password(
        &mut self,
        remove: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = &self.io.store else { return };
        if !store.library() || remove && !store.encrypted() {
            return;
        }
        let pending = match self.quick.has_disk_drafts(store.path()) {
            Ok(pending) => pending,
            Err(message) => {
                self.notice = Some(message);
                cx.notify();
                return;
            }
        };
        if pending || self.quick.drafts_for_file(store.path()) {
            self.notice = Some("Сначала завершите быстрые записи в пространствах библиотеки");
            cx.notify();
            return;
        }
        let op = if remove {
            Operation::Remove
        } else if store.encrypted() {
            Operation::Change
        } else {
            Operation::Set
        };
        self.commit_data_cell(cx);
        self.ask(
            Mode::Password(PasswordEdit {
                id: None,
                op,
                credentials: None,
            }),
            w,
            cx,
        );
    }
    pub(crate) fn ask_protect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.note_password(None, false, w, cx)
    }
    pub(crate) fn ask_credentials(&mut self, caret: Pos, w: &mut Window, cx: &mut Context<Self>) {
        self.note_password(Some(caret), false, w, cx)
    }
    pub(super) fn remove_note_password(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.note_password(None, true, w, cx)
    }
    fn note_password(
        &mut self,
        credentials: Option<Pos>,
        remove: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.preview_id().map(str::to_owned) else {
            return;
        };
        let private = self.io.private.as_ref().filter(|n| n.id() == id);
        if self.io.busy.is_some()
            || self.shielded()
            || session::pending(cx)
            || remove && !private.is_some_and(PrivateNote::can_remove_password)
            || !remove && self.io.dialog.is_some()
            || self
                .io
                .store
                .as_ref()
                .is_none_or(|s| s.protected(&id) != private.is_some())
        {
            return;
        }
        if self.quick.has_draft(&id) || self.quick.private_draft(&id) {
            self.notice =
                Some("Сохраните или удалите черновик быстрой записи перед защитой заметки");
            cx.notify();
            return;
        }
        let op = if remove {
            Operation::Remove
        } else if private.is_some() {
            Operation::Change
        } else {
            Operation::Set
        };
        self.commit_data_cell(cx);
        self.ask(
            Mode::Password(PasswordEdit {
                id: Some(id),
                op,
                credentials,
            }),
            w,
            cx,
        )
    }

    pub(super) fn apply_password(
        &mut self,
        edit: PasswordEdit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.io.store.clone() else {
            return;
        };
        let Some(dialog) = self.io.dialog.as_ref() else {
            return;
        };
        let remember = dialog.remember;
        let term = dialog.term;
        let passwords = match dialog.passwords(edit.op, cx) {
            Ok(p) => p,
            Err((field, message)) => {
                self.io.error = Some(message);
                self.io.refocus = false;
                field.update(cx, |f, cx| f.focus_and_select(w, cx));
                return;
            }
        };
        self.finish_board();
        self.flush_cameras(cx);
        let layout = Layout::capture(&self.maps[FOLDERS..]);
        let mut profile = self.library.profile.clone();
        let device = self.io.enrollment_device(cx);
        let ticket = session::epoch(cx);
        self.io.error = None;
        self.access.writing = true;
        self.io.busy = Some(match edit.op {
            Operation::Set => "Включаю защиту и сохраняю изменения…",
            Operation::Change => "Проверяю пароль и обновляю защиту…",
            Operation::Remove => "Проверяю пароль и снимаю защиту…",
        });
        let task = cx.background_spawn(async move {
            let result = edit.run(
                store,
                layout,
                passwords,
                profile.as_mut(),
                device.as_ref(),
                remember,
            );
            (edit, profile, result)
        });
        let window = w.window_handle();
        cx.spawn(async move |view, cx| {
            let (edit, profile, result) = task.await;
            if let Ok(applied) = &result
                && let Some(target) = &applied.revoked
            {
                cx.update(|cx| {
                    for win in cx
                        .windows()
                        .iter()
                        .filter_map(|win| win.downcast::<MapView>())
                    {
                        let _ = win.update(cx, |v, _, cx| v.forgotten(target, false, cx));
                    }
                });
            }
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.io.busy = None;
                    v.library.profile = profile;
                    match result {
                        Ok(applied) => v.finish_password(
                            edit,
                            applied,
                            term,
                            session::valid(ticket, cx),
                            w,
                            cx,
                        ),
                        Err(message) => {
                            v.io.error = Some(message);
                            v.io.refocus = true;
                        }
                    }
                    v.wrote(cx);
                })
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_password(
        &mut self,
        edit: PasswordEdit,
        applied: Applied,
        term: NoteTerm,
        active: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Applied {
            opened,
            private,
            status,
            warning,
            ..
        } = applied;
        let path = opened.store.path().to_owned();
        let library = edit.id.is_none();
        let here = edit
            .id
            .clone()
            .or_else(|| self.preview_id().map(str::to_owned));
        let folder = self.maps[self.idx].id.clone();
        let view = self.browsing_view();
        let camera = self.scene().camera;
        let tabs = self.take_tab_state();
        self.io.dismiss();
        self.install_file(opened, here.as_deref(), cx);
        self.restore_tab_state(tabs);
        if library {
            self.undo_sessions.forget_file(&path);
            self.access.recent.retain(|(file, _)| file != &path);
            self.io.device.file = status.clone();
            self.io.device.prompt = Default::default();
            if here.is_none()
                && let Some(index) = self
                    .maps
                    .iter()
                    .enumerate()
                    .skip(FOLDERS)
                    .find_map(|(i, m)| (m.id == folder).then_some(i))
            {
                self.apply_browsing_view(
                    videron_map::storage::Navigation {
                        page: index - FOLDERS,
                        ..view
                    },
                    None,
                );
                self.scene_mut().camera = camera;
                self.seen[index] = true;
            }
        }
        // If a Windows lock overtook the disk write, wrote() will now freeze
        // the committed store. Do not revive a key, a title or a private pane.
        if !active || self.shielded() {
            return;
        }
        status.verify(cx);
        if let Some(note) = private
            && self.preview_id() == Some(note.id())
        {
            if let Some(source) = note.source() {
                self.reader.sources.insert(note.id().to_owned(), source);
            }
            self.io.device.preview = Some(note.id().to_owned());
            self.io.device.note = status.clone();
            self.remember_note(&note, term, cx);
            self.io.private = Some(note);
        }
        self.sync_editor(w, if self.dark(w) { DARK } else { LIGHT }, cx);
        if let Some(caret) = edit.credentials
            && let Some(editor) = self.editors.current.clone()
            && editor.read(cx).private
            && edit.id.as_deref() == Some(&editor.read(cx).id)
        {
            self.io.refocus = false;
            editor.update(cx, |v, cx| {
                v.doc.select(caret, caret);
                v.insert_widget("credentials", w, cx)
            });
        }
        self.notice = warning
            .or(status.message)
            .or(Some(match (library, edit.op) {
                (true, Operation::Set) => "Личная библиотека защищена",
                (true, Operation::Change) => "Пароль библиотеки изменён",
                (true, Operation::Remove) => "Пароль библиотеки снят",
                (false, Operation::Set) => "Заметка защищена · Файл сохранён",
                (false, Operation::Change) => "Пароль заметки изменён",
                (false, Operation::Remove) => "Пароль заметки снят",
            }));
    }
}
