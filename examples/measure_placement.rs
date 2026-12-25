//! cargo run --locked --release --no-default-features --example measure_placement
//! Local temporary workspaces only. No UI, network, encryption or live profile.
use serde_json::json;
use std::{fs, path::Path, time::Instant};
use videron_map::{
    board::Command,
    folders::FolderMap,
    save_layout::Layout,
    storage::{Checkpoint, FolderPlan, OpenFile, Store},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SAMPLES: usize = 3;
const CYCLES: usize = 5; // Alternate directions, ending in folder B.
const ID: &str = "n0";
const DRAFT: &str = "Edited immediately before moving";

fn fixture(path: &Path, count: usize, side: usize) -> Result<Box<OpenFile>> {
    let half = count / 2;
    assert!(count == half * 2 && half < side * side && count >= 4);
    let mut notes = Vec::with_capacity(count);
    for i in 0..count {
        let text = format!("{i:04} {}", "x".repeat(1019));
        assert_eq!(text.len(), 1024);
        // Every note has one link. Moving n0 changes which links cross folders.
        let grid = if i < half { "ga" } else { "gb" };
        notes.push(json!({
            "id":format!("n{i}"), "type":"text", "title":format!("Note {i}"),
            "bodyVersion":1, "body":[{"type":"paragraph","runs":[{"text":text}]}],
            "plain":text, "weight":text.len(), "tags":[], "links":[format!("n{}",(i+count-1)%count)],
            "areaId":grid, "slot":i%half
        }));
    }
    let grid = json!({"cols":side,"rows":side,"spacing":96,"rowSpacing":72,"x":17,"y":31});
    let doc = json!({"name":"Placement", "notes":notes, "areas":[
        {"id":"a","name":"A","folderLayoutVersion":1,"anchor":{"x":-96,"y":0}},
        {"id":"b","name":"B","folderLayoutVersion":1,"anchor":{"x":96,"y":0}},
        {"id":"ga","parentId":"a","name":"Source","grid":grid},
        {"id":"gb","parentId":"b","name":"Destination","grid":grid}
    ]});
    fs::write(path, serde_json::to_vec(&doc)?)?;
    let file = Store::open(path, None)?;
    let layout = Layout::capture(&file.file.maps);
    let FolderPlan::Ready(plan) = file.store.start_history(&layout)? else {
        return Err("missing initial revision".into());
    };
    Ok(plan.commit()?)
}

fn check(maps: &[FolderMap], count: usize, last: usize, moved: bool) {
    let (a, b) = (&maps[1], &maps[2]);
    assert_eq!((a.id.as_str(), b.id.as_str()), ("a", "b"));
    assert_eq!(a.scene.nodes.len(), count / 2 - usize::from(moved));
    assert_eq!(b.scene.nodes.len(), count / 2 + usize::from(moved));
    assert_eq!(a.grids[0].slots[0].as_deref(), (!moved).then_some(ID));
    assert_eq!(b.grids[0].slots[last].as_deref(), moved.then_some(ID));
    assert_eq!(a.grids[0].slots[1].as_deref(), Some("n1"));
    let (map, slot) = if moved { (b, last) } else { (a, 0) };
    let node = map.scene.nodes.iter().find(|n| n.id == ID).unwrap();
    assert_eq!(node.pos, map.grids[0].position(slot));
    let edges: usize = maps
        .iter()
        .map(|m| m.scene.links.len() + m.outgoing.len())
        .sum();
    assert_eq!(edges, count);
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn run(count: usize, side: usize) -> Result<()> {
    let last = side * side - 1;
    for run in 0..=SAMPLES {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Videron.space");
        let mut open = fixture(&path, count, side)?;
        let draft = json!({"type":"paragraph", "runs":[{"text":DRAFT}]});
        open.store.edit_note(ID, "Note 0", &[draft])?;
        let board = &mut open.file.board;
        let maps = &mut open.file.maps;
        let initial = Layout::capture(maps);
        check(maps, count, last, false);
        let mut moves = [0.; CYCLES];
        let mut undos = [0.; CYCLES];
        let mut redos = [0.; CYCLES];
        for i in 0..CYCLES {
            let forward = i % 2 == 0;
            let (src, page, slot) = if forward { (1, 2, last) } else { (2, 1, 0) };
            let cmd = Command::PlaceNote {
                id: ID.into(),
                page,
                seat: Some((maps[page].grids[0].id, slot)),
            };
            let start = Instant::now();
            let moved = board.run(maps, src, cmd)?;
            moves[i] = ms(start);
            assert_eq!(moved.page, page);
            check(maps, count, last, forward);

            let start = Instant::now();
            let undone = board.history(maps, false)?;
            undos[i] = ms(start);
            assert_eq!(undone.page, src);
            check(maps, count, last, !forward);

            let start = Instant::now();
            let redone = board.history(maps, true)?;
            redos[i] = ms(start);
            assert_eq!(redone.page, page);
            check(maps, count, last, forward);
        }
        let start = Instant::now();
        let layout = Layout::capture(maps);
        let capture = ms(start);
        assert!(initial != layout);
        let start = Instant::now();
        let staged = open.store.checkpoint(&layout)?;
        let checkpoint = ms(start);
        assert_eq!(staged, Checkpoint::Staged);
        let start = Instant::now();
        open.store.save(&layout)?;
        let save = ms(start);
        assert!(!open.store.changed(&layout));
        assert_eq!(open.store.recovery_warning(), None);
        drop(open);

        let start = Instant::now();
        let reopened = Store::open(&path, None)?;
        let reopen = ms(start);
        check(&reopened.file.maps, count, last, true);
        assert!(Layout::capture(&reopened.file.maps) == layout);
        assert!(!reopened.store.recovered());
        assert_eq!(reopened.store.editor_note(ID).unwrap()["plain"], DRAFT);
        assert!(reopened.store.public_links("n1").eq([ID]));
        let history = reopened
            .history
            .as_ref()
            .ok_or("lost history")?
            .as_ref()
            .map_err(|e| *e)?;
        let list = history.list()?;
        assert_eq!(list.warning, None);
        assert_eq!(list.revisions.len(), 2);
        let previous = &list.revisions[1];
        assert_eq!(previous.notes, count);
        assert_eq!(previous.different, 1);
        let start = Instant::now();
        let old = history.read(previous)?;
        let history_read = ms(start);
        assert!(Layout::capture(&videron_map::legacy_workspace::read(&old)?.maps) == initial);
        assert!(!old.contains(DRAFT));

        if run > 0 {
            let bytes = fs::metadata(&path)?.len();
            print!("{count},{side},{run},{bytes},{CYCLES}");
            for mut times in [moves, undos, redos] {
                times.sort_unstable_by(f64::total_cmp);
                print!(",{:.4},{:.4}", times[CYCLES / 2], times[CYCLES - 1]);
            }
            println!(",{capture:.4},{checkpoint:.4},{save:.4},{reopen:.4},{history_read:.4}");
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    println!(
        "notes,side,run,final_bytes,cycles,move_ms,move_max_ms,undo_ms,undo_max_ms,redo_ms,redo_max_ms,capture_ms,checkpoint_ms,save_ms,reopen_ms,history_read_ms"
    );
    run(10, 3)?;
    run(5000, 100)
}

#[test]
fn placement_history_roundtrip() -> Result<()> {
    run(10, 3)
}
