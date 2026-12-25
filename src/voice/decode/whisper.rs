//! Whisper receives a single bounded 16 kHz WAV through stdin. No audio,
//! transcript or diagnostic file is created, even when the child is killed.
use super::{Audio, DECODE, Language, MODEL, RATE, Result, TEXT_LIMIT};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub(super) type Paths = (PathBuf, PathBuf, PathBuf);

fn header(n: usize) -> [u8; 44] {
    let mut wav = [0; 44];
    let bytes = 2 * n as u32;
    wav[..4].copy_from_slice(b"RIFF");
    wav[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    wav[8..16].copy_from_slice(b"WAVEfmt ");
    wav[16..20].copy_from_slice(&16u32.to_le_bytes());
    wav[20..24].copy_from_slice(&[1, 0, 1, 0]);
    wav[24..28].copy_from_slice(&(RATE as u32).to_le_bytes());
    wav[28..32].copy_from_slice(&(RATE as u32 * 2).to_le_bytes());
    wav[32..36].copy_from_slice(&[2, 0, 16, 0]);
    wav[36..40].copy_from_slice(b"data");
    wav[40..44].copy_from_slice(&bytes.to_le_bytes());
    wav
}

fn write_wav(mut stdin: impl Write, pcm: &[i16]) -> std::io::Result<()> {
    stdin.write_all(&header(pcm.len()))?;
    let mut bytes = Zeroizing::new([0u8; 8192]);
    for samples in pcm.chunks(bytes.len() / 2) {
        for (pair, sample) in bytes.chunks_exact_mut(2).zip(samples) {
            pair.copy_from_slice(&sample.to_le_bytes());
        }
        stdin.write_all(&bytes[..2 * samples.len()])?;
    }
    Ok(())
}

fn model_path(model: &Path, dir: &Path) -> Result<PathBuf> {
    // The Windows CLI expects a narrow C path. Its verified assets are
    // siblings of the runtime directory, so no profile name is needed.
    if cfg!(windows) {
        if model.parent() != dir.parent() {
            return Err(MODEL);
        }
        return Ok(Path::new("..").join(model.file_name().ok_or(MODEL)?));
    }
    Ok(model.to_owned())
}

fn output(stdout: impl Read) -> Result<String> {
    let mut raw = Zeroizing::new(Vec::new());
    stdout
        .take(TEXT_LIMIT as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| DECODE)?;
    if raw.len() > TEXT_LIMIT {
        return Err(DECODE);
    }
    let text = std::str::from_utf8(&raw).map_err(|_| DECODE)?.trim();
    Ok(if text == "[BLANK_AUDIO]" {
        String::new()
    } else {
        text.to_owned()
    })
}

pub(super) struct Task {
    child: Child,
    buffer: Option<JoinHandle<std::io::Result<()>>>,
    text: Option<JoinHandle<Result<String>>>,
    started: Instant,
    pub(super) draft: bool,
    count: usize,
}

impl Task {
    pub(super) fn start(
        paths: &Paths,
        language: Language,
        audio: Audio,
        draft: bool,
    ) -> Result<Self> {
        let (cli, model, vad) = paths;
        if !cli.is_absolute() || !model.is_absolute() || !vad.is_absolute() {
            return Err(MODEL);
        }
        let dir = cli.parent().ok_or(MODEL)?;
        let model = if draft {
            model.with_file_name("ggml-base-q5_1.bin")
        } else {
            model.clone()
        };
        let lang = match language {
            Language::Ru => "ru",
            Language::En => "en",
            Language::Auto => "auto",
        };
        let count = audio.len();
        if count == 0 || count > 15 * RATE {
            return Err(DECODE);
        }
        let context = (count.div_ceil(320) + 100).clamp(if draft { 320 } else { 480 }, 1500);
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(6));
        let mut cmd = Command::new(cli);
        cmd.env_clear().current_dir(dir);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let system = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .ok_or(MODEL)?;
            cmd.env("SystemRoot", &system)
                .env("PATH", system.join("System32"))
                .creation_flags(0x0800_0000);
        }
        #[cfg(unix)]
        cmd.env("PATH", "/usr/bin:/bin").env("LANG", "C.UTF-8");
        cmd.arg("--model")
            .arg(model_path(&model, dir)?)
            .args(["--language", lang, "--vad", "--vad-model"])
            .arg(model_path(vad, dir)?)
            .arg("--audio-ctx")
            .arg(context.to_string())
            .args([
                "--suppress-nst",
                "--no-fallback",
                "--no-timestamps",
                "--no-prints",
            ]);
        if draft {
            cmd.args(["--beam-size", "1", "--best-of", "1"]);
        }
        // An explicit basename enables stdout for stdin input. No output
        // format switch is passed, so the basename is never written.
        cmd.arg("--threads")
            .arg(threads.to_string())
            .args(["--no-gpu", "--output-file", "voice", "--file", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let child = cmd.spawn().map_err(|_| MODEL)?;
        let mut task = Self {
            child,
            buffer: None,
            text: None,
            started: Instant::now(),
            draft,
            count,
        };
        let stdin = task.child.stdin.take().ok_or(DECODE)?;
        let stdout = task.child.stdout.take().ok_or(DECODE)?;
        // Both pipes can fill independently. Never block the capture or
        // streaming worker on a full pipe while the user is still talking.
        task.buffer = Some(
            Builder::new()
                .name("voice-stdin".into())
                .spawn(move || write_wav(stdin, &audio))
                .map_err(|_| DECODE)?,
        );
        task.text = Some(
            Builder::new()
                .name("voice-stdout".into())
                .spawn(move || output(stdout))
                .map_err(|_| DECODE)?,
        );
        Ok(task)
    }

    pub(super) fn poll(&mut self) -> Result<Option<String>> {
        let Some(status) = self.child.try_wait().map_err(|_| DECODE)? else {
            if self.started.elapsed() > Duration::from_secs(180) {
                return Err("Распознавание заняло слишком много времени");
            }
            return Ok(None);
        };
        if !status.success() {
            return Err(DECODE);
        }
        self.buffer
            .take()
            .ok_or(DECODE)?
            .join()
            .map_err(|_| DECODE)?
            .map_err(|_| DECODE)?;
        let text = self
            .text
            .take()
            .ok_or(DECODE)?
            .join()
            .map_err(|_| DECODE)??;
        // A short unfinished syllable can cause greedy decoding to repeat.
        if self.draft && text.split_whitespace().count() > 12 + 12 * self.count / RATE {
            return Ok(Some(String::new()));
        }
        Ok(Some(text))
    }
}
impl Drop for Task {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(writer) = self.buffer.take() {
            let _ = writer.join();
        }
        if let Some(reader) = self.text.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_gets_an_exact_little_endian_mono_wav() {
        let mut out = Vec::new();
        let data = [-128i16, 0, 16, i16::MAX];
        write_wav(&mut out, &data).unwrap();
        assert_eq!(&out[0..4], b"RIFF");
        assert_eq!(&out[4..8], &44u32.to_le_bytes());
        assert_eq!(&out[8..16], b"WAVEfmt ");
        assert_eq!(&out[20..24], &[1, 0, 1, 0]);
        assert_eq!(&out[24..28], &16000u32.to_le_bytes());
        assert_eq!(&out[28..32], &32000u32.to_le_bytes());
        assert_eq!(&out[36..40], b"data");
        assert_eq!(&out[40..44], &8u32.to_le_bytes());
        assert_eq!(&out[44..], &[128, 255, 0, 0, 16, 0, 255, 127]);
    }
    #[test]
    fn no_transcript_for_blank_commands_or_invalid_data() {
        assert_eq!(output(&b"[BLANK_AUDIO]\r\n"[..]).unwrap(), "");
        assert_eq!(output(" Проверка. ".as_bytes()).unwrap(), "Проверка.");
        assert!(output(&[255u8][..]).is_err());
        assert!(output(&vec![0; TEXT_LIMIT + 1][..]).is_err());
    }
}
