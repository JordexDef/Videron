//! Run explicitly with tools/measure-voice.ps1. Only a disposable cache
//! and locally synthesised speech are used. No microphones are opened.
use super::*;
use std::path::PathBuf;

fn cases() -> [(Language, Mode, bool); 5] {
    [
        (Language::Ru, Mode::Live, false),
        (Language::En, Mode::Live, false),
        (Language::Auto, Mode::Fast, false),
        (Language::Ru, Mode::Fast, true),
        (Language::Ru, Mode::Accurate, true),
    ]
}

#[test]
#[ignore = "manual download of pinned local recognizers"]
fn prepare_speech_fixture() {
    let Some(path) = std::env::var_os("VIDERON_PREPARE_SYNTHETIC_SPEECH") else {
        return;
    };
    let root = PathBuf::from(path).join("voice-models");
    let mut missing = Vec::new();
    for (lang, mode, preview) in cases() {
        let plan = assets::plan(&root, lang, mode, preview).unwrap();
        println!("preparing {mode:?} {lang:?}: {} bytes", plan.bytes);
        let last = std::cell::Cell::new(0);
        match assets::install(
            plan,
            &AtomicBool::new(false),
            |bytes| {
                if std::env::var("VIDERON_ALLOW_MODEL_MIRROR").as_deref() != Ok("1") {
                    return Err("alternate download requires opt-in");
                }
                println!("approved alternate source: {bytes} bytes");
                last.set(0);
                Ok(())
            },
            |n, bytes| {
                assert!(n >= last.get() && n <= bytes);
                last.set(n)
            },
        ) {
            Ok(engines) => {
                assert_eq!(engines.vosk.is_some(), preview || mode == Mode::Live);
                assert_eq!(engines.whisper.is_some(), mode != Mode::Live);
                assert_eq!(assets::plan(&root, lang, mode, preview).unwrap().bytes, 0);
            }
            Err(e) => missing.push((mode, lang, last.get(), e)),
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}

// SAPI emits WAVEFORMATEX, so the data need not start at offset 44.
fn synthetic_pcm(path: PathBuf) -> Vec<i16> {
    let wav = std::fs::read(path).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    let mut at = 12;
    let mut supported = false;
    while at + 8 <= wav.len() {
        let id = &wav[at..at + 4];
        let len = u32::from_le_bytes(wav[at + 4..at + 8].try_into().unwrap()) as usize;
        at += 8;
        let bytes = &wav[at..at + len];
        match id {
            b"fmt " => {
                // PCM, 1 channel, 16000 Hz, 32000 B/s, 2 B/frame, 16 bits.
                supported =
                    bytes.starts_with(&[1, 0, 1, 0, 128, 62, 0, 0, 0, 125, 0, 0, 2, 0, 16, 0]);
            }
            b"data" => {
                assert!(
                    supported && len > 0 && len.is_multiple_of(2),
                    "expected mono PCM16 at 16 kHz"
                );
                return bytes
                    .chunks_exact(2)
                    .map(|p| i16::from_le_bytes([p[0], p[1]]))
                    .collect();
            }
            _ => {}
        }
        at += len + (len % 2);
    }
    panic!("missing WAV data");
}

#[test]
#[ignore = "real, cached models on local synthetic speech, no microphone"]
fn decode_speech_fixture() {
    let Some(path) = std::env::var_os("VIDERON_TEST_SYNTHETIC_SPEECH") else {
        return;
    };
    let dir = PathBuf::from(path);
    assert!(dir.is_absolute());
    let root = dir.join("voice-models");
    let mut missing = Vec::new();
    for (lang, mode, preview) in cases() {
        let english = lang == Language::En;
        let test = format!("{lang:?} {mode:?} preview={preview}");
        let load = Instant::now();
        let cancel = Arc::new(AtomicBool::new(false));
        // The Ready path verifies the cache once, as in a real session.
        // Never allow this measurement to trigger an actual download.
        let engines = match assets::prepare(&root, lang, mode, preview, &cancel) {
            Ok(assets::Prepared::Ready(engines)) => Some(engines),
            Ok(assets::Prepared::Download(plan)) => {
                println!("SKIP {test}: {} bytes not cached", plan.bytes);
                None
            }
            Err(message) => {
                println!("SKIP {test}: {message}");
                None
            }
        };
        let Some(engines) = engines else {
            if mode == Mode::Live {
                missing.push(test);
            }
            continue;
        };
        assert_eq!(engines.vosk.is_some(), preview || mode == Mode::Live);
        assert_eq!(engines.whisper.is_some(), mode != Mode::Live);
        let mut decoder = decode::Decoder::new(engines, lang, mode, cancel).unwrap();
        let load_ms = load.elapsed().as_millis();
        let pcm = synthetic_pcm(dir.join(if english { "en.wav" } else { "ru.wav" }));
        let audio = Duration::from_secs_f64(pcm.len() as f64 / 16000.);
        let mut hypothesis = None;
        let mut partials = 0;
        let mut finals = Vec::new();
        let mut sent = 0;
        let start = Instant::now();
        let mut emit = |text: &str, final_phrase: bool| {
            if text.trim().is_empty() {
                return;
            }
            if final_phrase {
                finals.push(text.trim().to_owned());
            } else {
                partials += 1;
                hypothesis.get_or_insert_with(|| start.elapsed());
            }
        };
        // Absolute deadlines account for time spent recognizing the previous
        // packet. The last, short packet arrives at the exact end of speech.
        for chunk in pcm.chunks(640) {
            sent += chunk.len();
            let deadline = Duration::from_secs_f64(sent as f64 / 16000.);
            std::thread::sleep(deadline.saturating_sub(start.elapsed()));
            decoder.push(chunk, &mut emit).unwrap();
        }
        let stop = Instant::now();
        decoder.finish(&mut emit).unwrap();
        let flush = stop.elapsed();
        let elapsed = start.elapsed();
        let transcript = finals.join(" ");
        println!(
            "{test} load_ms={load_ms} audio_s={:.3} elapsed_s={:.3} first_partial_ms={} flush_ms={} after_audio_ms={} partials={partials} finals={} transcript={transcript}",
            audio.as_secs_f64(),
            elapsed.as_secs_f64(),
            hypothesis.map_or("none".to_owned(), |t| t.as_millis().to_string()),
            flush.as_millis(),
            elapsed.saturating_sub(audio).as_millis(),
            finals.len()
        );
        if mode == Mode::Live || preview {
            assert!(
                hypothesis.is_some_and(|t| t < audio),
                "{test}: no partial while speaking"
            );
        }
        let words = transcript.to_lowercase();
        let tokens: Vec<_> = words
            .split(|c: char| !c.is_alphabetic())
            .filter(|s| !s.is_empty())
            .collect();
        // These synthetic fixtures intentionally contain no repeated phrases.
        // An appended refinement would otherwise still pass a vocabulary check.
        let mut phrases = std::collections::HashSet::new();
        assert!(
            tokens.windows(3).all(|phrase| phrases.insert(phrase)),
            "{test}: duplicated phrase in {transcript}"
        );
        let vocabulary: &[&str] = if english {
            &[
                "today", "good", "day", "need", "buy", "milk", "bread", "tomorrow",
            ]
        } else {
            &[
                "сегодня",
                "хорошая",
                "погода",
                "завтра",
                "нужно",
                "купить",
                "молоко",
                "хлеб",
            ]
        };
        let hits = vocabulary
            .iter()
            .filter(|word| tokens.contains(*word))
            .count();
        assert!(
            hits >= 2,
            "{test}: not enough expected words in {transcript}"
        );
    }
    assert!(
        missing.is_empty(),
        "live fixtures must be installed first: {missing:?}"
    );
}
