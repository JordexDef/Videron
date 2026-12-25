#[test]
fn note_copy_keyboard_in_both_themes() {
    use serde_json::json;
    use std::collections::HashSet;

    fs::create_dir_all("output").unwrap();
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","view":{"manualLayout":true},
        "areas":[{"id":"desk","name":"Работы","anchor":{"x":220,"y":-120}}],
        "mapInk":[{"id":"mark","areaId":"desk","type":"rect","x":-205,"y":-110,"w":76,"h":60}],
        "notes":[
            {"id":"a","title":"План","x":-120,"y":-75,"links":["b"],"tags":[],
             "bodyVersion":1,"plain":"Маршрут","body":[
                {"type":"paragraph","runs":[{"text":"Маршрут","bold":true}]},
                {"type":"attachment","name":"route.txt","data":"SGk="}]},
            {"id":"b","title":"Приложение","x":80,"y":-75,"links":[],"tags":[],
             "bodyVersion":1,"plain":"Билет","body":[
                {"type":"paragraph","runs":[{"text":"Билет","italic":true}]}]}
        ]
    }}});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let result = launch(dir.path(), &format!("note-copy-{theme}"));
        let notes = result["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 4);
        let ids: HashSet<_> = notes.iter().map(|n| n["id"].as_str().unwrap()).collect();
        assert_eq!(ids.len(), 4);
        let mut copies = Vec::new();
        for original in data["spaces"]["personal"]["notes"].as_array().unwrap() {
            let source = notes.iter().find(|n| n["id"] == original["id"]).unwrap();
            assert!(source["areaId"].is_null());
            assert_eq!(source["body"], original["body"]);
            assert_eq!(source["links"], original["links"]);
            let copy = notes
                .iter()
                .find(|n| n["areaId"] == "desk" && n["body"] == source["body"])
                .unwrap();
            copies.push(copy);
        }
        assert_eq!(copies[0]["links"], json!([copies[1]["id"]]));
        assert_eq!(copies[1]["links"], json!([]));
    }
}
