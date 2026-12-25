use super::*;
use serde_json::json;

fn document(notes: Value) -> Value {
    json!({"name":"Desk","areas":[],"notes":notes})
}

fn clean(base: &Value, a: &Value, b: &Value) -> Value {
    let result = merge(base, a, b, &BTreeMap::new()).unwrap();
    assert!(result.conflicts.is_empty(), "{:?}", result.conflicts);
    let inverse = merge(base, b, a, &BTreeMap::new()).unwrap();
    assert!(inverse.conflicts.is_empty());
    assert_eq!(result.value, inverse.value);
    result.value
}

#[test]
fn go_space_round_trip_and_offline_edits_to_independent_notes() {
    let wrapper: Value = serde_json::from_str(include_str!("../../fixtures/legacy.space")).unwrap();
    let base = &wrapper["space"];
    let mut left = base.clone();
    let mut right = base.clone();
    left["notes"][0]["title"] = "Слева".into();
    right["notes"][1]["title"] = "Справа".into();
    let mut expected = left.clone();
    expected["notes"][1]["title"] = "Справа".into();
    let merged = clean(base, &left, &right);
    assert_eq!(merged, expected);
    assert_eq!(clean(base, &merged, &merged), expected);
}

#[test]
fn editing_against_deletion_restores_only_selected_links() {
    let base = document(json!([
        {"id":"hub","links":["a","b","gone","unknown"]},
        {"id":"a","title":"A"},{"id":"b","title":"B"},{"id":"gone"}
    ]));
    let mut left =
        document(json!([{"id":"hub","links":["b","unknown"]},{"id":"b","title":"keep b"}]));
    let mut right =
        document(json!([{"id":"hub","links":["a","unknown"]},{"id":"a","title":"keep a"}]));
    left["name"] = "Left".into();
    right["name"] = "Right".into();
    let plan = merge(&base, &left, &right, &BTreeMap::new()).unwrap();
    assert_eq!(plan.conflicts.len(), 3);
    assert_eq!(plan.conflicts[1].key, "note:a");
    assert!(plan.conflicts[1].local.is_none());
    assert!(plan.conflicts[2].remote.is_none());
    let mut choices = BTreeMap::from([("setting:name".to_owned(), true)]);
    let partial = merge(&base, &left, &right, &choices).unwrap();
    assert_eq!(partial.conflicts.len(), 2);
    assert_eq!(partial.value["name"], "Right");
    for keep in [true, false] {
        choices.insert("note:a".to_owned(), keep);
        choices.insert("note:b".to_owned(), !keep);
        let result = merge(&base, &left, &right, &choices).unwrap();
        assert!(result.conflicts.is_empty());
        let notes = &result.value["notes"];
        if keep {
            assert_eq!(notes[0]["links"], json!(["unknown", "a", "b"]));
            assert_eq!(notes[1]["title"], "keep a");
            assert_eq!(notes[2]["title"], "keep b");
        } else {
            assert_eq!(notes, &json!([{"id":"hub","links":["unknown"]}]));
        }
    }
    assert!(merge(&base, &base, &base, &choices).is_err());
}

#[test]
fn sealed_data_stays_opaque_while_public_style_changes_and_routes_are_scrubbed() {
    let base = document(json!([{"id":"a","sealed":"old","mapLabel":"old"}]));
    let (mut l, mut r) = (base.clone(), base.clone());
    l["notes"][0].as_object_mut().unwrap().remove("mapLabel");
    l["notes"][0]["appearance"] = json!({"shape":"square"});
    r["notes"][0]["sealed"] = "new".into();
    l["routes"] = json!([{"id":"r","stops":[{"noteId":"a","fragment":"secret"}]}]);
    let result = clean(&base, &l, &r);
    assert_eq!(
        result["notes"][0],
        json!({"id":"a","sealed":"new","appearance":{"shape":"square"}})
    );
    assert!(result["routes"][0]["stops"][0]["fragment"].is_null());
    assert_eq!(l["routes"][0]["stops"][0]["fragment"], "secret");
    l["notes"][0]["sealed"] = "another".into();
    let conflict = merge(&base, &l, &r, &BTreeMap::new()).unwrap();
    assert_eq!(conflict.conflicts[0].key, "note:a");
    let resolved = merge(
        &base,
        &l,
        &r,
        &BTreeMap::from([("note:a".to_owned(), true)]),
    )
    .unwrap();
    assert_eq!(resolved.value["notes"], r["notes"]);
    r["notes"][0]["title"] = "private".into();
    assert!(merge(&base, &base, &r, &BTreeMap::new()).is_err());
}

#[test]
fn concurrent_move_drawing_and_code_edit() {
    let mut base = document(
        json!([{"id":"n","mapGroupId":"g","x":10,"y":12,"type":"data","dataText":"print(1)"}]),
    );
    base["areas"] = json!([{"id":"desk","name":"Folder","color":"#010203"}]);
    base["mapInk"] = json!([{"id":"f","mapGroupId":"g","x":0,"y":0}]);
    let (mut l, mut r) = (base.clone(), base.clone());
    for name in ["notes", "mapInk"] {
        l[name][0]["areaId"] = "desk".into();
        l[name][0]["x"] = 20.into();
    }
    r["notes"][0]["dataText"] = "print(2)".into();
    r["mapInk"][0]["stroke"] = "#ffffff".into();
    let merged = clean(&base, &l, &r);
    assert_eq!(merged["notes"][0]["dataText"], "print(2)");
    assert_eq!(merged["mapInk"][0]["stroke"], "#ffffff");
    assert_eq!(merged["mapInk"][0]["areaId"], "desk");
    for name in ["notes", "mapInk"] {
        r[name][0]["y"] = 100.into();
    }
    let conflict = merge(&base, &l, &r, &BTreeMap::new()).unwrap();
    assert_eq!(conflict.conflicts.len(), 2);
}

#[test]
fn deleting_folder_retains_concurrent_nested_records_and_reserves_requested_seats_first() {
    let mut base = document(json!([]));
    base["areas"] = json!([
        {"id":"p"},{"id":"folder","parentId":"p"},
        {"id":"g","parentId":"folder","grid":{"rows":1,"cols":2,"x":10,"y":15,"spacing":100}}
    ]);
    let (mut l, mut r) = (base.clone(), base.clone());
    l["areas"].as_array_mut().unwrap().remove(1);
    l["notes"] = json!([{"id":"a","areaId":"g","slot":0},{"id":"c","areaId":"g","slot":1}]);
    r["notes"] = json!([{"id":"b","areaId":"g","slot":0},{"id":"d","areaId":"folder"}]);
    r["mapInk"] = json!([{"id":"i","areaId":"folder"}]);
    let merged = clean(&base, &l, &r);
    assert_eq!(merged["areas"][1]["parentId"], "p");
    assert_eq!(merged["notes"][0]["x"], 10);
    assert_eq!(merged["notes"][1]["areaId"], "p");
    assert!(merged["notes"][1]["slot"].is_null());
    assert_eq!(merged["notes"][2]["x"], 110);
    assert_eq!(merged["notes"][3]["areaId"], "p");
    assert_eq!(merged["mapInk"][0]["areaId"], "p");
}

#[test]
fn transient_drift_is_not_a_text_conflict_but_a_pinned_move_is_explicit() {
    let base = document(json!([{"id":"n","title":"original","links":["x"],"x":1,"opens":3}]));
    let (mut l, mut r) = (base.clone(), base.clone());
    l["notes"][0]["x"] = 10.into();
    l["notes"][0]["opens"] = 5.into();
    r["notes"][0]["x"] = 11.into();
    r["notes"][0]["title"] = "edited".into();
    let deleted = document(json!([]));
    assert_eq!(clean(&base, &l, &deleted), deleted);
    l["notes"][0]["links"] = json!(["a"]);
    r["notes"][0]["links"] = json!(["x", "z"]);
    let result = clean(&base, &l, &r);
    assert_eq!(
        result["notes"][0],
        json!({"id":"n","title":"edited","links":["a","z"],"x":11,"opens":5})
    );
    l["notes"][0]["pinned"] = true.into();
    r["notes"][0]["pinned"] = true.into();
    assert_eq!(
        merge(&base, &l, &r, &BTreeMap::new())
            .unwrap()
            .conflicts
            .len(),
        1
    );
}

#[test]
fn plugin_null_absence_exact_decimals_and_duplicate_ids() {
    let mut base = document(json!([]));
    base["setting"] = serde_json::from_str("9007199254740992.0").unwrap();
    let (mut l, mut r) = (base.clone(), base.clone());
    l["setting"] = serde_json::from_str("9007199254740992").unwrap();
    r["setting"] = serde_json::from_str("9007199254740993").unwrap();
    l["added"] = Value::Null;
    let result = clean(&base, &l, &r);
    assert_eq!(result["setting"], r["setting"]);
    assert_eq!(result.get("added"), Some(&Value::Null));
    l.as_object_mut().unwrap().remove("setting");
    let result = merge(&base, &l, &r, &BTreeMap::new()).unwrap();
    assert_eq!(result.conflicts[0].key, "setting:setting");
    r["notes"] = json!([{"id":"bad"},{"id":"bad"}]);
    assert!(merge(&base, &l, &r, &BTreeMap::new()).is_err());
}
