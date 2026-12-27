//! Windows update state belongs to the library window, never to a workspace.
//! Downloading a release does not confer permission to interrupt later edits.
use super::*;
use crate::updater::{self, Error, Prepared, Release};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use videron_map::profile::UpdateOptions;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Toggle,
    Check,
    Open,
    Install,
}

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Phase {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Error(&'static str),
}

impl Phase {
    pub fn busy(self) -> bool {
        matches!(self, Self::Checking | Self::Downloading)
    }

    pub fn action(self, installed: bool) -> Option<(Action, &'static str)> {
        match self {
            Self::Checking | Self::Downloading => None,
            Self::Available if !installed => Some((Action::Open, "Открыть релиз")),
            Self::Available | Self::Ready => Some((Action::Install, "Обновить и перезапустить")),
            _ => Some((Action::Check, "Проверить обновления")),
        }
    }
}

fn message(e: Error) -> Phase {
    Phase::Error(match e {
        Error::Network => "Не удалось связаться с GitHub. Проверьте подключение.",
        Error::Invalid => "Проверка обновления не пройдена. Установка отменена.",
        Error::Storage => "Не удалось записать обновление на диск.",
        Error::Launch => "Не удалось запустить установщик.",
    })
}

#[derive(Default)]
pub(super) struct State {
    pub prefs: UpdateOptions,
    pub installed: bool,
    pub phase: Phase,
    pub offer: Option<Release>,
    pub warning: Option<&'static str>,
    pub initialized: bool,
    prepared: Option<Prepared>,
    restart: Option<(u64, u64)>,
}

impl State {
    pub fn badge(&self) -> bool {
        self.offer.is_some() || self.prefs.available_for.as_deref() == Some(updater::VERSION)
    }

    pub fn cancel_restart(&mut self) {
        self.restart = None;
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl MapView {
    pub(super) fn start_updates(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.library.profile.clone() else {
            return;
        };
        if self.updates.initialized {
            return;
        }
        let task =
            cx.background_spawn(async move { (profile.load_updates(), updater::installed()) });
        cx.spawn(async move |view, cx| {
            let (options, installed) = task.await;
            let due = view.update(cx, |v, cx| {
                let state = &mut v.updates;
                state.initialized = true;
                state.installed = installed;
                match options {
                    Ok(prefs) => state.prefs = prefs,
                    Err(_) => {
                        // Unreadable consent must not silently re-enable network access.
                        state.prefs.automatic = false;
                        state.warning = Some("Не удалось прочитать настройки обновлений.");
                    }
                }
                cx.notify();
                !cfg!(test) && !session::smoke(cx) && state.prefs.due(now())
            });
            if !matches!(due, Ok(true)) {
                return;
            }
            // Let the first frame and workspace open take priority.
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = view.update(cx, |v, cx| {
                if v.updates.phase == Phase::Idle && v.updates.prefs.due(now()) {
                    v.check_updates(cx);
                }
            });
        })
        .detach();
    }

    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) || session::smoke(cx) || self.updates.phase.busy() {
            return;
        }
        self.updates.phase = Phase::Checking;
        cx.notify();
        let task = cx.background_spawn(async move { updater::check() });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                let state = &mut v.updates;
                state.prefs.last_check = now();
                state.phase = match result {
                    Ok(release) => {
                        state.offer = release;
                        state.prefs.available_for =
                            state.offer.as_ref().map(|_| updater::VERSION.to_owned());
                        if state.offer.is_some() {
                            Phase::Available
                        } else {
                            Phase::Current
                        }
                    }
                    Err(e) => message(e),
                };
                if let Some(profile) = &v.library.profile {
                    state.warning = profile.save_updates(&state.prefs).err();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn in_update_settings(&self) -> bool {
        self.access.menu
            && self.library.settings == Some(settings::Section::General)
            && self.settings_back().is_none()
            && !self.io.blocked()
            && !self.shielded()
    }

    pub(super) fn update_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if !self.in_update_settings() || !self.updates.initialized {
            return;
        }
        if action == Action::Toggle {
            let Some(profile) = &self.library.profile else {
                return;
            };
            let mut next = self.updates.prefs.clone();
            next.automatic = !next.automatic;
            self.updates.warning = profile.save_updates(&next).err();
            if self.updates.warning.is_none() {
                self.updates.prefs = next;
            }
            cx.notify();
            return;
        }
        if cfg!(test)
            || session::smoke(cx)
            || self
                .updates
                .phase
                .action(self.updates.installed)
                .map(|p| p.0)
                != Some(action)
        {
            return;
        }
        if action == Action::Check {
            self.check_updates(cx);
            return;
        }
        let Some(release) = self.updates.offer.clone() else {
            return;
        };
        if action == Action::Open {
            cx.open_url(&release.url());
            return;
        }
        if self.updates.prepared.is_some() {
            self.restart_for_update(w, cx);
            return;
        }
        self.updates.phase = Phase::Downloading;
        cx.notify();
        let window = w.window_handle();
        let ticket = session::epoch(cx);
        let form = self.library.form_generation;
        let job = cx.background_spawn(async move { updater::prepare(&release) });
        cx.spawn(async move |view, cx| {
            let result = job.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| {
                    match result {
                        Ok(package) => {
                            v.updates.prepared = Some(package);
                            v.updates.phase = Phase::Ready;
                            if session::valid(ticket, cx)
                                && v.library.form_generation == form
                                && v.in_update_settings()
                                && w.is_window_active()
                            {
                                v.restart_for_update(w, cx);
                            }
                        }
                        Err(e) => v.updates.phase = message(e),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn restart_for_update(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if cx.windows().len() > 1 {
            self.io.error = Some("Закройте остальные окна Videron и повторите обновление.");
            cx.notify();
            return;
        }
        self.updates.restart = Some((session::epoch(cx), self.library.form_generation));
        self.resume_close(w, cx);
    }

    // Both synchronous and deferred close paths call this *after* the normal
    // draft, save and server guards succeed. A failed launch leaves Videron open.
    pub(super) fn install_before_exit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((epoch, form)) = self.updates.restart.take() else {
            return true;
        };
        if !session::valid(epoch, cx) || self.shielded() || self.library.form_generation != form {
            return true;
        }
        if cx.windows().len() > 1 || self.io.auto.dirty() || self.io.auto.error.is_some() {
            self.io.closing = false;
            self.io.error = Some("Сохраните изменения и закройте остальные окна Videron.");
            cx.notify();
            return false;
        }
        let Some(package) = self.updates.prepared.take() else {
            return false;
        };
        if let Err(e) = package.launch() {
            self.io.closing = false;
            self.updates.phase = message(e);
            cx.notify();
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Error, Phase, State, message};
    use crate::{library_ui, updater};
    #[test]
    fn offers_only_install_from_setup_and_never_while_busy() {
        assert_eq!(Phase::Available.action(false).unwrap().0, Action::Open);
        assert_eq!(Phase::Available.action(true).unwrap().0, Action::Install);
        for stage in [Phase::Checking, Phase::Downloading] {
            assert!(stage.busy());
            assert!(stage.action(true).is_none());
        }
        for failure in [
            Error::Network,
            Error::Invalid,
            Error::Storage,
            Error::Launch,
        ] {
            assert_eq!(message(failure).action(true).unwrap().0, Action::Check);
        }
    }
    #[test]
    fn badge_never_authorizes_install_and_is_scoped_to_the_current_build() {
        let mut state = State::default();
        assert!(!state.badge());
        state.prefs.available_for = Some(updater::VERSION.to_string());
        assert!(state.badge());
        assert_eq!(state.phase.action(true).unwrap().0, Action::Check);
        state.prefs.available_for = Some("old".into());
        assert!(!state.badge());
    }
    #[test]
    fn navigating_and_reopening_settings_invalidates_restart_intent() {
        let mut library = library_ui::Library::default();
        let original = library.form_generation;
        library.clear_detail();
        assert_ne!(original, library.form_generation);
        let next = library.form_generation;
        library.clear_form();
        assert_ne!(next, library.form_generation);
    }
}
