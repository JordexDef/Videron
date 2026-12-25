use super::*;
use serde_json::json;

#[test]
fn markdown_preserves_markup_and_limits_link_destinations() {
    assert_eq!(
        escaped("#tag\r\n## title\r1. text\n---\n\n3) test", false),
        "#tag\n\\## title\n1\\. text\n\\---\n\n3\\) test"
    );
    assert_eq!(label(" #tag\r\n  [text] _"), r"\#tag \[text\] \_");
    let run = json!({"text":" Цена [USD] ","bold":true,"italic":true});
    assert_eq!(run_text(&run), r" ***Цена \[USD\]*** ");
    assert_eq!(
        run_text(&json!({"text":"Price [USD]","href":"https://example.test/a b(a)"})),
        r"[Price \[USD\]](<https://example.test/a%20b(a)>)"
    );
    for run in [
        json!({"text":"safe","href":"javascript:private()"}),
        json!({"text":"safe","folderPath":"C:/private","href":"https://example.test/"}),
        json!({"text":"safe","href":"file:///tmp/private"}),
    ] {
        assert_eq!(run_text(&run), "safe");
    }
    assert!(run_text(&json!({"text":"private","password":"private"})).is_empty());
}

#[test]
fn numbered_lists_keep_parent_counters_and_task_outcomes() {
    let list = [
        json!({"type":"paragraph","listStyle":"decimal"}),
        json!({"type":"paragraph","listStyle":"task-choice","indent":1,"taskState":"cancelled"}),
        json!({"type":"paragraph","listStyle":"task","indent":1,"taskState":"done"}),
        json!({"type":"paragraph","listStyle":"decimal"}),
        json!({"type":"quote"}),
        json!({"type":"paragraph","listStyle":"decimal"}),
    ];
    let mut levels = Vec::new();
    let markers: Vec<_> = list
        .iter()
        .map(|b| marker(b, &mut levels).unwrap_or_default())
        .collect();
    assert_eq!(
        markers,
        ["1. ", "    - [-] ", "    - [x] ", "2. ", "", "1. "]
    );
}

#[test]
fn yaml_metadata_and_nested_credential_counts() {
    let title = "Заголовок \"#\"\n---\u{2028}tags:\u{85}";
    let quoted = quoted(title);
    assert!(!quoted.contains(['\n', '\u{2028}', '\u{85}']));
    assert_eq!(serde_json::from_str::<String>(&quoted).unwrap(), title);
    assert!(valid_tag("наука/2020-21"));
    assert!(!valid_tag("2020") && !valid_tag("tags: fail") && !valid_tag("/bad"));
    let note = json!({"body":[
        {"type":"credentials","entries":[{},{}]},
        {"type":"drawing","board":{"elements":[
            {"type":"text","body":[{"type":"credentials"}]},
            {"type":"credentials"},
            {"type":"text","body":[{"type":"paragraph","runs":[{"type":"credentials"}]}]}
        ]}}
    ]});
    assert_eq!(credentials(&note), 4);
}

fn context() -> Context<'static> {
    Context {
        omitted_credentials: "*Учётные данные исключены*",
        batch: super::super::Batch {
            name: "Test".into(),
            directories: vec![],
            files: vec![],
            summary: Default::default(),
        },
        names: Default::default(),
        images: Default::default(),
        cancel: &|| false,
        source: "Test.md",
        size: 0,
    }
}

#[test]
fn export_calculates_across_boards_and_redacts_stale_canvas_caches() {
    let source = json!({"plain":"private preview","body":[
        {"type":"drawing","board":{"elements":[
            {"type":"table","name":"Costs","rows":1,"cols":1,"cells":{"$a$1":"005"}},
            {"type":"rect","label":"A box"},
            {"type":"line"}
        ]}},
        {"type":"drawing","board":{"elements":[
            {"type":"text","text":"private cache","body":[
                {"type":"credentials","entries":[{"password":"private password"}]},
                {"type":"paragraph","runs":[{"text":"After","bold":true}]}
            ]},
            {"type":"table","name":"Twice","rows":2,"cols":2,"headerRows":[0],
                "cells":{"A1":"Total","B1":"Memo","A2":"=Costs::A1*2","B2":"a|b\nc"}}
        ]}}
    ]});
    let mut ctx = context();
    let result = serialize(&source, "Notes", &mut ctx).unwrap();
    assert!(
        result.contains("| A |\n| --- |\n| 005 |\n\nA box"),
        "{result}"
    );
    assert!(
        result.contains("| Total | Memo |\n| --- | --- |\n| 10 | a\\|b<br>c |"),
        "{result}"
    );
    assert!(!result.contains("private"));
    assert!(result.contains("*Учётные данные исключены*\n\n**After**"));
    assert_eq!(ctx.batch.summary.omitted_drawings, 1);
    assert_eq!(credentials(&source), 1);
}

#[test]
fn export_fences_code_and_preserves_task_continuations() {
    let mut ctx = context();
    let source = json!({"type":"quick","tags":["#путь","путь","123"],"body":[
        {"type":"paragraph","listStyle":"task","taskState":"done","runs":[{"text":"a\nb"}]},
        {"type":"paragraph","listStyle":"bullet","indent":1,"runs":[{"text":"c"}]}
    ]});
    assert_eq!(
        serialize(&source, "Новое", &mut ctx).unwrap(),
        "---\ntitle: \"Новое\"\ntags:\n  - \"путь\"\n---\n\n- [x] a\n      b\n    - c"
    );
    let source = json!({"type":"data","dataLanguage":"markdown","dataText":"```\nHello\n```"});
    let content = serialize(&source, "Data", &mut ctx).unwrap();
    assert!(content.ends_with("````markdown\n```\nHello\n```\n````"));
    ctx.size = 128 << 20;
    assert!(serialize(&source, "Data", &mut ctx).is_err());
    ctx.cancel = &|| true;
    assert_eq!(
        serialize(&source, "Data", &mut ctx).unwrap_err(),
        super::super::CANCELLED
    );
}

#[test]
fn credential_blocks_leave_one_marker_each_between_their_neighbors() {
    let source = json!({
        "plain":"discardedcache",
        "body":[
            {"type":"paragraph","runs":[{"text":"Before"}]},
            {"type":"credentials","text":"discardedlabel","entries":[
                {"resource":"discardedsite","login":"discardedname","password":"discardedvalue"},
                {"resource":"discardedother"}
            ]},
            {"type":"paragraph","runs":[{"text":"Middle"}]},
            {"type":"credentials","entries":[]},
            {"type":"paragraph","runs":[{"text":"After"}]}
        ]
    });
    let mut ctx = context();
    let result = serialize(&source, "Note", &mut ctx).unwrap();
    let omitted = ctx.omitted_credentials;
    assert!(result.ends_with(&format!(
        "Before\n\n{omitted}\n\nMiddle\n\n{omitted}\n\nAfter"
    )));
    assert!(!result.contains("discarded"));
    assert_eq!(credentials(&source), 2);
    assert!(ctx.batch.files.is_empty());
}
