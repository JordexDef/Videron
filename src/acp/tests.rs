use super::*;
use serde_json::json;

fn config() -> Config {
    Config {
        command: std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        args: vec![],
        cwd: None,
        prompt: "Synthetic request".into(),
        resume: None,
    }
}

#[test]
fn rejects_stale_grant_missing_folder_and_unsafe_argv_before_spawn() {
    let valid = config();
    assert!(matches!(
        start(
            valid.clone(),
            json!({}),
            "synthetic".into(),
            Arc::new(|| false)
        ),
        Err(REVOKED)
    ));
    for name in [
        "",
        "./adapter",
        "test/adapter",
        "..\\adapter",
        "bad\0command",
        "one\ntwo",
    ] {
        assert!(
            super::launch::Launch::prepare(&Config {
                command: name.into(),
                ..valid.clone()
            })
            .is_err()
        );
    }
    assert!(matches!(
        super::launch::Launch::prepare(&Config {
            cwd: Some("relative".into()),
            ..valid.clone()
        }),
        Err(FOLDER)
    ));
    assert!(matches!(
        super::launch::Launch::prepare(&Config {
            args: vec!["\0".into()],
            ..valid.clone()
        }),
        Err(CONFIG)
    ));
    assert!(matches!(
        super::launch::Launch::prepare(&Config {
            resume: Some("session".into()),
            ..valid
        }),
        Err("VD_AGENT_RESUME_FOLDER")
    ));
}

#[test]
fn cwd_is_temporary_and_neither_key_nor_prompt_go_in_argv() {
    let mut cfg = config();
    cfg.args = vec!["--fixture".into(), "& %PATH% | $literal".into()];
    let launch = launch::Launch::prepare(&cfg).unwrap();
    let dir = launch.directory.clone();
    assert!(dir.is_absolute() && dir.is_dir());
    assert_eq!(
        launch.command.get_args().collect::<Vec<_>>(),
        ["--fixture", "& %PATH% | $literal"]
    );
    drop(launch);
    assert!(!dir.exists());
}

fn fixture_run() -> Run {
    let (wake, _rx) = mpsc::sync_channel(1);
    let (events, _notices) = async_channel::bounded(1);
    Run {
        wake,
        control: Arc::new(Control {
            live: Arc::new(|| true),
            cancelled: AtomicBool::new(false),
            current: Mutex::default(),
            events,
        }),
    }
}

#[test]
fn live_state_copies_only_new_text_across_skipped_notifications() {
    let run = fixture_run();
    let mut view = LiveState::default();
    let chunk = "Привет 🌎";
    let mut bytes = 0;
    for i in 0..1024 {
        run.control.change(|s| {
            s.status = Status::Working;
            s.text.push_str(chunk);
            s.activity = format!("Step {i}");
        });
        if i % 17 == 0 {
            bytes += view.refresh(&run);
            assert_eq!(view.activity, format!("Step {i}"));
            assert_eq!(view.refresh(&run), 0);
        }
    }
    run.control.change(|s| {
        s.status = Status::Completed;
        s.activity.clear();
        s.resumable = true;
        s.session_id = Some("session".into());
    });
    bytes += view.refresh(&run);
    assert_eq!(view.status, Status::Completed);
    assert!(view.activity.is_empty() && view.resumable);
    assert_eq!(view.text, chunk.repeat(1024));
    assert_eq!(bytes, chunk.len() * 1024);

    // Reusing a view for a resumed conversation must not mix two replies.
    let old = Arc::downgrade(&run.control);
    drop(run);
    assert!(old.upgrade().is_none());
    let resumed = fixture_run();
    resumed.control.change(|s| {
        s.session_id = Some("session".into());
        s.text = "new".into();
        s.status = Status::Failed;
        s.error = Some("test".into());
    });
    assert_eq!(view.refresh(&resumed), 3);
    assert_eq!(view.text, "new");
    assert_eq!(view.error.as_deref(), Some("test"));
    assert!(!view.resumable);
}

#[test]
fn expired_choice_stays_invalid_between_supervisor_ticks() {
    let run = fixture_run();
    run.control.change(|s| {
        s.status = Status::Permission;
        s.permission = Some(Permission {
            id: "expired".into(),
            title: "test".into(),
            expires: Instant::now(),
            options: vec![Choice {
                id: "once".into(),
                name: "Allow".into(),
                kind: "allow_once".into(),
            }],
        });
    });
    let mut view = LiveState::default();
    view.refresh(&run);
    assert_eq!(view.permission.as_ref().unwrap().id, "expired");
    view.dismiss_request();
    assert!(view.permission.is_none());
    assert!(!run.answer("expired", Some("once")));
    assert!(run.control.current.lock().unwrap().reply.is_none());
}

#[cfg(windows)]
#[test]
fn windows_launches_node_instead_of_interpreting_batch_arguments() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let shim = dir.path().join("test.cmd");
    let script = dir
        .path()
        .join("node_modules")
        .join("test agent")
        .join("entry.js");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "").unwrap();
    let node = dir.path().join("node.exe");
    fs::write(&node, "").unwrap();
    fs::write(
        &shim,
        r#"endLocal & "%_prog%" "%dp0%\node_modules\test agent\entry.js" %*"#,
    )
    .unwrap();
    let cfg = Config {
        command: shim.to_string_lossy().into_owned(),
        args: vec!["& | %literal%".into()],
        ..config()
    };
    let launch = launch::Launch::prepare(&cfg).unwrap();
    assert_eq!(launch.command.get_program(), node.as_os_str());
    assert_eq!(launch.command.get_args().next(), Some(script.as_os_str()));
    assert_eq!(launch.command.get_args().nth(1).unwrap(), "& | %literal%");
    for bad in [
        "echo custom",
        r#""%_prog%" "%dp0%\node_modules\..\evil.js" %*"#,
    ] {
        fs::write(&shim, bad).unwrap();
        assert!(matches!(
            launch::Launch::prepare(&cfg),
            Err("VD_AGENT_LAUNCHER")
        ));
    }
}
