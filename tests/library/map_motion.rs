#[test]
fn grid_form_stage_touch_and_motion_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = serde_json::json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное",
            "areas":[{"id":"flow","name":"Работы","grid":{"cols":2,"rows":2,"spacing":144,
                "rowSpacing":110,"x":-72,"y":-55,"stages":["Проект","Готово"]}}],
            "notes":[{"id":"keep","title":"План","areaId":"flow","slot":1,"body":[]}]
        }}});
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("grid-form-stage-{theme}"));
        let space = &saved["spaces"]["personal"];
        assert_eq!(
            space["areas"][0]["grid"]["stages"],
            serde_json::json!(["Проект", "Готово"])
        );
        assert_eq!(space["notes"][0]["slot"], 1);
    }
}

#[test]
fn tiles_cover_loading_and_motion_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    let fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/journal/Videron.space")).unwrap();
    let photo = &fixture["space"]["notes"][0]["body"][2];
    let notes = (0..36)
        .map(|i| {
            serde_json::json!({
                "id":format!("image-{i:02}"), "title":format!("Бухта {i:02}"), "areaId":"coast",
                "x":i % 6 * 116, "y": i / 6 * 112, "bodyVersion":1, "body":[photo]
            })
        })
        .collect::<Vec<_>>();
    let data = serde_json::json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[{"id":"coast","name":"Северный берег",
        "anchor":{"x":35,"y":100},"folderLayoutVersion":1}],"notes":notes
    }}});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("tiles-loading-{theme}"));
        assert!(saved["spaces"] == data["spaces"]);
    }
}
fn layer_fixture(case: &str, space: Value) {
    fs::create_dir_all("output").unwrap();
    let data = serde_json::json!({"version":3,"active":"personal","spaces":{"personal":space}});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("map-box-{case}-{theme}"));
        assert!(saved["spaces"] == data["spaces"]);
    }
}

#[test]
fn map_box_zoom_layers_in_both_themes() {
    use serde_json::json;
    let mut notes = vec![
        json!({"id":"beacon","title":"Маяк","pinned":true,"x":-115,"y":0,"body":[],
        "appearance":{"shape":"circle","radius":40,"icon":"lucide/flag","color":"#cc6424",
            "leftIcon":"phosphor/robot","rightIcon":"lucide/atom"}}),
    ];
    for i in 0..80 {
        notes.push(
            json!({"id":format!("jetty-{i}"), "title":format!("Причал № {i}"),
            "x":40 + (i % 10)*46, "y":-238+(i / 10)*68, "body":[], "pinned":true,
            "appearance":{"shape":"circle","radius":14}}),
        );
    }
    layer_fixture("zoom", json!({"name":"Личное","areas":[],"notes":notes}));
}

#[test]
fn map_box_drag_layers_in_both_themes() {
    layer_fixture(
        "drag",
        serde_json::json!({"name":"Личное","areas":[
        {"id":"dock","name":"Порт","anchor":{"x":182,"y":-68},"folderLayoutVersion":1},
        {"id":"seats","name":"Стоянка","grid":{"cols":2,"rows":2,"spacing":108,"rowSpacing":104,"x":-196,"y":148}}
    ], "notes":[{"id":"boat","title":"Яхта","x":-196,"y":-68,"body":[],"pinned":true,
        "appearance":{"shape":"circle","radius":23}}]}),
    );
}
