#[test]
fn sheet_mixed_direct_removal_undo_and_restart_in_both_themes() {
    use serde_json::json;

    fn body<'a>(library: &'a Value, id: &str) -> &'a Value {
        let notes = library["spaces"]["personal"]["notes"].as_array().unwrap();
        let note = notes.iter().find(|note| note["id"] == id).unwrap();
        assert!(note.get("board").is_none());
        &note["body"]
    }

    // The same IDs in separate drawings do not establish ownership. Both
    // neighbours and opaque Go metadata must survive each round trip.
    let before = json!({"type":"paragraph","runs":[{"text":"Заказы на неделю","bold":true}]});
    let after = json!({"type":"paragraph","runs":[{"text":"Согласовано с типографией"}]});
    let source = json!({"type":"table","id":"source","name":"Print","rows":2,"cols":3,
        "x":17,"y":22,"w":366,"h":123,"cells":{"A1":"3","A2":"7","B1":"=SUM(A1:A2)"}});
    let chart = json!({"type":"chart","id":"sales","tableId":"source","range":"A1:A2",
        "chartType":"bar","x":27,"y":154,"w":366,"h":156});
    let locked = json!({"type":"chart","id":"locked","tableId":"source","range":"A1:A2",
        "locked":true,"chartType":"line","x":30,"y":322,"w":366,"h":146,"custom":"keep"});
    let peer = json!({"type":"table","id":"bill","name":"Bill","rows":2,"cols":3,
        "x":21,"y":504,"w":366,"h":123,"cells":{"A1":"=Print::A1+1","A2":"9"}});
    let other = json!({"type":"chart","id":"other","tableId":"bill","range":"A1:A2",
        "chartType":"line","x":39,"y":656,"w":366,"h":142});
    let note_body = |elements: Value| {
        json!([
            before,
            {"type":"drawing","id":"direct","extension":{"source":"legacy"},
             "board":{"version":2,"elements":elements}},
            after
        ])
    };
    let mixed = note_body(json!([source, chart, locked, peer, other]));
    let single = note_body(json!([source, chart]));
    let fixture = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[
            {"id":"mixed","title":"Таблицы и графики","bodyVersion":1,"body":mixed,"x":10,"y":20},
            {"id":"restored","title":"Возврат таблицы","bodyVersion":1,"body":single,"x":210,"y":20},
            {"id":"deleted","title":"Удаление таблицы","bodyVersion":1,"body":single,"x":410,"y":20}
        ]
    }}});
    let mut broken = peer.clone();
    broken["cells"]["A1"] = "=#REF!+1".into();
    let remaining = note_body(json!([locked, broken, other]));
    let removed = json!([before, after]);
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();
        for phase in ["", "reopen-"] {
            let saved = launch(dir.path(), &format!("sheet-mixed-{phase}{theme}"));
            assert_eq!(body(&saved, "mixed"), &remaining);
            assert_eq!(body(&saved, "restored"), &single);
            assert_eq!(body(&saved, "deleted"), &removed);
        }
    }
}
