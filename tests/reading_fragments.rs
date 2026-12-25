use serde_json::{Value, json};
use videron_map::reading_fragments::{fragments, pinned, preferred};

fn para(text: &str) -> Value {
    json!({"type":"paragraph","runs":[{"text":text}]})
}

#[test]
fn desktop_fingerprints_are_utf16_and_duplicate_keys_follow_block_order() {
    let note = json!({"body":[
        {"type":"heading","runs":[{"text":"Сводка"}]},
        para("#work #today"),para("  🚀 Удачи "),para("🚀 Удачи"),
        {"type":"quote","runs":[{"text":"Привет, "},{"text":"мир!"}]},
        {"type":"attachment","name":"C:\\Private\\Résumé\u{202e}.txt","src":"secret"},
        {"type":"code","text":"const x = 5;"}
    ]});
    let items = fragments(&note);
    assert_eq!(preferred(&items, None), 2);
    // Values captured using frontend/map-reading.js fingerprint().
    assert_eq!(items[0].key, "heading/27ihsi");
    assert_eq!(
        items[2].preference(),
        json!({"key":"paragraph/rgxhs2","path":"body/2","kind":"text"})
    );
    assert_eq!(items[3].key, "paragraph/rgxhs2/1");
    assert_eq!(items[4].key, "quote/oww6a0");
    assert_eq!(items[5].text, "Résumé.txt");
    assert_eq!(items[6].key, "code/1d22k79");
    assert_eq!(items[6].kind, "code");
}

#[test]
fn chosen_content_survives_moves_then_uses_path_and_kind_after_edit() {
    let pin = fragments(&json!({"plain":"One\nДва"}))[1].preference();
    assert_eq!(pin["key"], "paragraph/pv2bc9");
    for (text, expected) in [("Два\nOne", 0), ("Zero\nOne\nДва", 2), ("Zero\nНовое", 1)]
    {
        let items = fragments(&json!({"plain":text}));
        assert_eq!(preferred(&items, Some(&pin)), expected);
        assert!(pinned(&items, expected, Some(&pin)));
        assert!(!pinned(&items, expected, None));
    }
    let items = fragments(&json!({"body":[para("One"),{"type":"code","text":"src"}]}));
    assert_eq!(preferred(&items, Some(&pin)), 0);
    assert!(!pinned(&items, 0, Some(&pin)));
    assert!(!pinned(&[], 0, Some(&pin)));
}

#[test]
fn text_is_bounded_even_when_an_emoji_crosses_the_limit() {
    for n in [958, 959, 960] {
        let line = format!("{}🚀!", "a".repeat(n));
        let items = fragments(&json!({"type":"data","dataText":line}));
        assert_eq!(items[0].kind, "code");
        assert!(items[0].text.ends_with('…'));
        assert!(items[0].text.encode_utf16().count() <= 960);
    }
    let items = fragments(&json!({"type":"quick","body":[
        {"type":"paragraph","listStyle":"task-choice","taskState":"cancelled","runs":[{"text":"Отмена"}]},
        {"type":"paragraph","listStyle":"task","taskState":"cancelled","runs":[{"text":"Задача"}]},
        {"type":"paragraph","listStyle":"task","taskState":"done","runs":[{"text":"Готово"}]},
        para(&format!("{}  ","а".repeat(960)))]}));
    assert_eq!(
        items.iter().map(|f| f.task).collect::<Vec<_>>(),
        [Some("cancelled"), Some("pending"), Some("done"), None]
    );
    assert_eq!(items[3].text, "а".repeat(960));
}

#[test]
fn resolves_board_labels_attachments_and_nested_text_without_copying_media() {
    let note = json!({"type":"canvas","board":{"elements":[
        {"type":"rect","id":"ring","label":"Подпись"},
        {"type":"image","id":"img","src":"data:image/png;base64,AAAA","alt":"Озеро"},
        {"type":"text","id":"caption","body":[para("One"),{"type":"image","src":"data:image/jpeg;base64,BBBB"}]},
        {"type":"image","src":"https://external.invalid/file.png"}
    ]}});
    let items = fragments(&note);
    assert_eq!(items.len(), 5);
    assert_eq!(items[0].key, "drawing/ring");
    assert!(std::ptr::eq(
        items[0].source(&note).unwrap(),
        &note["board"]
    ));
    assert_eq!(items[1].text, "Подпись");
    assert_eq!(items[2].text, "Озеро");
    assert_eq!(items[3].path, "canvas/2/0");
    assert_eq!(items[3].key, "object/caption/7ym8b3");
    assert_eq!(items[4].path, "canvas/2/1");
    assert!(std::ptr::eq(
        items[4].source(&note).unwrap(),
        &note["board"]["elements"][2]["body"][1]
    ));
}

#[test]
fn no_secret_or_stale_text_from_any_level() {
    let private = json!({"type":"credentials","rows":[{"login":"ID","password":"SECRET"}]});
    let hidden = json!({"type":"paragraph","runs":[{"text":"SECRET","vault":"payload"}]});
    let visible = para("ok");
    let mut note = json!({"body":[visible,private,hidden],"plain":"SECRET"});
    let items = fragments(&note);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].text, "ok");
    note["sealed"] = Value::Null;
    assert!(fragments(&note).is_empty());
    assert!(items[0].source(&note).is_none());
    let board = json!({"type":"canvas","board":{"elements":[{"type":"text","text":"SECRET","body":[private]}]}});
    assert!(fragments(&board).is_empty());
    assert!(fragments(&json!({"body":[private],"plain":"SECRET"})).is_empty());
}

#[test]
fn visible_table_corner_evaluates_outside_cells_across_separate_boards_with_reused_ids() {
    let table = |name: &str, cells: Value| {
        json!({"type":"drawing","board":{"elements":[{
            "type":"table","name":name,"id":"same","rows":50,"cols":8,"headerRows":[0],"headerCols":[1],"cells":cells
        }]}})
    };
    let mut note = json!({"body":[
        table("Revenue",json!({"H50":"4"})),
        table("Costs",json!({"A1":"=Revenue!H50*2","B2":"=A1+H50","H50":"7","B1":"=B1"}))
    ]});
    let items = fragments(&note);
    assert_eq!(items[0].key, "object/same");
    assert_eq!(items[1].key, "object/same/1");
    assert_eq!(items[1].path, "body/1/0");
    let t = items[1].table(&note).unwrap();
    assert_eq!(t.header_rows, [0]);
    assert_eq!(t.header_cols, [1]);
    assert_eq!((t.rows.len(), t.rows[0].len()), (4, 4));
    assert_eq!(t.rows[0][0], "8");
    assert_eq!(t.rows[1][1], "15");
    assert!(t.rows[0][1].starts_with('#'));
    note["body"][0]["sealed"] = "sealed".into();
    assert_ne!(items[1].table(&note).unwrap().rows[0][0], "8");
    note["body"][1]["board"]["password"] = "secret".into();
    assert!(items[1].table(&note).is_none());
}

#[test]
fn journal_text_and_canvas_addresses_match_the_original_desktop_reader() {
    // Generated with readingFragments and preferredFragment from the Go
    // checkout's frontend/map-reading.js on this same anonymous fixture.
    let journal: Value =
        serde_json::from_slice(include_bytes!("../fixtures/journal/Videron.space")).unwrap();
    let notes = journal["space"]["notes"].as_array().unwrap();
    for (i, default, expected) in [
        (
            0,
            1,
            [
                ("text", "heading/1u3xy8e", "body/0"),
                ("text", "paragraph/1r6cx29", "body/1"),
                ("image", "image/54050/12g5fnf", "body/2"),
                ("table", "object/plan", "body/3/0"),
                ("drawing", "drawing/body/4", "body/4"),
                ("text", "attachment/kd25wo", "body/5"),
            ],
        ),
        (
            1,
            0,
            [
                ("drawing", "drawing/coast", "canvas"),
                ("image", "object/coast", "canvas/0"),
                ("text", "object/light", "canvas/1"),
                ("text", "object/bay", "canvas/2"),
                ("text", "object/distance", "canvas/4"),
                ("table", "object/stock", "canvas/5"),
            ],
        ),
    ] {
        let items = fragments(&notes[i]);
        let addresses = items
            .iter()
            .map(|f| (f.kind, f.key.as_str(), f.path.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(addresses, expected);
        assert_eq!(preferred(&items, None), default);
        assert!(items.iter().all(|f| f.source(&notes[i]).is_some()));
        let table = items
            .iter()
            .find(|f| f.kind == "table")
            .unwrap()
            .table(&notes[i])
            .unwrap();
        assert_eq!(table.rows[3][1], ["18", "10"][i]);
    }
}
