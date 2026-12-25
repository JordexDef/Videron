#[test]
fn editor_links_folder_paths_selection_and_undo_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let folder = temp.path().join("Отчёты за май");
        assert!(!folder.exists()); // All link activations must end before launching the file manager.
        let body = json!([
            {"type":"paragraph","runs":[{"text":"Мой ","bold":true,"folderPath":folder},{"text":"каталог","italic":true,"folderPath":folder}]},
            {"type":"quote","runs":[{"text":"Заметки к отчёту","color":"#11AA33"}]},
            {"type":"paragraph","runs":[]}
        ]);
        let data = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
            {"id":"album","title":"Ссылки на папки","bodyVersion":1,"body":body,"x":10,"y":20}
        ]}}});
        fs::write(temp.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("editor-links-{theme}"));
        let after = &saved["spaces"]["personal"]["notes"][0]["body"];
        assert_eq!(after[0], body[0]);
        assert_eq!(after[1], body[1]);
        assert_eq!(after[2]["runs"][0]["text"], "Отчёты за май");
        assert_eq!(after[2]["runs"][0]["folderPath"], folder.to_str().unwrap());
        assert!(after[2]["runs"][0].get("href").is_none());
    }
}
