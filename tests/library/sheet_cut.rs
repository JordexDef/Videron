#[test]
fn sheet_cut_preserves_formulas_and_chart_in_both_themes_after_restart() {
    use serde_json::json;
    let board = json!({"version":2,"elements":[
        {"id":"print","type":"table","name":"Тираж","x":-356,"y":-166,"w":300,"h":141,
            "rows":3,"cols":3,"headerRows":[0],"cells":{
                "A1":"Проба","B1":"Допечатка","C1":"Итого","A2":"3","B2":"7","C2":"=SUM(A2,B2)"}},
        {"id":"cost","type":"table","name":"Смета","x":-338,"y":43,"w":300,"h":141,
            "rows":3,"cols":3,"headerRows":[0],"cells":{
                "A1":"Работа","B1":"Цена","C1":"Сумма","A2":"Печать","B2":"2","C2":"='Тираж'::C2*B2"}},
        {"id":"chart","type":"chart","tableId":"print","range":"A1:C2","chartType":"bar",
            "x":4,"y":-116,"w":372,"h":269}
    ]});
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[
            {"id":"album","title":"Печать альбома","type":"canvas","board":board,"x":10,"y":12}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(dir.path(), &format!("sheet-cut-{theme}"));
        let saved = &data["spaces"]["personal"]["notes"][0]["board"];
        let items = saved["elements"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        let source = items.iter().find(|e| e["id"] == "print").unwrap();
        assert_ne!(
            source["x"].as_f64().unwrap(),
            board["elements"][0]["x"].as_f64().unwrap(),
            "move was saved"
        );
        assert_eq!(source["cells"], board["elements"][0]["cells"]);
        assert!(items.contains(&board["elements"][1]), "original formula");
        assert!(items.contains(&board["elements"][2]), "original chart");
        let reopened = launch(dir.path(), &format!("sheet-cut-reopen-{theme}"));
        assert_eq!(reopened["spaces"]["personal"]["notes"][0]["board"], *saved);
    }
}
