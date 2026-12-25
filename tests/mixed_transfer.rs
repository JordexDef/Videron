//! Small native equivalent of the mixed desktop benchmark. Only the second
//! frame moves. Links crossing the seam become directed folder links.
use serde_json::json;
use std::{collections::BTreeSet, fs};
use videron_map::{
    board::{Command, DropAt, expand_selection},
    folders::FolderMap,
    p,
    save_layout::Layout,
    storage::{OpenFile, Store},
};

fn fixture() -> String {
    let mut notes = Vec::new();
    let mut ink = Vec::new();
    for group in 0..2 {
        let id = format!("10800000-0000-4000-8000-{group:012}");
        let y = group as i32 * 1000;
        ink.extend([
            json!({"id":format!("frame-{group}"),"mapGroupId":id,"type":"rect",
                   "x":-48,"y":y-48,"w":996,"h":996,"glow":true}),
            json!({"id":format!("label-{group}"),"mapGroupId":id,"type":"text",
                   "x":437,"y":y-46,"w":26,"h":22,"fontSize":18,"text":format!("E{group}")}),
            json!({"id":format!("pen-{group}"),"mapGroupId":id,"type":"pen",
                   "x":414,"y":y+927,"w":72,"h":12,"points":[[0,0.5],[0.25,1],[0.75,0],[1,0.5]]}),
        ]);
        for i in group * 100..group * 100 + 100 {
            let mut links = vec![];
            if i % 10 < 9 {
                links.push(format!("n{}", i + 1));
            }
            if i < 190 {
                links.push(format!("n{}", i + 10));
            }
            let shape = [
                "circle", "square", "diamond", "triangle", "pentagon", "hexagon",
            ][i % 6];
            notes.push(json!({"id":format!("n{i}"),"mapGroupId":id,"links":links,
                "x":(i%10*100) as f32 + 0.25,"y":(i/10*100) as f32 - 0.5,"pinned":i%2==0,
                "appearance":{"shape":shape,"radius":31+i%4,"icon":"lucide/flag",
                              "leftIcon":"phosphor/robot","rightIcon":"lucide/atom","badgeSize":"large"}}));
        }
    }
    json!({"notes":notes,"mapInk":ink,"areas":[
        {"id":"inbox","name":"Inbox","anchor":{"x":-170,"y":0}},
        {"id":"archive","name":"Archive","parentId":"inbox","anchor":{"x":-170,"y":100}}
    ]})
    .to_string()
}

fn links(maps: &[FolderMap], moved: bool) {
    let index = |id: &str| id.strip_prefix('n').unwrap().parse::<usize>().unwrap();
    let mut pairs = BTreeSet::new();
    for (page, map) in maps.iter().enumerate() {
        let nodes = &map.scene.nodes;
        for e in &map.scene.links {
            assert!(e.manual);
            assert!(pairs.insert((index(&nodes[e.a].id), index(&nodes[e.b].id))));
        }
        for e in &map.outgoing {
            assert_eq!((page, e.target), (0, 2));
            assert!(pairs.insert((index(&e.from), index(&e.to))));
        }
    }
    assert_eq!(maps[0].outgoing.len(), if moved { 10 } else { 0 });
    assert_eq!(pairs.len(), 370);
    for i in 0..200 {
        if i % 10 < 9 {
            assert!(pairs.contains(&(i, i + 1)));
        }
        if i < 190 {
            assert!(pairs.contains(&(i, i + 10)));
        }
    }
}

fn save_and_reopen(open: &mut OpenFile, moved: bool) {
    let current = Layout::capture(&open.file.maps);
    links(&open.file.maps, moved);
    open.store.save(&current).unwrap();
    let reopened = Store::open(open.store.path(), None).unwrap();
    // Checks coordinates, pin flags, appearance, stroke samples and membership.
    assert!(Layout::capture(&reopened.file.maps) == current);
    links(&reopened.file.maps, moved);
}

#[test]
fn mixed_frame_preserves_offsets_links_and_pins_across_save_undo_and_redo() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.json");
    fs::write(&path, fixture()).unwrap();
    let mut open = Store::open(&path, None).unwrap();
    let maps = &mut open.file.maps;
    let original = Layout::capture(maps);
    let root = &mut maps[0];
    let before = root.ink[3..].to_vec();
    root.selected_ink.insert(before[0].id);
    expand_selection(root);
    assert_eq!(root.scene.count(), 100);
    assert_eq!(root.selected_ink.len(), 3);
    open.file
        .board
        .run(
            maps,
            0,
            Command::Move {
                target: DropAt::Folder(2),
                leader: None,
            },
        )
        .unwrap();
    assert_eq!(maps[0].scene.nodes.len(), 100);
    let dest = &maps[2];
    assert_eq!(dest.frames.len(), 1);
    assert_eq!(dest.frames[0].members.len(), 100);
    assert_eq!(dest.frames[0].ink.len(), 3);
    assert_eq!(dest.scene.nodes.len(), 100);
    let delta = dest.ink[0].origin - before[0].origin;
    assert_ne!(delta, p(0., 0.));
    for (index, n) in dest.scene.nodes.iter().enumerate() {
        let i = index + 100;
        assert_eq!(n.id, format!("n{i}"));
        assert_eq!(n.pinned, i % 2 == 0);
        assert_eq!(n.appearance.left_icon, Some("phosphor/robot"));
        assert_eq!(n.appearance.right_icon, Some("lucide/atom"));
        assert_eq!(
            n.pos,
            p((i % 10 * 100) as f32 + 0.25, (i / 10 * 100) as f32 - 0.5) + delta
        );
    }
    let mut expected = before;
    for item in &mut expected {
        item.origin = item.origin + delta;
    }
    assert_eq!(dest.ink, expected);
    let moved = Layout::capture(maps);
    save_and_reopen(&mut open, true);

    // Swap two pins, keeping the count constant. A failed undo must be atomic
    // and leave its history entry available after the external edit is reverted.
    let maps = &mut open.file.maps;
    maps[2].scene.nodes[0].pinned = false;
    maps[2].scene.nodes[1].pinned = true;
    let external = Layout::capture(maps);
    assert!(
        open.file
            .board
            .history_with_store(maps, false, &mut open.store)
            .is_err()
    );
    assert!(Layout::capture(maps) == external);
    links(maps, true);
    maps[2].scene.nodes[0].pinned = true;
    maps[2].scene.nodes[1].pinned = false;
    open.file
        .board
        .history_with_store(maps, false, &mut open.store)
        .unwrap();
    assert!(Layout::capture(maps) == original);
    save_and_reopen(&mut open, false);
    open.file
        .board
        .history_with_store(&mut open.file.maps, true, &mut open.store)
        .unwrap();
    assert!(Layout::capture(&open.file.maps) == moved);
    save_and_reopen(&mut open, true);
}

// Also exercise the actual desktop benchmark file, including its non-integer
// coordinates and a group moved from the middle of the ink stacking order.
#[test]
#[ignore = "large synthetic desktop fixture, requires Python 3"]
fn mixed_desktop_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let python = if cfg!(windows) { "python" } else { "python3" };
    assert!(
        std::process::Command::new(python)
            .arg("tools/desktop_fixture.py")
            .arg("--mixed")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let mut open = Store::open(&path, None).unwrap();
    let maps = &mut open.file.maps;
    let original = Layout::capture(maps);
    let root = &mut maps[0];
    assert_eq!(root.ink.len(), 243);
    root.selected_ink.insert(root.ink[120].id);
    expand_selection(root);
    assert_eq!(root.scene.count(), 100);
    open.file
        .board
        .run(
            maps,
            0,
            Command::Move {
                target: DropAt::Folder(2),
                leader: None,
            },
        )
        .unwrap();
    let moved = Layout::capture(maps);
    for step in [0, 1, 2] {
        let maps = &mut open.file.maps;
        if step != 0 {
            open.file
                .board
                .history_with_store(maps, step == 2, &mut open.store)
                .unwrap();
        }
        let current = Layout::capture(maps);
        assert!(
            current
                == if step == 1 {
                    original.clone()
                } else {
                    moved.clone()
                }
        );
        open.store.save(&current).unwrap();
        let reread = Store::open(&path, None).unwrap();
        for (page, live) in maps.iter().enumerate() {
            let loaded = &reread.file.maps[page];
            assert_eq!(loaded.id, live.id);
            assert_eq!(loaded.scene.nodes.len(), live.scene.nodes.len());
            assert_eq!(loaded.scene.links, live.scene.links);
            assert_eq!(loaded.outgoing, live.outgoing);
            for (a, b) in live.scene.nodes.iter().zip(&loaded.scene.nodes) {
                assert_eq!(
                    (&a.id, a.pos, a.pinned, a.appearance),
                    (&b.id, b.pos, b.pinned, b.appearance)
                );
            }
            // In-memory ink IDs are assigned by load order and need not
            // match across processes. Match each layer by its group instead.
            let layers = |map: &FolderMap| {
                map.ink
                    .iter()
                    .map(|ink| {
                        let frame = map.frames.iter().find(|f| f.ink.contains(&ink.id)).unwrap();
                        (
                            frame.members.clone(),
                            ink.origin,
                            ink.style,
                            ink.shape.clone(),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(loaded.frames.len(), live.frames.len());
            assert_eq!(layers(live), layers(loaded));
        }
    }
}

fn projection(maps: &[FolderMap]) -> BTreeSet<(usize, String, usize, String)> {
    let mut edges = BTreeSet::new();
    for (page, map) in maps.iter().enumerate() {
        for e in &map.scene.links {
            assert!(e.manual);
            // edges() orders an undirected line by scene slot. A live drop
            // appends nodes, whereas reload can enumerate them in file order.
            // Compare stable IDs instead. Cross-map links remain directed.
            let a = &map.scene.nodes[e.a].id;
            let b = &map.scene.nodes[e.b].id;
            assert!(edges.insert((page, a.min(b).clone(), page, a.max(b).clone())));
        }
        for link in &map.outgoing {
            assert!(edges.insert((page, link.from.clone(), link.target, link.to.clone())));
        }
    }
    edges
}

#[test]
fn moving_512_of_3072_linked_notes_between_branches_matches_a_full_reload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let notes: Vec<_> = (0..3072)
        .map(|i| {
            json!({"id":format!("n{i}"),"x":(i%48)*100,"y":(i/48)*100,
            "areaId":if i<2048 {"source"} else {"target"},
            "links":[format!("n{}",(i+1)%3072),format!("n{}",(i+1024)%3072)]})
        })
        .collect();
    fs::write(
        &path,
        json!({"notes":notes,"areas":[
            {"id":"left","name":"Left"},{"id":"source","name":"Source","parentId":"left"},
            {"id":"right","name":"Right"},{"id":"target","name":"Target","parentId":"right"}
        ]})
        .to_string(),
    )
    .unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let original = Layout::capture(&opened.file.maps);
    let links = projection(&opened.file.maps);
    assert_eq!(links.len(), 6144);
    let ids: Vec<_> = (0..2048).step_by(4).map(|i| format!("n{i}")).collect();
    let (board, maps, store) = (
        &mut opened.file.board,
        &mut opened.file.maps,
        &mut opened.store,
    );
    board.move_batch(maps, 2, &ids, &[], 4).unwrap();
    for undo in [false, true] {
        if undo {
            board.history(maps, false).unwrap();
            assert!(!board.can_undo());
            assert!(Layout::capture(maps) == original);
            let restored = projection(maps);
            assert!(
                links == restored,
                "first differing restored link: {:?}",
                links.symmetric_difference(&restored).next()
            );
        } else {
            assert_eq!(maps[2].scene.nodes.len(), 1536);
            assert_eq!(maps[4].scene.nodes.len(), 1536);
            assert_eq!(projection(maps).len(), 6144);
        }
        let current = Layout::capture(maps);
        store.save(&current).unwrap();
        let reread = Store::open(&path, None).unwrap();
        let rebuilt = &reread.file.maps;
        assert!(Layout::capture(rebuilt) == current);
        let visible = projection(maps);
        let reloaded = projection(rebuilt);
        assert!(
            visible == reloaded,
            "first differing link after undo={undo}: {:?}",
            visible.symmetric_difference(&reloaded).next()
        );
        // The source records remain directed, including same-map links.
        for i in 0..3072 {
            let from = format!("n{i}");
            let actual: Vec<_> = reread.store.public_links(&from).collect();
            assert_eq!(
                actual,
                [
                    format!("n{}", (i + 1) % 3072),
                    format!("n{}", (i + 1024) % 3072)
                ],
                "{from}"
            );
        }
        for (page, live) in maps.iter().enumerate() {
            assert_eq!(live.markers, rebuilt[page].markers);
        }
    }
}
