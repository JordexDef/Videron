//! Repeated edits to an ordinary note must agree with one edit from disk.
use serde_json::{Value, json};
use std::fs;
use tempfile::{TempDir, tempdir};
use videron_map::{
    save_layout::Layout,
    storage::{Checkpoint, Store},
};

fn paragraph(text: &str) -> Value {
    json!({"type":"paragraph","runs":[{"text":text}]})
}

fn fixture() -> (TempDir, Store, Layout) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("library.json");
    let doc = json!({"version":3,"active":"main","spaces":{"main":{"areas":[],"notes":[
        {"id":"n","type":"text","title":"Original","body":[paragraph("Original")],
         "tags":[],"links":["other"],"x":14,"y":8,"pinned":true,"created":42,
         "custom":{"opaque":[null,{"type":"credentials","future":true}]}},
        {"id":"other","body":[]}
    ]}}});
    fs::write(&path, doc.to_string()).unwrap();
    let opened = Store::open(&path, None).unwrap();
    (dir, opened.store, Layout::capture(&opened.file.maps))
}

#[test]
fn repeated_splices_match_a_single_edit_including_metadata_and_opaque_fields() {
    let (_dir, original, layout) = fixture();
    let mut pending = original.clone();
    let mut body = vec![paragraph("same"); 256];
    body[0] = json!({"type":"future","custom":{"keep":[null,"☄"]}});
    body[1] = json!({"type":"image","alt":"Фото","src":"data:image/png;base64,AA=="});
    body[254] = json!({"type":"code","text":"#ignored"});
    let mut check = |title: &str, body: &[Value]| {
        pending.edit_note("n", title, body).unwrap();
        let mut single = original.clone();
        single.edit_note("n", title, body).unwrap();
        let actual = pending.editor_note("n").unwrap();
        let mut expected = single.editor_note("n").unwrap().clone();
        assert!(actual["modified"].is_u64());
        expected["modified"] = actual["modified"].clone();
        assert_eq!(actual, &expected);
        assert_eq!(actual["body"].as_array().unwrap().as_slice(), body);
        for key in ["links", "custom", "x", "y", "pinned", "created"] {
            assert_eq!(actual[key], original.editor_note("n").unwrap()[key]);
        }
        assert!(pending.changed(&layout));
        actual["tags"].clone()
    };

    check("First", &body);
    body[128] = json!({"type":"heading","runs":[
        {"text":"🍋 #Сев","bold":true},{"text":"ер"},{"text":" #skip","href":"https://example.test"}
    ]});
    assert_eq!(check("#План", &body), json!(["план", "север"]));
    body.splice(129..129, [paragraph(""), paragraph("e\u{301} #Ещё")]);
    assert_eq!(check("#План", &body), json!(["план", "север", "ещё"]));
    body.drain(128..131);
    assert_eq!(check("#План", &body), json!(["план"]));
    body.insert(0, paragraph("start #新"));
    check("Start", &body);
    body.push(paragraph("end #🚀"));
    check("End", &body);
    assert_eq!(check("#Title", &body), json!(["title", "新"]));
    body.remove(0);
    body.pop();
    check("Removed both ends", &body);
    check("Empty", &[]);
    check("Restored", &body);
}

#[test]
fn reordering_cells_keeps_plain_and_recovered_table_in_sync() {
    let (_dir, mut store, layout) = fixture();
    let path = store.path().to_owned();
    let table = |cells: Value| json!({"type":"drawing","board":{"elements":[{"type":"table","cells":cells}]}});
    let before = table(json!({"A1":"alpha","B1":"beta"}));
    let after = table(json!({"B1":"beta","A1":"alpha"}));
    store
        .edit_note("n", "Table", std::slice::from_ref(&before))
        .unwrap();
    store.flush(&layout).unwrap();
    drop(store);
    let mut store = Store::open(&path, None).unwrap().store;
    store.edit_note("n", "Table", &[before]).unwrap();
    store
        .edit_note("n", "Table", std::slice::from_ref(&after))
        .unwrap();
    let check = |s: &Store| {
        let n = s.editor_note("n").unwrap();
        assert_eq!(n["body"][0].to_string(), after.to_string());
        assert_eq!(
            n["plain"],
            videron_map::storage::editor_plain(n["body"].as_array().unwrap())
        );
    };
    check(&store);
    assert_eq!(store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    drop(store);
    let recovered = Store::open(&path, None).unwrap().store;
    assert!(recovered.recovered());
    check(&recovered);
}

#[test]
fn rejected_credential_block_preserves_pending_changes_and_recovery() {
    let (_dir, mut store, layout) = fixture();
    let mut body = vec![paragraph("head"), paragraph("middle"), paragraph("tail")];
    store.edit_note("n", "#Valid", &body).unwrap();
    let valid = store.editor_note("n").unwrap().clone();
    body[1] = paragraph("must not stick");
    body.insert(2, json!({"type":"credentials","entries":[]}));
    assert!(store.edit_note("n", "#Rejected", &body).is_err());
    assert_eq!(store.editor_note("n"), Some(&valid));
    assert!(store.changed(&layout));
    assert_eq!(store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    let path = store.path().to_owned();
    drop(store);
    let recovered = Store::open(&path, None).unwrap().store;
    assert!(recovered.recovered());
    assert_eq!(recovered.editor_note("n"), Some(&valid));
}

#[test]
fn saving_a_snapshot_keeps_later_edits_pending_and_independent() {
    let (_dir, mut store, layout) = fixture();
    let mut body = vec![paragraph("first"), paragraph("middle"), paragraph("last")];
    store.edit_note("n", "Snapshot", &body).unwrap();
    let mut saving = store.clone();
    let snapshot = saving.editor_note("n").unwrap().clone();
    body[1] = paragraph("later #Edit");
    store.edit_note("n", "Later", &body).unwrap();
    body.insert(1, paragraph("inserted"));
    store.edit_note("n", "Latest", &body).unwrap();
    let latest = store.editor_note("n").unwrap().clone();
    assert_eq!(saving.editor_note("n"), Some(&snapshot));
    saving.flush(&layout).unwrap();
    store.acknowledge(saving).unwrap();
    assert!(store.changed(&layout));
    assert_eq!(store.editor_note("n"), Some(&latest));
    let path = store.path().to_owned();
    let disk = || Store::open(&path, None).unwrap().store;
    assert_eq!(disk().editor_note("n"), Some(&snapshot));
    store.flush(&layout).unwrap();
    assert!(!store.changed(&layout));
    assert_eq!(disk().editor_note("n"), Some(&latest));
}
