use super::*;
use std::time::{Duration, Instant};

// Only these fixture tests run an interpreter. They never use the user's
// scripts. Like the desktop client, the suite has just one process slot.
static SERIAL: Mutex<()> = Mutex::new(());

fn next(rx: &Receiver<Event>) -> Event {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        match rx.try_recv() {
            Ok(event) => return event,
            Err(async_channel::TryRecvError::Empty) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            e => panic!("missing Python event: {e:?}"),
        }
    }
}

fn launch(source: String) -> Option<(Run, Receiver<Event>)> {
    let run = start(source).unwrap();
    let rx = run.events();
    match next(&rx) {
        Event::Started => Some((run, rx)),
        Event::Failed(s) if s == interpreter::MISSING => {
            eprintln!("Python 3 absent, skipping interpreter fixture");
            None
        }
        e => panic!("failed to start fixture: {e:?}"),
    }
}

fn wait_for_prompt(rx: &Receiver<Event>, prompt: &str) {
    let mut out = String::new();
    while !out.contains(prompt) {
        if let Event::Stdout(text) = next(rx) {
            out.push_str(&text);
        } else {
            panic!("missing prompt {prompt}");
        }
    }
}

fn finish(rx: &Receiver<Event>) -> (String, String, i32) {
    let (mut output, mut errors) = (String::new(), String::new());
    loop {
        match next(rx) {
            Event::Stdout(s) => output.push_str(&s),
            Event::Stderr(s) => errors.push_str(&s),
            Event::Exit(code) => return (output, errors, code),
            e => panic!("unexpected event: {e:?}"),
        }
    }
}

#[test]
fn cancelled_before_probe_never_starts_an_interpreter() {
    let (input, _reader) = bounded(INPUT_QUEUE);
    let (_tx, events) = bounded(1);
    let run = Run {
        control: Arc::new(Control::default()),
        input,
        events,
    };
    run.stop();
    let mut command = Command::new("never-start-a-probe");
    assert_eq!(
        run.control.spawn(&mut command).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn interactive_stdin_utf8_independent_streams_and_exit() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let source = "\u{feff}".to_owned()
        + &"# long source\n".repeat(5000)
        + r#"
import sys, os
assert sys.argv == ['<videron>']
assert __file__ == '<videron>'
assert os.path.samefile('.', os.path.expanduser('~'))
answer = input('Готово? ')
print('Ответ: ' + answer)
print('Ошибки 🌙', file=sys.stderr)
sys.exit(7)
"#;
    let Some((run, rx)) = launch(source) else {
        return;
    };
    wait_for_prompt(&rx, "Готово?");
    assert_eq!(start("print(2)".into()).err(), Some(BUSY));
    assert!(run.input("ю".repeat(MAX_INPUT / 2 + 1)).is_err());
    run.input("два 🌙".into()).unwrap();
    let (out, err, code) = finish(&rx);
    assert_eq!(out.trim(), "Ответ: два 🌙");
    assert_eq!(err.trim(), "Ошибки 🌙");
    assert_eq!(code, 7);
    assert_eq!(run.input(String::new()), Err(CLOSED));
}

#[test]
fn traceback_reports_the_source_line() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_run, rx)) = launch("x = 1\nraise ValueError('пример')".into()) else {
        return;
    };
    let (_, err, code) = finish(&rx);
    assert_ne!(code, 0);
    assert!(err.contains("raise ValueError('пример')"), "{err}");
    assert!(
        err.contains("<videron>") && !err.contains("<string>"),
        "{err}"
    );
}

#[test]
fn rejects_oversized_script_and_caps_input_queue() {
    assert!(start("a".repeat(MAX_SOURCE + 1)).is_err());
    let (input, _reader) = bounded(INPUT_QUEUE);
    let (_tx, events) = bounded(1);
    let run = Run {
        control: Arc::new(Control::default()),
        input,
        events,
    };
    assert_eq!(run.input(String::new()), Err(CLOSED));
    run.control.running.store(true, Ordering::Release);
    run.input("a".repeat(MAX_INPUT)).unwrap();
    for _ in 1..INPUT_QUEUE {
        run.input(String::new()).unwrap();
    }
    assert!(run.input(String::new()).unwrap_err().contains("заполнена"));
    run.stop();
    assert_eq!(run.input(String::new()), Err(CLOSED));
}

#[test]
fn dropping_run_and_explicit_stop_collect_descendants() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let temp = tempfile::tempdir().unwrap();
    let trigger = temp.path().join("trigger");
    let marker = temp.path().join("alive");
    let child = format!(
        r#"
import os, time
# Do not leave a separate newline event queued before Stopped.
print('child ready', end='', flush=True)
for i in range(500):
    if os.path.exists({}):
        open({}, 'w').close()
        break
    time.sleep(.02)
"#,
        serde_json::to_string(&trigger).unwrap(),
        serde_json::to_string(&marker).unwrap()
    );
    let script = format!(
        "import sys, subprocess\nsubprocess.run([sys.executable, '-u', '-c', {}])",
        serde_json::to_string(&child).unwrap()
    );
    for explicit in [true, false] {
        let Some((run, rx)) = launch(script.clone()) else {
            return;
        };
        wait_for_prompt(&rx, "child ready");
        if explicit {
            run.stop();
            run.stop();
        }
        drop(run);
        assert!(matches!(next(&rx), Event::Stopped));
        std::fs::write(&trigger, b"").unwrap();
        thread::sleep(Duration::from_millis(250));
        assert!(!marker.exists(), "descendant survived interpreter stop");
        std::fs::remove_file(&trigger).unwrap();
    }
}

#[test]
fn flooded_output_preserves_tail_and_exit_without_waiting_for_ui() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_run, rx)) = launch("print('🌙' * 2097152)\nprint('FINAL')".into()) else {
        return;
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !rx.is_closed() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(rx.is_closed(), "output backpressure blocked the script");
    let (mut truncated, mut tail) = (false, String::new());
    loop {
        match next(&rx) {
            Event::Truncated => truncated = true,
            Event::Stdout(s) => tail.push_str(&s),
            Event::Exit(0) => break,
            e => panic!("unexpected event {e:?}"),
        }
    }
    assert!(truncated && tail.trim_end().ends_with("FINAL"));
    assert!(!tail.contains('�'));
}
