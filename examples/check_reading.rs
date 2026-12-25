//! Fixture bridge for tools/check_map_reading.mjs. No profile or UI required.
use serde::Deserialize;
use serde_json::{Value, json};
use std::io;
use videron_map::reading_fragments::{fragments, pinned, preferred};

#[derive(Deserialize)]
struct Case {
    note: Value,
    preferences: Vec<Option<Value>>,
}

fn project(case: Case) -> Value {
    let items = fragments(&case.note);
    let fragments: Vec<_> = items
        .iter()
        .map(|f| {
            let table = f.table(&case.note).map(|t| {
                json!({
                    "rows": t.rows, "headerRows": t.header_rows, "headerCols": t.header_cols
                })
            });
            json!({
                "address": f.preference(), "text": f.text, "heading": f.heading,
                "task": f.task, "table": table
            })
        })
        .collect();
    let choices: Vec<_> = case
        .preferences
        .iter()
        .map(|pref| {
            let i = preferred(&items, pref.as_ref());
            items.get(i).map(|f| {
                json!({
                    "key": f.key, "pinned": pinned(&items, i, pref.as_ref())
                })
            })
        })
        .collect();
    json!({ "fragments": fragments, "choices": choices })
}

fn main() -> serde_json::Result<()> {
    let cases: Vec<Case> = serde_json::from_reader(io::stdin().lock())?;
    let results: Vec<_> = cases.into_iter().map(project).collect();
    serde_json::to_writer(io::stdout().lock(), &results)
}
