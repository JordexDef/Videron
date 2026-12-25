#[test]
fn editor_text_controls_drag_and_details_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let body = json!([
            {"type":"paragraph","runs":[{"text":"alpha","bold":true,"href":"https://example.test/"}]},
            {"type":"paragraph","runs":[{"text":"bravo","italic":true}]},
            {"type":"paragraph","runs":[{"text":"charlie"}]},
            {"type":"divider"},
            {"type":"paragraph","runs":[{"text":"delta"}]}
        ]);
        let items = |n: usize| (0..n)
            .map(|i| json!({"type":"paragraph","runs":[{"text":format!("Paragraph {i}")}]}))
            .collect::<Vec<_>>();
        let data = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
            {"id":"draft","title":"Draft","bodyVersion":1,"body":body,"x":10,"y":20},
            {"id":"rows","title":"Rows","bodyVersion":1,"body":items(72),"x":210,"y":20},
            {"id":"long","title":"Long","bodyVersion":1,"body":items(250),"x":410,"y":20},
            {"id":"board","title":"Canvas","type":"canvas","board":{"version":2,"elements":[]},"x":400,"y":240}
        ]}}});
        fs::write(temp.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("editor-text-{theme}"));
        let notes = &saved["spaces"]["personal"]["notes"];
        for i in 0..3 {
            assert_eq!(notes[i]["body"], data["spaces"]["personal"]["notes"][i]["body"]);
        }
        let details = temp.path().join("note-details.json");
        assert_eq!(fs::read_to_string(&details).unwrap(), "true");
        let saved = launch(temp.path(), &format!("editor-text-reopen-{theme}"));
        assert_eq!(fs::read_to_string(details).unwrap(), "false");
        assert_eq!(saved["spaces"]["personal"]["notes"][0]["body"], body);
    }
}
