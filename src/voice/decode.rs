//! A single short-lived decoder per dictation, always on the audio worker.
//! The live recognizer consumes 100 ms packets. Optional Whisper refinement
//! runs concurrently, with one active process and a bounded queue of finals.
use super::{Language, Mode, assets::Engines};
use std::collections::VecDeque;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use zeroize::{Zeroize, Zeroizing};

mod segments;
mod vosk;
mod whisper;

const RATE: usize = 16000;
const TEXT_LIMIT: usize = 96 << 10;
const MODEL: &str = "Не удалось загрузить модель распознавания";
const DECODE: &str = "Не удалось распознать речь";
const CANCELLED: &str = "Диктовка отменена";
const TOO_SLOW: &str = "Распознавание не успевает за речью. Выберите режим «В реальном времени».";
type Audio = Zeroizing<Vec<i16>>;
type Result<T> = std::result::Result<T, &'static str>;
type Emit<'a> = dyn FnMut(&str, bool) + 'a;

pub struct Decoder {
    stream: Option<vosk::Stream>,
    segments: segments::Segments,
    packet: Audio,
    hybrid: Audio,
    queue: VecDeque<(Audio, String)>,
    task: Option<whisper::Task>,
    refining: String,
    partial: String,
    visible: String,
    language: Language,
    cancel: Arc<AtomicBool>,
    closed: bool,
    // Last to drop. On Windows this keeps the verified files locked until
    // both the native recognizer and any child process have been released.
    engines: Engines,
}

impl Decoder {
    pub fn new(
        engines: Engines,
        language: Language,
        mode: Mode,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self> {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED);
        }
        let live = mode == Mode::Live && language != Language::Auto;
        if live != engines.whisper.is_none()
            || (live && engines.vosk.is_none())
            || (language == Language::Auto && engines.vosk.is_some())
        {
            return Err(MODEL);
        }
        let stream = match &engines.vosk {
            Some((library, model)) => Some(vosk::Stream::open(library, model, &cancel)?),
            None => None,
        };
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED);
        }
        Ok(Self {
            stream,
            segments: Default::default(),
            packet: Vec::with_capacity(RATE / 10).into(),
            hybrid: Default::default(),
            queue: VecDeque::new(),
            task: None,
            refining: String::new(),
            partial: String::new(),
            visible: String::new(),
            language,
            cancel,
            closed: false,
            engines,
        })
    }

    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Acquire) || self.closed {
            Err(CANCELLED)
        } else {
            Ok(())
        }
    }

    /// The caller can poll for completed refinements with an empty packet.
    /// Input is typed PCM16, not an arbitrary (possibly odd-length) byte buffer.
    pub fn push(&mut self, mut pcm: &[i16], emit: &mut Emit<'_>) -> Result<()> {
        self.check()?;
        self.poll(emit)?;
        let size = if self.stream.is_some() {
            RATE / 10
        } else {
            segments::FRAME
        };
        while !pcm.is_empty() {
            self.check()?;
            let n = (size - self.packet.len()).min(pcm.len());
            self.packet.extend_from_slice(&pcm[..n]);
            pcm = &pcm[n..];
            if self.packet.len() == size {
                self.process_packet(emit)?;
            }
        }
        Ok(())
    }

    fn process_packet(&mut self, emit: &mut Emit<'_>) -> Result<()> {
        if let Some(stream) = self.stream.as_mut() {
            let (mut text, mut end) = stream.accept(&self.packet)?;
            if self.engines.whisper.is_some() {
                self.hybrid.extend_from_slice(&self.packet);
                if !end && self.hybrid.len() >= segments::MAX {
                    text = stream.finish()?;
                    end = true;
                }
            }
            self.handle_stream(text, end, emit)?;
        } else if let Some(piece) = self.segments.push(&self.packet) {
            self.handle_piece(piece, emit)?;
        }
        self.packet.zeroize();
        Ok(())
    }

    fn handle_stream(&mut self, text: String, end: bool, emit: &mut Emit<'_>) -> Result<()> {
        self.check()?;
        if end {
            self.partial.clear();
            if self.engines.whisper.is_none() {
                if !text.is_empty() {
                    self.commit(&text, emit);
                }
            } else if let Some(audio) =
                segments::clip(std::mem::take(&mut self.hybrid), !text.is_empty())
            {
                self.enqueue(audio, text, emit)?;
            }
        } else if text != self.partial {
            self.partial = text;
        } else {
            return Ok(());
        }
        self.show(emit);
        Ok(())
    }

    fn handle_piece(&mut self, piece: segments::Piece, emit: &mut Emit<'_>) -> Result<()> {
        match piece {
            segments::Piece::Final(audio) => {
                let draft = std::mem::take(&mut self.partial);
                self.enqueue(audio, draft, emit)?;
            }
            // Dropping a late draft costs no lost speech. The final job
            // always contains the entire phrase with fresh context.
            segments::Piece::Draft(audio) if self.task.is_none() && self.queue.is_empty() => {
                let paths = self.engines.whisper.as_ref().ok_or(MODEL)?;
                self.task = whisper::Task::start(paths, self.language, audio, true).ok();
            }
            _ => {}
        }
        Ok(())
    }

    fn enqueue(&mut self, audio: Audio, draft: String, emit: &mut Emit<'_>) -> Result<()> {
        if self.task.as_ref().is_some_and(|t| t.draft) {
            // The final always supersedes the live preview, even while
            // the latter is waiting for stdin or producing a transcript.
            self.task = None;
        }
        if self.queue.len() >= 8 {
            return Err(TOO_SLOW);
        }
        self.queue.push_back((audio, draft));
        self.poll(emit)
    }

    fn poll(&mut self, emit: &mut Emit<'_>) -> Result<()> {
        if let Some(task) = self.task.as_mut() {
            let draft = task.draft;
            let response = match task.poll() {
                Ok(None) => return Ok(()),
                Ok(Some(text)) => Ok(text),
                Err(e) => Err(e),
            };
            self.task = None;
            self.check()?;
            if draft {
                if let Ok(text) = response
                    && !text.is_empty()
                {
                    self.partial = text;
                }
            } else {
                let fallback = std::mem::take(&mut self.refining);
                match response {
                    Ok(text) if !text.is_empty() => self.commit(&text, emit),
                    _ if !fallback.is_empty() && self.engines.vosk.is_some() => {
                        self.commit(&fallback, emit)
                    }
                    Err(e) => return Err(e),
                    _ => {}
                }
            }
            self.show(emit);
        }
        if self.task.is_none()
            && let Some((audio, draft)) = self.queue.pop_front()
        {
            self.refining = draft;
            self.task = Some(whisper::Task::start(
                self.engines.whisper.as_ref().ok_or(MODEL)?,
                self.language,
                audio,
                false,
            )?);
        }
        Ok(())
    }

    fn commit(&mut self, text: &str, emit: &mut Emit<'_>) {
        self.visible.clear();
        emit(text, true);
    }
    fn show(&mut self, emit: &mut Emit<'_>) {
        let now = std::iter::once(self.refining.as_str())
            .chain(self.queue.iter().map(|(_, text)| text.as_str()))
            .chain(std::iter::once(self.partial.as_str()))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if now != self.visible {
            self.visible = now;
            emit(&self.visible, false);
        }
    }

    pub fn finish(&mut self, emit: &mut Emit<'_>) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        self.check()?;
        if !self.packet.is_empty() {
            self.process_packet(emit)?;
        }
        if let Some(mut stream) = self.stream.take() {
            let text = stream.finish()?;
            drop(stream);
            self.handle_stream(text, true, emit)?;
        } else if let Some(piece) = self.segments.finish() {
            self.handle_piece(piece, emit)?;
        }
        while self.task.is_some() || !self.queue.is_empty() {
            self.check()?;
            self.poll(emit)?;
            if self.task.is_some() {
                std::thread::sleep(Duration::from_millis(8));
            }
        }
        self.closed = true;
        Ok(())
    }
}
