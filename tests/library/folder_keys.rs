#[test]
fn folder_keys_in_both_themes() {
    use serde_json::json;
    let data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","view":{"manualLayout":true,"links":false},
            "areas":[
                {"id":"desk","name":"Работы","anchor":{"x":200,"y":-120}},
                {"id":"nested","name":"Эскизы","parentId":"desk","anchor":{"x":270,"y":148}}
            ],
            "notes":[
                {"id":"a","areaId":"desk","x":-72,"y":10,"title":"Описание","links":["b"],"body":[],"mapGroupId":"pair"},
                {"id":"b","areaId":"desk","x":120,"y":0,"title":"Чертёж","body":[]}
            ],
            "mapInk":[{"id":"frame","areaId":"desk","mapGroupId":"pair","type":"rect","x":-152,"y":-40,"w":126,"h":110}]
        }
    }});
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("folder-keys-{theme}"));
        let saved = &saved["spaces"]["personal"];
        let a = saved["notes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == "a")
            .unwrap();
        assert_eq!(a["links"], json!(["b"]));
        assert_eq!(a["x"].as_f64(), Some(-72.));
        assert_eq!(a["y"].as_f64(), Some(10.));
        let ink = &saved["mapInk"][0];
        assert_eq!(ink["areaId"], "desk");
        assert_eq!(ink["mapGroupId"], a["mapGroupId"]);
        assert!(ink["mapGroupId"].is_string());
    }
}
