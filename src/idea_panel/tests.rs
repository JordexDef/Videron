use super::{PREVIEW, Plan, Store};
use serde_json::json;

fn fixture(entries: &[(&str, f64)]) -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tasks.json");
    let mut notes = vec![json!({"id":"root","title":"Idea"})];
    for (i, (status, weight)) in entries.iter().enumerate() {
        let id = format!("item-{i}");
        notes.push(json!({"id":id,"title":id,"agentTask":{
            "key":id,"rootId":"root","status":status,"weight":weight,"result":"saved"
        }}));
    }
    std::fs::write(&path, json!({"notes":notes,"areas":[]}).to_string()).unwrap();
    (dir, Store::open(&path, None).unwrap().store)
}

#[test]
fn prioritizes_help_then_work_then_queue_and_folds_long_plans() {
    let (_d, s) = fixture(&[
        ("cancelled", 100.),
        ("done", 3.),
        ("pending", 1.),
        ("working", 1.),
        ("blocked", 1.),
        ("pending", 1.),
        ("pending", 1.),
        ("pending", 1.),
        ("pending", 1.),
    ]);
    let mut plan = Plan::default();
    plan.sync(&s, "root");
    assert_eq!(plan.summary.count(), 8);
    assert_eq!(plan.summary.percent(), 30);
    assert!(plan.summary.weighted);
    assert_eq!(plan.rows[0].status, "blocked");
    assert_eq!(plan.rows[1].status, "working");
    assert_eq!(plan.rows[2].id.as_ref(), "item-2");
    assert_eq!(plan.visible(), PREVIEW);
    plan.closed = true;
    assert_eq!(plan.visible(), PREVIEW + 2);
    assert_eq!(plan.rows[plan.row_index(PREVIEW)].status, "done");
    assert_eq!(plan.rows[plan.row_index(PREVIEW + 1)].status, "cancelled");
    plan.more = true;
    assert_eq!(plan.visible(), 9);
    plan.sync(&s, "item-4");
    assert!(!plan.more && !plan.closed && plan.rows.is_empty());
    assert_eq!(plan.own.unwrap().1.as_ref(), "Idea");
}

#[test]
fn tiny_open_task_does_not_round_to_finished_and_cancelled_tasks_do_not_count() {
    let (_d, mut s) = fixture(&[("done", 1000.), ("pending", 0.0001), ("cancelled", 999.)]);
    let mut plan = Plan::default();
    plan.sync(&s, "root");
    assert_eq!(plan.summary.percent(), 99);
    assert_eq!(plan.summary.count(), 2);
    plan.folded = true;
    s.set_agent_status("item-1", "root", "item-1", "pending", "cancelled")
        .unwrap();
    plan.sync(&s, "root");
    assert_eq!(plan.summary.percent(), 100);
    assert!(plan.folded);
    s.set_agent_status("item-0", "root", "item-0", "done", "cancelled")
        .unwrap();
    plan.sync(&s, "root");
    assert_eq!(plan.summary.count(), 0);
    assert_eq!(plan.summary.percent(), 0);
    assert!(plan.showing());
}

#[test]
#[ignore = "manual release timings for the idea panel model"]
fn measure_idea_panel() {
    use std::{hint::black_box, time::Instant};
    for tasks in [8, 256] {
        let list: Vec<_> = (0..tasks)
            .map(|i| {
                (
                    ["working", "pending", "blocked", "done", "cancelled"][i % 5],
                    (i % 8 + 1) as f64,
                )
            })
            .collect();
        let (_d, store) = fixture(&list);
        let mut plan = Plan::default();
        plan.sync(&store, "root");
        for (stage, batch) in [("refresh", 32), ("cached", 4096)] {
            let mut times = Vec::new();
            for run in 0..34 {
                let start = Instant::now();
                for _ in 0..batch {
                    if stage == "refresh" {
                        plan.revision = None;
                    }
                    plan.sync(black_box(&store), black_box("root"));
                    black_box(&plan);
                }
                if run >= 3 {
                    times.push(start.elapsed().as_secs_f64() * 1000. / batch as f64);
                }
            }
            times.sort_by(f64::total_cmp);
            assert_eq!(plan.rows.len(), tasks);
            eprintln!(
                "panel,{tasks},{stage},{batch},31,{:.8},{:.8},{:.8}",
                times[15], times[29], times[30]
            );
        }
    }
}
