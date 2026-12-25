//! Expose a note's table blocks as a single temporary sheet strip. Only
//! editable spreadsheet fields are ever written back. Positions, synthetic
//! IDs, groups and the viewport belong to the strip alone.
use super::{BTreeMap, Doc, Editor, Value, json};
use std::collections::{HashMap, HashSet};
use videron_map::{
    canvas_model::{formula_tokens, object_size, table_name},
    legacy_note::private,
};

#[derive(Clone, Copy)]
enum Source {
    Editable,
    Peer,
    Chart(usize),
}

struct Slot {
    row: usize,
    index: usize,
    source: Source,
}
pub(super) struct Workbook(Vec<Slot>);

pub(in crate::editor) fn arrange_sheets(scene: &mut Value) {
    let mut x = 0.;
    for t in scene["elements"].as_array_mut().into_iter().flatten() {
        t["x"] = x.into();
        x += object_size(t).x + 64.;
    }
}

const FIELDS: &[&str] = &[
    "name",
    "cells",
    "rows",
    "cols",
    "w",
    "h",
    "headerRows",
    "headerCols",
    "showName",
    "showRowNumbers",
    "showColumnLetters",
];

impl Workbook {
    pub(super) fn open(body: &[Value], row: usize, sheet: usize) -> Option<(Self, Value, usize)> {
        let mut slots = Vec::new();
        let mut tables = Vec::new();
        let mut charts = Vec::new();
        let mut selected = None;
        let mut budget = 120_000usize;
        let mut names = HashSet::new();
        let mut ambiguous = HashSet::new();
        for (r, block) in body.iter().enumerate() {
            if block["type"] != "drawing" {
                continue;
            }
            let board = &block["board"];
            let Some(elements) = board["elements"].as_array() else {
                continue;
            };
            let direct = Editor::is_table_block(block);
            let mut ids = HashMap::new();
            for (index, table) in elements
                .iter()
                .enumerate()
                .filter(|(_, el)| el["type"] == "table")
            {
                if r >= 4096
                    || index >= 4096
                    || tables.len() >= 4095
                    || private(block)
                    || private(board)
                    || private(table)
                    || board
                        .get("version")
                        .is_some_and(|v| !matches!(v.as_u64(), Some(1 | 2)))
                    || !matches!(table["cells"], Value::Null | Value::Object(_))
                {
                    return None;
                }
                let rows = table["rows"].as_f64().unwrap_or(5.).clamp(1., 500.) as usize;
                let cols = table["cols"].as_f64().unwrap_or(4.).clamp(1., 52.) as usize;
                budget = budget.checked_sub(rows * cols)?;
                let name = table_name(table)
                    .chars()
                    .take(80)
                    .collect::<String>()
                    .to_lowercase();
                if !names.insert(name.clone()) {
                    ambiguous.insert(name);
                }
                let editable = direct && table["locked"] != true;
                if editable && (r, index) == (row, sheet) {
                    selected = Some(tables.len());
                }
                // Tables inside drawings participate in formula resolution.
                // Their content remains editable only in their own drawing.
                let mut t = json!({"type":"table","id":tables.len().to_string(),
                    "locked": !editable,"angle":0,"y":0});
                for key in FIELDS {
                    if let Some(value) = table.get(*key) {
                        t[*key] = value.clone();
                    }
                }
                if direct && let Some(id) = table["id"].as_str().filter(|s| !s.is_empty()) {
                    // IDs are local to the source board. A duplicate cannot
                    // unambiguously own a chart, so leave that link untouched.
                    ids.entry(id)
                        .and_modify(|entry| *entry = None)
                        .or_insert(Some(tables.len()));
                }
                tables.push(t);
                slots.push(Slot {
                    row: r,
                    index,
                    source: if editable {
                        Source::Editable
                    } else {
                        Source::Peer
                    },
                });
            }
            if direct && !ids.is_empty() {
                for (index, chart) in elements.iter().enumerate() {
                    if chart["type"] == "chart"
                        && let Some(source) = chart["tableId"]
                            .as_str()
                            .and_then(|id| ids.get(id))
                            .copied()
                            .flatten()
                    {
                        if index >= 4096 || private(chart) || tables.len() + charts.len() >= 4095 {
                            return None;
                        }
                        charts.push((r, index, source, chart));
                    }
                }
            }
        }
        // parse_boards prefers a local name in the source drawing. A
        // flattened board cannot preserve that scope when the same name
        // occurs in several drawings. Never rewrite a different local link.
        if !ambiguous.is_empty()
            && tables
                .iter()
                .filter_map(|t| t["cells"].as_object())
                .flat_map(|cells| cells.values().filter_map(Value::as_str))
                .flat_map(formula_tokens)
                .filter_map(|r| r.sheet)
                .any(|name| ambiguous.contains(&name.to_lowercase()))
        {
            return None;
        }
        // Keep tables first for keyboard navigation. Direct charts participate
        // in axis edits with their local source remapped into the temporary
        // workbook. Only their adjusted ranges can be written back.
        if tables.len() + charts.len() > 4095 {
            return None;
        }
        for (row, index, source, chart) in charts {
            let mut temp = json!({"type":"chart","id":tables.len().to_string(),
                "tableId":source.to_string(),"locked":true,"angle":0,"y":0});
            for key in ["chartType", "range", "w", "h"] {
                if let Some(value) = chart.get(key) {
                    temp[key] = value.clone();
                }
            }
            tables.push(temp);
            slots.push(Slot {
                row,
                index,
                source: Source::Chart(source),
            });
        }
        let mut scene = json!({"version":2});
        scene["elements"] = Value::Array(tables);
        arrange_sheets(&mut scene);
        Some((Self(slots), scene, selected?))
    }

    pub(super) fn preview(
        &self,
        doc: &mut Doc,
        scene: &Value,
        before: &mut BTreeMap<usize, Value>,
    ) {
        let Some(items) = scene["elements"].as_array() else {
            return;
        };
        // There is no representation for added, removed or reordered shapes
        // in a strip. Never write into a different source block by accident.
        if items.len() != self.0.len()
            || items.iter().enumerate().any(|(i, t)| {
                t["id"].as_str().and_then(|id| id.parse().ok()) != Some(i)
                    || match self.0[i].source {
                        Source::Chart(source) => {
                            t["type"] != "chart"
                                || t["tableId"].as_str().and_then(|id| id.parse().ok())
                                    != Some(source)
                        }
                        _ => t["type"] != "table",
                    }
            })
        {
            return;
        }
        for (slot, table) in self.0.iter().zip(items) {
            let Slot {
                row,
                index,
                source: kind,
            } = *slot;
            let source = &doc.body[row]["board"]["elements"][index];
            // Structural edits also remap references in read-only peers.
            let fields: &[&str] = match kind {
                Source::Editable => FIELDS,
                Source::Peer => &["cells"],
                Source::Chart(_) => &["range"],
            };
            if fields.iter().all(|key| source.get(*key) == table.get(*key)) {
                continue;
            }
            before.entry(row).or_insert_with(|| doc.body[row].clone());
            let target = doc.preview_drawing_mut(row)["board"]["elements"][index]
                .as_object_mut()
                .unwrap();
            for key in fields {
                if target.get(*key) != table.get(*key) {
                    if let Some(v) = table.get(*key) {
                        target.insert((*key).to_owned(), v.clone());
                    } else {
                        target.remove(*key);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BTreeMap, Doc, Workbook, json};
    use videron_map::canvas_model::rename_table;

    #[test]
    fn direct_charts_follow_their_own_table_across_temporary_workbook_ids() {
        let mut doc = Doc::new(vec![
            json!({"type":"drawing","board":{"elements":[
                {"type":"chart","id":"c","tableId":"same","range":"A1:A2","custom":"before"},
                {"type":"table","id":"same","name":"First","rows":2,"cells":{"A1":"3","A2":"7"}}
            ]}}),
            json!({"type":"drawing","board":{"elements":[
                {"type":"table","id":"same","name":"Second","cells":{"A1":"=First::A1"}},
                {"type":"chart","id":"c","tableId":"same","range":"B1:B2","locked":true}
            ]}}),
        ]);
        let initial = doc.body.clone();
        let (book, mut scene, selected) = Workbook::open(&doc.body, 0, 1).unwrap();
        assert_eq!(selected, 0);
        assert_eq!(scene["elements"][2]["tableId"], "0");
        assert_eq!(scene["elements"][3]["tableId"], "1");
        let mut before = BTreeMap::new();
        book.preview(&mut doc, &scene, &mut before);
        assert!(before.is_empty());
        scene["elements"][0]["rows"] = 3.into();
        scene["elements"][2]["range"] = "A1:A3".into();
        scene["elements"][2]["chartType"] = "bar".into();
        scene["elements"][2]["tableId"] = "1".into();
        book.preview(&mut doc, &scene, &mut before);
        assert!(before.is_empty());
        scene["elements"][2]["tableId"] = "0".into();
        book.preview(&mut doc, &scene, &mut before);
        let mut expected = initial.clone();
        expected[0]["board"]["elements"][1]["rows"] = 3.into();
        expected[0]["board"]["elements"][0]["range"] = "A1:A3".into();
        assert_eq!(doc.body, expected);
        doc.finish_drawings(before);
        doc.undo(false);
        assert_eq!(doc.body, initial);
    }

    #[test]
    fn workbook_updates_only_source_fields_and_links_as_one_step() {
        let mut doc = Doc::new(vec![
            json!({"type":"drawing","board":{"elements":[
                {"type":"table","name":"Costs","x":12,"y":3,"angle":7,"groupIds":["private"],"cells":{"A1":"5"}},
                {"type":"table","name":"Hours","id":"legacy","cells":{"A1":"=Costs::A1"}}
            ]}}),
            json!({"type":"drawing","presentation":"drawing","board":{"elements":[
                {"type":"image","blob":"original"},
                {"type":"table","name":"Summary","cells":{"A1":"=Costs::A1+1"}}
            ]}}),
        ]);
        let original = doc.body.clone();
        let mut before = BTreeMap::new();
        let (book, mut scene, index) = Workbook::open(&doc.body, 0, 1).unwrap();
        assert_eq!(index, 1);
        assert_eq!(scene["elements"][2]["locked"], true);
        assert!(Workbook::open(&doc.body, 1, 1).is_none());
        book.preview(&mut doc, &scene, &mut before);
        assert!(before.is_empty());
        assert!(rename_table(&mut scene, 0, "Prices"));
        scene["elements"][0]["showRowNumbers"] = false.into();
        scene["elements"][1]["headerCols"] = json!([0]);
        scene["elements"][2]["w"] = 700.into();
        book.preview(&mut doc, &scene, &mut before);
        assert_eq!(before.len(), 2);
        let after = doc.body.clone();
        assert_eq!(after[0]["board"]["elements"][0]["angle"], 7);
        assert_eq!(after[0]["board"]["elements"][1]["id"], "legacy");
        assert_eq!(after[0]["board"]["elements"][1]["headerCols"], json!([0]));
        assert_eq!(
            after[1]["board"]["elements"][0],
            original[1]["board"]["elements"][0]
        );
        assert!(after[1]["board"]["elements"][1].get("w").is_none());
        assert!(
            after[1]["board"]["elements"][1]["cells"]["A1"]
                .as_str()
                .unwrap()
                .contains("Prices")
        );
        doc.finish_drawings(before);
        doc.undo(false);
        assert_eq!(doc.body, original);
        doc.undo(true);
        assert_eq!(doc.body, after);
    }

    #[test]
    fn workbook_rejects_protected_or_ambiguous_sources_and_foreign_shapes() {
        let block = json!({"type":"drawing","board":{"elements":[
            {"type":"table","name":"Costs","cells":{"A1":"5","B1":"=Costs::A1"}}
        ]}});
        assert!(Workbook::open(&[block.clone(), block.clone()], 0, 0).is_none());
        let mut protected = block.clone();
        protected["board"]["elements"][0]["sealed"] = true.into();
        assert!(Workbook::open(&[protected], 0, 0).is_none());
        let mut doc = Doc::new(vec![block.clone()]);
        let (book, mut scene, _) = Workbook::open(&doc.body, 0, 0).unwrap();
        scene["elements"][0]["id"] = "alien".into();
        scene["elements"][0]["cells"]["A1"] = "partial".into();
        let mut before = BTreeMap::new();
        book.preview(&mut doc, &scene, &mut before);
        assert!(before.is_empty());
        assert_eq!(doc.body[0], block);
    }
}
