//! Exercise the real child process and its pipes with an offline ACP adapter.
//! The GPUI harness also uses this adapter, in "integrated" mode with test MCP.
#![cfg(feature = "desktop")]

use serde_json::json;
use std::{
    env, fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use videron_map::acp::{self, Config, Run, State, Status};

const KEY: &str = "test-only-random-key-for-echo-redaction-012345";
const SESSION: &str = "fixture-session";
const TIMEOUT: Duration = Duration::from_secs(10);

fn interpreter() -> Option<String> {
    let binary = if cfg!(windows) {
        "python.exe"
    } else {
        "python3"
    };
    for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        let path = dir.join(binary);
        if path.is_absolute() && path.is_file() && !dir.ends_with("Microsoft/WindowsApps") {
            return Some(path.to_string_lossy().into_owned());
        }
    }
    eprintln!("Python 3 absent, skipping ACP fixture");
    None
}

fn config(python: &str, dir: &Path, mode: &str) -> Config {
    Config {
        command: python.into(),
        args: vec![
            "-I".into(),
            "-B".into(),
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/acp_agent.py").into(),
            "--mode".into(),
            mode.into(),
        ],
        cwd: Some(dir.to_owned()),
        prompt: "fixture idea · Привет 🌍".into(),
        resume: None,
    }
}

fn launch(config: Config) -> (Run, Arc<AtomicBool>, async_channel::Receiver<()>) {
    let valid = Arc::new(AtomicBool::new(true));
    let current = valid.clone();
    let server = json!({
        "name":"videron","command":"synthetic-only","args":["--agent-mcp-paired"],
        "env":[
            {"name":"VIDERON_AGENT_CLIENT","value":"synthetic-client"},
            {"name":"VIDERON_AGENT_KEY","value":KEY}
        ]
    });
    let (run, events) = acp::start(
        config,
        server,
        KEY.to_owned(),
        Arc::new(move || current.load(Ordering::SeqCst)),
    )
    .unwrap();
    (run, valid, events)
}

fn wait(run: &Run, status: Status) -> State {
    let limit = Instant::now() + TIMEOUT;
    loop {
        let s = run.snapshot();
        assert!(!s.text.contains(&KEY[..12]));
        assert!(!s.text.contains("wrong-session"));
        assert!(!s.text.contains("not-visible"));
        assert!(!s.activity.contains(KEY));
        assert!(!s.error.as_deref().unwrap_or("").contains(KEY));
        if s.status == status {
            return s;
        }
        assert!(
            !s.status.finished() && Instant::now() < limit,
            "Expected {status:?}, got {:?} ({:?})",
            s.status,
            s.error
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn new_session_optional_folder_and_both_resume_methods() {
    let Some(python) = interpreter() else { return };
    let dir = tempfile::tempdir().unwrap();
    let config = config(&python, dir.path(), "success");
    let (run, _, _events) = launch(config.clone());
    let state = wait(&run, Status::Completed);
    assert_eq!(state.session_id.as_deref(), Some(SESSION));
    assert!(state.resumable);
    assert!(state.text.contains("session/new"));

    for (mode, method) in [("success", "session/load"), ("resume", "session/resume")] {
        let mut next = config.clone();
        *next.args.last_mut().unwrap() = mode.into();
        next.resume = state.session_id.clone();
        let (run, _, _events) = launch(next);
        let resumed = wait(&run, Status::Completed);
        assert!(resumed.text.contains(method));
        assert_eq!(resumed.session_id, state.session_id);
    }

    let (run, _, _events) = launch(Config {
        cwd: None,
        ..config
    });
    assert!(!wait(&run, Status::Completed).resumable);
}

#[test]
fn permission_allows_one_answer_and_never_approves_a_permanent_grant() {
    let Some(python) = interpreter() else { return };
    let dir = tempfile::tempdir().unwrap();
    for (option, text) in [
        (Some("yes"), "Разрешено"),
        (Some("no"), "Отклонено"),
        (None, "Отменено"),
    ] {
        let (run, _, events) = launch(config(&python, dir.path(), "permission"));
        let pending = wait(&run, Status::Permission).permission.unwrap();
        assert!(events.try_recv().is_ok(), "window must be notified");
        assert_eq!(pending.title, "Проверить маршрут поездки");
        assert_eq!(pending.options.len(), 2);
        assert!(!run.answer("wrong-request", Some("yes")));
        assert!(!run.answer(&pending.id, Some("always")));
        assert!(run.answer(&pending.id, option));
        assert!(!run.answer(&pending.id, Some("yes")));
        let complete = wait(&run, Status::Completed);
        assert!(complete.text.ends_with(text));
        assert!(complete.permission.is_none());
    }
}

#[test]
fn stop_and_lock_cancel_pending_permission_and_notify_adapter() {
    let Some(python) = interpreter() else { return };
    for locked in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (run, valid, _events) = launch(config(&python, dir.path(), "stop"));
        let pending = wait(&run, Status::Permission).permission.unwrap();
        if locked {
            valid.store(false, Ordering::SeqCst);
        } else {
            run.stop();
        }
        let stopped = wait(&run, Status::Stopped);
        assert!(stopped.permission.is_none());
        assert!(!run.answer(&pending.id, Some("yes")));
        assert!(dir.path().join("cancelled").exists());
    }
}

#[test]
fn secret_split_over_message_chunks_stays_hidden_even_on_failure() {
    let Some(python) = interpreter() else { return };
    let dir = tempfile::tempdir().unwrap();
    let (run, _, _events) = launch(config(&python, dir.path(), "redact"));
    let pending = wait(&run, Status::Permission).permission.unwrap();
    assert!(!pending.title.contains(KEY));
    assert!(run.answer(&pending.id, None));
    let state = wait(&run, Status::Failed);
    assert!(state.text.contains("test key"));
    assert!(state.error.is_some());
}

// Python takes a real OS file lock. Releasing both locks proves the adapter
// and its descendant are gone, not just that the UI received a stop event.
fn released(dir: &Path, role: &str) -> bool {
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(format!("{role}.lease")))
        .unwrap();
    file.try_lock().is_ok()
}

#[test]
fn stop_and_drop_interrupt_blocked_prompt_and_terminate_descendants() {
    let Some(python) = interpreter() else { return };
    for explicit in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut cfg = config(&python, dir, "hang");
        cfg.prompt.push_str(&"x".repeat(1 << 20));
        let (run, _, _events) = launch(cfg);
        let limit = Instant::now() + TIMEOUT;
        for role in ["adapter", "child"] {
            while !dir.join(format!("{role}.ready")).exists() {
                assert!(Instant::now() < limit && !run.snapshot().status.finished());
                thread::sleep(Duration::from_millis(10));
            }
            assert!(!released(dir, role));
        }
        let limit = Instant::now() + Duration::from_secs(5);
        if explicit {
            run.stop();
            wait(&run, Status::Stopped);
        }
        drop(run);
        while !released(dir, "adapter") || !released(dir, "child") {
            assert!(Instant::now() < limit, "agent tree survived cancellation");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(Instant::now() < limit);
    }
}
