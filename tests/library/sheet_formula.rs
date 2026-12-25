#[test]
fn sheet_formula_catalog_in_both_themes_after_restart() {
    use serde_json::json;
    let board = json!({"version":2,"elements":[
        {"id":"source","type":"table","name":"Счёт","x":-195,"y":-70,"w":390,"h":141,
        "rows":3,"cols":4,"cells":{"A1":"1,25","B1":"3","C1":"=A1+B1","D1":"Чек \"№\"\r\nстрока"}}
    ]});
    let fixture = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
        {"id":"album","title":"Расчёты","type":"canvas","board":board,"x":10,"y":12}
    ]}}});
    fs::create_dir_all("output").unwrap();
    let mut expected = board.clone();
    expected["elements"][0]["cells"]["C1"] = json!("=SUM(ROUND(ABS(A1+B1);2);3)");
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();
        for action in ["", "reopen-"] {
            let data = launch(dir.path(), &format!("sheet-formula-{action}{theme}"));
            assert_eq!(data["spaces"]["personal"]["notes"][0]["board"], expected);
        }
    }
}
