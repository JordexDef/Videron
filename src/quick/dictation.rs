use super::*;
use crate::speech_ui::{Job, Phase};
use std::ops::Range;
use videron_map::voice::speech::Event;

pub(super) struct Dictation {
    pub job: Job,
    pub partial: Zeroizing<String>,
    replace: Option<(Zeroizing<String>, Range<usize>)>,
    heard: bool,
    save: bool,
    pub(super) hold: bool,
}
impl Capture {
    pub(super) fn speech_space(&self) -> f32 {
        if self.speech_error.is_some() {
            58.
        } else if self.speech.is_some() {
            44.
        } else {
            0.
        }
    }
    pub(super) fn recording(&self) -> bool {
        self.speech
            .as_ref()
            .is_some_and(|s| matches!(s.job.phase, Phase::Listening | Phase::Finishing))
    }
}
fn spaced(text: &str, at: Range<usize>, words: &str) -> String {
    let before = text[..at.start].chars().next_back();
    let after = text[at.end..].chars().next();
    let mut result = String::new();
    if before.is_some_and(|c| !c.is_whitespace() && !"([«{".contains(c))
        && !words.starts_with([',', '.', '!', '?', ':', ';', '…'])
    {
        result.push(' ');
    }
    result.push_str(words);
    if after.is_some_and(|c| !c.is_whitespace() && !",.;:!?…)]»}".contains(c)) {
        result.push(' ');
    }
    result
}
impl MapView {
    /// Navigation must not drop the worker while its last phrase is in flight.
    /// Explicit cancellation and the security lock remain immediate.
    pub(crate) fn keep_live_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(a) = self.quick.active.as_mut().filter(|a| a.recording()) else {
            return false;
        };
        if let Some(s) = &mut a.speech {
            s.hold = true;
        }
        cx.notify();
        true
    }

    pub(super) fn begin_speech(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect() || session::pending(cx) {
            return;
        }
        let Some(a) = self
            .quick
            .active
            .as_ref()
            .filter(|a| a.speech.is_none() && !a.discard_prompt)
        else {
            return;
        };
        let input = a.input.clone();
        let field = input.read(cx);
        if field.composing() {
            return;
        }
        let selection = field.selection_bytes();
        let replace =
            (!selection.is_empty()).then(|| (Zeroizing::new(field.as_str().to_owned()), selection));
        let result = Job::start(self, None, Some(input.clone()), w, cx);
        let a = self.quick.active.as_mut().unwrap();
        a.speech_error = None;
        match result {
            Ok(job) => {
                a.speech = Some(Dictation {
                    job,
                    partial: Default::default(),
                    replace,
                    heard: false,
                    save: false,
                    hold: false,
                })
            }
            Err(err) => a.speech_error = Some(err),
        }
        input.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }
    pub(super) fn finish_speech(&mut self, save: bool, cx: &mut Context<Self>) -> bool {
        let Some(a) = self.quick.active.as_mut() else {
            return false;
        };
        if !a.recording() {
            if save && a.ready {
                a.speech = None;
            }
            return false;
        }
        let speech = a.speech.as_mut().unwrap();
        speech.save |= save;
        speech.job.stop();
        cx.notify();
        true
    }
    pub(super) fn cancel_speech(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(a) = self.quick.active.as_mut()
            && a.speech.take().is_some()
        {
            cx.notify();
            return true;
        }
        false
    }
    pub(crate) fn dictation_event(
        &mut self,
        input: &Entity<CaptionInput>,
        event: Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(a) = self.quick.active.as_mut().filter(|a| &a.input == input) else {
            return false;
        };
        let Some(s) = a.speech.as_mut() else {
            return false;
        };
        s.job.apply(&event);
        match event {
            Event::Text(words, false) => s.partial = Zeroizing::new(words),
            Event::Text(words, true) => {
                s.partial = Default::default();
                let words = Zeroizing::new(words);
                let words = words.trim();
                if words.is_empty() {
                    return true;
                }
                input.update(cx, |field, cx| {
                    let at = field.selection_bytes();
                    // Never overwrite something selected while a prediction was pending.
                    let range =
                        if s.replace.take().is_some_and(|(text, original)| {
                            original == at && *text == field.as_str()
                        }) {
                            at
                        } else {
                            at.end..at.end
                        };
                    let insert = Zeroizing::new(spaced(field.as_str(), range.clone(), words));
                    field.insert_phrase(range, &insert, w, cx);
                });
                s.heard = true;
            }
            Event::Done => {
                let save = s.save && s.heard;
                if !s.heard {
                    a.speech_error =
                        Some("Не удалось разобрать речь. Проверьте микрофон и язык в настройках.");
                }
                a.speech = None;
                if save {
                    self.save_quick(w, cx);
                }
            }
            Event::Error(e) => {
                a.speech = None;
                a.speech_error = Some(e);
            }
            Event::Input(reason) => {
                a.speech = None;
                a.speech_error = Some(voice_ui::error_text(reason));
            }
            _ => {}
        }
        cx.notify();
        true
    }
}
#[cfg(feature = "screenshots")]
impl QuickCapture {
    pub(crate) fn speech_stage(&self) -> &'static str {
        match self.active.as_ref().and_then(|a| a.speech.as_ref()) {
            None => "idle",
            Some(s) if matches!(s.job.phase, Phase::Offer { alternate: true }) => "alternate",
            Some(s) if matches!(s.job.phase, Phase::Offer { .. }) => "offer",
            Some(s) if s.job.phase == Phase::Listening && !s.partial.is_empty() => "partial",
            Some(_) => "busy",
        }
    }
}
#[cfg(test)]
mod tests {
    use super::spaced;
    #[test]
    fn dictate_in_a_word_or_between_punctuation() {
        assert_eq!(spaced("аб", 2..2, "слово"), " слово ");
        assert_eq!(spaced("«»", 2..2, "один два"), "один два");
        assert_eq!(spaced("До утра.", 5..13, "завтра"), "завтра");
        assert_eq!(spaced("Уже здесь", 6..6, ", сегодня"), ", сегодня");
    }
}
