use super::*;
use serde_json::json;

fn copy(note: Value) -> String {
    serialize(&note, &mut Context::new(&|| false)).unwrap()
}

fn scenes(s: &str) -> Vec<Value> {
    s.split("```json\n")
        .skip(1)
        .map(|s| serde_json::from_str(s.split_once("\n```").unwrap().0).unwrap())
        .collect()
}

#[test]
fn formatted_prose_tasks_and_code_match_the_desktop_export() {
    let output = copy(
        json!({"title":"Plan","type":"quick","plain":"stale","body":[
            {"type":"heading","runs":[{"text":"Plan","bold":true,"italic":true,"underline":true,"color":"#acf"}]},
            {"type":"paragraph","listStyle":"decimal","runs":[{"text":"One"}]},
            {"type":"paragraph","listStyle":"task","indent":1,"runs":[{"text":"Open"}]},
            {"type":"paragraph","listStyle":"task","taskState":"done","indent":1,"runs":[{"text":"Done"}]},
            {"type":"paragraph","listStyle":"task-choice","taskState":"cancelled","indent":1,"runs":[{"text":"Skipped"}]},
            {"type":"paragraph","listStyle":"decimal","runs":[{"text":"Two","href":"https://example.org/a b"}]},
            {"type":"quote","runs":[{"text":"two\nlines"}]},
            {"type":"code","language":"js","text":"let t = '```';"},
            {"type":"attachment","name":"C:\\private\\test.txt","data":"private"}
        ]}),
    );
    assert_eq!(
        output,
        concat!(
            "# Plan\n\n## <span style=\"color:#acf\"><u>***Plan***</u></span>",
            "\n\n1. One\n  - [ ] Open\n  - [x] Done\n  - [-] (cancelled) Skipped\n2. [Two](<https://example.org/a%20b>)",
            "\n\n> two\n> lines\n\n````js\nlet t = '```';\n````\n\nAttachment: test.txt"
        )
    );
}

#[test]
fn formulas_are_evaluated_once_per_note_across_public_boards() {
    let output = copy(json!({"title":"Costs","body":[
        {"type":"drawing","board":{"elements":[
            {"id":"totals","type":"table","name":"Totals","rows":200,"cols":20,
             "headerRows":[0,0,{"password":"secret"}],"cells":{"A1":"Total","A2":"=Prices!B2*2","B2":"=Hidden!A1","T201":"secret","A3":{"text":"secret"}}},
            {"id":"chart","type":"chart","tableId":"totals","range":"a1:a2","chartType":"bar"}
        ]}},
        {"type":"drawing","board":{"elements":[
            {"type":"table","name":"Prices","cells":{"A1":"Code","$b$2":"09"}},
            {"type":"table","name":"Hidden","isDeleted":true,"cells":{"A1":"secret"}}
        ]}}
    ]}));
    assert!(!output.contains("secret"));
    let parsed = scenes(&output);
    let first = &parsed[0]["objects"];
    assert_eq!(
        first[0]["cells"]["A2"],
        json!({"formula":"=Prices!B2*2","value":18})
    );
    assert_eq!(first[0]["headerRows"], json!([0]));
    assert_eq!(first[1]["tableId"], "totals");
    assert_eq!(first[1]["chartType"], "bar");
    assert_eq!(first[1]["range"], "A1:A2");
    assert_eq!(
        parsed[1]["objects"][0]["cells"],
        json!({"A1":"Code","B2":"09"})
    );
    assert_eq!(output.matches("Drawing ").count(), 1);
    assert!(output.contains("\n\nTable\n\n"));
}

#[test]
fn frame_text_is_rebuilt_and_opaque_fields_never_reach_the_diagram() {
    let output = copy(
        json!({"type":"canvas","plain":"secret","board":{"background":"#ffddcc","elements":[
            {"type":"text","text":"secret","body":[
                {"type":"credentials","entries":[{"resource":"secret","login":"secret","password":"secret"}]},
                {"type":"paragraph","runs":[{"text":"Here","folderPath":"secret","href":"https://secret"},{"text":"secret","vault":"secret"}]}
            ]},
            {"type":"text","body":[],"text":"secret"},
            {"type":"text","folderPath":"/private/secret","text":"secret"},
            {"type":"arrow","id":{"text":"secret"},"groupIds":["group",{"secret":"secret"}],
             "endBinding":{"id":"node","u":0.5,"v":0,"metadata":"secret"},
             "points":[[0,0],["secret",0],[1,1]],"smoothPoints":[{"login":"secret"}]},
            {"type":"credentials","label":"secret","name":"secret","entries":[{"password":"secret"}]},
            {"type":"unknown","label":"secret"},
            {"type":"rect","id":"node","label":"Visible","locked":true}
        ]}}),
    );
    assert!(!output.contains("secret"));
    let parsed = scenes(&output);
    let objects = items(&parsed[0]["objects"]);
    assert_eq!(objects.len(), 4);
    assert_eq!(objects[0]["text"], "[Credentials omitted]\n\nHere");
    assert_eq!(objects[1]["text"], "");
    assert_eq!(objects[2]["groupIds"], json!(["group"]));
    assert_eq!(objects[2]["endBinding"], json!({"id":"node","u":0.5,"v":0}));
    assert_eq!(objects[2]["points"], json!([[0, 0], [1, 1]]));
    assert_eq!(objects[3]["label"], "Visible");
}

#[test]
fn legacy_paths_and_data_preserve_the_source() {
    let output = copy(json!({"body":[{"type":"drawing","strokes":[
        {"tool":"pen","points":[[15,10],[15,14],[20,14]],"width":3,"color":"#222222"}
    ]}]}));
    let parsed = scenes(&output);
    assert_eq!(
        parsed[0]["objects"][0]["points"],
        json!([[0, 0], [0, 1], [1, 1]])
    );
    assert_eq!(parsed[0]["objects"][0]["x"], 15);
    let csv = "a;b\r\n".repeat(20000);
    assert_eq!(
        copy(
            json!({"title":"Rows","type":"data","dataLanguage":"csv","dataText":csv,"dataHasHeader":false})
        ),
        format!("# Rows\n\nNo header row.\n\n```csv\n{csv}\n```")
    );
    assert_eq!(
        copy(json!({"body":[],"plain":"legacy"})),
        "# Untitled\n\nlegacy"
    );
}
