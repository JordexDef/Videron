use super::{Bookmark, Row, Target, collect};
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use videron_map::storage::Store;

fn task(text: &str) -> Value {
    json!({"type":"paragraph","listStyle":"task","runs":[{"text":text}]})
}

fn rows(notes: &[Value]) -> Vec<Row> {
    collect(notes.iter(), |id| {
        notes.iter().find(|note| note["id"] == id)
    })
}

#[test]
fn keep_original_coordinates_in_notes_drawings_and_canvases() {
    let mut body = vec![
        json!({"type":"paragraph","listStyle":"task","taskState":"done","runs":[{"text":"Готово"}]}),
        task(" \t "),
        json!({"type":"paragraph","listStyle":"task-choice", "indent":1,
            "runs":[{"text":"Отправить "},{"text":"черновик","bold":true}]}),
    ];
    let board = json!({"elements":[{"type":"text","id":"frame","body":body}]});
    body.push(json!({"type":"drawing","board":board}));
    let notes = [
        json!({"id":"one","title":"Первая","body":body}),
        json!({"id":"two","type":"canvas","title":"Вторая","board":board}),
    ];
    let entries = rows(&notes);
    assert_eq!(entries.len(), 3);
    assert_eq!(
        entries.iter().map(Row::block).collect::<Vec<_>>(),
        [Some(2), Some(3), None]
    );
    for (i, row) in entries.iter().enumerate() {
        assert_eq!(row.index, 2);
        assert_eq!(row.label.as_ref(), "Отправить черновик");
        let source = if i == 2 { 1 } else { 0 };
        assert_eq!(row.bookmark().find(&entries, &notes[source]), Some(i));
        if i > 0 {
            let mark = row.canvas_line(&notes[source]).expect("nested row");
            assert_eq!(
                (mark.frame, mark.count, mark.first, mark.lines),
                (0, 1, 2, 1)
            );
            assert_eq!(
                row.target,
                Target::Canvas {
                    drawing: row.block(),
                    element: "frame".into()
                }
            );
        }
    }
}

#[test]
fn only_real_pending_rows_from_public_records_in_the_current_workspace() {
    let link = |root: &str, status: &str| json!({"rootId":root,"status":status,"key":"review","result":"","weight":1});
    let ignored = task("Не показывать");
    let file = json!({"version":3,"active":"main","spaces":{
        "main":{"areas":[],"notes":[
            {"id":"sealed","title":"Private","sealed":"envelope","body":[ignored]},
            {"id":"locked","locked":true,"body":[ignored]},
            {"id":"removed","isDeleted":true,"body":[ignored]},
            {"id":"removed-frame","type":"canvas","board":{"elements":[
                {"type":"text","id":"removed-element","isDeleted":true,"body":[ignored]}
            ]}},
            {"id":"orphan","title":"Child of private idea","agentTask":link("sealed","working")},
            {"id":"data","type":"data","dataText":"[ ] csv","body":[ignored]},
            {"id":"quick","type":"quick","body":[ignored]},
            {"id":"idea","title":"Открытая идея","body":[
                {"type":"paragraph","runs":[{"text":"[ ] просто текст"}]},
                {"type":"code","text":"[ ] example","listStyle":"task"},
                {"type":"paragraph","listStyle":"task","runs":[{"sealed":"envelope","text":"secret"}]},
                {"type":"credentials","entries":[{"resource":"[ ] internal server"}]},
                {"type":"drawing","board":{"elements":[{"id":"frame","type":"text","password":"private","body":[ignored]}]}},
                {"type":"paragraph","listStyle":"task-choice","taskState":"cancelled","runs":[{"text":"Отмена"}]}
            ]},
            {"id":"closed","title":"Completed task","agentTask":link("idea","done")},
            {"id":"blocked","title":"Запросить правки","agentTask":link("idea","blocked")},
            {"id":"child","title":"Дочерняя","type":"text","body":[]}
        ]},
        "other":{"areas":[],"notes":[{"id":"different","title":"Other","body":[ignored]}]}
    }});
    let temp = tempdir().unwrap();
    let path = temp.path().join("test.json");
    fs::write(&path, file.to_string()).unwrap();
    let mut store = Store::open(&path, None).unwrap().store;
    let read = |s: &Store| collect(s.public_notes(), |id| s.public_note(id));
    let entries = read(&store);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].status, Some("Нужна помощь"));
    assert_eq!(entries[0].source.as_ref(), "Идея «Открытая идея»");
    assert_eq!(entries[0].label.as_ref(), "Запросить правки");
    assert_eq!(entries[0].block(), None);
    store
        .edit_note("child", "В работе", &[task("Сразу видно")])
        .unwrap();
    let live = read(&store);
    assert_eq!(live.len(), 2);
    assert_eq!(live[1].source.as_ref(), "В работе");
    assert_eq!(live[1].label.as_ref(), "Сразу видно");
}

#[test]
fn invalid_parent_or_agent_fields_and_closed_task_are_not_open() {
    let mut note = json!({"id":"child","title":"Запрос","agentTask":{
        "rootId":"parent","status":"working","key":"key-1","weight":1,"result":""
    }});
    let parent = json!({"id":"parent","title":"Идея"});
    let inspect = |n: &Value| rows(&[parent.clone(), n.clone()]);
    assert_eq!(inspect(&note)[0].status, Some("В работе"));
    note["agentTask"]["status"] = "pending".into();
    assert_eq!(inspect(&note)[0].status, Some("В очереди"));
    for (key, value) in [
        ("rootId", json!("child")),
        ("rootId", json!("absent")),
        ("status", json!("cancelled")),
        ("status", json!("ready")),
        ("weight", json!(0)),
        ("key", json!("!")),
        ("result", Value::Null),
    ] {
        let mut bad = note.clone();
        bad["agentTask"][key] = value;
        assert!(inspect(&bad).is_empty());
    }
}

#[test]
fn bookmark_tracks_moved_row_but_not_identical_text_after_completion() {
    let duplicate = task("Проверить");
    let mut note = json!({"id":"n","body":[task("До"),duplicate,task("После"),duplicate]});
    let mark = rows(&[note.clone()])[1].bookmark();
    note["body"]
        .as_array_mut()
        .unwrap()
        .insert(0, task("Вставка"));
    let entries = rows(&[note.clone()]);
    assert_eq!(mark.find(&entries, &note), Some(2));
    assert_eq!(Bookmark::new_checklist("n").find(&entries, &note), Some(0));
    let mark = entries[2].bookmark();
    note["body"][2]["taskState"] = "done".into();
    assert_eq!(mark.find(&rows(&[note.clone()]), &note), None);
}

#[test]
fn labels_trim_once_and_never_partially_expose_a_private_row() {
    let notes = [json!({"id":"first","title":"  First  ","body":[
        task("  "),
        {"type":"paragraph","listStyle":"task","runs":[{"text":"public"},{"password":"private","text":"hidden"}]},
        {"type":"paragraph","listStyle":"task","runs":[{"text":123}]},
        task("  Текст  "),
        {"type":"paragraph","listStyle":"task","runs":[{"text":"  Те"},{"text":"кст  "}]}
    ]})];
    let entries = rows(&notes);
    assert_eq!(entries.len(), 2);
    for (index, row) in entries.iter().enumerate() {
        assert_eq!(row.source.as_ref(), "First");
        assert_eq!(row.label.as_ref(), "Текст");
        assert_eq!(row.block(), Some(index + 3));
    }
}
