#[test]
fn editor_tab_order_and_block_editing_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    let body = json!([
        {"type":"paragraph","runs":[{"text":"Стоимость печати","bold":true}]},
        {"type":"drawing","id":"direct","board":{"version":2,"elements":[
            {"type":"table","id":"quote","name":"Тираж","rows":2,"cols":2,
             "x":0,"y":0,"w":300,"h":123,"cells":{"A1":"3","B1":"7","A2":"10","B2":"=A1+B1"}}
        ]}},
        {"type":"code","language":"python","text":"print(3 + 7)"},
        {"type":"paragraph","listStyle":"bullet","runs":[{"text":"Согласовать тираж"}]},
        {"type":"paragraph","runs":[{"text":"Передать в печать","italic":true}]}
    ]);
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
        {"id":"draft","title":"Макет","bodyVersion":1,"body":body,"x":10,"y":20}
    ]}}});
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("editor-tab-{theme}"));
        assert_eq!(saved["spaces"]["personal"]["notes"][0]["body"], body);
    }
}
