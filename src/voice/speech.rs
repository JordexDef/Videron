//! A capture owns its worker, permission request, and the sole receiver.
//! Audio stays on the native side. The UI can cancel even during model setup.
use super::{
    Devices, Failure, Language, Meter, Mode, Preferences, assets, capture, decode::Decoder,
};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum Event {
    Offer {
        bytes: u64,
        preview: bool,
        alternate: bool,
    },
    Progress(u64),
    Loading,
    Opening {
        name: String,
        number: usize,
    },
    Listening,
    Level(u8),
    Text(String, bool),
    Ready,
    Done,
    Input(Failure),
    Error(&'static str),
}

pub type Events = async_channel::Receiver<Event>;
type Output = async_channel::Sender<Event>;
const CLOSED: &str = "Диктовка отменена";
pub struct Session {
    cancel: Arc<AtomicBool>,
    meter: Arc<Meter>,
    stop: Arc<AtomicBool>,
    confirm: mpsc::Sender<bool>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.meter.cancelled.store(true, Ordering::Release);
    }
}
impl Session {
    pub fn confirm(&self, alternate: bool) {
        let _ = self.confirm.send(alternate);
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
    fn spawn(
        worker: impl FnOnce(Run) -> Result<Event, &'static str> + Send + 'static,
    ) -> Result<(Self, Events), &'static str> {
        let (confirm, wait) = mpsc::channel();
        let (out, events) = async_channel::bounded(12);
        let session = Self {
            cancel: Default::default(),
            stop: Default::default(),
            meter: Default::default(),
            confirm,
        };
        let run = Run {
            cancel: session.cancel.clone(),
            stop: session.stop.clone(),
            meter: session.meter.clone(),
            wait,
            out: out.clone(),
        };
        std::thread::Builder::new()
            .name("dictation".into())
            .spawn(move || {
                let end = worker(run).unwrap_or_else(Event::Error);
                let _ = out.send_blocking(end);
            })
            .map_err(|_| "Не удалось запустить голосовой ввод")?;
        Ok((session, events))
    }
    pub fn start(
        root: PathBuf,
        prefs: Preferences,
        install_only: bool,
    ) -> Result<(Self, Events), &'static str> {
        Self::spawn(move |run| run.start(root, prefs, install_only))
    }

    #[cfg(feature = "screenshots")]
    #[doc(hidden)]
    pub fn simulate(install_only: bool) -> Result<(Self, Events), &'static str> {
        Self::spawn(move |run| {
            run.offer(60_234_346, false)?;
            run.send(Event::Progress(30_117_173))?;
            // Simulate a network failure partway through the primary source.
            run.approve(91_289_240, false, true)?;
            run.send(Event::Progress(0))?;
            if install_only {
                return Ok(Event::Ready);
            }
            run.send(Event::Opening {
                name: "Студийный микрофон USB".into(),
                number: 2,
            })?;
            run.send(Event::Listening)?;
            run.send(Event::Level(67))?;
            run.send(Event::Text("Утром встретиться у".into(), false))?;
            while !run.stop.load(Ordering::Acquire) {
                run.check()?;
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(120));
            run.send(Event::Text("Утром встретиться у маяка".into(), true))?;
            Ok(Event::Done)
        })
    }
}
struct Run {
    cancel: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    meter: Arc<Meter>,
    wait: mpsc::Receiver<bool>,
    out: Output,
}
impl Run {
    fn check(&self) -> Result<(), &'static str> {
        if self.cancel.load(Ordering::Acquire) || self.out.is_closed() {
            Err(CLOSED)
        } else {
            Ok(())
        }
    }
    fn send(&self, event: Event) -> Result<(), &'static str> {
        self.check()?;
        self.out.send_blocking(event).map_err(|_| CLOSED)
    }
    fn offer(&self, bytes: u64, preview: bool) -> Result<(), &'static str> {
        self.approve(bytes, preview, false)
    }
    fn approve(&self, bytes: u64, preview: bool, alternate: bool) -> Result<(), &'static str> {
        self.send(Event::Offer {
            bytes,
            preview,
            alternate,
        })?;
        // Never interpret a second click on the original download as
        // acceptance of a different source or transfer size.
        while self.wait.recv().map_err(|_| CLOSED)? != alternate {
            self.check()?;
        }
        self.check()
    }
    fn start(
        self,
        root: PathBuf,
        prefs: Preferences,
        install_only: bool,
    ) -> Result<Event, &'static str> {
        let mode = prefs.effective_mode();
        let preview = prefs.language != Language::Auto && mode != Mode::Live && prefs.preview;
        let mut input = None;
        if !install_only {
            let devices: Devices = match super::devices() {
                Ok(d) => d,
                Err(error) => return Ok(Event::Input(error)),
            };
            let Some((number, chosen)) = devices.selected_numbered(prefs.device.as_deref()) else {
                return Ok(Event::Input(if prefs.device.is_some() {
                    Failure::Disconnected
                } else {
                    Failure::Unavailable
                }));
            };
            input = Some((number, chosen.clone()));
        }
        self.check()?;
        let engines = match assets::prepare(&root, prefs.language, mode, preview, &self.cancel)? {
            assets::Prepared::Ready(engines) => engines,
            assets::Prepared::Download(plan) => {
                let bytes = plan.bytes;
                let preview = plan.preview && mode != Mode::Live;
                self.offer(bytes, preview)?;
                self.send(Event::Progress(0))?;
                let mut last = Instant::now();
                assets::install(
                    plan,
                    &self.cancel,
                    |bytes| {
                        self.approve(bytes, preview, true)?;
                        self.send(Event::Progress(0))
                    },
                    |done, bytes| {
                        if last.elapsed() >= Duration::from_millis(100) || done == bytes {
                            let _ = self.out.try_send(Event::Progress(done.min(bytes)));
                            last = Instant::now();
                        }
                    },
                )?
            }
        };
        self.check()?;
        let Some((number, chosen)) = input else {
            return Ok(Event::Ready);
        };
        self.send(Event::Loading)?;
        let mut decoder = Decoder::new(engines, prefs.language, mode, self.cancel.clone())?;
        self.send(Event::Opening {
            name: chosen.name,
            number,
        })?;
        // Pin the actual input shown to the user for this session, even
        // if the system default changes while the model is loading.
        let (stream, audio) = match capture::open(Some(&chosen.id), self.meter.clone()) {
            Ok(pair) => pair,
            Err(e) => return Ok(Event::Input(e)),
        };
        self.send(Event::Listening)?;
        let mut stream = Some(stream);
        let mut last_sample = Instant::now();
        let mut last_read = last_sample;
        let mut last_level = None;
        let mut error = None;
        let mut emit = |text: &str, final_phrase: bool| {
            if final_phrase {
                let _ = self.send(Event::Text(text.to_owned(), true));
            } else {
                let _ = self.out.try_send(Event::Text(text.to_owned(), false));
            }
        };
        loop {
            self.check()?;
            if stream.is_some() {
                if let Some(&failure) = self.meter.failure.get() {
                    error = Some(failure);
                }
                if error.is_some() || self.stop.load(Ordering::Acquire) {
                    drop(stream.take());
                }
            }
            match audio.recv_timeout(super::TICK) {
                Ok(chunk) => {
                    last_sample = Instant::now();
                    decoder.push(&chunk, &mut emit)?;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if stream.is_some() {
                        error = Some(Failure::Disconnected);
                    }
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if stream.is_none() {
                        break;
                    }
                    if last_sample.elapsed() > super::STALLED {
                        error = Some(Failure::Timeout);
                        break;
                    }
                    decoder.push(&[], &mut emit)?;
                }
            }
            if last_read.elapsed() >= super::TICK {
                if let Some(level) = self.meter.read_level() {
                    let bars = u16::from(level).div_ceil(10);
                    if Some(bars) != last_level && self.out.try_send(Event::Level(level)).is_ok() {
                        last_level = Some(bars);
                    }
                }
                last_read = Instant::now();
            }
        }
        drop(stream);
        self.check()?;
        decoder.finish(&mut emit)?;
        Ok(error
            .or(self.meter.failure.get().copied())
            .map_or(Event::Done, Event::Input))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_a_download_offer_does_not_consent() {
        let (session, events) = Session::spawn(|run| {
            run.offer(10, false)?;
            panic!("download cannot start without consent");
        })
        .unwrap();
        assert!(matches!(
            events.recv_blocking(),
            Ok(Event::Offer { bytes: 10, .. })
        ));
        drop(session);
        assert!(matches!(events.recv_blocking(), Ok(Event::Error(CLOSED))));
    }
    #[test]
    fn queued_primary_click_cannot_approve_a_mirror() {
        let (session, events) = Session::spawn(|run| {
            run.offer(10, false)?;
            run.approve(18, false, true)?;
            Ok(Event::Ready)
        })
        .unwrap();
        assert!(matches!(
            events.recv_blocking(),
            Ok(Event::Offer {
                alternate: false,
                ..
            })
        ));
        session.confirm(false);
        session.confirm(false);
        assert!(matches!(
            events.recv_blocking(),
            Ok(Event::Offer {
                alternate: true,
                bytes: 18,
                ..
            })
        ));
        drop(session);
        assert!(matches!(events.recv_blocking(), Ok(Event::Error(CLOSED))));
    }

    #[test]
    fn stop_flushes_one_final_before_done() {
        let (session, events) = Session::spawn(|run| {
            run.offer(1, false)?;
            run.send(Event::Listening)?;
            while !run.stop.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            run.send(Event::Text("запись".into(), true))?;
            Ok(Event::Done)
        })
        .unwrap();
        assert!(matches!(events.recv_blocking(), Ok(Event::Offer { .. })));
        session.confirm(false);
        assert!(matches!(events.recv_blocking(), Ok(Event::Listening)));
        session.stop();
        session.stop();
        assert!(matches!(events.recv_blocking(),Ok(Event::Text(s,true)) if s=="запись"));
        assert!(matches!(events.recv_blocking(), Ok(Event::Done)));
        assert!(events.recv_blocking().is_err());
    }
}
