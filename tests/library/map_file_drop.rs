include!("map_file_drop_cases.rs");

#[test]
fn map_file_drop_keeps_target_layout_and_data_across_restarts() {
    use serde_json::json;
    use std::collections::HashSet;

    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let dir = temp.path();
        let library = json!({"version":3, "active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[
                {"id":"port","name":"Порт","folderLayoutVersion":1,
                 "anchor":{"x":MAP_DROP_ANCHOR.0,"y":MAP_DROP_ANCHOR.1}},
                {"id":"office","name":"Архив","anchor":{"x":-185,"y":-74}}
            ],"notes":[
                {"id":"keep","title":"Маяк","areaId":"office","x":33,"y":80,"pinned":true,
                 "body":[],"extra":{"keep":17}}
            ]},
            "other":{"name":"Работа","areas":[{"id":"port","name":"Другая папка"}],"notes":[]}
        }});
        let project = json!({"version":3,"active":"travel","spaces":{
            "travel":{"name":"Путешествие","areas":[],"notes":[]}
        }});
        fs::write(dir.join("library.json"), library.to_string()).unwrap();
        fs::write(dir.join("Проект.json"), project.to_string()).unwrap();
        fs::write(dir.join("Сбой.json"), r#"{"vault":"bogus","version":3}"#).unwrap();
        fs::write(dir.join("Контакты.json"), r#"[{"name":"Ирина"}]"#).unwrap();
        for (name, _, text) in MAP_DROP_FILES {
            fs::write(dir.join(name), text).unwrap();
        }

        let saved = launch(dir, &format!("map-file-drop-{theme}"));
        assert_eq!(saved["active"], "personal");
        assert_eq!(saved["spaces"]["other"], library["spaces"]["other"]);
        let space = &saved["spaces"]["personal"];
        assert_eq!(space["areas"].as_array().unwrap().len(), 2);
        let notes = space["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2 + MAP_DROP_FILES.len());
        assert_eq!(notes[0]["id"], "keep");
        assert_eq!(notes[0]["areaId"], "office");
        assert_eq!(notes[0]["extra"]["keep"], 17);
        let mut ids = HashSet::new();
        for (i, note) in notes[1..].iter().enumerate() {
            let (name, lang, text) = MAP_DROP_FILES[i.saturating_sub(1)];
            assert!(ids.insert(note["id"].as_str().unwrap()));
            assert_eq!(note["areaId"], "port");
            assert_eq!(note["title"], name);
            assert_eq!(note["type"], "data");
            assert_eq!(note["dataLanguage"], lang);
            assert_eq!(note["dataText"], text);
            let (x, y) = if i == 0 {
                MAP_DROP_ANCHOR
            } else {
                let index = (i - 1) as i32;
                (
                    MAP_DROP_POINT.0 + index % 5 * 110,
                    MAP_DROP_POINT.1 + index / 5 * 110,
                )
            };
            for (field, expected) in [("x", x), ("y", y)] {
                let actual = note[field].as_f64().unwrap();
                assert!(
                    (actual - f64::from(expected)).abs() < 0.01,
                    "{theme} {name} {field} = {actual}, expected {expected}"
                );
            }
        }
        // A restart must not replay either cancelled import or depend on
        // re-reading the originals. The project remains available for Open.
        for (name, _, text) in MAP_DROP_FILES {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), text);
            fs::remove_file(dir.join(name)).unwrap();
        }
        let reopened = launch(dir, &format!("map-file-drop-reopen-{theme}"));
        assert_eq!(reopened["spaces"], saved["spaces"]);
        assert_eq!(
            fs::read_to_string(dir.join("Проект.json")).unwrap(),
            project.to_string()
        );
    }
}
