#[test]
fn tree_drag_hover_scroll_root_and_cancel_in_both_themes() {
    use serde_json::json;
    let mut areas = vec![
        json!({"id":"source", "name":"Альбом", "anchor":{"x":-120, "y":0}, "folderLayoutVersion":1}),
        json!({"id":"seats", "name":"План", "parentId":"source", "grid":{
            "cols":2, "rows":1, "spacing":125, "rowSpacing":125, "x":0, "y":0
        }}),
        json!({"id":"branch", "name":"Каталог", "anchor":{"x":120, "y":0}}),
    ];
    for i in 0..40 {
        areas.push(
            json!({"id":format!("part-{i:02}"), "name":format!("Серия {i:02}"),
            "parentId":"branch", "anchor":{"x":(i%8)*170, "y":(i/8)*120}}),
        );
    }
    let data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","view":{"manualLayout":true},"areas":areas,
            "notes":[
                {"id":"moving","title":"Обложка","areaId":"seats","slot":0,"pinned":true,"body":[]},
                {"id":"peer","title":"Эскиз","areaId":"seats","slot":1,"pinned":true,"body":[]},
                {"id":"first","title":"Карандаш","areaId":"source","x":-100,"y":150,"body":[]},
                {"id":"second","title":"Масло","areaId":"source","x":100,"y":150,"body":[]}
            ]
        }
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("tree-drag-{theme}"));
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 4);
        let note = |id: &str| notes.iter().find(|n| n["id"] == id).unwrap();
        for id in ["first", "second"] {
            assert!(note(id)["areaId"].as_str().unwrap_or_default().is_empty());
        }
        for (id, slot) in [("moving", 0), ("peer", 1)] {
            assert_eq!(note(id)["areaId"], "seats");
            assert_eq!(note(id)["slot"], slot);
        }
    }
}
