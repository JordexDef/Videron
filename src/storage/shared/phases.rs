//! Manual benchmark of a single incoming edit with the real storage path.
//! Only the test target contains phase markers. No server, UI or user files.
use super::*;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    time::{Duration, Instant},
};

type Marks = Vec<(&'static str, Instant)>;
thread_local! {
    static TRACE: RefCell<Option<Marks>> = const { RefCell::new(None) };
}

pub(super) fn mark(label: &'static str) {
    TRACE.with_borrow_mut(|probe| {
        if let Some(trace) = probe {
            trace.push((label, Instant::now()));
        }
    });
}

fn deliver(src: &Path, dst: &Path) {
    for kind in ["objects", "revisions"] {
        let target = dst.join(kind);
        fs::create_dir_all(&target).unwrap();
        for entry in fs::read_dir(src.join(kind)).unwrap() {
            let item = entry.unwrap();
            let path = target.join(item.file_name());
            if !path.try_exists().unwrap() {
                fs::copy(item.path(), path).unwrap();
            }
        }
    }
}

#[test]
#[ignore = "manual release benchmark, uses two temporary working copies"]
fn single_remote_edit_phases() {
    const N: usize = 1000;
    const SAMPLES: usize = 5;
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let local = left.path().join("Videron.space");
    let remote = right.path().join("Videron.space");
    let notes: Vec<_> = (0..N)
        .map(|i| {
            let text = format!("{i:04} {}", "x".repeat(1019));
            json!({
                "id":format!("n{i}"),"type":"text","title":format!("Note {i}"),
                "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":text}]}],
                "plain":text,"weight":text.len(),"tags":[],"links":[],
                "x":(i%32)*100,"y":(i/32)*100
            })
        })
        .collect();
    let lineage = "a".repeat(64);
    let data =
        json!({"name":"Fixture","areas":[],"notes":notes,"_videronSync":{"lineage":lineage}});
    fs::write(&remote, serde_json::to_vec(&data).unwrap()).unwrap();
    let source = right.path().join(".videron-sync").join(&lineage);
    let dest = left.path().join(".videron-sync").join(&lineage);
    let mut sender = Store::open(&remote, None).unwrap();
    sender
        .store
        .save(&Layout::capture(&sender.file.maps))
        .unwrap();
    fs::copy(&remote, &local).unwrap();
    deliver(&source, &dest);
    let mut receiver = Store::open(&local, None).unwrap();
    let mut times: BTreeMap<_, Vec<Duration>> = BTreeMap::new();
    for sample in 0..=SAMPLES {
        let text = format!("edit {sample} {}", "y".repeat(1017));
        let body = [json!({"type":"paragraph","runs":[{"text":text}]})];
        sender.store.edit_note("n0", "Note 0", &body).unwrap();
        sender
            .store
            .save(&Layout::capture(&sender.file.maps))
            .unwrap();
        deliver(&source, &dest);
        let layout = Layout::capture(&receiver.file.maps);

        TRACE.set(Some(Vec::with_capacity(8)));
        let start = Instant::now();
        let FolderPlan::Ready(plan) = receiver.store.plan_folder(&layout, None).unwrap() else {
            panic!("expected fast-forward");
        };
        mark("build state");
        let next = plan.commit().unwrap();
        mark("write");
        let trace = TRACE.take().unwrap();
        assert_eq!(trace.len(), 6);
        if sample != 0 {
            let mut previous = start;
            for (name, end) in trace {
                times.entry(name).or_default().push(end - previous);
                previous = end;
            }
            times.entry("total").or_default().push(previous - start);
        }
        receiver = *next;
        assert_eq!(receiver.file.maps[0].scene.nodes.len(), N);
        assert_eq!(receiver.store.editor_note("n0").unwrap()["plain"], text);
        assert_eq!(
            receiver.store.editor_note("n999").unwrap()["plain"],
            data["notes"][999]["plain"]
        );
        assert_eq!(receiver.store.marker, sender.store.marker);
        assert!(matches!(
            receiver.store.plan_folder(&layout, None).unwrap(),
            FolderPlan::Current
        ));
    }
    let reopened = Store::open(&local, None).unwrap();
    assert_eq!(reopened.store.marker, sender.store.marker);
    assert_eq!(
        reopened.store.editor_note("n0"),
        sender.store.editor_note("n0")
    );
    for (phase, mut values) in times {
        values.sort_unstable();
        println!(
            "single edit notes={N} phase={phase} median={:?} max={:?} samples={SAMPLES}",
            values[SAMPLES / 2],
            values[SAMPLES - 1]
        );
    }
}
