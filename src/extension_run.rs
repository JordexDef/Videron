//! One WebView, event queue and capability per approved invocation. Everything
//! received from the renderer is untrusted, even messages sent by the SDK.
use super::*;
use serde_json::{Value, json};
use std::cell::Cell;
use videron_map::extensions::Request;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use videron_map::extensions::webkit::Host;
#[cfg(windows)]
use videron_map::extensions::windows::Host;

#[cfg(windows)]
const FAILED: &str = "Не удалось запустить расширение. Проверьте манифест и наличие WebView2";
#[cfg(not(windows))]
const FAILED: &str = "Не удалось запустить изолированное окно расширения";
const BUSY: &str = "Идёт сохранение. Повторите команду позже";
pub(crate) struct Running {
    pub index: usize,
    host: Host,
    id: Rc<()>,
    grant: Grant,
    phase: Phase,
    dark: Cell<bool>,
}
#[derive(PartialEq)]
enum Phase {
    Opening,
    Booting,
    Preparing,
    Ready,
}

fn theme(dark: bool) -> &'static str {
    if dark { "dark" } else { "light" }
}
impl Running {
    fn send(&self, msg: &Value) -> Result<(), &'static str> {
        self.host.send(&msg.to_string()).map_err(|_| FAILED)
    }
    fn begin(&mut self, data: String, dark: bool) -> Result<(), &'static str> {
        self.send(&json!({"type":"videron:theme","theme":theme(dark)}))?;
        self.host.send_owned(data).map_err(|_| FAILED)?;
        if let Some(cmd) = &self.grant.command {
            self.send(&json!({"type":"videron:command","id":cmd,"noteId":self.grant.target()}))?;
        }
        self.dark.set(dark);
        self.phase = Phase::Ready;
        Ok(())
    }
    pub(super) fn reply(&self, request: &str, result: Result<Value, &'static str>) {
        let mut msg = json!({"type":"videron:response","requestId":request});
        match result {
            Ok(value) => msg["result"] = value,
            Err(error) => msg["error"] = error.into(),
        }
        let _ = self.send(&msg);
    }
}
impl Panel {
    pub(in crate::extension_ui) fn run_id(&self) -> Option<&Rc<()>> {
        match &self.screen {
            Screen::Running(run) => Some(&run.id),
            _ => None,
        }
    }
    pub(crate) fn run_status(&self, dark: bool) -> &'static str {
        if let Screen::Running(run) = &self.screen
            && run.phase == Phase::Ready
        {
            if run.dark.replace(dark) != dark {
                let _ = run.send(&json!({"type":"videron:theme","theme":theme(dark)}));
            }
            "Окно расширения открыто"
        } else {
            "Подключаю расширение…"
        }
    }
}

impl MapView {
    pub(super) fn launch_extension(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let handle = w.window_handle().downcast::<MapView>().ok_or(FAILED)?;
        let ticket = session::epoch(cx);
        let dark = self.dark(w);
        let panel = self.library.extensions.as_mut().ok_or(CLOSED)?;
        let Screen::Ask(index, grant) = &panel.screen else {
            return Err(CLOSED);
        };
        let view = &panel.views[*index];
        if !view.enabled
            || (grant.target().is_some()
                && panel
                    .target_kind(self.io.store.as_ref().ok_or(CLOSED)?)
                    .is_none())
        {
            return Err(CLOSED);
        }
        let id = Rc::new(());
        let manager = panel.id.clone();
        let (tx, rx) = async_channel::bounded(32);
        let host = Host::open(
            include_str!("extensions/host.html").to_owned(),
            move |payload| {
                if tx.try_send(payload).is_err() {
                    tx.close();
                }
            },
        )
        .map_err(|_| FAILED)?;
        let Screen::Ask(index, grant) = std::mem::replace(&mut panel.screen, Screen::List) else {
            return Err(CLOSED);
        };
        panel.set(Screen::Running(Running {
            index,
            host,
            id: id.clone(),
            grant,
            phase: Phase::Opening,
            dark: Cell::new(dark),
        }));
        cx.spawn(async move |_, cx| {
            loop {
                let msg = rx
                    .recv()
                    .await
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok());
                if !handle
                    .update(cx, |v, w, cx| {
                        if !v
                            .active_extensions(&manager, ticket, cx)
                            .and_then(|p| p.run_id())
                            .is_some_and(|r| Rc::ptr_eq(r, &id))
                        {
                            return false;
                        }
                        match msg.as_ref().map(|m| v.extension_event(m, w, cx)) {
                            Some(Ok(())) => (),
                            result => {
                                if let Some(panel) = v.library.extensions.as_mut() {
                                    panel.back();
                                }
                                v.io.error = Some(result.and_then(Result::err).unwrap_or(FAILED));
                            }
                        }
                        cx.notify();
                        v.library
                            .extensions
                            .as_ref()
                            .and_then(Panel::run_id)
                            .is_some_and(|r| Rc::ptr_eq(r, &id))
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }

    fn extension_event(
        &mut self,
        msg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let dark = self.dark(w);
        let store = self.io.store.as_ref().ok_or(CLOSED)?;
        let panel = self.library.extensions.as_mut().ok_or(CLOSED)?;
        let Screen::Running(run) = &mut panel.screen else {
            return Err(CLOSED);
        };
        let manifest = &panel.views[run.index];
        if !manifest.enabled || self.archive.version.is_some() {
            return Err(CLOSED);
        }
        match msg["type"].as_str() {
            Some("videron:back") => {
                panel.back();
            }
            Some("videron:error") => return Err(FAILED),
            Some("videron:host-ready") if run.phase == Phase::Opening => {
                run.send(&json!({"type":"videron:init","html":manifest.html,"theme":theme(dark)}))?;
                run.phase = Phase::Booting;
            }
            Some("videron:ready") if run.phase == Phase::Booting => {
                if run
                    .grant
                    .target()
                    .is_some_and(|id| store.extension_note_type(id).is_none())
                {
                    return Err(CLOSED);
                }
                let revision = self.board.revision();
                let layout = Layout::capture(&self.maps[FOLDERS..]);
                let store = store.clone();
                let locale = self.library.language.locale().to_owned();
                let manager = panel.id.clone();
                let id = run.id.clone();
                let ticket = session::epoch(cx);
                let handle = w.window_handle().downcast::<MapView>().ok_or(FAILED)?;
                run.phase = Phase::Preparing;
                let task = cx.background_spawn(async move {
                    let data = store.extension_snapshot_for(&layout).map(|mut data| {
                        data["type"] = "videron:data".into();
                        data["apiVersion"] = 1.into();
                        data["language"] = locale.into();
                        data.to_string()
                    });
                    (store, data)
                });
                cx.spawn(async move |_, cx| {
                    let (snapshot, data) = task.await;
                    let _ = handle.update(cx, |v, w, cx| {
                        let current = v.board.revision() == revision
                            && v.io
                                .store
                                .as_ref()
                                .is_some_and(|s| s.same_snapshot(&snapshot))
                            && v.archive.version.is_none();
                        let dark = v.dark(w);
                        let Some(panel) = v.active_extensions(&manager, ticket, cx) else {
                            return;
                        };
                        let Screen::Running(run) = &mut panel.screen else {
                            return;
                        };
                        if !Rc::ptr_eq(&run.id, &id) || run.phase != Phase::Preparing {
                            return;
                        }
                        // Never deliver a stale projection, even to a reopened
                        // instance of the same view. A lock revokes the ticket.
                        let result = if current && panel.views[run.index].enabled {
                            data.and_then(|payload| run.begin(payload, dark))
                        } else {
                            Err(CLOSED)
                        };
                        if let Err(e) = result {
                            panel.back();
                            v.io.error = Some(e)
                        }
                        cx.notify()
                    });
                })
                .detach();
            }
            Some("videron:open-note") if run.phase == Phase::Ready && !self.io.blocked() => {
                if let Some(id) = msg["id"].as_str().filter(|id| store.extension_visible(id)) {
                    self.dismiss_session_menu(w, cx);
                    self.open_target(id, w, cx);
                }
            }
            Some("videron:request") if run.phase == Phase::Ready => {
                let Some(request) = msg["requestId"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 128)
                else {
                    return Ok(());
                };
                if self.io.blocked() || panel.pending_create.is_some() {
                    run.reply(request, Err(BUSY));
                    return Ok(());
                }
                let kind = run
                    .grant
                    .target()
                    .and_then(|id| store.extension_note_type(id));
                match run.grant.authorize(msg, kind) {
                    Err(e) => run.reply(request, Err(e)),
                    Ok(Request::Read(id)) => {
                        let result = store.extension_read(id);
                        if !session::pending(cx) {
                            run.reply(request, result);
                        }
                    }
                    Ok(Request::Append(id, text)) => {
                        let id = id.to_owned();
                        let result = self.extension_append(&id, text, w, cx);
                        if let Some(Panel {
                            screen: Screen::Running(run),
                            ..
                        }) = &self.library.extensions
                        {
                            run.reply(request, result.map(|_| json!({"id":id})));
                        }
                    }
                    Ok(Request::Create(title, text)) => {
                        panel.pending_create = Some(request.to_owned());
                        self.create_entry(
                            title.to_owned(),
                            NewBody::Extension(text.to_owned()),
                            cx,
                        );
                    }
                }
            }
            _ => (),
        }
        Ok(())
    }

    fn extension_append(
        &mut self,
        id: &str,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let body = self
            .io
            .store
            .as_ref()
            .ok_or(CLOSED)?
            .extension_append_body(id, text)?;
        // open_target normally refuses modal navigation. Keep the manager out
        // of the normal navigation cleanup until the target is active.
        let panel = self.library.extensions.take();
        self.access.menu = false;
        let editor = self.open_target(id, w, cx);
        self.library.extensions = panel;
        self.library.page = Page::Extensions;
        self.access.menu = true;
        self.focus.focus(w, cx);
        let editor = editor.ok_or(CLOSED)?;
        editor.update(cx, |ed, cx| ed.extension_append(body, cx))?;
        self.persist_editor(&editor, None, cx)
    }
}
