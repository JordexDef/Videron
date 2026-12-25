#[test]
fn canvas_parity_gestures_text_and_embedded_media_in_both_themes() {
    use serde_json::json;
    let scene = json!({"version":2, "background":"#98c4da", "elements":[]});
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[
            {"id":"board","title":"Схема","type":"canvas","board":scene,"x":10,"y":12},
            {"id":"prose","title":"План","bodyVersion":1,"plain":"Рисунок","x":100,"y":30,
                "body":[{"type":"paragraph","runs":[{"text":"Рисунок"}]},
                        {"type":"drawing","presentation":"drawing","board":scene},
                        {"type":"paragraph","runs":[]}]}
        ]}
    }});
    for stage in ["canvas-parity-light", "canvas-parity-dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(temp.path(), stage);
        let notes = &data["spaces"]["personal"]["notes"];
        let board = &notes[0]["board"];
        assert_eq!(board["background"], "#98c4da");
        let body = board["elements"][3]["body"].as_array().unwrap();
        assert!(
            body.iter()
                .any(|b| b["type"] == "code" && b["text"] == "print(42)")
        );
        assert!(body.iter().any(|b| {
            b["type"] == "image"
                && b["src"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("data:image/png;base64,"))
        }));
        let plain = &notes[1]["body"][1]["board"]["elements"][0];
        assert_eq!(plain["text"], "Быстрый набросок");
        assert!(plain.get("body").is_none());
    }
}
