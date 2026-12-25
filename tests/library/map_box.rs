#[test]
fn map_box_selection_preserves_grid_notes_and_folder_contents_in_both_themes() {
    use serde_json::json;
    let data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное",
            "areas":[
                {"id":"folder","name":"Работы","anchor":{"x":-110,"y":-156}},
                {"id":"g1","name":"Идеи","grid":{"cols":1,"rows":1,"spacing":140,"rowSpacing":140,"x":-140,"y":24}},
                {"id":"g2","name":"В работе","grid":{"cols":2,"rows":1,"spacing":112,"rowSpacing":110,"x":49,"y":24}}
            ],
            "notes":[
                {"id":"a","title":"Материалы","links":["b"],"areaId":"g1","slot":0,"pinned":true,"body":[]},
                {"id":"b","title":"Съёмка","areaId":"g2","slot":1,"pinned":true,"body":[]},
                {"id":"c","title":"Архив","areaId":"folder","body":[]}
            ]
        }
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("map-box-{theme}"));
        let personal = &saved["spaces"]["personal"];
        assert_eq!(personal["areas"].as_array().unwrap().len(), 3);
        assert_eq!(personal["notes"].as_array().unwrap().len(), 3);
        for (id, folder) in [("a", "g1"), ("b", "g2"), ("c", "folder")] {
            let note = personal["notes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == id)
                .unwrap();
            assert_eq!(note["areaId"], folder);
        }
        let mut tree = data.clone();
        tree["spaces"]["personal"]["notes"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id":"root","title":"Свободная","body":[]
            }));
        let probe = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(probe.path().join("library.json"), tree.to_string()).unwrap();
        launch(probe.path(), &format!("map-box-tree-{theme}"));
    }
}
