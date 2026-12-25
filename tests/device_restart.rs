//! Opt-in desktop test. Never use a real profile or open user documents.
#![cfg(feature = "screenshots")]
use std::{
    fs,
    process::Command,
    time::{Duration, Instant},
};
use videron_map::{
    device::{Device, Target},
    storage::Store,
};

struct Cleanup(Device, [Target; 2]);
impl Drop for Cleanup {
    fn drop(&mut self) {
        for t in &self.1 {
            let _ = self.0.forget(t);
        }
    }
}

#[test]
#[ignore = "uses the system credential store and launches five hidden application processes"]
fn five_independent_launches() {
    let dir = tempfile::Builder::new()
        .prefix("vd-device-test-")
        .tempdir()
        .unwrap();
    let file = dir.path().join("library.json");
    let fixture = include_bytes!("../fixtures/protected/library.json");
    fs::write(&file, fixture).unwrap();
    let test = Store::open(&file, Some("workspace-fixture-only"))
        .unwrap()
        .store;
    let cleanup = Cleanup(
        Device::in_profile(dir.path()),
        [
            test.current_file_target().unwrap(),
            test.note_target("log").unwrap(),
        ],
    );
    drop(test);
    for (phase, expected) in [
        ("enrol", [true, true]),
        ("automatic", [true, true]),
        ("remove-note", [true, false]),
        ("remove-file", [false, false]),
        ("manual", [false, false]),
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_videron-map"));
        cmd.arg("--smoke")
            .arg(format!("--device-check={phase}"))
            .env("VIDERON_DEVICE_FIXTURE", dir.path());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd.spawn().unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "{phase} returned {status}");
                break;
            }
            if start.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("timed out in {phase}")
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        for (t, enabled) in cleanup.1.iter().zip(expected) {
            assert_eq!(cleanup.0.enabled(t).unwrap(), enabled, "{phase}");
        }
        assert!(fs::read(&file).unwrap() == fixture);
        for item in fs::read_dir(dir.path().join("saved-unlock")).unwrap() {
            let bytes = fs::read(item.unwrap().path()).unwrap();
            assert!(
                bytes.is_empty() || bytes.len() == 64 && bytes.iter().all(u8::is_ascii_hexdigit)
            );
        }
    }
}
