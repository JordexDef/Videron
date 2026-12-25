#[test]
fn language_demo_live_editor_in_both_themes() {
    use serde_json::json;
    let samples: Vec<Value> =
        serde_json::from_str(include_str!("../../fixtures/demo-v01-content.json")).unwrap();
    let ids = [
        "e82d3c4c-e956-4697-8bee-ae96dbd4121d",
        "1520ba19-37da-49e9-af50-b6cc9fb1590c",
        "9C067E50-CEBC-4990-8574-A3027DF7DF42",
        "d01880dd-9819-4705-874c-74bf523dfdd6",
    ];
    let notes: Vec<_> = samples
        .iter()
        .enumerate()
        .map(|(i, sample)| {
            let mut note = sample["ru"].clone();
            note["id"] = if i < 23 {
                sample["id"].clone()
            } else {
                ids[i - 23].into()
            };
            note["links"] = if i == 23 { json!([ids[1]]) } else { json!([]) };
            note["x"] = (i * 50).into();
            note["y"] = 20.into();
            note["extension"] = json!({"value":i});
            note
        })
        .collect();
    let doc = json!({"version":3,"active":"demo","spaces":{
        "personal":{"areas":[],"notes":[]},
        "demo":{"name":"Пример карты","areas":[],"notes":notes}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        fs::write(root.join("library.json"), doc.to_string()).unwrap();
        fs::write(root.join("interface-theme.json"), json!(theme).to_string()).unwrap();
        let saved = launch(root, &format!("language-demo-{theme}"));
        let after = saved["spaces"]["demo"]["notes"].as_array().unwrap();
        assert_eq!(after.len(), notes.len());
        for (i, note) in after.iter().enumerate() {
            if i == 23 {
                assert_eq!(note["title"], "Моя заметка");
                assert_eq!(note["body"], samples[i]["en"]["body"]);
                for key in ["id", "links", "extension"] {
                    assert_eq!(note[key], notes[i][key]);
                }
            } else {
                assert_eq!(note, &notes[i]);
            }
        }
    }
}
