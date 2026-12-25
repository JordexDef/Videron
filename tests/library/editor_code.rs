#[test]
fn editor_code_feedback_and_word_count_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let body = vec![
            json!({"type":"paragraph","runs":[{"text":"При"},{"text":"мер","bold":true},{"text":" данных"}]}),
            json!({"type":"code","language":"json","text":"[\n  {\"ключ\":\"🚀\",\"x\":}\n]"}),
            json!({"type":"paragraph","runs":[]}),
        ];
        let fixture = json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное","areas":[],"notes":[{
                "id":"code","title":"Запуск","bodyVersion":1,"body":body,
                "plain":videron_map::storage::editor_plain(&body)
            }]
        }}});
        fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("editor-code-{theme}"));
        let note = &saved["spaces"]["personal"]["notes"][0];
        assert_eq!(note["body"].as_array().unwrap(), &body);
        assert_eq!(note["plain"], videron_map::storage::editor_plain(&body));
    }
}
