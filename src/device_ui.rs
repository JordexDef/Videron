//! Device consent belongs to the exact document, never to the last password
//! prompt or to a display name. Run OS calls on the background executor.
use super::*;
use std::path::Path;
use videron_map::{
    device::{Device, Target},
    storage::{LOCKED, OpenFile, Store},
};

#[derive(Default, Clone)]
pub(super) struct Status {
    pub target: Option<Target>,
    pub saved: bool,
    pub message: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Access {
    pub file: Status,
    pub note: Status,
    pub prompt: Status,
    pub preview: Option<String>,
    pub checking: bool,
}
impl Status {
    pub(super) fn lookup(device: &Device, target: Target) -> Self {
        let result = device.enabled(&target);
        Self {
            target: Some(target),
            saved: result.unwrap_or(false),
            message: result.err(),
        }
    }
    pub(super) fn note(device: &Device, store: &Store, id: &str) -> Self {
        store
            .note_target(id)
            .map(|t| Self::lookup(device, t))
            .unwrap_or_default()
    }
    pub(super) fn stored(&mut self, result: Result<(), &'static str>) {
        match result {
            Ok(()) => {
                self.saved = true;
                self.message = None;
            }
            Err(videron_map::device::CLEANUP_PENDING) => {
                self.saved = true;
                self.message = Some(videron_map::device::CLEANUP_PENDING);
            }
            Err(_) => {
                self.message =
                    Some("Доступ открыт, но ключ не сохранён. Проверьте системное хранилище.")
            }
        }
    }
    pub(super) fn can_retry_touch_id(&self, cx: &App) -> bool {
        self.saved
            && self.target.is_some()
            && self.message == Some(videron_map::device::TOUCH_ID_RETRY)
            && self.allowed(cx)
    }
    pub(super) fn allowed(&self, cx: &App) -> bool {
        self.target
            .as_ref()
            .is_none_or(|t| session::device(cx).is_some_and(|d| d.allowed(t)))
    }
    pub(super) fn verify(&self, cx: &App) {
        if let (Some(t), Some(d)) = (&self.target, session::device(cx)) {
            d.verified(t);
        }
    }
    // A read failure only disables convenience. Manual authentication remains
    // possible, and a bad password must never replace a saved credential.
    pub(super) fn open(
        &mut self,
        path: &Path,
        pass: Option<&str>,
        remember: bool,
        device: Option<&Device>,
    ) -> Result<OpenFile, &'static str> {
        let Some(device) = device else {
            return Store::open(path, pass);
        };
        let opened = if pass.is_some() {
            Store::open(path, pass)?
        } else {
            match Store::open_auto(path, device) {
                Ok(opened) => opened,
                Err(e) => {
                    let Ok(t) = Store::file_target(path) else {
                        return Err(e);
                    };
                    *self = Self::lookup(device, t);
                    if e != LOCKED {
                        self.message = Some(e);
                    }
                    return Err(LOCKED);
                }
            }
        };
        if let Ok(t) = opened.store.current_file_target() {
            *self = Self::lookup(device, t);
            if remember && pass.is_some() {
                self.stored(opened.store.remember_file(device));
            }
        }
        Ok(opened)
    }
}
impl MapView {
    pub(super) fn file_ready(&mut self, status: Status, manual: bool, cx: &App) {
        if manual {
            status.verify(cx);
        }
        if let Some(msg) = status.message {
            self.notice = Some(msg);
        }
        self.io.device.file = status;
        self.io.device.prompt = Default::default();
    }
    pub(super) fn device_note(&mut self, cx: &mut Context<Self>) {
        let Some(device) = session::device(cx) else {
            return;
        };
        if self.io.blocked() || self.shielded() || self.io.private.is_some() || session::pending(cx)
        {
            return;
        }
        let Some(id) = self.preview_id() else {
            self.io.device.preview = None;
            self.io.device.note = Status::default();
            return;
        };
        if self.io.device.preview.as_deref() == Some(id) {
            return;
        }
        let id = id.to_owned();
        self.io.device.preview = Some(id.clone());
        self.io.device.note = Status::default();
        let Some(store) = self.io.store.as_ref().filter(|s| s.protected(&id)).cloned() else {
            return;
        };
        let ticket = session::epoch(cx);
        self.io.device.checking = true;
        self.io.busy = Some("Открываю заметку…");
        let task = cx.background_spawn(async move {
            let mut state = Status::note(&device, &store, &id);
            // Reading also finishes an interrupted revocation even without an active marker.
            let result = match store.unlock_saved(&id, &device) {
                Ok(note) => {
                    let src = note.source();
                    Some((note, src))
                }
                Err(e) => {
                    if e != LOCKED {
                        state = Status::note(&device, &store, &id);
                        state.message = Some(e);
                    }
                    None
                }
            };
            (id, state, result)
        });
        cx.spawn(async move |view, cx| {
            let (id, state, result) = task.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) {
                    return;
                }
                v.io.busy = None;
                v.io.device.checking = false;
                if v.preview_id() == Some(id.as_str()) {
                    v.io.device.note = state;
                    if let Some((note, src)) = result
                        && v.io.device.note.allowed(cx)
                    {
                        if let Some(src) = src {
                            v.reader.sources.insert(id, src);
                        }
                        v.remember_note(&note, v.io.note_term(note.id(), cx), cx);
                        v.io.private = Some(note);
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn forget_access(&mut self, state: Status, cx: &mut Context<Self>) {
        let Some(target) = state.target else { return };
        let Some(device) = session::device(cx) else {
            return;
        };
        if self.io.busy.is_some() || session::pending(cx) {
            return;
        }
        self.io.busy = Some("Удаляю сохранённый ключ…");
        let ticket = session::epoch(cx);
        device.lock(&target);
        let work = cx.background_spawn(async move {
            let result = device.forget(&target);
            let saved = result.is_err() && device.enabled(&target).unwrap_or(true);
            (target, saved, result.err())
        });
        cx.spawn(async move |view, cx| {
            let (target, saved, error) = work.await;
            cx.update(|cx| {
                if !session::valid(ticket, cx) {
                    return;
                }
                for win in cx
                    .windows()
                    .iter()
                    .filter_map(|win| win.downcast::<MapView>())
                {
                    let _ = win.update(cx, |v, _, cx| {
                        v.forgotten(&target, saved, cx);
                    });
                }
            });
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) {
                    return;
                }
                v.io.busy = None;
                let msg =
                    error.unwrap_or("Ключ удалён. При следующем открытии понадобится пароль.");
                if v.io.dialog.is_some() {
                    v.io.error = error;
                    v.io.refocus = true;
                    if let Some(d) = v.io.dialog.as_mut() {
                        d.remember = false;
                        d.touch_id = d.touch_id.map(|_| false);
                    }
                } else {
                    v.notice = Some(msg);
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn forgotten(&mut self, t: &Target, saved: bool, cx: &mut Context<Self>) {
        for state in [
            &mut self.io.device.file,
            &mut self.io.device.note,
            &mut self.io.device.prompt,
        ] {
            if state.target.as_ref() == Some(t) {
                state.saved = saved;
                state.message = None;
            }
        }
        if let Some(store) = &self.io.store {
            self.access
                .leases
                .retain(|id, _| store.note_target(id).as_ref() != Ok(t));
        }
        for (_, access) in &mut self.access.recent {
            if access.as_ref().is_some_and(|a| &a.target() == t) {
                *access = None;
            }
        }
        cx.notify();
    }
    pub(super) fn forget_button(
        &self,
        id: &'static str,
        label: &'static str,
        state: &Status,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = state.clone();
        let button = div()
            .id(id)
            .rounded_md()
            .cursor_pointer()
            .px_2()
            .py_1()
            .text_size(px(13.))
            .text_color(rgb(pal.highlight))
            .hover(move |d| d.bg(rgb(pal.active)))
            .child(crate::tr(label))
            .on_click(cx.listener(move |v, _, _, cx| v.forget_access(state.clone(), cx)));
        #[cfg(feature = "screenshots")]
        let button = crate::library_checks::watch_filter(button.relative(), id);
        button.into_any_element()
    }
}
