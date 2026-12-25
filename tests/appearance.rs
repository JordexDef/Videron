use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::tempdir;
use videron_map::{
    Appearance, BadgeSize, Shape,
    board::{Command, DropAt},
    content_radius, legacy_grid, legacy_note, legacy_workspace, p,
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

fn style() -> Appearance {
    Appearance {
        shape: Shape::Pentagon,
        color: Some(0x0a8cfe),
        radius: Some(78),
        icon: Some("lucide/flag"),
        left_icon: Some("phosphor/robot"),
        right_icon: Some("lucide/atom"),
        badge_size: BadgeSize::Large,
    }
}

#[test]
fn automatic_tint_tracks_live_folder_grid_and_undo_without_changing_the_override() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("colors.json");
    let source = json!({"areas":[
        {"id":"folder","color":"#b00b45"},
        {"id":"seats","parentId":"folder","color":"#0f7","grid":{"rows":1,"cols":1}}
    ], "notes":[{"id":"a","color":"#135","appearance":{"color":"#DC86FF"}}]});
    fs::write(&path, source.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let maps = &mut opened.file.maps;
    let board = &mut opened.file.board;
    let move_to = |target| Command::Move {
        target,
        leader: Some("a".into()),
    };
    let grid = maps[1].grids[0].id;
    maps[0].scene.nodes[0].selected = true;
    board.run(maps, 0, move_to(DropAt::Folder(1))).unwrap();
    opened.store.refresh_tints(maps);
    assert_eq!(maps[1].scene.nodes[0].inherited_tint, Some(0xb00b45));
    maps[1].scene.nodes[0].selected = true;
    board.run(maps, 1, move_to(DropAt::Slot(grid, 0))).unwrap();
    let before = Layout::capture(maps);
    opened.store.refresh_tints(maps);
    assert!(Layout::capture(maps) == before);
    assert_eq!(maps[1].scene.nodes[0].inherited_tint, Some(0x00ff77));
    assert_eq!(maps[1].scene.nodes[0].appearance.color, Some(0xdc86ff));
    board.history(maps, false).unwrap();
    opened.store.refresh_tints(maps);
    assert_eq!(maps[1].scene.nodes[0].inherited_tint, Some(0xb00b45));
    board.history(maps, false).unwrap();
    opened.store.refresh_tints(maps);
    assert_eq!(maps[0].scene.nodes[0].inherited_tint, Some(0x113355));

    let new_grid = board
        .run(
            maps,
            0,
            Command::Grid {
                center: p(80., 50.),
                cols: 1,
                rows: 1,
            },
        )
        .unwrap()
        .grid
        .unwrap();
    maps[0].scene.nodes[0].selected = true;
    board
        .run(maps, 0, move_to(DropAt::Slot(new_grid, 0)))
        .unwrap();
    opened.store.refresh_tints(maps);
    assert_eq!(maps[0].scene.nodes[0].inherited_tint, Some(0xa7b9cf));
    opened.store.save(&Layout::capture(maps)).unwrap();
    let reopened = Store::open(&path, None).unwrap();
    assert_eq!(
        reopened.file.maps[0].scene.nodes[0].inherited_tint,
        Some(0xa7b9cf)
    );
}

#[test]
fn later_style_survives_background_acknowledgment_and_editor_only_recovery() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.json");
    let source = json!({"areas":[], "notes":[{"id":"n","title":"Draft","body":[]}]});
    fs::write(&path, source.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let maps = &mut opened.file.maps;
    maps[0].scene.nodes[0].set_appearance(style());
    let initial = Layout::capture(maps);
    let mut background = opened.store.clone();
    let next = Appearance {
        color: None,
        badge_size: BadgeSize::Hidden,
        radius: None,
        ..style()
    };
    maps[0].scene.nodes[0].set_appearance(next);
    let changed = Layout::capture(maps);
    background.save(&initial).unwrap();
    opened.store.acknowledge(background).unwrap();
    assert!(opened.store.changed(&changed));
    assert_eq!(
        opened.store.checkpoint(&changed).unwrap(),
        Checkpoint::Staged
    );
    drop(opened);

    let mut recovered = Store::open(&path, None).unwrap();
    assert!(recovered.store.recovered());
    assert_eq!(recovered.file.maps[0].scene.nodes[0].appearance, next);
    let last = Appearance {
        left_icon: None,
        icon: Some("phosphor/heart"),
        ..next
    };
    recovered.file.maps[0].scene.nodes[0].set_appearance(last);
    let final_layout = Layout::capture(&recovered.file.maps);
    recovered.store.save(&final_layout).unwrap();
    recovered.store.rename("n", None, "Edited").unwrap();
    assert_eq!(
        recovered.store.checkpoint(&final_layout).unwrap(),
        Checkpoint::Staged
    );
    drop(recovered);
    let mut resumed = Store::open(&path, None).unwrap();
    assert!(resumed.store.recovered());
    assert_eq!(resumed.file.maps[0].scene.nodes[0].appearance, last);
    assert_eq!(resumed.store.public_title("n"), Some("Edited"));
    resumed
        .store
        .flush(&Layout::capture(&resumed.file.maps))
        .unwrap();
    let saved = read(&path);
    assert_eq!(
        saved["notes"][0]["appearance"],
        json!({
            "shape":"pentagon","icon":"phosphor/heart","color":null,
            "badgeSize":"hidden","rightIcon":"lucide/atom"
        })
    );
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn import_uses_public_fields_and_retains_auto_size_under_a_seat_limit() {
    let file = json!({
        "areas":[{"id":"g","color":"#3C9","grid":{"rows":1,"cols":1,"spacing":24}}],
        "notes":[{"id":"n","areaId":"g","slot":0,"type":"data","dataText":"🍏🍏","color":"#f00",
            "appearance":{"shape":"pentagon","color":"#0A8CfE","icon":"lucide/flag",
                "radius":78.0,"leftIcon":"phosphor/robot","rightIcon":"lucide/atom","badgeSize":"large"}}]
    }).to_string();
    let mut loaded = legacy_workspace::read(&file).unwrap();
    let scene = &mut loaded.maps[0].scene;
    let node = &scene.nodes[0];
    assert_eq!(node.appearance, style());
    assert_eq!(node.shape, Shape::Pentagon);
    assert_eq!(node.inherited_tint, Some(0x33cc99));
    assert_eq!(node.r, 78.);
    assert!(scene.seated(node) && scene.radius(node) < node.r);
    assert_eq!(node.auto_radius, content_radius(4));
    assert_eq!(
        legacy_grid::load_map(&file).unwrap().scene.nodes[0].appearance,
        style()
    );
    let node = &mut scene.nodes[0];
    node.set_appearance(Appearance::default());
    assert_eq!(node.r, content_radius(4));
    assert_eq!(node.shape, Shape::Circle);
    assert_eq!(node.inherited_tint, Some(0x33cc99));
}

#[test]
fn catalogue_ids_and_limits_are_checked_on_input_and_before_writing() {
    let mut parsed = legacy_note::parse(
        &json!({"id":"n","appearance":{
            "shape":"unknown","color":"#abc","radius":78.5,"badgeSize":"bad",
            "icon":"file:///icon.svg","leftIcon":{"svg":"data"},"rightIcon":"phosphor/missing"
        }}),
        0,
    )
    .unwrap();
    assert_eq!(parsed.appearance, Appearance::default());
    for &id in Appearance::icons() {
        let value = json!({"id":"n","appearance":{"icon":id}});
        let n = legacy_note::parse(&value, 0).unwrap();
        assert_eq!(n.appearance.icon, Some(id));
        assert!(n.appearance.valid());
    }
    let mut maps = [videron_map::folders::FolderMap::default()];
    parsed.set_appearance(style());
    maps[0].scene.nodes.push(parsed);
    let before = Layout::capture(&maps);
    for invalid in [
        Appearance {
            radius: Some(15),
            ..style()
        },
        Appearance {
            radius: Some(79),
            ..style()
        },
        Appearance {
            color: Some(0x1000000),
            ..style()
        },
        Appearance {
            right_icon: Some("<svg/>"),
            ..style()
        },
    ] {
        assert!(!invalid.valid());
        maps[0].scene.nodes[0].appearance = invalid;
        let mut raw = json!({"areas":[],"notes":[{"id":"n"}]});
        assert!(before.apply(&Layout::capture(&maps), &mut raw).is_err());
        assert!(raw["notes"][0].get("appearance").is_none());
    }
}

#[test]
fn style_save_then_undo_retains_source_extensions_and_new_editor_changes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.json");
    let original = json!({"areas":[], "notes":[
        {"id":"a","title":"A","color":"#f05","body":[],"extra":42,
         "appearance":{"color":"#FEDcBA","badgeSize":"small","extension":{"t":1}}},
        {"id":"b","appearance":{"icon":"future/unknown","color":"#bad","future":true}}
    ]});
    fs::write(&path, original.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let maps = &mut opened.file.maps;
    let initial = maps[0].scene.nodes[0].appearance;
    assert_eq!(initial.badge_size, BadgeSize::Small);
    assert_eq!(initial.color, Some(0xfedcba));
    assert_eq!(opened.store.inherited_color("a", ""), 0xff0055);
    maps[0].scene.nodes[0].set_appearance(Appearance {
        shape: Shape::Square,
        ..initial
    });
    opened.store.save(&Layout::capture(maps)).unwrap();
    let mut expected = original.clone();
    expected["notes"][0]["appearance"]["shape"] = json!("square");
    assert_eq!(read(&path), expected);

    maps[0].scene.nodes[0].set_appearance(style());
    let changed = Layout::capture(maps);
    assert!(opened.store.changed(&changed));
    opened.store.save(&changed).unwrap();
    assert!(!opened.store.changed(&changed));
    assert_eq!(opened.store.tab_color("a", ""), 0x0a8cfe);
    assert_eq!(opened.store.tab_symbol("a"), ("text", style().icon));
    let saved = read(&path);
    assert_eq!(
        saved["notes"][0]["appearance"],
        json!({
            "color":"#0a8cfe","icon":"lucide/flag","shape":"pentagon","leftIcon":"phosphor/robot",
            "rightIcon":"lucide/atom","radius":78,"badgeSize":"large","extension":{"t":1}
        })
    );
    assert_eq!(saved["notes"][1], original["notes"][1]);
    let reopened = Store::open(&path, None).unwrap();
    assert_eq!(reopened.file.maps[0].scene.nodes[0].appearance, style());

    opened.store.rename("a", None, "Edited").unwrap();
    maps[0].scene.nodes[0].set_appearance(initial);
    let undo = Layout::capture(maps);
    opened.store.save(&undo).unwrap();
    let restored = read(&path);
    assert_eq!(restored["notes"][0]["title"], "Edited");
    assert_eq!(
        restored["notes"][0]["appearance"],
        original["notes"][0]["appearance"]
    );
    assert_eq!(restored["notes"][0]["extra"], 42);
    assert_eq!(opened.store.tab_color("a", ""), 0xfedcba);
}

#[test]
fn v050_sealed_style_patch_merges_with_new_badges_without_changing_ciphertext() {
    use std::collections::BTreeMap;
    use videron_map::shared_merge::merge;
    // Generated and checked with the actual tagged checkNote and
    // WorkspaceRecords in tools/check_appearance_v050.mjs.
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/appearance-v050.json")).unwrap();
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.json");
    const PASSWORD: &str = "note-fixture-only";
    let doc = json!({"name":"Desk","areas":[],"notes":[{
        "id":"a","title":"Private title","body":[{"type":"code","text":"Private content"}],
        "tags":[],"links":[],"appearance":fixture["base"]
    }]});
    fs::write(&path, doc.to_string()).unwrap();
    let f = Store::open(&path, None).unwrap();
    f.store
        .protect_note("a", PASSWORD, &Layout::capture(&f.file.maps))
        .unwrap();
    let base = read(&path);
    assert_eq!(base["notes"][0]["appearance"], fixture["base"]);
    let mut legacy = base.clone();
    let edit = &fixture["patch"]["notes"]["edit"][0];
    assert_eq!(edit["id"], legacy["notes"][0]["id"]);
    // set.appearance is a replacement, not a deep merge.
    legacy["notes"][0]
        .as_object_mut()
        .unwrap()
        .extend(edit["set"].as_object().unwrap().clone());
    let mut modern = base.clone();
    modern["notes"][0]["appearance"] = fixture["modern"].clone();
    let choices = BTreeMap::new();
    let forward = merge(&base, &legacy, &modern, &choices).unwrap();
    let reverse = merge(&base, &modern, &legacy, &choices).unwrap();
    assert!(forward.conflicts.is_empty() && reverse.conflicts.is_empty());
    assert_eq!(forward.value, reverse.value);
    assert_eq!(
        forward.value["notes"][0]["sealed"],
        base["notes"][0]["sealed"]
    );
    assert!(!forward.value.to_string().contains("Private"));
    fs::write(&path, forward.value.to_string()).unwrap();
    let reopened = Store::open(&path, None).unwrap();
    let node = &reopened.file.maps[0].scene.nodes[0];
    assert!(node.locked);
    assert_eq!(
        node.appearance,
        Appearance {
            shape: Shape::Square,
            color: Some(0xfedcba),
            icon: Some("phosphor/heart"),
            ..style()
        }
    );
    let private = reopened.store.unlock("a", PASSWORD).unwrap();
    assert_eq!(
        private.editor_note().unwrap()["body"],
        doc["notes"][0]["body"]
    );

    // Neither a competing shape edit nor a reset is safe to infer.
    let check_conflict = |local: &Value, remote: &Value| {
        let conflict = merge(&base, local, remote, &choices).unwrap();
        assert_eq!(conflict.conflicts.len(), 1);
        assert_eq!(conflict.conflicts[0].key, "note:a");
        for use_remote in [false, true] {
            let choices = BTreeMap::from([("note:a".to_owned(), use_remote)]);
            let selected = merge(&base, local, remote, &choices).unwrap();
            assert!(selected.conflicts.is_empty());
            let chosen = if use_remote { remote } else { local };
            assert_eq!(selected.value["notes"], chosen["notes"]);
        }
    };
    let mut competing = modern.clone();
    competing["notes"][0]["appearance"]["shape"] = json!("triangle");
    check_conflict(&legacy, &competing);
    legacy["notes"][0]["appearance"] = json!({"shape":"circle","icon":null,"color":null});
    check_conflict(&legacy, &modern);
}

#[test]
fn locked_style_edit_and_reset_leave_ciphertext_and_private_extensions_intact() {
    const PASSWORD: &str = "note-fixture-only";
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.json");
    let original = json!({"areas":[], "notes":[{
        "id":"a","title":"Private title","body":[{"type":"code","text":"Private content"}],
        "tags":[],"links":[],"weight":12345,
        "appearance":{"shape":"diamond","radius":40,"icon":"phosphor/heart",
            "leftIcon":"phosphor/flag-pennant","badgeSize":"hidden","extension":"Private extension"}
    }]});
    fs::write(&path, original.to_string()).unwrap();
    let unsealed = Store::open(&path, None).unwrap();
    unsealed
        .store
        .protect_note("a", PASSWORD, &Layout::capture(&unsealed.file.maps))
        .unwrap();
    let protected = read(&path);
    let sealed = &protected["notes"][0]["sealed"];
    assert!(sealed.is_string());
    let mut opened = Store::open(&path, None).unwrap();
    let node = &mut opened.file.maps[0].scene.nodes[0];
    assert!(node.locked && node.plain.is_empty());
    assert_eq!(node.auto_radius, content_radius(0));
    assert_eq!(node.appearance.badge_size, BadgeSize::Hidden);
    node.set_appearance(style());
    let layout = Layout::capture(&opened.file.maps);
    assert_eq!(
        opened.store.checkpoint(&layout).unwrap(),
        Checkpoint::Staged
    );
    opened.store.save(&layout).unwrap();
    let saved = read(&path);
    assert_eq!(&saved["notes"][0]["sealed"], sealed);
    assert!(!saved.to_string().contains("Private"));
    let mut reopened = Store::open(&path, None).unwrap();
    let node = &mut reopened.file.maps[0].scene.nodes[0];
    assert_eq!(node.appearance, style());

    // Apply just the three public fields known to the older client. The
    // encrypted content and the newer style fields must survive this update.
    let partial = Appearance {
        shape: Shape::Square,
        color: Some(0xfedcba),
        icon: Some("phosphor/heart"),
        ..node.appearance
    };
    node.set_appearance(partial);
    reopened
        .store
        .save(&Layout::capture(&reopened.file.maps))
        .unwrap();
    let mut expected = saved;
    let appearance = &mut expected["notes"][0]["appearance"];
    appearance["shape"] = json!("square");
    appearance["color"] = json!("#fedcba");
    appearance["icon"] = json!("phosphor/heart");
    assert_eq!(read(&path), expected);
    let mut reopened = Store::open(&path, None).unwrap();
    let node = &mut reopened.file.maps[0].scene.nodes[0];
    assert!(node.locked);
    assert_eq!(node.appearance, partial);
    node.set_appearance(Appearance::default());
    assert_eq!(node.r, content_radius(0));
    reopened
        .store
        .save(&Layout::capture(&reopened.file.maps))
        .unwrap();
    let reset = read(&path);
    assert_eq!(&reset["notes"][0]["sealed"], sealed);
    assert_eq!(
        reset["notes"][0]["appearance"],
        json!({"shape":"circle","icon":null,"color":null})
    );
    assert!(!reset.to_string().contains("Private"));
    let final_file = Store::open(&path, None).unwrap();
    let private = final_file.store.unlock("a", PASSWORD).unwrap();
    assert_eq!(private.title(), "Private title");
    assert_eq!(private.plain(), "Private content");
    assert_eq!(
        private.editor_note().unwrap()["appearance"],
        json!({
            "shape":"circle","icon":null,"color":null,"extension":"Private extension"
        })
    );
}
