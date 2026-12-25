#[test]
fn grid_form_at_map_edge_reopens_with_selected_colors_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = serde_json::json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное",
            "areas":[{"id":"desk","name":"Рабочие материалы","color":"#b9bdc2","anchor":{"x":-160,"y":-80}}],
            "notes":[]
        }}});
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("grid-form-edit-{theme}"));
        let areas = &saved["spaces"]["personal"]["areas"];
        assert_eq!(areas[0]["color"], "#c5aa86");
        assert_eq!(areas[1]["color"], "#cb9890");
        assert_eq!(areas[1]["grid"]["spacing"], 120);
        assert_eq!(areas[1]["grid"]["rowSpacing"], 72);
        launch(dir.path(), &format!("grid-form-reopen-{theme}"));
    }
}

#[test]
fn grid_form_group_undo_reopen_tab_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = serde_json::json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное",
            "areas":[{"id":"seats","name":"Работы","grid":{"cols":2,"rows":2,"spacing":112,"rowSpacing":110,"x":0,"y":0}}],
            "notes":[{"id":"keep","title":"План","areaId":"seats","slot":2,"pinned":true,
                "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Подготовить чертёж"}]}]}],
            "mapInk":[{"id":"draft","type":"rect","x":-154,"y":54,"w":184,"h":110}]
        }}});
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("grid-form-group-{theme}"));
        let space = &saved["spaces"]["personal"];
        let note = &space["notes"][0];
        assert_eq!(note["areaId"], "seats");
        assert_eq!(note["slot"], 2);
        assert_eq!(note["pinned"], true);
        assert!(note.get("mapGroupId").is_none());
        assert_eq!(space["mapInk"], data["spaces"]["personal"]["mapInk"]);
        launch(dir.path(), &format!("grid-form-group-reopen-{theme}"));
    }
}
