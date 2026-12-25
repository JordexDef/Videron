//! Exercise CPAL and the real input callback without enumerating sound cards.
use super::{Arc, Duration, Meter, capture};
use rustix::fs::{CWD, Mode, mkfifoat};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::sync::{atomic::Ordering, mpsc::TryRecvError};
use std::time::Instant;
use std::{env, fs, thread};

// This is the entire ALSA configuration. No system or user config is included.
const CONFIG: &str = r#"
pcm.default {
    type file
    slave.pcm { type null }
    file "/dev/null"
    infile "tone.raw"
    format "raw"
}
"#;

#[test]
fn synthetic_alsa_capture() {
    const CHILD: &str = "VD_TEST_PRIVATE_ALSA";
    if env::var_os(CHILD).is_some() {
        assert_eq!(env::var("ALSA_CONFIG_PATH").unwrap(), "alsa.conf");
        assert_eq!(fs::read_to_string("alsa.conf").unwrap(), CONFIG);
        run_capture();
        fs::write("passed", []).unwrap();
        return;
    }

    // libasound caches process-wide state. Never change the test runner's
    // environment or let any other tests share the fixture's default PCM.
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    fs::write(dir.path().join("alsa.conf"), CONFIG).unwrap();
    let mut child = Command::new(env::current_exe().unwrap())
        .current_dir(dir.path())
        .env_clear()
        .env(CHILD, "1")
        .env("ALSA_CONFIG_PATH", "alsa.conf")
        .args([
            "--exact",
            "voice::native::linux_test::synthetic_alsa_capture",
            "--nocapture",
        ])
        .spawn()
        .unwrap();
    // Bound FIFO reads/writes and the CPAL worker join even on backend failure.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success() && dir.path().join("passed").exists());
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("ALSA capture or teardown stalled");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn run_capture() {
    // A FIFO gates the otherwise unclocked null backend. The test can deliver
    // another full buffer after cancellation, without relying on sleep timing.
    mkfifoat(CWD, "tone.raw", Mode::RUSR | Mode::WUSR).unwrap();
    let fifo = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("tone.raw")
        .unwrap();
    let meter = Arc::new(Meter::default());
    let (stream, audio) = capture::open(None, meter.clone()).unwrap();
    let mut source = fifo; // close before the stream joins, even during unwinding

    // CPAL prefers 48 kHz stereo float on the unconstrained null PCM. Supply
    // 40 ms of 1 kHz square wave in opposite phase so averaging would cancel it.
    let mut cycle = Vec::new();
    for x in [0.5_f32, -0.5] {
        for _ in 0..24 {
            cycle.extend(x.to_ne_bytes());
            cycle.extend((-x).to_ne_bytes());
        }
    }
    let tone = cycle.repeat(40);
    source.write_all(&tone).unwrap();
    let packet = audio.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(packet.len(), 640);
    for (i, &sample) in packet.iter().enumerate() {
        assert_eq!(sample, if i % 16 < 8 { 16384 } else { -16384 });
    }
    assert_eq!(meter.read_level(), Some(90));

    meter.cancelled.store(true, Ordering::Release);
    source.write_all(&tone).unwrap();
    while rustix::io::ioctl_fionread(&source).unwrap() != 0 {
        thread::sleep(Duration::from_millis(1));
    }
    drop(source);
    drop(stream);
    assert!(matches!(audio.try_recv(), Err(TryRecvError::Disconnected)));
    assert_eq!(meter.read_level(), None);
    assert_eq!(meter.failure.get(), None);
}
