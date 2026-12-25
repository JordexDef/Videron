#[test]
fn credential_protection_lock_and_history_in_both_themes() {
    use serde_json::json;
    use videron_map::storage::Store;

    let neighbors = json!([
        {"type":"paragraph","runs":[{"text":"Before","bold":true}]},
        {"type":"paragraph","runs":[{"text":"After","italic":true}]}
    ]);
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[
            {"id":"race","tags":[],"links":[],"title":"Блокировка","body":[{"type":"paragraph","runs":[{"text":"Original"}]}],"x":-180,"y":0},
            {"id":"account","tags":[],"links":[],"title":"Доступы","bodyVersion":1,"body":neighbors,"x":0,"y":0},
            {"id":"control","tags":[],"links":[],"title":"Горизонт","body":[],"x":180,"y":0}
        ]
    }}});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let path = dir.path().join("library.json");
        fs::write(&path, library.to_string()).unwrap();
        for phase in ["password-privacy", "password-privacy-reopen"] {
            let saved = launch(dir.path(), &format!("{phase}-{theme}"));
            assert!(!saved.to_string().contains("privacyfixture"));
            let opened = Store::open(&path, None).unwrap();
            assert!(opened.store.protected("race"));
            assert!(!opened.store.protected("account"));
            assert!(opened.store.editor_note("account").unwrap()["body"] == neighbors);
        }
    }
}
