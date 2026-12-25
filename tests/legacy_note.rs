use serde_json::{Value, json};
use videron_map::{
    Shape, content_radius,
    legacy_note::{color, parse},
    p,
};

fn node(value: Value) -> videron_map::Node {
    parse(&value, 0).unwrap()
}

#[test]
fn map_fields_from_public_appearance_precede_defaults() {
    for (name, shape) in [
        ("circle", Shape::Circle),
        ("square", Shape::Square),
        ("triangle", Shape::Triangle),
        ("diamond", Shape::Diamond),
        ("pentagon", Shape::Pentagon),
        ("hexagon", Shape::Hexagon),
    ] {
        let value = json!({
            "id":"a","x":-72.75,"y":88.5,"pinned":true,"title":"Line\nTwo",
            "areaId":"folder","mapGroupId":"frame","color":"#f00",
            "appearance":{"shape":name,"radius":52,"color":"#A9C6ED"}
        });
        let n = parse(&value, 7).unwrap();
        assert_eq!(n.shape, shape);
        assert_eq!(n.pos, p(-72.75, 88.5));
        assert_eq!(n.title, "Line Two");
        assert_eq!(n.r, 52.);
        assert!(n.pinned && !n.selected && n.group.is_none());
        assert_eq!(n.color, 1);
        assert_eq!(color(&value, Some("#00ff00")), 1);
    }
    let value = json!({"color":"#f00","appearance":{"color":"invalid"}});
    assert_eq!(color(&value, Some("#00ff00")), 2);
    assert_eq!(color(&value, None), 3);
    assert_eq!(color(&json!({"color":"#b5abde"}), None), 0);
}

#[test]
fn legacy_spiral_and_automatic_size_follow_the_frontend() {
    let note = json!({"id":"a","x":56,"plain":"🍏","weight":1,
                      "appearance":{"shape":"bad","radius":78.5}});
    let n = parse(&note, 2).unwrap();
    assert_eq!(n.pos.x, 56.);
    assert!((n.pos.y - 4.8_f32.sin() * 52. * 2_f32.sqrt()).abs() < 0.0001);
    assert_eq!(n.r, content_radius(2));
    assert_eq!(n.shape, Shape::Circle);
    assert_eq!(n.plain, "🍏");
    assert_eq!(n.title, "Без названия");
    assert_eq!(node(json!({"id":"z","weight":241})).r, content_radius(241));
    for bad in [Value::Null, json!({"id":""}), json!({"id":"a","x":-1e20})] {
        assert!(parse(&bad, 0).is_err());
    }
}

#[test]
fn sealed_even_null_exposes_only_public_map_fields() {
    for sealed in [
        Value::Null,
        json!(false),
        json!("payload"),
        json!({"secret":"x"}),
    ] {
        let n = node(json!({
            "id":"a","sealed":sealed,"title":"private","mapLabel":"private","plain":"private",
            "type":"data","dataText":"private","weight":10000,"x":10,"y":20,
            "appearance":{"shape":"diamond"},"body":[{"type":"code","text":"private"}]
        }));
        assert_eq!(n.title, "Зашифрованная заметка");
        assert!(n.plain.is_empty());
        assert_eq!(n.r, content_radius(0));
        assert_eq!(n.shape, Shape::Diamond);
        assert_eq!(n.pos, p(10., 20.));
        assert!(!format!("{n:?}").contains("private"));
    }
}

#[test]
fn credentials_and_private_sections_never_fall_back_to_cached_text() {
    let credentials = json!({"type":"credentials","entries":[{"resource":"site","login":"admin","password":"private"}]});
    let board = json!({"elements":[{"type":"text","text":"private","body":[credentials]}]});
    for value in [
        json!({"id":"a","body":[credentials],"plain":"private"}),
        json!({"id":"a","body":[{"type":"code","text":"private","sealed":null}],"plain":"private"}),
        json!({"id":"a","body":[credentials],"type":"data","dataText":"private"}),
        json!({"id":"a","type":"canvas","plain":"private","board":board}),
        json!({"id":"a","plain":"private","body":[{"type":"drawing","board":board}]}),
        json!({"id":"a","plain":"private","body":[{"type":"custom","text":"private"}]}),
        json!({"id":"a","plain":"private","body":false}),
    ] {
        assert!(node(value).plain.is_empty());
    }
    let n = node(json!({"id":"a","plain":"private","body":[
        {"type":"paragraph","runs":[{"text":"OK","folderPath":"private","href":"private"},
            {"text":"private","sealed":null},{"type":"credentials","text":"private"}]},
        {"type":"image","src":"private","alt":"private"},
        {"type":"attachment","data":"private","name":"private"}
    ]}));
    assert_eq!(n.plain, "OK");
}

#[test]
fn quick_entries_keep_order_and_text_blocks_preserve_lists_and_code() {
    let quick = node(json!({"id":"a","type":"quick","plain":"old mirror","body":[
        {"type":"paragraph","created":23,"runs":[{"text":"Све"},{"text":"жая\r\nзапись"}]},
        {"type":"paragraph","created":12,"runs":[{"text":"Раньше"}]}
    ]}));
    assert_eq!(quick.plain, "Свежая\nзапись\nРаньше");
    let text = node(json!({"id":"b","body":[
        {"type":"heading","runs":[{"text":"Title"}]},
        {"type":"paragraph","listStyle":"decimal","runs":[{"text":"Check"}]},
        {"type":"paragraph","listStyle":"task","indent":1,"runs":[{"text":"One"}]},
        {"type":"paragraph","listStyle":"task","indent":1,"taskState":"done","runs":[{"text":"Two"}]},
        {"type":"paragraph","listStyle":"task-choice","indent":1,"taskState":"cancelled","runs":[{"text":"Three"}]},
        {"type":"paragraph","listStyle":"decimal","runs":[{"text":"Finish"}]},
        {"type":"code","language":"python","text":"print(42)"}
    ]}));
    assert_eq!(
        text.plain,
        "Title\n1. Check\n  ☐ One\n  ☑ Two\n  ☒ Three\n2. Finish\nprint(42)"
    );
}

#[test]
fn data_uses_source_without_copying_a_million_lines() {
    let data = node(
        json!({"id":"a","type":"data","dataLanguage":"csv","dataText":"id,name\r\n1,тест","plain":"x"}),
    );
    assert_eq!(data.plain, "id,name\n1,тест");
    assert_eq!(
        data.r,
        content_radius("id,name\r\n1,тест".encode_utf16().count())
    );
    let large = node(
        json!({"id":"z","type":"data","dataLanguage":"python","dataText":"🍀\n".repeat(1_000_000)}),
    );
    assert!(large.plain.starts_with("🍀\n"));
    assert!(large.plain.ends_with('…'));
    assert!(large.plain.encode_utf16().count() <= 16_384);
    assert_eq!(large.r, content_radius(3_000_000));
}

#[test]
fn board_text_is_read_from_visible_fields_only() {
    let n = node(json!({"id":"b","type":"canvas","board":{"elements":[
        {"type":"text","text":"A"},
        {"type":"text","text":"stale","body":[{"type":"quote","runs":[{"text":"B"}]}]},
        {"type":"ellipse","label":"C"},
        {"type":"image","src":"private"},
        {"type":"table","name":"D"}
    ]}}));
    assert_eq!(n.plain, "A\n› B\nC\nD");
}
