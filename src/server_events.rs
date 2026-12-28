//! A long poll only wakes the ordinary, version-checked exchange. There is
//! never a second writer, nor any metadata from a wait installed in the cache.
use super::*;
use videron_map::sync_server::project::EventCancel;

const SAFETY_CHECK: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Events {
    wait: Option<EventCancel>,
    // Set only between an event and the exchange that covers it.
    pub(super) triggered: Option<String>,
    retry: Option<Instant>,
}

impl Transfer {
    pub(crate) fn listening(&self) -> bool {
        self.events.wait.is_some()
    }

    pub(crate) fn reconnected(&mut self) {
        self.events.retry = None;
        self.events.triggered = None;
    }

    pub(crate) fn stop_listening(&mut self) {
        if let Some(wait) = self.events.wait.take() {
            wait.stop();
        }
    }

    fn listen_from(&mut self) -> Option<String> {
        let cursor = self.cache.cursor(self.link.as_ref()?)?;
        // A server or relay which returns stale notifications must not
        // accidentally turn the long poll into a tight request loop.
        if self.events.triggered.take().as_deref() == Some(cursor) {
            self.events.retry = Some(Instant::now() + SAFETY_CHECK);
        }
        if self
            .events
            .retry
            .is_some_and(|retry| retry > Instant::now())
        {
            return None;
        }
        Some(cursor.to_owned())
    }
}

impl MapView {
    // The local folder still has its own probe. Skip network polling while
    // notifications are healthy, except for a periodic safety check.
    pub(crate) fn project_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let t = &self.library.server.transfer;
        if t.busy {
            return true;
        }
        if t.listening()
            && t.checked.is_some_and(|c| c.elapsed() < SAFETY_CHECK)
            && self.io.store.as_ref().is_some_and(|s| t.cache.confirmed(s))
        {
            return false;
        }
        self.poll_project(false, cx)
    }

    pub(super) fn listen_project(&mut self, cx: &mut Context<Self>) {
        if !self.library.server.online()
            || self.io.closing
            || self.shielded()
            || session::pending(cx)
        {
            return;
        }
        let Some(dir) = self.server_dir() else { return };
        let state = &mut self.library.server;
        if state
            .transfer
            .link
            .as_ref()
            .is_some_and(|l| !state.permits(l))
        {
            return;
        }
        let t = &mut state.transfer;
        if t.busy || t.listening() || t.error.is_some() {
            return;
        }
        let Some(cursor) = t.listen_from() else {
            return;
        };
        let (Some(link), Some(access), Some(store)) = (&t.link, &state.access, &self.io.store)
        else {
            return;
        };
        if !link.matches(store) {
            return;
        }
        let project = Project::new(&dir, access, link.id(), t.cancel.clone());
        let ticket = session::epoch(cx);
        let token = EventCancel::default();
        let receiver = token.clone();
        let (send, receive) = async_channel::bounded(1);
        // A blocking HTTP wait must not occupy a GPUI worker, especially
        // on two-core machines. Cancellation shuts down just this socket.
        if std::thread::Builder::new()
            .name("videron-events".into())
            .spawn(move || {
                let started = Instant::now();
                let result = project.wait_change(&cursor, &receiver);
                let _ = send.try_send((result, cursor, started.elapsed()));
            })
            .is_err()
        {
            t.events.retry = Some(Instant::now() + SAFETY_CHECK);
            return;
        }
        t.events.wait = Some(token.clone());
        cx.spawn(async move |view, cx| {
            let response = receive.recv().await;
            let _ = view.update(cx, |v, cx| {
                if token.stopped() || !session::valid(ticket, cx) {
                    return;
                }
                let t = &mut v.library.server.transfer;
                t.events.wait = None;
                let Ok((result, cursor, duration)) = response else {
                    return;
                };
                match result {
                    Ok(true) => {
                        #[cfg(feature = "screenshots")]
                        {
                            t.notified_at = Some(Instant::now());
                        }
                        t.events.triggered = Some(cursor);
                        cx.notify();
                        v.wake_project(cx);
                    }
                    Ok(false) if duration >= Duration::from_secs(1) => v.listen_project(cx),
                    Err(Error::Auth) => v.server_denied(cx),
                    Err(Error::Cancelled) => {}
                    Ok(false)
                    | Err(Error::Missing | Error::Protocol | Error::Legacy | Error::Rate) => {
                        t.events.retry = Some(Instant::now() + SAFETY_CHECK);
                    }
                    Err(_) => {
                        // Test connectivity through the ordinary exchange. A
                        // dropped wait alone is not a failed save.
                        t.events.retry = Some(Instant::now() + Duration::from_secs(4));
                        v.wake_project(cx);
                    }
                }
            });
        })
        .detach();
    }

    fn wake_project(&mut self, cx: &mut Context<Self>) {
        if self.poll_project(false, cx) || !self.library.server.online() {
            return;
        }
        // Briefly defer if a save, menu operation, or local reconciliation
        // is in progress. Never apply a stale projection over a draft.
        let token = self.library.server.transfer.cancel.clone();
        let ticket = session::epoch(cx);
        cx.spawn(async move |view, cx| {
            for delay in [80, 160, 320, 640, 1280] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                if view
                    .update(cx, |v, cx| {
                        token.stopped()
                            || !session::valid(ticket, cx)
                            || !v.library.server.online()
                            || v.library.server.transfer.listening()
                            || v.poll_project(false, cx)
                    })
                    .unwrap_or(true)
                {
                    break;
                }
            }
        })
        .detach();
    }
}
