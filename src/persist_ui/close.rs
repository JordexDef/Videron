//! Continue a single native close even if a minimized window never repaints.
//! Local writers must finish. The network gets one short, shared deadline.
use super::*;
use std::time::Duration;

const NETWORK_WAIT: Duration = Duration::from_secs(2);

enum Wait {
    Local,
    Server {
        deadline: Instant,
        sent: bool,
        seq: u64,
        board: u64,
    },
}

impl Session {
    pub(crate) fn cancel_close_wait(&mut self) {
        self.close_wait = None;
        if self.closing {
            self.busy = None;
            self.closing = false;
        }
    }

    #[cfg(all(feature = "screenshots", windows))]
    pub(crate) fn waiting_to_close(&self) -> bool {
        self.close_wait.is_some()
    }
}

impl MapView {
    // GPUI can receive WM_ENDSESSION without WM_CLOSE. It releases every
    // window before awaiting quit observers, with only a short grace period.
    // Capture detached work now. Never publish over another writer, replace a
    // queued rename, or resurrect an explicitly discarded edit on shutdown.
    pub(crate) fn shutdown_checkpoint(&mut self, cx: &mut Context<Self>) -> Task<()> {
        // The normal close guard may already have released these. An OS
        // shutdown can bypass it entirely, even after the library closed.
        self.stop_mcp();
        self.library.voice = None;
        if self.io.closing
            || self.shielded()
            || session::pending(cx)
            || self.access.writing
            || self.io.busy.is_some()
            || self.io.auto.running
            || self.io.auto.error.is_some()
            || self.io.store.is_none()
        {
            return Task::ready(());
        }
        let captures = self.shutdown_captures(cx);
        let snapshot = self
            .io
            .store
            .as_ref()
            .filter(|_| !self.io.auto.staged() && self.io.dialog.is_none() && self.draft.is_none())
            .and_then(|store| {
                let layout = Layout::capture(&self.maps[FOLDERS..]);
                store.changed(&layout).then(|| (store.clone(), layout))
            });
        cx.background_spawn(async move {
            for capture in captures.into_iter().flatten() {
                let _ = capture.finish();
            }
            if let Some((store, layout)) = snapshot {
                let _ = store.checkpoint(&layout);
            }
        })
    }

    fn busy_before_close(&self) -> bool {
        self.io.busy.is_some() || (self.access.writing && !self.io.auto.running)
    }

    pub(super) fn defer_busy_close(&mut self, w: &Window, cx: &mut Context<Self>) -> bool {
        if !self.busy_before_close() {
            return false;
        }
        // Never carry a request made during unlocking into the new session.
        if !self.shielded() {
            self.wait_to_close(Wait::Local, w, cx);
        }
        true
    }

    pub(super) fn ready_to_exit(&mut self, w: &Window, cx: &mut Context<Self>) -> bool {
        let mut sent = false;
        if !self.pending_server_on_close(&mut sent, cx) {
            return true;
        }
        self.io.closing = true;
        self.io.busy = Some("Сверяю с сервером…");
        self.wait_to_close(
            Wait::Server {
                deadline: Instant::now() + NETWORK_WAIT,
                sent,
                seq: self.io.auto.seq,
                board: self.board.revision(),
            },
            w,
            cx,
        );
        cx.notify();
        false
    }

    fn wait_to_close(&mut self, mut wait: Wait, w: &Window, cx: &mut Context<Self>) {
        let ticket = session::epoch(cx);
        let window = w.window_handle();
        self.io.close_wait = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;
                let pending = window
                    .update(cx, |_, w, cx| {
                        view.update(cx, |v, cx| {
                            if !session::valid(ticket, cx) || v.shielded() {
                                v.io.cancel_close_wait();
                                return false;
                            }
                            match &mut wait {
                                Wait::Local => {
                                    if v.busy_before_close() {
                                        return true;
                                    }
                                    v.io.cancel_close_wait();
                                    // An operation needing a password, correction
                                    // or confirmation must keep its own dialog.
                                    if !v.io.blocked() && !(v.access.menu && v.io.error.is_some()) {
                                        v.resume_close(w, cx);
                                    }
                                }
                                Wait::Server {
                                    deadline,
                                    sent,
                                    seq,
                                    board,
                                } => {
                                    if v.io.auto.dirty()
                                        || v.io.auto.seq != *seq
                                        || v.board.revision() != *board
                                    {
                                        // A deferred editor callback arrived after
                                        // publication. Save this revision as well.
                                        v.io.cancel_close_wait();
                                        v.resume_close(w, cx);
                                    } else if Instant::now() < *deadline
                                        && v.pending_server_on_close(sent, cx)
                                    {
                                        return true;
                                    } else {
                                        v.io.cancel_close_wait();
                                        v.finish_close(w, cx);
                                    }
                                }
                            }
                            false
                        })
                        .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if !pending {
                    break;
                }
            }
        }));
    }
}
