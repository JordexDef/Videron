use super::*;
use crate::note_find::Options;
use serde_json::json;

fn pattern(s: &str) -> Query {
    Query::new(
        s,
        Options {
            regex: true,
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn boundaries_respect_unicode_and_are_rechecked_before_writing() {
    let mut scene = json!({"elements":[
        {"type":"rect","label":"ШАГ шаг шаг_1 шаг2 Шаги (шаг)"},
        {"type":"text","text":"шаг","isDeleted":true},
        {"type":"text","text":"шаг"}
    ]});
    let opts = Options {
        whole_word: true,
        case_sensitive: true,
        regex: false,
    };
    let q = Query::new("шаг", opts).unwrap();
    let hits = q.find(&scene).unwrap();
    assert_eq!(hits.len(), 3);
    scene["elements"][2]["text"] = "шаги".into();
    let result = q.replace(&mut scene, &hits, "$1").unwrap();
    assert_eq!(result.count, 2);
    assert_eq!(scene["elements"][0]["label"], "ШАГ $1 шаг_1 шаг2 Шаги ($1)");
    assert_eq!(scene["elements"][2]["text"], "шаги");
    assert_eq!(scene["elements"][1]["text"], "шаг");
    assert!(
        Query::new(
            "(",
            Options {
                regex: true,
                ..opts
            }
        )
        .is_err()
    );
}

#[test]
fn named_groups_reorder_styled_runs_and_keep_metadata() {
    let mut scene = json!({"elements":[{"type":"text","angle":12,"body":[
        {"type":"paragraph","listStyle":"task","taskState":"done","runs":[
           {"text":"Отчёт","bold":true,"href":"https://example.org"},
           {"text":" 42","italic":true,"color":"#213cde"}
        ]}
    ]}]});
    let q = pattern(r"(?<word>\w+) (\d+)");
    let hits = q.find(&scene).unwrap();
    let result = q.replace(&mut scene, &hits, "$2 • $<word>").unwrap();
    assert_eq!(result.count, 1);
    let frame = &scene["elements"][0];
    assert_eq!(frame["text"], "42 • Отчёт");
    assert_eq!(result.next, Some("42 • Отчёт".len()));
    assert_eq!(frame["angle"], 12);
    let task = &frame["body"][0];
    assert_eq!(task["taskState"], "done");
    assert_eq!(
        task["runs"][0],
        json!({"text":"42","italic":true,"color":"#213cde"})
    );
    assert_eq!(task["runs"][1]["href"], "https://example.org");
    assert_eq!(task["runs"][1]["bold"], true);
}

#[test]
fn formula_guard_applies_after_group_expansion_or_prefix_removal() {
    let mut scene = json!({"elements":[{"type":"table","rows":1,"cols":4,
        "cells":{"A1":"x  =A2","B1":"x123","C1":"  =x","D1":10}}]});
    let original = scene.clone();
    for (needle, replacement) in [(r"^x(.*)", "$1"), ("^x", "")] {
        scene = original.clone();
        let q = pattern(needle);
        let hits = q.find(&scene).unwrap();
        let result = q.replace(&mut scene, &hits, replacement).unwrap();
        assert_eq!((result.count, result.skipped), (1, 1));
        assert_eq!(scene["elements"][0]["cells"]["B1"], "123");
        assert_eq!(scene["elements"][0]["cells"]["A1"], "x  =A2");
    }
    let before = scene.clone();
    let q = pattern(r"=x|^10$");
    let hits = q.find(&scene).unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits[0].read_only);
    assert_eq!(q.replace(&mut scene, &hits, " =1").unwrap().skipped, 1);
    assert_eq!(scene, before);
}

#[test]
fn anchors_and_oversized_expansion_are_atomic() {
    let mut scene =
        json!({"elements":[{"type":"text","text":"a\r\nб"},{"type":"rect","label":"ч"}]});
    let q = pattern("$");
    let hits = q.find(&scene).unwrap();
    assert_eq!(hits.len(), 3);
    assert_eq!(q.replace(&mut scene, &hits, "!").unwrap().count, 3);
    assert_eq!(scene["elements"][0]["text"], "a!\r\nб!");
    assert_eq!(scene["elements"][1]["label"], "ч!");
    scene["elements"][1]["label"] = "b".repeat(65536).into();
    let before = scene.clone();
    let q = pattern("(.+)");
    let hits = q.find(&scene).unwrap();
    let huge = "$1".repeat(MAX_INSERT_BYTES / 65536 + 1);
    assert!(q.replace(&mut scene, &hits, &huge).is_err());
    assert_eq!(scene, before);
}

#[test]
fn sheet_edits_keep_sparse_keys_and_ignore_unrelated_cells_in_storage_order() {
    let mut scene = json!({"elements":[{"type":"table","rows":3,"cols":3,
        "cells":{"c3":"id:3","A4":"id:4","$B$1":"id:1","A2":"id:2","C1":"=id:1","x":"id:0"}}]});
    let q = pattern(r"id:(\d)");
    let hits = q.find(&scene).unwrap();
    assert_eq!(hits.len(), 4);
    assert_eq!(q.replace(&mut scene, &hits, "$1").unwrap().count, 3);
    assert_eq!(
        scene["elements"][0]["cells"],
        json!({"c3":"3","A4":"id:4","$B$1":"1","A2":"2","C1":"=id:1","x":"id:0"})
    );
    let q = pattern("^[13]$");
    let hits = q.find(&scene).unwrap();
    assert_eq!(q.replace(&mut scene, &hits, "").unwrap().count, 2);
    assert_eq!(
        scene["elements"][0]["cells"],
        json!({"A4":"id:4","A2":"2","C1":"=id:1","x":"id:0"})
    );
}

#[test]
fn scoped_axes_filter_before_matching_and_never_widen_on_an_empty_selection() {
    let source = json!({"elements":[
        {"type":"rect","label":"value"},
        {"type":"table","rows":4,"cols":3,"cells":{
            "A1":"value","B1":"value","C1":"value","A2":"value","B2":"value",
            "A3":"value","B3":"value","C3":"=VALUE(A1)"}},
        {"type":"table","rows":4,"cols":3,"cells":{"A1":"value"}}
    ]});
    let q = pattern("value");
    for (rows, columns, expected) in [
        (
            vec![0, 2],
            vec![0, 1, 2],
            vec!["A1", "B1", "C1", "A3", "B3"],
        ),
        (vec![0, 1, 2], vec![0, 2], vec!["A1", "C1", "A2", "A3"]),
        (vec![3], vec![0, 1], vec![]),
        (vec![], vec![0], vec![]),
    ] {
        let scope = CellScope {
            index: 1,
            rows,
            columns,
        };
        let hits = q.find_in(&source, Some(Scope::Cells(&scope))).unwrap();
        let mut scene = source.clone();
        let result = q.replace(&mut scene, &hits, "new").unwrap();
        assert_eq!(result.count, expected.len());
        let mut wanted = source.clone();
        for cell in expected {
            wanted["elements"][1]["cells"][cell] = "new".into();
        }
        assert_eq!(scene, wanted);
    }
    assert!(
        q.find_in(&source, Some(Scope::Objects(&[])))
            .unwrap()
            .is_empty()
    );
}
