//! Adapter for tools/check_search_locations.mjs. Only addresses cross stdout.
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;
use videron_map::full_text::{Field, Options, Target, occurrence_page};

fn addresses(case: &Value) -> Vec<Value> {
    let opts = Options {
        field: if case["field"] == "title" {
            Field::Title
        } else {
            Field::Body
        },
        regex: case["regex"] == true,
        case_sensitive: case["exactCase"] == true,
        ..Options::default()
    };
    let note = &case["note"];
    let query = case["query"].as_str().unwrap();
    let mut result = Vec::new();
    let mut cursor = None;
    let stop = AtomicBool::new(false);
    loop {
        let page = occurrence_page(note, query, opts, &stop, cursor.as_ref()).unwrap();
        if page.is_empty() {
            break;
        }
        for item in &page {
            let at = &item.location;
            let source = match at.field {
                Target::Title => json!(["title"]),
                Target::Data => json!(["data"]),
                Target::Block(i) => json!(["block", i]),
                Target::Canvas {
                    block,
                    element,
                    sub,
                    cell,
                } => json!(["canvas", block, element, sub, cell]),
                _ => panic!("unexpected field in fixture"),
            };
            result.push(json!([source, at.range.start, at.range.end]));
        }
        assert!(
            result.len() <= 10_000,
            "cursor failed to advance in a synthetic fixture"
        );
        cursor = page.into_iter().last();
    }
    result
}

fn main() {
    let cases: Vec<Value> = serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let actual = cases.iter().map(addresses).collect::<Vec<_>>();
    serde_json::to_writer(std::io::stdout().lock(), &actual).unwrap();
}
