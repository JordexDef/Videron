#[test]
fn editor_block_grips_at_both_ends_and_single_block_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    let notes = json!([{
        "id":"plan","title":"Поездка","bodyVersion":1,"body":[
            {"type":"paragraph","runs":[{"text":"Билеты","bold":true}]},
            {"type":"paragraph","runs":[{"text":"Гостиница","italic":true}]},
            {"type":"paragraph","runs":[{"text":"Встреча в субботу"}]}
        ]
    },{
        "id":"single","title":"Один блок","bodyVersion":1,
        "body":[{"type":"paragraph","runs":[{"text":"Согласовать время встречи"}]}]
    }]);
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":notes}}});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("editor-blocks-grip-{theme}"));
        for (i, note) in notes.as_array().unwrap().iter().enumerate() {
            assert_eq!(
                saved["spaces"]["personal"]["notes"][i]["body"],
                note["body"]
            );
        }
    }
}
