#[test]
fn map_picker_moves_only_selected_notes_and_reopens_new_folder_in_both_themes() {
    use serde_json::json;
    let fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/protected/open/Videron.space")).unwrap();
    let mut log = fixture["space"]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "log")
        .unwrap()
        .clone();
    log["x"] = json!(196);
    log["y"] = json!(150);
    log["pinned"] = json!(true);
    let mut data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[
            {"id":"archive","name":"Архив","anchor":{"x":-175,"y":-165},"folderLayoutVersion":1},
            {"id":"old","name":"Зимний порт","parentId":"archive"},
            {"id":"port","name":"Порт","color":"#b075ec","parentId":"archive","folderLayoutVersion":1},
            {"id":"short","name":"Причал","parentId":"archive","color":"#228480",
             "grid":{"cols":2,"rows":1,"spacing":100,"x":55,"y":35}},
            {"id":"empty","parentId":"port","grid":{"cols":3,"rows":2,"spacing":90,"x":0,"y":0}}
        ],"notes":[
            {"id":"scheme","title":"План","x":-105,"y":15,"body":[],"pinned":true},
            {"id":"route","title":"Маршрут","x":85,"y":15,"body":[],"pinned":true},
            {"id":"seat","title":"Маяк","areaId":"short","slot":0,"body":[],"pinned":true},
            log
        ],"mapInk":[{"id":"frame","type":"rect","x":190,"y":-120,"w":76,"h":54}]}
    }});
    let areas = data["spaces"]["personal"]["areas"].as_array_mut().unwrap();
    for i in 0..50 {
        areas
            .push(json!({"id":format!("s{i}"),"name":format!("Ящик {i:02}"),"parentId":"archive"}));
    }
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("map-picker-{theme}"));
        let space = &saved["spaces"]["personal"];
        let areas = space["areas"].as_array().unwrap();
        assert_eq!(areas.len(), 56);
        let created = areas.iter().find(|a| a["name"] == "Репортаж").unwrap();
        assert_eq!(created["parentId"], "port");
        let notes = space["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 4);
        for id in ["route", "scheme"] {
            assert_eq!(
                notes.iter().find(|n| n["id"] == id).unwrap()["areaId"],
                created["id"]
            );
        }
        let seat = notes.iter().find(|n| n["id"] == "seat").unwrap();
        assert_eq!(seat["areaId"], "short");
        assert_eq!(seat["slot"], 0);
        let reopened = launch(temp.path(), &format!("map-picker-reopen-{theme}"));
        assert_eq!(reopened["spaces"], saved["spaces"]);
    }
}
