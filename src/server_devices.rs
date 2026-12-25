//! Device management is scoped to the server, independent of the active project.
use super::*;
use server::Device;

#[derive(Clone)]
pub(crate) enum Action {
    Open,
    Ask(String),
    Revoke(String),
    Verify,
    Back,
}

#[derive(Default)]
pub(crate) struct Devices {
    pub rows: Vec<Device>,
    pub target: Option<Device>,
    pub password: Option<Entity<ink_text::CaptionInput>>,
    pub error: Option<Error>,
    pub revoked: bool,
    request: Option<Task<()>>,
}

impl Devices {
    fn set_rows(&mut self, mut devices: Vec<Device>) {
        devices.sort_by_key(|d| (!d.current, d.legacy, std::cmp::Reverse(d.last_seen)));
        self.rows = devices;
    }

    pub fn busy(&self) -> bool {
        self.request.is_some()
    }
}

enum Reply {
    Listed(Vec<Device>),
    Revoked,
    Verified(Connection, Result<Vec<Device>, Error>),
}

impl MapView {
    pub(crate) fn device_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.server_dir() else { return };
        let dark = self.dark(w);
        let state = &mut self.library.server;
        if !matches!(self.library.page, Page::Server) || state.form.active() {
            return;
        }
        let Some(access) = state.access.clone() else {
            return;
        };
        if state.devices.is_none() && !matches!(action, Action::Open) {
            return;
        }
        let panel = state.devices.get_or_insert_with(Default::default);
        if panel.busy() && !matches!(action, Action::Back) {
            return;
        }
        self.focus.focus(w, cx);
        cx.notify();
        let mut password = None;
        let mut revoke = None;
        match action {
            Action::Back => {
                if panel.busy() || panel.target.take().is_none() {
                    state.devices = None;
                } else {
                    panel.error = None;
                }
                return;
            }
            Action::Ask(id) => {
                if panel.error.is_none() && panel.target.is_none() {
                    panel.target = panel
                        .rows
                        .iter()
                        .find(|d| d.id == id && !d.current)
                        .cloned();
                    panel.revoked = false;
                }
                return;
            }
            Action::Revoke(id) => {
                if !panel
                    .target
                    .as_ref()
                    .is_some_and(|d| d.id == id && !d.current)
                {
                    return;
                }
                revoke = Some(id);
            }
            Action::Open if access.device_id().is_empty() => {
                let input = panel.password.get_or_insert_with(|| field(None, dark, cx));
                input.read(cx).focus_handle(cx).focus(w, cx);
                return;
            }
            Action::Open if panel.target.is_some() => return,
            Action::Open => {}
            Action::Verify => {
                let Some(input) = &panel.password else { return };
                password = Some(input.update(cx, |f, cx| {
                    let password = f.take_password();
                    cx.notify();
                    password
                }));
            }
        }
        panel.error = None;
        panel.revoked = false;
        let verifying = password.is_some();
        let ticket = session::epoch(cx);
        let work = cx.background_spawn(async move {
            if let Some(password) = password {
                access.verify_device(&dir, &password).map(|conn| {
                    let rows = conn.access.list_devices(&dir);
                    Reply::Verified(conn, rows)
                })
            } else if let Some(id) = revoke {
                access.revoke_device(&dir, &id).map(|_| Reply::Revoked)
            } else {
                access.list_devices(&dir).map(Reply::Listed)
            }
        });
        // Closing the sheet or changing the session drops this task. A late
        // reply cannot target another window, server or confirmation.
        panel.request = Some(cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx)
                    || v.shielded()
                    || !matches!(v.library.page, Page::Server)
                {
                    return;
                }
                let state = &mut v.library.server;
                let Some(panel) = &mut state.devices else {
                    return;
                };
                panel.request = None;
                match result {
                    Ok(Reply::Listed(rows)) => panel.set_rows(rows),
                    Ok(Reply::Revoked) => {
                        if let Some(target) = panel.target.take() {
                            panel.rows.retain(|d| d.id != target.id);
                        }
                        panel.revoked = true;
                    }
                    Ok(Reply::Verified(_, Err(Error::Auth))) => {
                        // The new grant was revoked between verification and
                        // listing. Do not persist it or discard the old session.
                        panel.error = Some(Error::Auth);
                        v.refresh_server(true, cx);
                    }
                    Ok(Reply::Verified(conn, rows)) => {
                        // Same pinned origin. Drop all work using the old shared
                        // grant before starting the normal catalog/links refresh.
                        panel.password = None;
                        match rows {
                            Ok(rows) => panel.set_rows(rows),
                            Err(e) => panel.error = Some(e),
                        }
                        state.transfer = Default::default();
                        state.live = None;
                        if state.remembered
                            && let Some(dir) = v.server_dir()
                            && conn.access.remember(&dir).is_err()
                        {
                            v.io.error = Some(Error::Device.message());
                        }
                        v.library.server.access = Some(conn.access.clone());
                        v.server_run(false, cx, move || Ok(conn));
                    }
                    Err(Error::Auth) if !verifying => v.server_denied(cx),
                    Err(e) => {
                        panel.error = Some(e);
                        if !verifying {
                            panel.target = None;
                            panel.rows.clear();
                        }
                    }
                }
                cx.notify();
            });
        }));
    }
}
