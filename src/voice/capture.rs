//! A single CPAL producer and a single offline decoder. Audio stays in memory.
//! The callback never waits on the decoder or allocates new sample buffers.
use super::{Failure, Meter, native};
use cpal::{FromSample, Sample, SizedSample};
use std::ops::Deref;
use std::sync::{
    Arc,
    mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
};
use zeroize::Zeroize;

const RATE: u32 = 16_000;
const PACKET: usize = 640; // 40 ms
const CAPACITY: usize = RATE as usize * 15 / PACKET;

/// Drop the stream to stop, then drain the receiver before finalizing speech.
/// Setting meter.cancelled first discards the unfinished packet instead.
pub(super) fn open(
    selected: Option<&str>,
    meter: Arc<Meter>,
) -> Result<(impl Sized + use<>, Receiver<Chunk>), Failure> {
    let (output, input) = sync_channel(CAPACITY);
    let stream = native::open_input(selected, meter, Some(output))?;
    Ok((stream, input))
}

pub(super) struct Chunk {
    pcm: [i16; PACKET],
    len: usize,
}

impl Default for Chunk {
    fn default() -> Self {
        Self {
            pcm: [0; PACKET],
            len: 0,
        }
    }
}

impl Deref for Chunk {
    type Target = [i16];
    fn deref(&self) -> &[i16] {
        &self.pcm[..self.len]
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        self.pcm.zeroize();
    }
}

pub(super) struct Encoder {
    meter: Arc<Meter>,
    tx: SyncSender<Chunk>,
    packet: Chunk,
    rate: u32,
    phase: u32,
    sum: f64,
    last: Option<f64>,
    power: Box<[f32]>,
    attack: f32,
    selected: usize,
}

impl Encoder {
    pub(super) fn new(
        rate: u32,
        channels: u16,
        meter: Arc<Meter>,
        tx: SyncSender<Chunk>,
    ) -> Result<Self, Failure> {
        if !(4_000..=768_000).contains(&rate) || !(1..=64).contains(&channels) {
            return Err(Failure::Unsupported);
        }
        Ok(Self {
            meter,
            tx,
            packet: Chunk::default(),
            rate,
            phase: 0,
            sum: 0.,
            last: None,
            power: vec![0.; usize::from(channels)].into_boxed_slice(),
            attack: 50. / rate as f32,
            selected: 0,
        })
    }

    pub(super) fn push<T: SizedSample>(&mut self, data: &[T])
    where
        f32: FromSample<T>,
    {
        let channels = self.power.len();
        if !data.len().is_multiple_of(channels) {
            self.meter.fail(Failure::Backend);
            return;
        }
        let sample = |value: T| {
            let f = f32::from_sample(value);
            if f.is_finite() { f.clamp(-1., 1.) } else { 0. }
        };
        for frame in data.chunks_exact(channels) {
            // Some interfaces feed one channel only, others duplicate a
            // microphone with opposite polarity. Track strongest RMS over
            // ~20 ms, switching only at a 3 dB advantage to avoid chatter.
            if channels > 1 {
                let mut best = self.selected;
                for (i, &value) in frame.iter().enumerate() {
                    let x = sample(value);
                    let old = self.power[i];
                    self.power[i] = (old + self.attack * (x * x - old)).max(1e-20);
                    if self.power[i] > self.power[best] {
                        best = i;
                    }
                }
                if self.power[best] > 2. * self.power[self.selected] {
                    self.selected = best;
                }
            }
            if !self.resample(f64::from(sample(frame[self.selected]))) {
                return;
            }
        }
    }

    // Same intervals as createVoicePCM in the Go client. The integer
    // remainder survives callback boundaries, even at 44.1 kHz.
    fn resample(&mut self, x: f64) -> bool {
        if self.rate == RATE {
            return self.write(x);
        }
        if self.rate > RATE {
            let room = self.rate - self.phase;
            if room > RATE {
                self.phase += RATE;
                self.sum += x * f64::from(RATE);
                return true;
            }
            let avg = (self.sum + x * f64::from(room)) / f64::from(self.rate);
            self.phase = RATE - room;
            self.sum = x * f64::from(self.phase);
            return self.write(avg);
        }
        // Upsample telephony inputs by interpolation. The last sample is
        // held until stop so a later callback can supply its neighbour.
        if let Some(last) = self.last.replace(x) {
            while self.phase < RATE {
                let t = f64::from(self.phase) / f64::from(RATE);
                if !self.write(last + (x - last) * t) {
                    return false;
                }
                self.phase += self.rate;
            }
            self.phase -= RATE;
        }
        true
    }

    fn write(&mut self, x: f64) -> bool {
        let value = x * if x < 0. { 32768. } else { 32767. };
        self.packet.pcm[self.packet.len] = (value + 0.5).floor() as i16;
        self.packet.len += 1;
        self.packet.len < PACKET || self.send()
    }

    fn send(&mut self) -> bool {
        let packet = std::mem::take(&mut self.packet);
        if self.meter.cancelled() || self.meter.failure.get().is_some() {
            return false;
        }
        self.meter
            .push(packet.iter().map(|&s| f32::from(s) / 32768.));
        match self.tx.try_send(packet) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                self.meter.fail(Failure::Overrun);
                false
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if self.meter.cancelled() || self.meter.failure.get().is_some() {
            return;
        }
        if let Some(last) = self.last {
            while self.phase + self.rate <= RATE {
                if !self.write(last) {
                    return;
                }
                self.phase += self.rate;
            }
        }
        if self.packet.len != 0 {
            self.send();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(rate: u32, channels: u16, capacity: usize) -> (Encoder, Receiver<Chunk>, Arc<Meter>) {
        let meter = Arc::new(Meter::default());
        let (output, input) = sync_channel(capacity);
        let encoder = Encoder::new(rate, channels, meter.clone(), output).unwrap();
        (encoder, input, meter)
    }

    fn convert(rate: u32, input: &[f32], block: usize) -> Vec<i16> {
        let (mut encoder, rx, meter) = setup(rate, 1, CAPACITY);
        for data in input.chunks(block) {
            encoder.push(data);
        }
        drop(encoder);
        assert!(meter.failure.get().is_none());
        let mut result = Vec::new();
        for packet in rx {
            assert_eq!(result.len() % PACKET, 0);
            assert!(!packet.is_empty());
            result.extend_from_slice(&packet);
        }
        result
    }

    #[test]
    fn time_is_sample_based_and_matches_the_go_client_across_callback_boundaries() {
        for rate in [8000, 11025, 16000, 22050, 44100, 48000, 96000, 192000] {
            let input: Vec<_> = (0..rate + 19).map(|i| (i as f32 * 0.015).sin()).collect();
            let output = convert(rate, &input, 137);
            assert_eq!(output.len(), input.len() * RATE as usize / rate as usize);
            assert_eq!(output, convert(rate, &input, 1024));
            let step = f64::from(rate) / f64::from(RATE);
            // Independent, whole-array reference like tests/voice-capture.test.mjs.
            for i in (0..output.len()).step_by(97) {
                let start = i as f64 * step;
                let end = start + step;
                let j = start.floor() as usize;
                let sample = if step < 1. {
                    let a = f64::from(input[j]);
                    let b = f64::from(input[(j + 1).min(input.len() - 1)]);
                    a + (b - a) * start.fract()
                } else {
                    (j..(end.ceil() as usize).min(input.len()))
                        .map(|k| {
                            let overlap = end.min((k + 1) as f64) - start.max(k as f64);
                            f64::from(input[k]) * overlap
                        })
                        .sum::<f64>()
                        / step
                };
                let target = sample * if sample < 0. { 32768. } else { 32767. };
                assert!(
                    (target - f64::from(output[i])).abs() <= 0.501,
                    "{rate} Hz, output {i}"
                );
            }
        }
        assert_eq!(
            convert(48000, &[1., 1., 1., -1., -1., -1., 0., 1., -1.], 4),
            [32767, -32768, 0]
        );
        assert_eq!(
            convert(8000, &[0., 1., 0.], 1),
            [0, 16384, 32767, 16384, 0, 0]
        );
        assert_eq!(
            convert(RATE, &[-2., f32::NAN, f32::INFINITY, 3.], 1),
            [-32768, 0, 0, 32767]
        );
    }

    #[test]
    fn one_sided_and_opposite_microphones_keep_their_level_and_flush_on_stop() {
        for pair in [[0., 0.5f32], [0.5, 0.], [0.5, -0.5]] {
            let (mut recorder, rx, meter) = setup(RATE, 2, 2);
            recorder.push(&pair.repeat(PACKET + 7));
            let packet = rx.try_recv().unwrap();
            assert_eq!(&*packet, &[16384; PACKET]);
            assert_eq!(meter.read_level(), Some(90));
            assert!(rx.try_recv().is_err());
            drop(recorder);
            assert_eq!(&*rx.recv().unwrap(), &[16384; 7]);
            assert!(rx.recv().is_err());
        }
    }

    #[test]
    fn stop_flushes_one_sample_and_disconnects_without_waiting_for_a_consumer() {
        use std::{sync::mpsc::TryRecvError, time::Duration};
        for capacity in [1, 2] {
            let (mut encoder, rx, meter) = setup(RATE, 1, capacity);
            let (done, stopped) = sync_channel(1);
            let handle = std::thread::spawn(move || {
                encoder.push(&[0i16; PACKET]);
                encoder.push(&[-128i16]);
                drop(encoder);
                done.send(()).unwrap();
            });
            // A blocking send on drop would prevent the stream thread joining.
            stopped.recv_timeout(Duration::from_secs(2)).unwrap();
            handle.join().unwrap();
            assert_eq!(rx.try_recv().unwrap().len(), PACKET);
            if capacity == 2 {
                assert_eq!(&*rx.try_recv().unwrap(), &[-128]);
                assert!(meter.failure.get().is_none());
            } else {
                assert_eq!(meter.failure.get(), Some(&Failure::Overrun));
            }
            assert!(matches!(rx.try_recv(), Err(TryRecvError::Disconnected)));
        }
    }

    #[test]
    fn cancellation_discards_partial_packets_and_backpressure_never_blocks_capture() {
        let (mut recorder, rx, meter) = setup(8000, 1, 1);
        recorder.push(&[1i16; 101]);
        meter
            .cancelled
            .store(true, std::sync::atomic::Ordering::Release);
        drop(recorder);
        assert!(rx.recv().is_err());
        assert!(meter.failure.get().is_none());
        let (mut recorder, rx, meter) = setup(RATE, 1, 1);
        recorder.push(&[0i16; PACKET * 3]);
        assert_eq!(meter.failure.get(), Some(&Failure::Overrun));
        drop(recorder);
        assert_eq!(rx.into_iter().count(), 1);
    }

    #[test]
    fn reject_invalid_formats_and_partial_interleaved_frames() {
        for (rate, channels) in [(0, 1), (RATE, 0), (u32::MAX, 1), (RATE, u16::MAX)] {
            let (tx, _) = sync_channel(1);
            assert!(matches!(
                Encoder::new(rate, channels, Default::default(), tx),
                Err(Failure::Unsupported)
            ));
        }
        let (mut recorder, rx, meter) = setup(RATE, 2, 1);
        recorder.push(&[0i16; 3]);
        drop(recorder);
        assert_eq!(meter.failure.get(), Some(&Failure::Backend));
        assert!(rx.recv().is_err());
    }
}
