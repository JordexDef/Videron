//! Storage-side MCP timings on synthetic, unencrypted, untracked workspaces.
//! Run with cargo run --release --example measure_agent_tasks. Stdout is CSV.
//! The transport, UI, fixture setup, assertions and reopening are not timed.
use serde_json::json;
use std::{collections::BTreeMap, fs, hint::black_box, time::Instant};
use videron_map::{
    save_layout::Layout,
    storage::{Store, TaskEdit, TaskInput, TaskSaved},
};

const WARMUPS: usize = 2;
const SAMPLES: usize = 21;
const BATCH: usize = 8;
const ROOT: &str = "idea";

fn fixture(count: usize, children: usize) -> Vec<u8> {
    let text = "abcdefgh".repeat(4096);
    let mut notes = Vec::with_capacity(count);
    notes.push(json!({
        "id": ROOT, "type":"text", "title":"Shared idea", "x":0, "y":0,
        "body":[{"type":"paragraph","runs":[{"text":text}]}]
    }));
    for i in 1..count {
        let mut note = json!({
            "id":format!("n{i}"), "type":"text", "title":format!("Item {i}"),
            "x":(i%100)*100, "y":(i/100)*100,
            "plain":"Test record", "body":[{"type":"paragraph","runs":[{"text":"Test record"}]}]
        });
        if i <= children {
            note["links"] = json!([ROOT]);
            note["agentTask"] = json!({
                "rootId": ROOT, "key":format!("existing_{i}"), "status":"pending",
                "weight":1, "result":""
            });
        }
        notes.push(note);
    }
    serde_json::to_vec(&json!({"areas":[],"notes":notes})).unwrap()
}

#[derive(Default)]
struct Measurements(BTreeMap<&'static str, Vec<f64>>);

impl Measurements {
    fn time<T>(&mut self, label: &'static str, f: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let value = black_box(f());
        let elapsed = started.elapsed().as_secs_f64() * 1_000.;
        self.0.entry(label).or_default().push(elapsed);
        value
    }
}

fn bench(count: usize, children: usize) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.json");
    let data = fixture(count, children);
    let create = TaskEdit::Create(
        (0..BATCH)
            .map(|i| TaskInput {
                key: format!("new_{i}"),
                title: format!("Step {i}"),
                description: "Read the example.\nRecord the outcome.".into(),
                weight: 1.5,
            })
            .collect(),
    );
    let update = TaskEdit::Update {
        key: "new_0".into(),
        status: Some("done".into()),
        weight: Some(2.),
        result: Some("Test completed".into()),
    };
    let mut times = Measurements::default();
    for _ in 0..WARMUPS + SAMPLES {
        // Every pass starts with identical records. No cumulative growth.
        fs::write(&path, &data).unwrap();
        let opened = Store::open(&path, None).unwrap();
        let (snapshot, layout) = times.time("capture", || {
            (opened.store.clone(), Layout::capture(&opened.file.maps))
        });
        let text = times.time("read_idea", || snapshot.mcp_idea(ROOT).unwrap());
        assert!(text.contains("abcdefgh") && text.len() >= 32768);
        let tasks = times.time("list_tasks", || snapshot.mcp_tasks(ROOT).unwrap());
        assert_eq!(tasks.len(), children);

        let plan = times.time("create_prepare", || {
            snapshot
                .plan_agent_tasks(layout, ROOT, &create)
                .unwrap()
                .unwrap()
        });
        // Commit includes publication, validation and, for new records,
        // construction of the refreshed projection returned to the window.
        let saved = times.time("create_commit", || plan.commit(&|| Ok(())).unwrap());
        let TaskSaved::Added(added) = saved else {
            panic!("missing refreshed map")
        };
        assert_eq!(added.store.mcp_tasks(ROOT).unwrap().len(), children + BATCH);
        let layout = Layout::capture(&added.file.maps);
        let retry = layout.clone();
        let replay = times.time("create_retry", || {
            added.store.plan_agent_tasks(retry, ROOT, &create).unwrap()
        });
        assert!(replay.is_none());

        let retry = layout.clone();
        let plan = times.time("update_prepare", || {
            added
                .store
                .plan_agent_tasks(layout, ROOT, &update)
                .unwrap()
                .unwrap()
        });
        let saved = times.time("update_commit", || plan.commit(&|| Ok(())).unwrap());
        let replay = times.time("update_retry", || {
            saved
                .store()
                .plan_agent_tasks(retry, ROOT, &update)
                .unwrap()
        });
        assert!(replay.is_none());

        let reopened = Store::open(&path, None).unwrap();
        let tasks = reopened.store.mcp_tasks(ROOT).unwrap();
        assert_eq!(tasks.len(), children + BATCH);
        let task = tasks.iter().find(|t| t["key"] == "new_0").unwrap();
        assert_eq!(task["status"], "done");
        assert_eq!(task["result"], "Test completed");
        assert_eq!(task["weight"].as_f64(), Some(2.));
    }
    for (operation, mut values) in times.0 {
        let samples = &mut values[WARMUPS..];
        assert_eq!(samples.len(), SAMPLES);
        samples.sort_by(f64::total_cmp);
        println!(
            "{count},{children},{BATCH},{},{operation},{SAMPLES},{:.5},{:.5},{:.5}",
            data.len(),
            samples[SAMPLES / 2],
            samples[(95 * SAMPLES).div_ceil(100) - 1],
            samples[SAMPLES - 1]
        );
    }
}

fn main() {
    println!(
        "initial_notes,initial_tasks,added_tasks,initial_bytes,operation,samples,p50_ms,p95_ms,max_ms"
    );
    bench(27, 8);
    bench(10_000, 248);
}
