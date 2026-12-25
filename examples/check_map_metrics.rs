//! Run via tools/check_map_metrics.mjs. Only synthetic notes on stdin.
use serde::Deserialize;
use serde_json::{Value, json};
use std::io;
use videron_map::map_metrics::{
    Binding, Metric, numeric_tables, parse_range, read, source, tables,
};

#[derive(Deserialize)]
struct Case {
    note: Value,
    binding: Binding,
    area: bool,
}

fn evaluate(
    Case {
        note,
        binding,
        area,
    }: Case,
) -> Option<Value> {
    let entries = tables(&note);
    let entry = &entries[source(&entries, &binding)?];
    let numbers = numeric_tables(&note);
    assert_eq!(
        read(&binding, area, entry),
        read(
            &binding,
            area,
            &numbers[source(&numbers, &binding).unwrap()]
        )
    );
    let range = parse_range(&binding.range, &entry.table, area).map(|r| r.text);
    let value = read(&binding, area, entry).map(|value| match value {
        Metric::Series(values) => json!({"values":values}),
        Metric::Progress { value, goal, ratio } => json!({"value":value,"goal":goal,"ratio":ratio}),
    });
    Some(json!({"range":range,"value":value,"name":entry.table.name}))
}

fn main() -> serde_json::Result<()> {
    let cases: Vec<Case> = serde_json::from_reader(io::stdin().lock())?;
    let answers: Vec<_> = cases.into_iter().map(evaluate).collect();
    serde_json::to_writer(io::stdout().lock(), &answers)
}
