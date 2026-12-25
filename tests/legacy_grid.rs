use serde_json::json;
use videron_map::{
    board::{Board, Command},
    legacy_grid::{demo, load_map, read},
    p,
};

const EXAMPLE: &str = include_str!("../fixtures/grids.json");

#[test]
fn old_workspace_matches_js_check_workspace_and_moves_as_one_edit() {
    let map = demo();
    assert_eq!(map.grids, read(EXAMPLE).unwrap());
    assert_eq!(map.id, "");
    assert_eq!(
        map.grids[0].stages,
        ["Идеи", "В работе", "Проверка", "Готово"]
    );
    assert_eq!(map.grids[0].step, p(140., 112.));
    assert_eq!(map.grids[1].step, p(184., 184.));
    // Positions produced by frontend/data.js checkWorkspace on grids.json.
    let points = [
        (-440., -112.),
        (-440., 0.),
        (-300., -112.),
        (-300., 0.),
        (-160., -112.),
        (-20., -112.),
        (238., -92.),
        (422., 92.),
    ];
    let positions = |map: &videron_map::folders::FolderMap| {
        map.scene.nodes.iter().map(|n| n.pos).collect::<Vec<_>>()
    };
    let original = positions(&map);
    assert_eq!(original, points.map(|(x, y)| p(x, y)));
    let before = map.grids.clone();
    let mut maps = [map];
    let mut board = Board::default();
    board
        .run(&mut maps, 0, Command::MoveStage(before[0].id, 0, 3))
        .unwrap();
    assert_eq!(maps[0].scene.nodes[0].pos, p(-20., -112.));
    assert_eq!(maps[0].scene.nodes[1].pos, p(-20., 0.));
    assert_eq!(maps[0].grids[1], before[1]);
    board.history(&mut maps, false).unwrap();
    assert_eq!(positions(&maps[0]), original);
    assert_eq!(maps[0].grids, before);
    assert!(!board.can_undo());
}

#[test]
fn inline_libraries_use_only_the_active_space_and_never_follow_paths() {
    let space: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
    for version in 1..=3 {
        let library = json!({"active":"personal","version":version,"spaces":{"personal":space,"demo":{"notes":[],"areas":[]}}});
        assert_eq!(
            read(&format!("\u{feff}{library}")).unwrap(),
            read(EXAMPLE).unwrap()
        );
    }
    let linked = json!({"active":"f","version":3,"spaces":{"personal":space,"f":{"name":"Do not open","folder":"not/on/disk","encrypted":true}}});
    assert!(
        read(&linked.to_string())
            .unwrap_err()
            .contains("ссылка на папку")
    );
    let unknown = json!({"active":"personal","version":4,"spaces":{"personal":space}});
    assert!(read(&unknown.to_string()).is_err());
    for bad in [
        "",
        "[]",
        "{}",
        "null",
        r#"{"notes":[],"areas":[]}"#,
        r#"{"areas":[{"id":"a","grid":{"rows":1,"cols":1}}]}"#,
    ] {
        assert!(read(bad).is_err());
    }
}

#[test]
fn folder_space_json_matches_go_envelope_and_keeps_vaults_closed() {
    let source: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
    let mut wrapped = json!({"format":"videron.space","version":1,"space":source});
    assert_eq!(read(&wrapped.to_string()).unwrap(), read(EXAMPLE).unwrap());
    wrapped["version"] = json!(2);
    assert!(read(&wrapped.to_string()).is_err());
    wrapped["version"] = json!(1);
    wrapped["format"] = json!("not.videron");
    assert!(read(&wrapped.to_string()).is_err());
    let locked = json!({"vault":"videron.space","version":1,"data":"private"});
    let err = read(&locked.to_string()).unwrap_err();
    assert!(err.contains("зашифрован"));
    assert!(!err.contains("private"));
}

#[test]
fn map_rejects_extreme_coordinates_and_preserves_line_labels() {
    let mut data = json!({"name":"One\ntwo","areas":[{"id":"a","name":"Week\nA","grid":{"cols":1,"rows":1,"stages":["Todo\n1"]}}],
        "notes":[{"id":"a0","areaId":"a","title":"One\ntwo","slot":0}]});
    let map = load_map(&data.to_string()).unwrap();
    assert_eq!(map.scene.nodes[0].title, "One two");
    assert_eq!(map.title, "One two");
    assert_eq!(map.grids[0].title, "Week A");
    assert_eq!(map.grids[0].stages, ["Todo 1"]);
    for x in [1e30, -1e30, 1e99] {
        data["areas"][0]["grid"]["x"] = json!(x);
        assert!(read(&data.to_string()).is_err());
    }
}

#[test]
fn invalid_properties_fall_back_exactly_like_old_grids() {
    let data = json!({"areas":[
        {"id":"legacy","grid":{"x":20.5,"y":-4,"cols":2,"rows":3,"spacing":78,"stages":["Повтор","Повтор"]}},
        {"id":"corrupt","grid":{"x":"bad","cols":1,"rows":1,"spacing":23,"rowSpacing":320,"stages":[" "]}},
        {"id":"too-wide","grid":{"cols":101,"rows":2}},
        {"id":"broken","grid":{"cols":1.5,"rows":1}},
        {"id":"too-long","grid":{"cols":1,"rows":2,"spacing":24,"rowSpacing":321,"stages":["🎛".repeat(41)]}},
        {"id":"boundary","grid":{"cols":1,"rows":2,"spacing":320,"rowSpacing":24,"stages":["🎛".repeat(40)]}}
    ],"notes":[]});
    let grids = read(&data.to_string()).unwrap();
    assert_eq!(grids.len(), 4);
    assert_eq!(grids[0].step, p(78., 78.));
    assert_eq!(grids[0].position(0), p(20.5, -4.));
    assert_eq!(grids[0].position(5), p(98.5, 152.));
    assert_eq!(grids[0].stages, ["Повтор", "Повтор"]);
    assert_eq!(grids[1].position(0), p(0., 0.));
    assert_eq!(grids[1].step, p(184., 320.));
    assert!(grids[1].stages.is_empty());
    assert!(grids[2].stages.is_empty());
    assert_eq!(grids[2].step, p(24., 24.));
    assert_eq!(grids[3].stages.len(), 1);
    assert_eq!(grids[3].step, p(320., 24.));
}

#[test]
fn reserve_valid_seats_before_sibling_overflow_and_keep_surplus_on_map() {
    let data = json!({"areas":[
        {"id":"parent","grid":{"cols":3,"rows":1}},
        {"id":"left","parentId":"parent","grid":{"cols":1,"rows":1}},
        {"id":"right","parentId":"parent","grid":{"cols":1,"rows":1}},
        {"id":"folder"}
    ],"notes":[
        {"id":"left-1","areaId":"left","slot":0},
        {"id":"left-2","areaId":"left","slot":0},
        {"id":"right-2","areaId":"right","slot":33},
        {"id":"free","areaId":"right","slot":null},
        {"id":"right-1","areaId":"right","slot":0},
        {"id":"parent-1","areaId":"parent","slot":1},
        {"id":"ordinary","areaId":"folder","slot":1}
    ]});
    let map = load_map(&data.to_string()).unwrap();
    assert_eq!(map.scene.nodes.len(), 6);
    let names = map.grids[0]
        .slots
        .iter()
        .flatten()
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(names, ["left-2", "parent-1", "right-2"]);
    assert_eq!(map.grids[1].slots[0].as_deref(), Some("left-1"));
    assert_eq!(map.grids[2].slots[0].as_deref(), Some("right-1"));
    let excess = &map.scene.nodes[3];
    assert_eq!(excess.id, "free");
    assert!(map.grids.iter().all(|g| g.nearest(excess.pos).is_none()));
}

#[test]
fn cycles_terminate_and_encrypted_records_export_no_private_text() {
    let data = json!({"areas":[
        {"id":"a","parentId":"b","grid":{"cols":1,"rows":1,"spacing":24}},
        {"id":"b","parentId":"a","grid":{"cols":1,"rows":1}}
    ],"notes":[
        {"id":"1","areaId":"a","slot":0,"sealed":"ciphertext","title":"secret","plain":"secret","body":[{"type":"credentials"}]},
        {"id":"2","areaId":"a","slot":0,"sealed":null,"title":"secret"},
        {"id":"3","areaId":"a","pinned":true}
    ]});
    let map = load_map(&data.to_string()).unwrap();
    assert_eq!(map.scene.nodes.len(), 3);
    assert_eq!(map.grids[1].slots[0].as_deref(), Some("2"));
    assert!(map.scene.radius(&map.scene.nodes[0]) < 12.);
    assert!(map.scene.nodes[2].pinned);
    for note in &map.scene.nodes[..2] {
        assert_eq!(note.title, "Зашифрованная заметка");
        assert!(note.plain.is_empty());
    }
}

#[test]
fn never_guess_between_duplicate_ids_or_overallocate_empty_layouts() {
    let a = json!({"id":"g","grid":{"cols":2,"rows":2}});
    let n = json!({"id":"n","areaId":"g","slot":0});
    assert!(read(&json!({"areas":[a,a],"notes":[n]}).to_string()).is_err());
    assert!(read(&json!({"areas":[a],"notes":[n,n]}).to_string()).is_err());
    let many = (0..101)
        .map(|i| json!({"id":i.to_string(),"grid":{"cols":100,"rows":100}}))
        .collect::<Vec<_>>();
    let data = json!({"areas":many,"notes":[]});
    assert!(read(&data.to_string()).unwrap_err().contains("миллиона"));
}
