//! Device-local input check. Never expose a raw sample buffer to the UI.
//! Enumeration and acquiring/closing the stream take place off the UI thread.
mod assets;
mod capture;
mod decode;
mod native;
mod preferences;
#[cfg(test)]
mod real_test;
pub mod speech;
pub use preferences::{Language, Mode, Preferences};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    pub inputs: Vec<Device>,
    pub default: Option<String>,
}

impl Devices {
    fn normalized(mut self) -> Self {
        let mut ids = std::collections::HashSet::new();
        self.inputs
            .retain(|d| preferences::valid_id(&d.id) && ids.insert(d.id.clone()));
        self.default = self.default.filter(|id| ids.contains(id));
        // Preserve empty names for the UI to label in the current locale.
        for d in &mut self.inputs {
            d.name = d.name.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        self
    }

    pub fn selected(&self, chosen: Option<&str>) -> Option<&Device> {
        self.selected_numbered(chosen).map(|(_, input)| input)
    }

    /// The one-based input number matches the picker, excluding its system row.
    pub fn selected_numbered(&self, chosen: Option<&str>) -> Option<(usize, &Device)> {
        let id = chosen.or(self.default.as_deref())?;
        self.inputs
            .iter()
            .enumerate()
            .find(|(_, d)| d.id == id)
            .map(|(i, d)| (i + 1, d))
    }
}

pub fn devices() -> Result<Devices, Failure> {
    native::devices().map(Devices::normalized)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Failure {
    Unavailable,
    Denied,
    Busy,
    Unsupported,
    Overrun,
    Disconnected,
    Backend,
    Timeout,
}

// The callback only computes mean square. Merge the loudest callback in
// each UI interval, including silent buffers. 0 = no callback, 1 = silence.
#[derive(Default)]
pub struct Meter {
    peak: AtomicU32,
    cancelled: AtomicBool,
    failure: OnceLock<Failure>,
}
impl Meter {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn push(&self, samples: impl Iterator<Item = f32>) {
        let mut sum = 0.0_f64;
        let mut count = 0usize;
        for value in samples {
            if value.is_finite() {
                let v = f64::from(value.clamp(-1., 1.));
                sum += v * v;
                count += 1;
            }
        }
        if count > 0 {
            self.peak.fetch_max(
                1 + ((sum / count as f64) as f32).to_bits(),
                Ordering::Relaxed,
            );
        }
    }

    fn fail(&self, failure: Failure) {
        let _ = self.failure.set(failure);
    }

    /// 0..100 over -60..0 dBFS. Never log or retain the samples.
    pub fn read_level(&self) -> Option<u8> {
        let power = f32::from_bits(self.peak.swap(0, Ordering::Relaxed).checked_sub(1)?);
        Some(((1. + power.max(1e-6).log10() / 6.).clamp(0., 1.) * 100.).round() as u8)
    }
}

const TICK: Duration = Duration::from_millis(50);
const STALLED: Duration = Duration::from_secs(4);

/// Dropping the owner wakes the native thread immediately, even in silence.
/// There is one bounded slot for the latest level or terminal error.
pub struct Probe {
    _stop: mpsc::Sender<()>,
    meter: Arc<Meter>,
}
impl Drop for Probe {
    fn drop(&mut self) {
        self.meter.cancelled.store(true, Ordering::Release);
    }
}
pub type Events = async_channel::Receiver<Result<u8, Failure>>;

impl Probe {
    pub fn open(selected: Option<String>) -> Result<(Self, Events), Failure> {
        Self::start(
            move |meter| native::open(selected.as_deref(), meter),
            STALLED,
        )
    }

    fn start<S>(
        open: impl FnOnce(Arc<Meter>) -> Result<S, Failure> + Send + 'static,
        timeout: Duration,
    ) -> Result<(Self, Events), Failure> {
        Self::start_meter(open, timeout, Arc::new(Meter::default()))
    }

    fn start_meter<S>(
        open: impl FnOnce(Arc<Meter>) -> Result<S, Failure> + Send + 'static,
        timeout: Duration,
        meter: Arc<Meter>,
    ) -> Result<(Self, Events), Failure> {
        let (stop, shutdown) = mpsc::channel::<()>();
        let owner = meter.clone();
        let (send, events) = async_channel::bounded(1);
        std::thread::Builder::new()
            .name("input-meter".into())
            .spawn(move || {
                if shutdown
                    .try_recv()
                    .is_err_and(|e| e == mpsc::TryRecvError::Disconnected)
                {
                    return;
                }
                let stream = match open(meter.clone()) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = send.force_send(Err(e));
                        return;
                    }
                };
                let mut last_buffer = Instant::now();
                let mut last = None;
                let failure = loop {
                    if shutdown.recv_timeout(TICK) != Err(mpsc::RecvTimeoutError::Timeout)
                        || send.is_closed()
                    {
                        break None;
                    }
                    if let Some(&error) = meter.failure.get() {
                        break Some(error);
                    }
                    let Some(level) = meter.read_level() else {
                        if last_buffer.elapsed() >= timeout {
                            break Some(Failure::Timeout);
                        }
                        continue;
                    };
                    last_buffer = Instant::now();
                    // Quick attack, slower decay. Skip redundant paints for a steady signal.
                    let value = level.max(last.unwrap_or(0u8).saturating_sub(8));
                    if last != Some(value) {
                        if send.force_send(Ok(value)).is_err() {
                            break None;
                        }
                        last = Some(value);
                    }
                };
                drop(stream);
                if let Some(e) = failure {
                    let _ = send.force_send(Err(e));
                }
            })
            .map_err(|_| Failure::Backend)?;
        Ok((
            Self {
                _stop: stop,
                meter: owner,
            },
            events,
        ))
    }

    #[cfg(feature = "screenshots")]
    #[doc(hidden)]
    pub fn simulated(levels: Arc<Meter>) -> Result<(Self, Events), Failure> {
        Self::start_meter(move |_| Ok(()), STALLED, levels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn list_has_stable_ids_with_no_silent_fallback() {
        let inputs = [
            ("a", " "),
            ("a", "clone"),
            ("", "bad"),
            ("b", "  USB\n Mic   "),
        ]
        .into_iter()
        .map(|(id, name)| Device {
            id: id.into(),
            name: name.into(),
        })
        .collect();
        let devices = Devices {
            inputs,
            default: Some("b".into()),
        }
        .normalized();
        assert_eq!(devices.inputs.len(), 2);
        assert_eq!(devices.selected(None).unwrap().name, "USB Mic");
        let (number, unnamed) = devices.selected_numbered(Some("a")).unwrap();
        assert_eq!(number, 1);
        assert!(unnamed.name.is_empty());
        assert_eq!(devices.selected_numbered(None).unwrap().0, 2);
        assert_eq!(devices.selected(Some("gone")), None);
    }

    #[test]
    fn meter_separates_silence_from_a_dead_stream_and_retains_short_peaks() {
        let m = Meter::default();
        m.push([f32::NAN, f32::INFINITY].into_iter());
        assert_eq!(m.read_level(), None);
        m.push([0., 0.].into_iter());
        assert_eq!(m.read_level(), Some(0));
        m.push([0.1, -0.1].into_iter());
        m.push([0.01, -0.01].into_iter());
        assert_eq!(m.read_level(), Some(67));
        m.push([1., -2.].into_iter());
        assert_eq!(m.read_level(), Some(100));
        assert_eq!(m.read_level(), None);
    }

    #[test]
    #[ignore = "enumerate native input devices without starting a stream"]
    fn enumerate_native_inputs() {
        let inputs = devices().unwrap();
        println!(
            "input devices {} default {}",
            inputs.inputs.len(),
            inputs.selected(None).is_some()
        );
    }

    struct Stream(mpsc::Sender<()>);
    impl Drop for Stream {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }

    #[test]
    fn closing_during_startup_releases_late_handle_and_never_queues_audio() {
        let (entered, opening) = channel();
        let (allow, rx) = channel();
        let (closed, end) = channel();
        let (probe, levels) = Probe::start(
            move |meter| {
                entered.send(()).unwrap();
                rx.recv().unwrap();
                assert!(meter.cancelled());
                meter.push([1.].into_iter());
                Ok(Stream(closed))
            },
            STALLED,
        )
        .unwrap();
        opening.recv_timeout(STALLED).unwrap();
        drop(probe);
        allow.send(()).unwrap();
        end.recv_timeout(STALLED).unwrap();
        assert!(levels.recv_blocking().is_err());
    }

    #[test]
    fn unplug_and_stall_release_stream_before_notifying_ui() {
        for expected in [Failure::Disconnected, Failure::Timeout] {
            let (closed, end) = channel();
            let (send, recv) = channel();
            let (_probe, levels) = Probe::start(
                move |meter| {
                    meter.push([0.5].into_iter());
                    send.send(meter).unwrap();
                    Ok(Stream(closed))
                },
                Duration::from_millis(300),
            )
            .unwrap();
            let meter = recv.recv_timeout(STALLED).unwrap();
            assert!(matches!(levels.recv_blocking(), Ok(Ok(90))));
            if expected == Failure::Disconnected {
                meter.fail(expected);
            }
            assert_eq!(levels.recv_blocking(), Ok(Err(expected)));
            assert_eq!(end.try_recv(), Ok(()));
            assert!(levels.recv_blocking().is_err());
        }
    }

    #[test]
    fn permission_denial_and_device_contention_are_distinct() {
        for reason in [Failure::Denied, Failure::Busy, Failure::Unavailable] {
            let (_probe, events) = Probe::start(move |_| Err::<(), _>(reason), STALLED).unwrap();
            assert_eq!(events.recv_blocking(), Ok(Err(reason)));
            assert!(events.recv_blocking().is_err());
        }
    }
}
