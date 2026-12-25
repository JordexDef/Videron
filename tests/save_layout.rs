use serde_json::{Value, json};
use videron_map::{
    board::{Command, DropAt, expand_selection},
    folders::FolderMap,
    ink::{Ink, InkColor, InkShape, InkStyle},
    legacy_workspace::{Loaded, read},
    p,
    save_layout::Layout,
};

fn legacy() -> Value {
    serde_json::from_str::<Value>(include_str!("../fixtures/legacy.space")).unwrap()["space"].take()
}

fn save(original: &Value, before: &Layout, loaded: &Loaded) -> Value {
    let mut copy = original.clone();
    before
        .apply(&Layout::capture(&loaded.maps), &mut copy)
        .unwrap();
    read(&copy.to_string()).unwrap();
    copy
}

fn item<'a>(items: &'a Value, id: &str) -> &'a Value {
    items
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap()
}

#[test]
fn never_saves_preview_content_and_preserves_extension_fields() {
    let file = json!({
        "notes":[{"id":"locked","sealed":"opaque","x":2,"y":3},
                 {"id":"a","custom":[1,2],"title":"First\nline","body":[{"type":"future","bytes":"raw"}]}],
        "areas":[{"id":"old","extra":"unmodified"}],
        "extension": {"custom":{"x":4.123456789}}
    });
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    let locked = &mut loaded.maps[0].scene.nodes[0];
    locked.selected = true;
    locked.title = "should never be visible".into();
    locked.plain = "secret".into();
    assert_eq!(save(&file, &before, &loaded), file);
    let locked = &mut loaded.maps[0].scene.nodes[0];
    locked.pos = p(-20., 6.);
    locked.pinned = true;
    let mut edited = file.clone();
    edited["notes"][0]["sealed"] = json!("edited envelope");
    let saved = save(&edited, &before, &loaded);
    edited["notes"][0]["x"] = json!(-20.);
    edited["notes"][0]["y"] = json!(6.);
    edited["notes"][0]["pinned"] = json!(true);
    assert_eq!(saved, edited);
    assert!(saved.get("mapInk").is_none());
}

#[test]
fn release_cells_with_no_stored_coordinates_without_jumping_or_keeping_a_slot() {
    let file = json!({
        "notes":[{"id":"one","areaId":"grid","slot":1}],
        "areas":[{"id":"grid","grid":{"rows":1,"cols":2,"x":33,"y":44,"spacing":96}}]
    });
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    assert!(before == Layout::capture(&loaded.maps));
    let id = loaded.maps[0].grids[0].id;
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::RemoveGrid(id))
        .unwrap();
    assert!(before != Layout::capture(&loaded.maps));
    let saved = save(&file, &before, &loaded);
    let reopened = read(&saved.to_string()).unwrap();
    assert_eq!(reopened.maps[0].scene.nodes[0].pos, p(129., 44.));
    assert!(saved["notes"][0].get("slot").is_none());
    loaded.board.history(&mut loaded.maps, false).unwrap();
    assert!(before == Layout::capture(&loaded.maps));
}

#[test]
fn repaired_overflow_note_stays_free_when_another_is_dragged_out() {
    let file = json!({
        "notes":[{"id":"one","areaId":"grid","slot":0},{"id":"two","areaId":"grid","slot":0}],
        "areas":[{"id":"grid","grid":{"rows":1,"cols":1,"x":33,"y":44,"spacing":96}}]
    });
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    assert_eq!(save(&file, &before, &loaded), file);
    loaded.maps[0].scene.nodes[0].selected = true;
    loaded
        .board
        .run(
            &mut loaded.maps,
            0,
            Command::Move {
                target: DropAt::Free(p(68., 88.)),
                leader: Some("one".into()),
            },
        )
        .unwrap();
    let saved = save(&file, &before, &loaded);
    let reopened = read(&saved.to_string()).unwrap();
    assert_eq!(reopened.maps[0].grids[0].slots, [None]);
    assert_eq!(
        reopened.maps[0].scene.nodes[1].pos,
        loaded.maps[0].scene.nodes[1].pos
    );
}

#[test]
fn transferred_art_keeps_final_paint_order_when_moved_out_and_back() {
    let file = json!({
        "notes":[], "areas":[{"id":"side"}],
        "mapInk":[
            {"id":"a","type":"rect","x":1,"y":2,"w":3,"h":4,"future":true},
            {"id":"b","type":"ellipse","x":3,"y":4,"w":5,"h":6,"areaId":"side"},
            {"id":"c","type":"text","x":5,"y":6,"w":7,"h":8,"text":"Text"}
        ]
    });
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    let front = loaded.maps[0].ink[0].id;
    loaded.maps[0].selected_ink.insert(front);
    for (from, to) in [(0, 1), (1, 0)] {
        loaded
            .board
            .run(
                &mut loaded.maps,
                from,
                Command::Move {
                    target: DropAt::Folder(to),
                    leader: None,
                },
            )
            .unwrap();
    }
    let mut resized = loaded.maps[0].ink[1].clone();
    resized.shape = InkShape::Rect(p(180., 135.));
    resized.style.glow = true;
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::ReplaceInk(vec![resized]))
        .unwrap();
    let saved = save(&file, &before, &loaded);
    assert_eq!(saved["mapInk"][0]["id"], "c");
    assert_eq!(saved["mapInk"][1], file["mapInk"][1]);
    assert_eq!(saved["mapInk"][2]["id"], "a");
    assert_eq!(saved["mapInk"][2]["w"], 180.);
    assert_eq!(saved["mapInk"][2]["glow"], true);
    assert_eq!(saved["mapInk"][2]["future"], true);
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::DeleteInk)
        .unwrap();
    let saved = save(&file, &before, &loaded);
    assert_eq!(saved["mapInk"].as_array().unwrap().len(), 2);
    assert!(
        saved["mapInk"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["id"] != "a")
    );
}

#[test]
fn move_group_with_ink_to_folder_and_undo_keeps_the_original_ids_and_precision() {
    let mut file = legacy();
    file["mapInk"][0]["custom"] = json!({"gradient":[0.18, 0.95]});
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    let root = &mut loaded.maps[0];
    root.selected_ink.insert(root.ink[0].id);
    expand_selection(root);
    loaded
        .board
        .run(
            &mut loaded.maps,
            0,
            Command::Move {
                target: DropAt::Folder(1),
                leader: None,
            },
        )
        .unwrap();
    let saved = save(&file, &before, &loaded);
    let frame = item(&saved["mapInk"], "frame");
    assert_eq!(frame["areaId"], "studio");
    assert_eq!(frame["custom"], file["mapInk"][0]["custom"]);
    assert_eq!(frame["mapGroupId"], file["mapInk"][0]["mapGroupId"]);
    for id in ["brief", "palette"] {
        let note = item(&saved["notes"], id);
        assert_eq!(note["areaId"], "studio");
        assert_eq!(note["mapGroupId"], frame["mapGroupId"]);
    }
    let restored = read(&saved.to_string()).unwrap();
    assert_eq!(restored.maps[1].frames[0].members.len(), 2);
    assert_eq!(restored.maps[1].frames[0].ink.len(), 2);
    loaded.board.history(&mut loaded.maps, false).unwrap();
    assert_eq!(save(&file, &before, &loaded), file);
}

#[test]
fn moved_stages_resize_and_spacing_persist_as_legacy_first_seat_and_slot() {
    let mut file = legacy();
    file["areas"][2]["grid"]["future"] = json!("keep");
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    let id = loaded.maps[0].grids[0].id;
    for command in [
        Command::MoveStage(id, 0, 2),
        Command::Resize(id, 3, 6),
        Command::Spacing(id, p(110., 68.)),
        Command::ShiftGrid(id, p(75., -19.)),
        Command::RenameGrid(id, "Tomorrow".into()),
        Command::InsertStage(id, 1, "Очередь".into()),
    ] {
        loaded.board.run(&mut loaded.maps, 0, command).unwrap();
    }
    let saved = save(&file, &before, &loaded);
    assert_eq!(saved["areas"][2]["grid"]["future"], "keep");
    assert_eq!(saved["areas"][2]["grid"]["rowSpacing"], 68);
    assert_eq!(saved["areas"][2]["grid"]["spacing"], 110);
    assert_eq!(item(&saved["notes"], "draft")["slot"], 3);
    let restored = read(&saved.to_string()).unwrap();
    assert_eq!(restored.maps[0].grids, loaded.maps[0].grids);
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::RemoveGrid(id))
        .unwrap();
    let saved = save(&file, &before, &loaded);
    assert_eq!(saved["areas"].as_array().unwrap().len(), 3);
    assert_eq!(
        saved["notes"].as_array().unwrap().len(),
        file["notes"].as_array().unwrap().len()
    );
    for id in ["draft", "review", "done"] {
        let note = item(&saved["notes"], id);
        assert!(note["areaId"].is_null() && note["slot"].is_null());
    }
}

#[test]
fn unpack_promotes_subfolders_and_grids_without_renaming_existing_records() {
    let mut file = legacy();
    file["areas"][1]["anchor"]["vendor"] = json!("keep");
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::Unpack(1))
        .unwrap();
    let saved = save(&file, &before, &loaded);
    assert_eq!(saved["areas"].as_array().unwrap().len(), 3);
    assert_eq!(
        item(&saved["areas"], "references")["anchor"]["vendor"],
        "keep"
    );
    assert!(item(&saved["areas"], "references")["parentId"].is_null());
    assert!(item(&saved["areas"], "swatches")["parentId"].is_null());
    assert!(item(&saved["notes"], "poster")["areaId"].is_null());
    assert!(item(&saved["mapInk"], "wave")["areaId"].is_null());
    assert_eq!(
        item(&saved["mapInk"], "wave")["points"],
        file["mapInk"][2]["points"]
    );
    assert_eq!(item(&saved["notes"], "blue")["areaId"], "swatches");
    let reopened = read(&saved.to_string()).unwrap();
    assert_eq!(reopened.maps.len(), 2);
    assert_eq!(reopened.maps[0].grids.len(), 2);
    loaded.board.history(&mut loaded.maps, false).unwrap();
    assert_eq!(save(&file, &before, &loaded), file);
}

#[test]
fn new_rows_have_stable_ids_on_repeat_saves_and_reopen_with_their_seats_and_shapes() {
    let file = json!({"areas":[],"notes":[{"id":"n","sealed":"opaque"},{"id":"s"}]});
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    loaded.maps.push(FolderMap {
        title: "Ideas".into(),
        id: "local-1".into(),
        ..Default::default()
    });
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::Folder(1, p(140., 0.)))
        .unwrap();
    let grid = loaded
        .board
        .run(
            &mut loaded.maps,
            0,
            Command::Track {
                center: p(0., 0.),
                title: "Queue".into(),
                stages: vec!["One".into(), "Two".into()],
                rows: 3,
            },
        )
        .unwrap()
        .grid
        .unwrap();
    loaded.maps[0].scene.nodes[1].selected = true;
    loaded
        .board
        .run(
            &mut loaded.maps,
            0,
            Command::Move {
                target: DropAt::Slot(grid, 3),
                leader: Some("s".into()),
            },
        )
        .unwrap();
    let ink = Ink {
        id: 0,
        origin: p(2., 5.),
        shape: InkShape::Pen([p(0., 0.), p(-3., -4.), p(4., -4.)].into()),
        style: InkStyle {
            color: InkColor::Rgb(0x962cee),
            width: 3.,
            glow: true,
        },
    };
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::Draw(ink))
        .unwrap();
    loaded.maps[0].scene.nodes[0].selected = true;
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::Group)
        .unwrap();
    loaded
        .board
        .run(
            &mut loaded.maps,
            0,
            Command::Move {
                target: DropAt::Folder(1),
                leader: Some("n".into()),
            },
        )
        .unwrap();
    let saved = save(&file, &before, &loaded);
    assert_eq!(save(&file, &before.clone(), &loaded), saved);
    let n = &saved["notes"][0];
    let group = n["mapGroupId"].as_str().unwrap();
    assert_eq!(group.len(), 36);
    assert_eq!(group.as_bytes()[14], b'4');
    assert!(matches!(group.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    assert_eq!(saved["mapInk"][0]["mapGroupId"], group);
    assert_eq!(n["areaId"], saved["areas"][0]["id"]);
    assert_ne!(n["areaId"], "local-1");
    assert_eq!(saved["notes"][1]["areaId"], saved["areas"][1]["id"]);
    assert_eq!(saved["notes"][1]["slot"], 3);
    let reopened = read(&saved.to_string()).unwrap();
    assert_eq!(reopened.maps[1].frames.len(), 1);
    assert_eq!(reopened.maps[1].ink[0].style, loaded.maps[1].ink[0].style);
    assert_eq!(
        reopened.maps[1].ink[0].bounds(),
        loaded.maps[1].ink[0].bounds()
    );
    loaded
        .board
        .run(&mut loaded.maps, 1, Command::Ungroup)
        .unwrap();
    let second = save(&file, &before, &loaded);
    assert_eq!(saved["areas"], second["areas"]);
    assert!(second["mapInk"][0].get("mapGroupId").is_none());
    assert!(second["notes"][0].get("mapGroupId").is_none());
}

#[test]
fn resizing_preserves_legacy_uniform_and_recorded_pen_profiles() {
    let file = json!({"areas":[],"notes":[],"mapInk":[
        {"id":"old","type":"pen","x":0,"y":0,"w":300,"h":50,"points":[[0,0],[0.6,1],[1,0]]},
        {"id":"new","type":"pen","x":0,"y":100,"w":300,"h":50,"points":[[0,0],[0.6,1],[1,0]],"strokeProfile":"freehand","pressures":[0.1,0.8,0.31]}
    ]});
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    for ink in &mut loaded.maps[0].ink {
        *ink = ink.resized(4, ink.origin + p(500., 70.), false);
    }
    let saved = save(&file, &before, &loaded);
    for i in [0, 1] {
        assert_eq!(saved["mapInk"][i]["w"].as_f64(), Some(500.));
        for key in ["pressures", "strokeProfile"] {
            assert_eq!(saved["mapInk"][i].get(key), file["mapInk"][i].get(key));
        }
    }
    let reopened = read(&saved.to_string()).unwrap();
    for (a, b) in reopened.maps[0].ink.iter().zip(&loaded.maps[0].ink) {
        let (InkShape::Pen(x), InkShape::Pen(y)) = (&a.shape, &b.shape) else {
            panic!("missing pen")
        };
        assert_eq!(x.profile(), y.profile());
    }
}

#[test]
fn pressure_survives_new_map_ink_folder_transfer_undo_and_reopening() {
    use videron_map::{ink::PenStroke, stroke::Profile};
    let file = json!({"areas":[{"id":"side"}],"notes":[],"mapInk":[]});
    let mut loaded = read(&file.to_string()).unwrap();
    let before = Layout::capture(&loaded.maps);
    let profile = Profile::Recorded([0.25, 0.75, 0.75].into());
    let stroke = PenStroke::from([p(0., 0.), p(-3., 9.), p(4., 1.)]).with_profile(profile.clone());
    let ink = Ink {
        id: 0,
        origin: p(10., 10.),
        shape: InkShape::Pen(stroke),
        style: InkStyle::default(),
    };
    loaded
        .board
        .run(&mut loaded.maps, 0, Command::Draw(ink))
        .unwrap();
    loaded
        .board
        .run(
            &mut loaded.maps,
            0,
            Command::Move {
                target: DropAt::Folder(1),
                leader: None,
            },
        )
        .unwrap();
    for (undo, page) in [(None, 1), (Some(false), 0), (Some(true), 1)] {
        if let Some(redo) = undo {
            loaded.board.history(&mut loaded.maps, redo).unwrap();
        }
        let saved = save(&file, &before, &loaded);
        let pen = &saved["mapInk"][0];
        assert_eq!(pen["strokeProfile"], "freehand");
        assert_eq!(pen["pressures"], json!([0.25, 0.75, 0.75]));
        assert_eq!(pen["points"].as_array().unwrap().len(), 3);
        let reopened = read(&saved.to_string()).unwrap();
        let InkShape::Pen(points) = &reopened.maps[page].ink[0].shape else {
            panic!("missing pen")
        };
        assert_eq!(points.profile(), &profile);
    }
}
