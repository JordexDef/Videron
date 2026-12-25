//! cargo run --locked --offline --release --example measure_acp > acp.csv
//!
//! This binary doubles as the local ACP adapter. Time real process launch,
//! pipes, JSON-RPC, notifications and snapshots. Also measure opening and
//! releasing the local MCP listener separately in a disposable profile.
//! No external traffic, model, customer data, MCP calls or UI rendering.
//! While a permission is pending, the supervisor checks the grant
//! even when there are no UI notifications. These are counts
//! over a 250 ms sleep, not CPU measurements. Task scans exclude loading,
//! sorting and rendering. Report 21 runs after discarding two warmups.
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    hint::black_box,
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use videron_map::{
    acp::{self, Config, Run, State, Status},
    mcp,
    storage::{AgentRow, Store},
};

const WARMUPS: usize = 2;
const SAMPLES: usize = 21;
const SESSION: &str = "test-run";
const CHUNKS: usize = 1024;

#[derive(Default)]
struct Times(BTreeMap<(&'static str, &'static str), Vec<f64>>);

impl Times {
    fn record(&mut self, label: &'static str, unit: &'static str, value: f64) {
        self.0.entry((label, unit)).or_default().push(value);
    }
    fn time<T>(&mut self, label: &'static str, f: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let value = black_box(f());
        self.record(label, "ms", start.elapsed().as_secs_f64() * 1000.);
        value
    }
    fn print(self, notes: usize, tasks: usize) {
        for ((op, unit), mut values) in self.0 {
            let v = &mut values[WARMUPS..];
            assert_eq!(v.len(), SAMPLES);
            v.sort_by(f64::total_cmp);
            println!(
                "{op},{notes},{tasks},{SAMPLES},{unit},{:.5},{:.5},{:.5}",
                v[SAMPLES / 2],
                v[(SAMPLES * 95).div_ceil(100) - 1],
                v[SAMPLES - 1]
            );
        }
    }
}

fn receive() -> Value {
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn ask(name: &str) -> Value {
    println!(
        "{}",
        json!({
            "jsonrpc":"2.0","method":"session/request_permission","id":name,
            "params":{"sessionId":SESSION,"toolCall":{"title":name,"toolCallId":name},
                "options":[
                    {"optionId":"yes","name":"Allow once","kind":"allow_once"},
                    {"optionId":"no","name":"Decline","kind":"reject_once"}
                ]}
        })
    );
    let response = receive();
    assert_eq!(response["id"], name);
    response["result"]["outcome"].clone()
}

fn adapter() {
    for (method, result) in [
        (
            "initialize",
            json!({"protocolVersion":1,"agentCapabilities":{}}),
        ),
        ("session/new", json!({"sessionId":SESSION})),
    ] {
        let request = receive();
        assert_eq!(request["method"], method);
        println!(
            "{}",
            json!({"jsonrpc":"2.0","id":request["id"],"result":result})
        );
    }
    let prompt = receive();
    assert_eq!(prompt["method"], "session/prompt");
    let reply = ask("prepare");
    if reply["outcome"] == "cancelled" {
        assert_eq!(receive()["method"], "session/cancel");
        return;
    }
    assert_eq!(reply["optionId"], "yes");
    // Prepare once, outside the streaming phase.
    let chunk = json!({
        "jsonrpc":"2.0","method":"session/update",
        "params":{"sessionId":SESSION,"update":{"sessionUpdate":"agent_message_chunk",
                  "content":{"type":"text","text":"А".repeat(32)}}}
    })
    .to_string();
    assert_eq!(ask("stream")["optionId"], "yes");
    {
        let mut out = io::stdout().lock();
        for _ in 0..CHUNKS {
            writeln!(out, "{chunk}").unwrap();
        }
    }
    assert_eq!(ask("finish")["optionId"], "no");
    println!(
        "{}",
        json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}})
    );
}

fn wait(run: &Run, events: &async_channel::Receiver<()>, target: Status) -> State {
    loop {
        let closed = events.recv_blocking().is_err();
        let state = run.snapshot();
        if state.status == target {
            return state;
        }
        assert!(
            !closed && !state.status.finished(),
            "Unexpected status {:?} {:?}",
            state.status,
            state.error
        );
    }
}

// Both readers consume at full speed. Omit GUI frame limiting from the
// comparison. Scheduling determines how many notifications coalesce.
// Count actual text payloads copied, excluding allocator traffic.
fn observe(run: &Run, events: &async_channel::Receiver<()>, incremental: bool) -> (usize, usize) {
    let mut view = acp::LiveState::default();
    let (mut snapshots, mut bytes) = (0, 0);
    loop {
        events.recv_blocking().unwrap();
        snapshots += 1;
        let status = if incremental {
            bytes += view.refresh(run);
            view.status
        } else {
            let state = black_box(run.snapshot());
            bytes += state.text.len();
            state.status
        };
        if status == Status::Permission {
            return (snapshots, bytes);
        }
        assert!(!status.finished(), "Unexpected status {status:?}");
    }
}

fn transport() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config {
        command: env::current_exe().unwrap().to_str().unwrap().into(),
        args: vec!["--adapter".into()],
        cwd: Some(dir.path().to_owned()),
        prompt: "Summarize this fixture.".into(),
        resume: None,
    };
    let profile = tempfile::tempdir().unwrap();
    let mcp_dir = profile.path().join("mcp");
    let mut times = Times::default();
    for i in 0..WARMUPS + SAMPLES {
        let mut actions = ["full", "delta", "stop", "revoke"];
        if i % 2 == 1 {
            actions.swap(0, 1);
        }
        for action in actions {
            let epoch = Arc::new(AtomicU64::new(1));
            let started = Instant::now();
            let (grant, _requests, _reader, local) =
                mcp::temporary(&mcp_dir, epoch.clone(), 1, false).unwrap();
            if action == "delta" {
                times.record("grant_open", "ms", started.elapsed().as_secs_f64() * 1000.);
            }
            let checks = Arc::new(AtomicUsize::new(0));
            let live = {
                let active = local.live;
                let count = checks.clone();
                Arc::new(move || {
                    count.fetch_add(1, Relaxed);
                    active() && started.elapsed() < Duration::from_secs(30)
                })
            };
            let cfg = config.clone();
            let start = Instant::now();
            let (run, events) = acp::start(cfg, local.server, local.secret, live).unwrap();
            let permission = wait(&run, &events, Status::Permission).permission.unwrap();
            if matches!(action, "stop" | "revoke") {
                // Both include cancellation of a pending permission and reaping.
                // Revoke only invalidates the grant. Stop also wakes the worker.
                let stopped = times.time(action, || {
                    if action == "stop" {
                        drop(grant);
                        run.stop()
                    } else {
                        epoch.store(2, Relaxed)
                    }
                    wait(&run, &events, Status::Stopped)
                });
                assert!(
                    stopped.permission.is_none() && started.elapsed() < Duration::from_secs(30)
                );
                continue;
            }
            let delta = action == "delta";
            if delta {
                times.record(
                    "launch_to_first_request",
                    "ms",
                    start.elapsed().as_secs_f64() * 1000.,
                );
            }
            let allow = Instant::now();
            assert!(run.answer(&permission.id, Some("yes")));
            let next = wait(&run, &events, Status::Permission).permission.unwrap();
            if delta {
                times.record(
                    "allow_to_next_request",
                    "ms",
                    allow.elapsed().as_secs_f64() * 1000.,
                );
            }
            assert_eq!(next.title, "stream");
            let (elapsed, notifications, volume) = if delta {
                ("stream_delta", "snapshots_delta", "text_delta")
            } else {
                ("stream_full", "snapshots_full", "text_full")
            };
            let (snapshots, bytes) = times.time(elapsed, || {
                assert!(run.answer(&next.id, Some("yes")));
                observe(&run, &events, delta)
            });
            times.record(notifications, "count", snapshots as f64);
            times.record(volume, "bytes", bytes as f64);
            let transcript = run.snapshot();
            assert_eq!(transcript.text, "А".repeat(32 * CHUNKS));
            if delta {
                assert_eq!(bytes, transcript.text.len());
            }
            let last = transcript.permission.unwrap();
            assert_eq!(last.title, "finish");
            if delta {
                // Drain the last request's notification before measuring idle time.
                thread::sleep(Duration::from_millis(10));
                while events.try_recv().is_ok() {}
                checks.store(0, Relaxed);
                thread::sleep(Duration::from_millis(250));
                times.record(
                    "idle_grant_checks",
                    "count_250ms",
                    checks.load(Relaxed) as f64,
                );
                // The UI channel coalesces notifications. Empty guarantees no wake.
                let notified = !events.is_empty();
                times.record("idle_ui_notified", "bool", u8::from(notified) as f64);
                assert!(!notified);
            }
            let decline = Instant::now();
            assert!(run.answer(&last.id, Some("no")));
            wait(&run, &events, Status::Completed);
            if delta {
                times.record(
                    "decline_to_exit",
                    "ms",
                    decline.elapsed().as_secs_f64() * 1000.,
                );
                times.time("grant_release", || drop(grant));
            } else {
                drop(grant);
            }
            assert!(!mcp_dir.join("active.json").exists());
        }
    }
    times.print(0, 0);
}

fn sum<'a>(tasks: impl Iterator<Item = AgentRow<'a>>) -> (usize, f64, f64) {
    let (mut count, mut done, mut total) = (0, 0., 0.);
    for task in tasks {
        count += 1;
        if task.status != "cancelled" {
            total += task.weight;
        }
        if task.status == "done" {
            done += task.weight;
        }
    }
    (count, done, total)
}

fn scan(count: usize, children: usize) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.json");
    let mut notes = Vec::with_capacity(count);
    for i in 0..count {
        let mut note = json!({
            "id":format!("n{i}"),"title":format!("Note {i}"),"type":"text",
            "x":(i%100)*100,"y":(i/100)*100,
            "body":[{"type":"paragraph","runs":[{"text":"Example"}]}]
        });
        if (1..=children).contains(&i) {
            let status = ["cancelled", "working", "done", "pending"][i % 4];
            note["links"] = json!(["n0"]);
            note["agentTask"] = json!({
                "rootId":"n0","key":format!("t{i}"),"status":status,
                "weight":1+i%4,"result":"A short example result"
            });
        }
        notes.push(note);
    }
    fs::write(
        &file,
        serde_json::to_vec(&json!({"areas":[],"notes":notes})).unwrap(),
    )
    .unwrap();
    let store = Store::open(&file, None).unwrap().store;
    let mut times = Times::default();
    let expected = (
        children,
        (children / 4 * 3) as f64,
        (children / 4 * 9) as f64,
    );
    // Compare identical task validation on the same records. The baseline
    // walks all notes and verifies the parent of each candidate.
    for i in 0..WARMUPS + SAMPLES {
        for indexed in [i % 2 == 0, i % 2 != 0] {
            let actual = if indexed {
                times.time("tasks_indexed", || sum(store.public_agent_tasks()))
            } else {
                times.time("tasks_full_scan", || {
                    sum(store
                        .public_notes()
                        .filter_map(AgentRow::from_note)
                        .filter(|t| store.public_note(t.root).is_some()))
                })
            };
            assert_eq!(actual, expected);
        }
    }
    times.print(count, children);
}

fn main() {
    if env::args().nth(1).as_deref() == Some("--adapter") {
        return adapter();
    }
    println!("operation,notes,tasks,samples,unit,p50,p95,max");
    transport();
    scan(27, 8);
    scan(10_000, 8);
    scan(10_000, 248);
}
