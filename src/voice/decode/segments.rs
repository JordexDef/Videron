//! Bound phrase work by captured samples, independent of UI or inference latency.
use super::{Audio, RATE};
use std::collections::VecDeque;
use zeroize::Zeroize;

pub(super) const FRAME: usize = RATE / 50;
pub(super) const MAX: usize = RATE * 14;
const EDGE: usize = RATE / 5;
const SHORTEST: usize = RATE * 14 / 100;
const FIRST: usize = RATE * 12 / 10;
const AGAIN: usize = RATE * 23 / 10;

pub(super) enum Piece {
    Draft(Audio),
    Final(Audio),
}

struct Gate(f64);

impl Default for Gate {
    fn default() -> Self {
        Self(0.014)
    }
}

impl Gate {
    fn speech(&mut self, frame: &[i16], active: bool) -> bool {
        let power = frame.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / frame.len() as f64;
        let level = power.sqrt() / 8192.; // The original meter measured 4 * RMS.
        let threshold = if active {
            (1.8 * self.0).clamp(0.009, 0.035)
        } else {
            (2.8 * self.0).clamp(0.012, 0.045)
        };
        if !active && level < threshold {
            self.0 += (level - self.0) * -(-(frame.len() as f64) / (0.4 * RATE as f64)).exp_m1();
        }
        level >= threshold
    }
}

#[derive(Default)]
pub(super) struct Segments {
    gate: Gate,
    lead: VecDeque<i16>,
    audio: Audio,
    onset: usize,
    last_voice: usize,
    voiced: usize,
    next: usize,
}
impl Segments {
    /// Each packet is 20 ms, except for the last one on Stop.
    pub(super) fn push(&mut self, frame: &[i16]) -> Option<Piece> {
        debug_assert!(!frame.is_empty() && frame.len() <= FRAME);
        let loud = self.gate.speech(frame, self.voiced > 0);
        if self.voiced == 0 {
            if !loud {
                self.lead
                    .drain(..(self.lead.len() + frame.len()).saturating_sub(EDGE));
                self.lead.extend(frame);
                return None;
            }
            self.onset = self.lead.len();
            self.audio.reserve(MAX + EDGE);
            self.audio.extend(self.lead.drain(..));
            self.next = FIRST;
        }
        self.audio.extend_from_slice(frame);
        let n = self.audio.len();
        let elapsed = n - self.onset;
        if loud {
            self.voiced += frame.len();
            self.last_voice = n;
        } else {
            let pause = n - self.last_voice;
            if pause >= RATE / 2 || (elapsed >= 7 * RATE && pause >= RATE * 22 / 100) {
                return self.finish();
            }
        }
        if elapsed >= MAX {
            return self.take(true);
        }
        if loud && elapsed >= self.next && self.voiced >= SHORTEST {
            self.next = elapsed + AGAIN;
            return Some(Piece::Draft(self.audio.clone()));
        }
        None
    }

    pub(super) fn finish(&mut self) -> Option<Piece> {
        self.take(false)
    }
    fn take(&mut self, forced: bool) -> Option<Piece> {
        let mut audio = std::mem::take(&mut self.audio);
        if std::mem::take(&mut self.voiced) < SHORTEST {
            return None;
        }
        if !forced && audio.len() > self.last_voice + EDGE {
            audio[self.last_voice + EDGE..].zeroize();
            audio.truncate(self.last_voice + EDGE);
        }
        Some(Piece::Final(audio))
    }
}
impl Drop for Segments {
    fn drop(&mut self) {
        self.lead.make_contiguous().zeroize();
    }
}

// In hybrid mode, Vosk owns the endpoint so its live draft corresponds
// exactly to one refinement. Silence around a soft Vosk word must not
// cause us to throw it away if the RMS gate sees nothing.
pub(super) fn clip(audio: Audio, heard: bool) -> Option<Audio> {
    let mut gate = Gate::default();
    let mut first = None;
    let mut last = 0;
    let mut voiced = 0;
    for (i, frame) in audio.chunks(FRAME).enumerate() {
        let start = i * FRAME;
        if gate.speech(frame, first.is_some() && start - last < RATE / 2) {
            first.get_or_insert(start);
            last = start + frame.len();
            voiced += frame.len();
        }
    }
    if voiced < SHORTEST {
        return (heard && !audio.is_empty()).then_some(audio);
    }
    let start = first?.saturating_sub(EDGE);
    let end = (last + EDGE).min(audio.len());
    Some(audio[start..end].to_vec().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(s: &mut Segments, voice: bool, frames: usize) -> Vec<Piece> {
        let data = [if voice { 1000 } else { 0 }; FRAME];
        (0..frames).filter_map(|_| s.push(&data)).collect()
    }
    #[test]
    fn spoken_clip_keeps_bounds_and_discards_clicks() {
        let mut s = Segments::default();
        run(&mut s, false, 1000);
        assert!(run(&mut s, true, 6).is_empty());
        assert!(run(&mut s, false, 25).is_empty());
        run(&mut s, false, 30);
        run(&mut s, true, 7);
        assert!(run(&mut s, false, 24).is_empty());
        let Some(Piece::Final(clip)) = s.push(&[0; FRAME]) else {
            panic!()
        };
        assert_eq!(clip.len(), 2 * EDGE + 7 * FRAME);
        assert!(s.finish().is_none());
    }
    #[test]
    fn preview_timing_short_pause_hard_boundary_and_manual_tail() {
        let mut s = Segments::default();
        assert!(run(&mut s, true, 59).is_empty());
        assert!(matches!(run(&mut s,true,1).as_slice(),[Piece::Draft(a)] if a.len()==FIRST));
        assert!(
            matches!(run(&mut s,true,115).as_slice(),[Piece::Draft(a)] if a.len()==FIRST+AGAIN)
        );
        run(&mut s, true, 175);
        assert!(run(&mut s, false, 10).is_empty());
        assert!(matches!(
            run(&mut s, false, 1).as_slice(),
            [Piece::Final(_)]
        ));
        assert!(matches!(run(&mut s,true,700).last(), Some(Piece::Final(a)) if a.len()==MAX));
        run(&mut s, true, 17);
        s.push(&[2000; 19]);
        assert!(matches!(s.finish(),Some(Piece::Final(a)) if a.len()==17*FRAME+19));
    }
    #[test]
    fn low_energy_endpoint_is_kept_only_if_vosk_heard_it() {
        assert!(clip(vec![1; RATE].into(), false).is_none());
        assert_eq!(clip(vec![1; RATE].into(), true).unwrap().len(), RATE);
    }
}
