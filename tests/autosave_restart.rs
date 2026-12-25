//! Native input and autosave on a disposable encrypted library. Each
//! launch authenticates separately, with no persistent profile access.
#![cfg(feature = "screenshots")]
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
use videron_map::storage::Store;

const FILE_PW: &str = "workspace-fixture-only";
const NOTE_PW: &str = "document-fixture-only";
const DRAFT: &str = "Черновик без Enter · 341";
const CANCEL: &str = "Отменённое название · 652";
const CONFIRM: &str = "Подтверждённое название · 794";

fn run(dir: &Path, stage: &str) {
    let file = dir.join("library.json");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_videron-map"));
    cmd.arg("--smoke")
        .arg(format!("--recovery-check={stage}"))
        .env("VIDERON_RECOVERY_FIXTURE", dir)
        .env(
            "VIDERON_RECOVERY_DIGEST",
            Sha256::digest(fs::read(&file).unwrap())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
        );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn().unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(
                stage != "draft" && status.success(),
                "{stage} exited with {status}"
            );
            break;
        }
        if stage == "draft" && dir.join("ready").exists() {
            child.kill().unwrap();
            assert!(!child.wait().unwrap().success());
            break;
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("autosave timed out in {stage}");
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        if path.is_file() {
            let bytes = fs::read(path).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            for secret in [FILE_PW, NOTE_PW, DRAFT, CANCEL, CONFIRM] {
                assert!(!text.contains(secret), "exposed in {stage}");
            }
        }
    }
}

fn committed(file: &Path, title: &str) {
    let opened = Store::open(file, Some(FILE_PW)).unwrap();
    assert!(opened.store.encrypted() && opened.store.protected("log"));
    assert!(!opened.store.recovered() && opened.store.recovery_warning().is_none());
    assert_eq!(opened.store.unlock("log", NOTE_PW).unwrap().title(), title);
}

#[test]
fn crash_while_typing_recovers_once_escape_discards_enter_autosaves() {
    fs::create_dir_all("output").unwrap();
    let temp = tempfile::Builder::new()
        .prefix("vd-recovery-test-")
        .tempdir()
        .unwrap();
    let dir = temp.path();
    let file = dir.join("library.json");
    let fixture = include_bytes!("../fixtures/protected/library.json");
    fs::write(&file, fixture).unwrap();

    run(dir, "draft");
    assert!(fs::read(&file).unwrap() == fixture);
    // Reopen with passwords, save recovered title, type another, then press Esc.
    run(dir, "recover");
    committed(&file, DRAFT);
    // Reopen after Esc, then commit another title with Enter but no Ctrl+S.
    run(dir, "confirm");
    committed(&file, CONFIRM);
}
