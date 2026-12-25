#[test]
fn credentials_ui_filter_focus_and_copy_both_themes() {
    use serde_json::json;
    use videron_map::storage::Store;

    // Start with no credentials. Only the test window enters the synthetic
    // values, after the note's own protection has been enabled.
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[{
            "id":"account","title":"Доступы","type":"text","tags":[],"links":[],
            "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Сервисы проекта"}]}],
            "x":90,"y":0
        },{
            "id":"edges","title":"Показатели","type":"canvas","x":430,"y":0,
            "board":{"version":2,"elements":[
                {"id":"source","type":"table","name":"Данные","x":0,"y":0,"w":300,"h":141,
                 "rows":3,"cols":3,"cells":{"A1":"-2","B1":"0","C1":"2"}},
                {"id":"line","type":"chart","tableId":"source","range":"A1:C1","chartType":"line",
                 "x":0,"y":-340,"w":372,"h":269}
            ]}
        }]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let path = dir.path().join("library.json");
        fs::write(&path, library.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("credentials-ui-{theme}"));
        let public = saved.to_string();
        assert!(!public.contains("shadow-") && !public.contains("test-B"));
        assert_eq!(
            saved["spaces"]["personal"]["notes"][1]["board"],
            library["spaces"]["personal"]["notes"][1]["board"]
        );

        let opened = Store::open(&path, None).unwrap();
        assert!(opened.store.protected("account"));
        let note = opened
            .store
            .unlock("account", "library-fixture-only")
            .unwrap();
        let body = note.editor_note().unwrap()["body"].as_array().unwrap();
        let entries = body.iter().find(|b| b["type"] == "credentials").unwrap()["entries"]
            .as_array()
            .unwrap();
        assert_eq!(entries.len(), 3);
        assert!(entries[0]["resource"] == "Почта");
        assert!(entries[1]["password"] == "Север shadow-one");
        assert!(entries[2]["login"] == "Test-C" && entries[2]["password"] == "shadow-two");
    }
}
