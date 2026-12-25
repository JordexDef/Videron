#[test]
fn sheet_transfer_totals_navigation_and_undo_both_themes() {
    use serde_json::json;
    let board = json!({"version":2,"elements":[
        {"id":"est","type":"table","name":"Смета","x":-240,"y":-140,"w":480,"h":281,
            "rows":8,"cols":5,"cells":{
                "A1":"3","A2":"7","A3":"9","A6":"11","A8":"13",
                "B1":"=A1+$A$1","C1":"Цена\r\nза пару","C2":"2"}}
    ]});
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[
            {"id":"album","title":"Счёт за печать","type":"canvas","board":board,"x":10,"y":12}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(dir.path(), &format!("sheet-transfer-{theme}"));
        let saved = &data["spaces"]["personal"]["notes"][0]["board"];
        let item = &saved["elements"][0];
        assert_eq!(item["cells"]["B3"], "=A3+$A$1");
        assert_eq!(item["cells"]["C1"], "Цена\r\nза пару!");
        assert_eq!(item["cells"]["A9"], "=SUM(A1:A8;C1:C8)");
        let reopened = launch(dir.path(), &format!("sheet-transfer-reopen-{theme}"));
        assert_eq!(reopened["spaces"]["personal"]["notes"][0]["board"], *saved);
    }
}
