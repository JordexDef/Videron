#[test]
fn inline_sketch_resize_selection_zoom_and_close_errors_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let mut body = vec![
            json!({"type":"heading","runs":[{"text":"Место встречи"}]}),
            json!({"type":"drawing","presentation":"drawing","frame":{"width":550,"height":262,"tag":"keep"},
            "board":{"version":2,"elements":[
                {"id":"shape","type":"rect","x":335,"y":105,"w":290,"h":150,"fill":"#427e70","label":"Площадь"}
            ]}}),
            json!({"type":"paragraph","runs":[{"text":"За сквером повернуть направо."}]}),
        ];
        for i in 0..38 {
            body.push(json!({"type":"paragraph","runs":[{"text":format!("Ориентир {}",i+1)}]}));
        }
        let fixture = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[{
            "id":"route","title":"Маршрут","bodyVersion":1,"body":body,
            "plain":videron_map::storage::editor_plain(&body)
        }]}}});
        fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();
        for action in ["edit", "reopen"] {
            let saved = launch(dir.path(), &format!("inline-sketch-{action}-{theme}"));
            let note = &saved["spaces"]["personal"]["notes"][0];
            assert_eq!(note["body"][1]["board"], body[1]["board"]);
            assert_eq!(
                note["body"][1]["frame"],
                json!({"width":534,"height":286,"tag":"keep"})
            );
            assert_eq!(
                note["plain"],
                fixture["spaces"]["personal"]["notes"][0]["plain"]
            );
        }
    }
}
