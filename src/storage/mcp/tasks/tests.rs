use super::*;

fn space() -> Value {
    json!({"areas":[{"id":"folder","name":"Folder"}],"notes":[
        {"id":"root","x":50,"y":100,"areaId":"folder","title":"Idea","body":[{"type":"drawing","board":{"elements":[]}}],"links":["other"]},
        {"id":"other","title":"Other","links":[]}
    ]})
}
fn item(key: &str) -> TaskInput {
    TaskInput {
        key: key.into(),
        title: "  Run tests  ".into(),
        description: String::new(),
        weight: 1.,
    }
}
fn create(keys: &[&str]) -> TaskEdit {
    TaskEdit::Create(keys.iter().map(|k| item(k)).collect())
}
fn done(key: &str) -> TaskEdit {
    TaskEdit::Update {
        key: key.into(),
        status: Some("done".into()),
        weight: Some(0.5),
        result: Some("All passed".into()),
    }
}
fn unchanged_on_error(space: &mut Value, edit: TaskEdit) {
    let before = space.clone();
    assert!(edit.apply(space, "root").is_err());
    assert_eq!(*space, before);
}

#[test]
fn same_ids_as_go_offline_retry_preserves_note_and_idea() {
    // Values from prepareAgentTaskIds in the original frontend.
    assert_eq!(
        task_id("ид-💡", "plan_1-A").unwrap(),
        "at-3e174458cf1562d2a43fea50c583a719"
    );
    assert_eq!(
        task_id("ид-<>&", "next").unwrap(),
        "at-b4cf2d99ad2869160c11b0e5699cb4ba"
    );
    let mut doc = space();
    let mut second = doc.clone();
    let mut first = item("plan_1-A");
    first.description = "One🚀\r\n#two\r".into();
    let edit = TaskEdit::Create(vec![first, item("next")]);
    let root = doc["notes"][0].clone();
    assert!(edit.apply(&mut doc, "root").unwrap());
    assert!(edit.apply(&mut second, "root").unwrap());
    assert_eq!(doc["notes"][0], root);
    let task = &doc["notes"][2];
    assert_eq!(task["id"], "at-1fa84f7e3f8e5eb8b619283818df6499");
    assert_eq!(task["id"], second["notes"][2]["id"]);
    assert_eq!(task["areaId"], "folder");
    assert_eq!(
        (task["x"].as_i64(), task["y"].as_i64()),
        (Some(150), Some(100))
    );
    assert_eq!(task["links"], json!(["root"]));
    assert_eq!(task["title"], "Run tests");
    assert_eq!(task["plain"], "One🚀\n#two\n");
    assert_eq!(task["weight"], 11);
    assert_eq!(task["tags"], json!(["two"]));
    assert_eq!(task["body"][1]["runs"][0]["text"], "#two");
    assert_eq!(task["body"][2]["runs"], json!([]));
    assert_eq!(
        task["agentTask"],
        json!({"key":"plan_1-A","rootId":"root","weight":1,"status":"pending","result":""})
    );
    doc["notes"][2]["title"] = "My edit".into();
    doc["notes"][2]["modified"] = 1.into();
    let mut restored: Value = serde_json::from_slice(&serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(!edit.apply(&mut restored, "root").unwrap());
    assert_eq!(restored, doc);
}

#[test]
fn update_changes_only_three_task_fields_and_modified_time() {
    let mut doc = space();
    create(&["first"]).apply(&mut doc, "root").unwrap();
    create(&["first", "second"])
        .apply(&mut doc, "other")
        .unwrap();
    let child = &mut doc["notes"][2];
    child["body"] = json!([{"type":"paragraph","runs":[{"text":"Work in progress"}]}]);
    child["links"] = json!(["root", "other"]);
    child["agentTask"]["custom"] = json!({"keep":true});
    child["modified"] = 1.into();
    let mut expected = doc.clone();
    let edit = done("first");
    assert!(edit.apply(&mut doc, "root").unwrap());
    assert!(doc["notes"][2]["modified"].as_u64().unwrap() > 1);
    let c = &mut expected["notes"][2];
    c["agentTask"]["status"] = "done".into();
    c["agentTask"]["result"] = "All passed".into();
    c["agentTask"]["weight"] = 0.5.into();
    c["modified"] = doc["notes"][2]["modified"].clone();
    assert_eq!(doc, expected);
    assert!(!edit.apply(&mut doc, "root").unwrap());
    assert_eq!(doc, expected);
    assert!(edit.update(&mut doc["notes"][3], "root").is_err());
    unchanged_on_error(&mut doc, done("second"));
}

#[test]
fn direct_model_rejects_bad_requests_atomically_and_counts_utf16() {
    let mut doc = space();
    unchanged_on_error(&mut doc, create(&[]));
    unchanged_on_error(&mut doc, create(&["same", "same"]));
    unchanged_on_error(&mut doc, create(&["ok", "bad:key"]));
    unchanged_on_error(
        &mut doc,
        TaskEdit::Create((0..65).map(|i| item(&i.to_string())).collect()),
    );
    for invalid in [0., -1., 1001., f64::INFINITY, f64::NAN] {
        let mut bad = item("bad");
        bad.weight = invalid;
        unchanged_on_error(&mut doc, TaskEdit::Create(vec![item("safe"), bad]));
    }
    let mut t = item(&"X".repeat(64));
    t.title = "📝".repeat(128);
    t.description = "🌍".repeat(8000);
    assert!(TaskEdit::Create(vec![t.clone()]).validate().is_ok());
    t.description.push('x');
    unchanged_on_error(&mut doc, TaskEdit::Create(vec![t.clone()]));
    t.description.clear();
    t.title.push('x');
    unchanged_on_error(&mut doc, TaskEdit::Create(vec![t.clone()]));
    t.title = "\u{FEFF} \n".into();
    unchanged_on_error(&mut doc, TaskEdit::Create(vec![t]));
    create(&["child"]).apply(&mut doc, "root").unwrap();
    for (status, result) in [("done", "x".repeat(32_001)), ("finished", "".into())] {
        unchanged_on_error(
            &mut doc,
            TaskEdit::Update {
                key: "child".into(),
                status: Some(status.into()),
                weight: None,
                result: Some(result),
            },
        );
    }
}
#[test]
fn repeated_keys_do_not_consume_capacity_and_a_full_idea_stays_unchanged() {
    let mut doc = space();
    for batch in 0..4 {
        let add = TaskEdit::Create((0..64).map(|i| item(&format!("t{batch}_{i}"))).collect());
        assert!(add.apply(&mut doc, "root").unwrap());
        assert!(!add.apply(&mut doc, "root").unwrap());
    }
    assert_eq!(doc["notes"].as_array().unwrap().len(), 258);
    unchanged_on_error(&mut doc, create(&["t0_0", "extra"]));
    assert!(done("t3_63").apply(&mut doc, "root").unwrap());
}

#[test]
fn sealed_and_ambiguous_children_never_overwrite_or_duplicate() {
    let mut original = space();
    create(&["first"]).apply(&mut original, "root").unwrap();
    for (index, field, value) in [
        (0, "sealed", json!(null)),
        (0, "body", json!([{"type":"credentials"}])),
        (2, "sealed", json!("private")),
        (
            2,
            "body",
            json!([{"type":"drawing","board":{"elements":[{"type":"credentials"}]}}]),
        ),
        (2, "agentTask", json!(null)),
        (2, "locked", json!(true)),
    ] {
        let mut doc = original.clone();
        doc["notes"][index][field] = value;
        unchanged_on_error(&mut doc, create(&["safe", "first"]));
        unchanged_on_error(&mut doc, done("first"));
    }
    let mut duplicate = original["notes"][2].clone();
    duplicate["id"] = "old-id".into();
    original["notes"].as_array_mut().unwrap().push(duplicate);
    unchanged_on_error(&mut original, done("first"));
    unchanged_on_error(&mut original, create(&["first"]));
}

#[test]
fn stage_zero_then_parent_seats_then_folder_without_displacing_any_note() {
    let mut doc = space();
    doc["areas"] = json!([
        {"id":"folder","name":"Folder"},
        {"id":"grid","parentId":"folder","grid":{"x":200,"y":300,"cols":2,"rows":1,"spacing":45}},
        {"id":"stages","parentId":"grid","grid":{"x":30,"y":40,"cols":3,"rows":2,"spacing":81,"rowSpacing":93,"stages":["Todo","Doing","Done"]}}
    ]);
    doc["notes"][0]["areaId"] = "stages".into();
    doc["notes"][0]["slot"] = 0.into();
    doc["notes"][1]["areaId"] = "grid".into();
    doc["notes"][1]["slot"] = 0.into();
    let original = doc["notes"].clone();
    assert!(create(&["a", "b", "c"]).apply(&mut doc, "root").unwrap());
    let notes = doc["notes"].as_array().unwrap();
    assert_eq!(notes[..2], original.as_array().unwrap()[..]);
    assert_eq!(notes[2]["areaId"], "stages");
    assert_eq!(notes[2]["slot"], 3);
    assert_eq!(notes[2]["x"], 30);
    assert_eq!(notes[2]["y"], 133);
    assert_eq!(notes[3]["areaId"], "grid");
    assert_eq!(notes[3]["slot"], 1);
    assert_eq!(notes[3]["x"], 245);
    assert_eq!(notes[3]["y"], 300);
    assert_eq!(notes[4]["areaId"], "folder");
    assert!(notes[4].get("slot").is_none());
    crate::legacy_workspace::read(&doc.to_string()).unwrap();
}
