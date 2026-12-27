//! Startup never opens a folder mentioned by a document. Only the local
//! registry and an explicit file chooser are allowed to supply a new path.
use super::*;
use std::path::PathBuf;
use videron_map::{
    profile::Profile,
    storage::{LOCKED, Store},
};
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct Startup {
    #[cfg(windows)]
    pub note: Option<String>,
    // A retry must respect an explicit profile root, including profiles that
    // failed to load their registry and have no Profile object yet.
    root: Option<PathBuf>,
    attempted: Option<PathBuf>,
    focus: Option<[FocusHandle; 3]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Landing {
    Retry,
    Home,
    File,
}

impl MapView {
    pub(super) fn start_library(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.io.store.is_some() || self.io.busy.is_some() {
            return;
        }
        self.library.startup.root = root.clone();
        self.library.startup.attempted = None;
        self.notice = None;
        self.io.busy = Some("Открываю библиотеку…");
        let ticket = session::epoch(cx);
        #[cfg(windows)]
        let present = self.access.window.filter(|_| root.is_none());
        let task = cx.background_spawn(async move {
            let profile = match root {
                Some(dir) => Profile::load_in(&dir)?,
                None => Profile::local()?,
            };
            let personal = profile.personal();
            if !profile.was_encrypted(personal) && matches!(personal.try_exists(), Ok(false)) {
                // create_personal uses create-new publication. A second instance
                // racing this one may have created the library in the meantime.
                if let Err(e) = Store::create_personal(personal)
                    && !personal.is_file()
                {
                    return Err(e);
                }
            }
            let path = profile.startup();
            let missing = path != profile.active();
            let preferred = profile.preferred_language();
            let theme = profile.load_theme().unwrap_or_default();
            let options = profile.load_display();
            Ok((profile, path, missing, preferred, theme, options))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) {
                    return;
                }
                v.io.busy = None;
                match result {
                    Ok((profile, path, missing, preferred, theme, options)) => {
                        v.dark = theme;
                        v.initial_display = Some(options);
                        v.library.language.start(preferred);
                        v.library.profile = Some(profile);
                        #[cfg(windows)]
                        v.start_updates(cx);
                        v.library.fallback = missing;
                        v.open_first(path, None, cx);
                    }
                    Err(e) => v.notice = Some(e),
                }
                cx.notify();
            });
            #[cfg(windows)]
            if let Some(window) = present {
                // Also present the error/lock screen when startup failed.
                let _ = window.update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.activate_window();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn open_first(
        &mut self,
        path: PathBuf,
        password: Option<Zeroizing<String>>,
        cx: &mut Context<Self>,
    ) {
        let Some(mut profile) = self.library.profile.clone() else {
            return;
        };
        if self.io.busy.is_some() || session::pending(cx) || self.io.store.is_some() {
            return;
        }
        let ticket = session::epoch(cx);
        let device = self.io.enrollment_device(cx);
        // A URI is a navigation request, never consent to use a stored key.
        #[cfg(windows)]
        let device = device.filter(|_| self.library.startup.note.is_none() || password.is_some());
        let remember = self.io.remember();
        let manual = password.is_some();
        let original = path.clone();
        self.library.startup.attempted = Some(path.clone());
        self.notice = None;
        let fallback = self.library.fallback && path == profile.personal();
        self.io.busy = Some("Открываю пространство…");
        let job = cx.background_spawn(async move {
            let mut status = device_ui::Status::default();
            let opened = profile
                .checked_file(&path)
                .and_then(|safe| {
                    status.open(
                        &safe,
                        password.as_ref().map(|p| p.as_str()),
                        remember,
                        device.as_ref(),
                    )
                })
                .and_then(|file| {
                    if profile.was_encrypted(&path) && !file.store.encrypted() {
                        return Err("Защита файла изменилась. Проверьте расположение.");
                    }
                    // If a removable drive went away, do not erase the last
                    // choice. A later launch can reopen it when it returns.
                    if !fallback {
                        profile.activate(&path, file.store.encrypted())?;
                    }
                    Ok(file)
                });
            (profile, opened, status)
        });
        cx.spawn(async move |view, cx| {
            let (profile, opened, status) = job.await;
            #[cfg(windows)]
            let mut launch = None;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) {
                    return;
                }
                v.io.busy = None;
                match opened {
                    Ok(file) if manual || status.allowed(cx) => {
                        v.library.profile = Some(profile);
                        v.library.fallback = false;
                        #[cfg(windows)]
                        if !fallback {
                            launch = v.access.window.zip(v.library.startup.note.take());
                        }
                        v.library.startup = Startup::default();
                        v.io.dismiss();
                        v.install_file(file, None, cx);
                        v.file_ready(status, manual, cx);
                        v.resume_server(cx);
                        if fallback && v.notice.is_none() {
                            v.notice =
                                Some("Последний файл недоступен · Открыта личная библиотека");
                        }
                    }
                    Ok(_) | Err(LOCKED) if !manual => {
                        #[cfg(windows)]
                        { v.library.startup.note = None; }
                        v.io.device.prompt = status;
                        v.io.pending_path = Some(original);
                    }
                    Err(e) => {
                        if manual {
                            v.io.error = Some(e);
                            v.io.refocus = true;
                        } else {
                            v.notice = Some(e);
                        }
                    }
                    Ok(_) => unreachable!(),
                }
                cx.notify()
            });
            #[cfg(windows)]
            if let Some((window, id)) = launch {
                let _ = window.update(cx, |_, w, cx| {
                    let _ = view.update(cx, |v, cx| v.open_note_uri(&id, w, cx));
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn landing_choices(&self) -> &'static [Landing] {
        let home = self.library.profile.as_ref().is_some_and(|p| {
            self.library
                .startup
                .attempted
                .as_deref()
                .unwrap_or(p.active())
                != p.personal()
        });
        if home {
            &[Landing::Retry, Landing::Home, Landing::File]
        } else {
            &[Landing::Retry, Landing::File]
        }
    }

    fn landing_action(&mut self, action: Landing, cx: &mut Context<Self>) {
        if self.io.store.is_some() || self.io.blocked() || self.shielded() || session::pending(cx) {
            return;
        }
        match action {
            Landing::Retry => {
                if let Some(path) = self.library.startup.attempted.clone() {
                    self.open_first(path, None, cx);
                } else {
                    self.start_library(self.library.startup.root.clone(), cx);
                }
            }
            Landing::Home => {
                if let Some(p) = &self.library.profile {
                    self.open_first(p.personal().to_owned(), None, cx);
                }
            }
            Landing::File => self.choose_workspace(cx),
        }
    }

    fn landing_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.io.blocked() {
            self.key(e, w, cx);
            return;
        }
        // While the profile is unavailable no map/editor shortcuts can run.
        w.prevent_default();
        cx.stop_propagation();
        let k = &e.keystroke;
        let choices = self.landing_choices();
        let Some(focus) = &self.library.startup.focus else {
            return;
        };
        let index = choices
            .iter()
            .position(|a| focus[*a as usize].is_focused(w))
            .unwrap_or(0);
        let m = k.modifiers;
        match shortcuts::key(k) {
            "tab" if !m.control && !m.platform && !m.alt => {
                let step = if m.shift { choices.len() - 1 } else { 1 };
                let choice = choices[(index + step) % choices.len()];
                focus[choice as usize].focus(w, cx);
                cx.notify();
            }
            "enter" | "space" if !e.is_held && m == Modifiers::default() => {
                self.landing_action(choices[index], cx)
            }
            "o" if !e.is_held && shortcuts::command(k) && !m.shift => {
                self.landing_action(Landing::File, cx)
            }
            _ => {}
        }
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn startup_retry_focused(&self, w: &Window) -> bool {
        self.library
            .startup
            .focus
            .as_ref()
            .is_some_and(|focus| focus[Landing::Retry as usize].is_focused(w))
    }

    pub(super) fn library_landing(
        &mut self,
        w: &mut Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.io.busy.is_some();
        let ready = !self.io.blocked();
        let mut actions = div().flex().flex_wrap().justify_center().gap_2();
        if ready {
            let choices = self.landing_choices();
            let focus = self
                .library
                .startup
                .focus
                .get_or_insert_with(|| std::array::from_fn(|_| cx.focus_handle()));
            if !choices.iter().any(|a| focus[*a as usize].is_focused(w)) {
                focus[Landing::Retry as usize].focus(w, cx);
            }
            for &choice in choices {
                let (id, label) = match choice {
                    Landing::Retry => ("retry-open", "Повторить открытие"),
                    Landing::Home => ("back-home", "Личная библиотека"),
                    Landing::File => ("choose-file", "Открыть файл…"),
                };
                let f = &focus[choice as usize];
                actions = actions.child(
                    session_panel::control(id, pal, choice == Landing::Retry)
                        .track_focus(f)
                        .border_1()
                        .border_color(rgba(if f.is_focused(w) {
                            (pal.outline[0] << 8) | 0xff
                        } else {
                            0
                        }))
                        .child(crate::tr(label))
                        .on_click(cx.listener(move |v, _, _, cx| v.landing_action(choice, cx))),
                );
            }
        }
        div()
            .id("home")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .font_family(ui_font())
            .text_size(px(14.))
            .text_color(rgb(pal.text))
            .bg(rgb(pal.bg))
            .gap_3()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::landing_key))
            .capture_key_down(|_, w, cx| session::input(w, cx))
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if ready && self.notice.is_some() {
                        crate::tr("Не удалось открыть пространство")
                    } else {
                        SharedString::from("Videron")
                    }),
            )
            .child(
                div().text_color(rgb(pal.muted)).child(crate::tr(
                    self.io
                        .busy
                        .or(self.notice)
                        .unwrap_or("Открыть пространство"),
                )),
            )
            .when(busy, |d| {
                d.child(crate::activity::opening("open-library-progress", pal))
            })
            .when(ready, |d| d.child(actions))
            .when(!busy && self.io.blocked(), |d| {
                d.child(self.io_panel(w, pal, cx))
            })
            .into_any_element()
    }
}
