#[test]
fn delayed_file_inserts_respect_closed_tabs_and_project_switches() {
    use serde_json::json;
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[
            undo_text_note("shared", "Дом"), undo_text_note("second", "Билеты")
        ]},
        "office":{"name":"Работа","areas":[],"notes":[undo_text_note("shared", "Офис")]}
    }});
    for stage in ["late-media-light", "late-media-dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(temp.path(), stage);
        assert_eq!(data["active"], "personal");
        let spaces = &data["spaces"];
        let personal = &spaces["personal"]["notes"];
        assert_eq!(personal[0]["plain"], "Новая версия");
        assert_eq!(personal[1]["plain"], "Билеты");
        assert!(!personal.to_string().contains("held.bin"));
        let office = &spaces["office"]["notes"][0]["body"];
        assert_eq!(office[0]["name"], "held.bin");
        assert_eq!(office[0]["data"], "c2FtcGxl");
        assert_eq!(office[1]["runs"][0]["text"], "Офис");
    }
}
