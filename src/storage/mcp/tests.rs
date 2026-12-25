use super::*;

fn open(doc: Value) -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.json");
    std::fs::write(&path, doc.to_string()).unwrap();
    (dir, Store::open(&path, None).unwrap().store)
}

fn task(key: &str) -> Value {
    json!({"rootId":"root","key":key,"status":"pending","weight":1,"result":""})
}

#[test]
fn one_current_note_without_link_targets_caches_or_attachments() {
    let (_dir, mut store) = open(json!({"version":3,"active":"a","spaces":{
        "a":{"areas":[],"notes":[
            {"id":"root","title":"Idea","tags":["hidden"],"links":["other"],"plain":"hidden","body":[
                {"type":"heading","runs":[{"text":"Read","bold":true,"href":"https://example.org/hidden"}]},
                {"type":"paragraph","runs":[{"text":"Files","folderPath":"C:\\hidden"}]},
                {"type":"attachment","name":"C:\\hidden.pdf","data":"hidden"},
                {"type":"image","alt":"hidden","src":"hidden"},
                {"type":"drawing","board":{"elements":[
                    {"type":"text","text":"hidden","body":[{"type":"paragraph","runs":[{"text":"Sketch"}]}]},
                    {"type":"image","alt":"hidden","src":"hidden"},
                    {"type":"table","name":"Costs","cells":{"A1":"7","B1":"=A1*2"}}
                ]}}
            ]},
            {"id":"other","title":"hidden","plain":"hidden","links":["root"]},
            {"id":"quick","type":"quick","title":"Draft","body":[{"type":"paragraph","runs":[{"text":"One"}]}]},
            {"id":"csv","type":"data","dataLanguage":"csv","dataText":"First,Last","plain":"hidden"}
        ]},
        "b":{"areas":[],"notes":[{"id":"outside","agentTask":task("other"),"plain":"hidden"}]}
    }}));
    let markdown = store.mcp_idea("root").unwrap();
    for visible in ["# Idea", "## **Read**", "Files", "Sketch", "=A1*2", "14"] {
        assert!(markdown.contains(visible), "{visible}");
    }
    for hidden in ["hidden", "Rich paste", "other", "example.org"] {
        assert!(!markdown.contains(hidden), "{hidden}");
    }
    assert!(store.mcp_tasks("root").unwrap().is_empty());
    assert!(!store.mcp_allowed("outside"));
    assert_eq!(store.mcp_idea("quick").unwrap(), "# Draft\n\nOne");
    assert!(store.mcp_idea("csv").unwrap().contains("First,Last"));
    store
        .edit_note(
            "root",
            "Edited",
            &[json!({"type":"paragraph","runs":[{"text":"Latest"}]})],
        )
        .unwrap();
    assert_eq!(store.mcp_idea("root").unwrap(), "# Edited\n\nLatest");
    store.set_deleted(&["root".into()], true).unwrap();
    assert!(!store.mcp_allowed("root"));
    assert!(store.mcp_idea("root").is_err());
    assert!(store.mcp_tasks("root").is_err());
}

#[test]
fn an_unlocked_private_editor_never_grants_agent_access() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    std::fs::write(
        &path,
        include_bytes!("../../../fixtures/protected/encrypted/Videron.space"),
    )
    .unwrap();
    let store = Store::open(&path, Some("workspace-fixture-only"))
        .unwrap()
        .store;
    let _editor = store.unlock("log", "document-fixture-only").unwrap();
    assert!(!store.mcp_allowed("log"));
    assert_eq!(store.mcp_idea("log").unwrap_err(), UNAVAILABLE);
    assert_eq!(store.mcp_tasks("log").unwrap_err(), UNAVAILABLE);
}

#[test]
fn private_blocks_are_excluded_both_as_roots_and_as_children() {
    let (_dir, store) = open(json!({"areas":[],"notes":[
        {"id":"root"},
        {"id":"sealed","sealed":null,"agentTask":task("x")},
        {"id":"vault","vault":{},"agentTask":task("x")},
        {"id":"pw","password":null,"agentTask":task("x")},
        {"id":"locked","locked":true,"agentTask":task("x")},
        {"id":"deleted","isDeleted":true,"agentTask":task("x")},
        {"id":"unknown","type":"unknown","agentTask":task("x")},
        {"id":"cred","body":[{"type":"credentials","entries":[{"password":"secret"}]}],
         "plain":"secret","agentTask":task("x")},
        {"id":"drawing","type":"canvas","plain":"secret","board":{"elements":[
            {"type":"text","text":"secret","body":[{"type":"credentials"}]}]},"agentTask":task("x")},
        {"id":"run","body":[{"type":"paragraph","runs":[{"text":"secret","vault":null}]}],"agentTask":task("x")},
        {"id":"file","body":[{"type":"paragraph","runs":[{"text":"C:\\secret","folderPath":"C:\\secret"}]}],"agentTask":task("x")}
    ]}));
    assert!(store.mcp_tasks("root").unwrap().is_empty());
    for id in [
        "sealed", "vault", "pw", "locked", "deleted", "unknown", "cred", "drawing", "run", "file",
        "missing",
    ] {
        assert!(!store.mcp_allowed(id), "{id}");
        assert_eq!(store.mcp_idea(id).unwrap_err(), UNAVAILABLE);
        assert_eq!(store.mcp_tasks(id).unwrap_err(), UNAVAILABLE);
    }
}

#[test]
fn go_task_snapshot_exposes_only_related_fields_in_source_order() {
    // ID and expected fields from Go's frontend/agent-tasks.js create_tasks
    // then update_task. Simulate a rich edit with a stale plain cache.
    let first = "at-1fa84f7e3f8e5eb8b619283818df6499";
    let (_dir, mut store) = open(json!({"areas":[],"notes":[
        {"id":"root","title":"Idea","agentTask":task("self")},
        {"id":first,"title":"First","links":["root","extra"],"plain":"stale","tags":["extra"],
         "body":[{"type":"paragraph","runs":[{"text":"Plan"},{"text":" one","bold":true}]},
                 {"type":"paragraph","runs":[]},{"type":"code","text":"End"}],
         "agentTask":{"rootId":"root","key":"plan_1-A","weight":0.5,"status":"done","result":"ok","extra":"hidden"}},
        {"id":"a","title":"Second","plain":"Fallback","agentTask":task("next")},
        {"id":"extra","title":"hidden","links":["root"]},
        {"id":"other","agentTask":{"rootId":first,"key":"next","status":"pending","weight":1,"result":""}}
    ]}));
    assert_eq!(
        store.mcp_tasks("root").unwrap(),
        vec![
            json!({"id":first,"key":"plan_1-A","title":"First","description":"Plan one\n\nEnd",
               "weight":0.5,"status":"done","result":"ok"}),
            json!({"id":"a","key":"next","title":"Second","description":"Fallback",
               "weight":1,"status":"pending","result":""}),
        ]
    );
    store.set_deleted(&[first.into()], true).unwrap();
    assert_eq!(store.mcp_tasks("root").unwrap().len(), 1);
}

#[test]
fn go_utf16_limits_never_split_surrogate_pairs_or_resume_after_one() {
    let title = "A".repeat(255);
    let text = "Б".repeat(15_999);
    let (_dir, store) = open(json!({"areas":[],"notes":[
        {"id":"root"},
        {"id":"t","title":format!("{title}🚀"),"agentTask":task("valid"),
         "body":[{"type":"paragraph","runs":[{"text":text},{"text":"🚀"},{"text":"!"}]}]},
        {"id":"invalid","agentTask":{"rootId":"root","key":"valid","weight":1,"status":"done","result":"🚀".repeat(16_001)}}
    ]}));
    let tasks = store.mcp_tasks("root").unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["title"], title);
    assert_eq!(tasks[0]["description"], text);
    assert_eq!(tasks[0]["descriptionTruncated"], true);
    assert_eq!(tasks[0]["titleTruncated"], true);
}

#[test]
fn duplicate_visible_keys_fail_and_invalid_tasks_are_ignored() {
    let mut notes = vec![
        json!({"id":"root"}),
        json!({"id":"one","agentTask":task("k")}),
    ];
    for (i, (field, value)) in [
        ("weight", json!(0)),
        ("weight", json!(1001)),
        ("weight", json!("1")),
        ("status", json!("live")),
        ("result", Value::Null),
        ("key", json!("a/b")),
        ("key", json!("x".repeat(65))),
        ("password", Value::Null),
        ("locked", json!(true)),
        ("isDeleted", json!(true)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut t = task("k");
        t[field] = value;
        notes.push(json!({"id":format!("bad{i}"),"agentTask":t}));
    }
    let (_dir, store) = open(json!({"areas":[],"notes":notes}));
    assert_eq!(store.mcp_tasks("root").unwrap().len(), 1);
    notes.push(json!({"id":"two","agentTask":task("k")}));
    let (_dir, store) = open(json!({"areas":[],"notes":notes}));
    assert!(store.mcp_tasks("root").is_err());
}

#[test]
fn panel_status_targets_one_record_and_preserves_simultaneous_text_and_result() {
    let (_dir, mut store) = open(json!({"areas":[],"notes":[
      {"id":"root","title":"Original"},
      {"id":"a","title":"One","agentTask":{"rootId":"root","key":"k","weight":1.5,"status":"working","result":"Saved","extension":7}},
      {"id":"b","agentTask":task("k")},
      {"id":"other","agentTask":task("other")}
    ]}));
    assert!(
        store.mcp_tasks("root").is_err(),
        "an agent cannot choose between duplicate keys"
    );
    store
        .edit_note(
            "a",
            "New title",
            &[json!({"type":"paragraph","runs":[{"text":"Unsaved changes"}]})],
        )
        .unwrap();
    let original = store.note("a").unwrap().clone();
    let revision = store.metrics_revision();
    assert!(
        store
            .set_agent_status("a", "root", "k", "working", "done")
            .unwrap()
    );
    assert_ne!(store.metrics_revision(), revision);
    let revision = store.metrics_revision();
    let mut expected = original;
    expected["agentTask"]["status"] = "done".into();
    expected["modified"] = store.note("a").unwrap()["modified"].clone();
    assert_eq!(&expected, store.note("a").unwrap());
    assert_eq!(store.agent_parent("b").unwrap().0.status, "pending");
    assert!(
        !store
            .set_agent_status("a", "root", "k", "done", "done")
            .unwrap()
    );
    for (root, key, before, next) in [
        ("root", "k", "working", "blocked"),
        ("root", "wrong", "done", "pending"),
        ("root", "k", "done", "missing"),
        ("other", "k", "done", "pending"),
    ] {
        assert!(
            store
                .set_agent_status("a", root, key, before, next)
                .is_err()
        );
    }
    assert_eq!(store.metrics_revision(), revision);
    assert_eq!(store.agent_parent("a").unwrap().0.status, "done");
}

#[test]
fn agent_projection_excludes_deleted_or_locked_ideas_tasks_and_private_metadata() {
    let (_dir, mut store) = open(json!({"areas":[],"notes":[
        {"id":"root"},{"id":"locked","sealed":"protected"},
        {"id":"child","agentTask":task("ok")},
        {"id":"hidden","vault":{},"agentTask":task("other")},
        {"id":"orphan","agentTask":{"rootId":"locked","key":"a","weight":1,"status":"done","result":"Hidden"}},
        {"id":"broken","agentTask":{"rootId":"root","key":"b","weight":0,"status":"done","result":"Hidden"}},
        {"id":"legacy","agentTask":{"rootId":"root","key":"c","weight":1,"status":"done","result":"Hidden","password":null}}
    ]}));
    assert_eq!(
        store
            .public_agent_tasks()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        ["child"]
    );
    for id in ["root", "child"] {
        store.set_deleted(&[id.into()], true).unwrap();
        assert_eq!(store.idea_tasks("root").count(), 0);
        assert!(store.agent_parent("child").is_none());
        assert!(
            store
                .set_agent_status("child", "root", "ok", "pending", "done")
                .is_err()
        );
        store.set_deleted(&[id.into()], false).unwrap();
        assert_eq!(store.idea_tasks("root").count(), 1);
    }
}
