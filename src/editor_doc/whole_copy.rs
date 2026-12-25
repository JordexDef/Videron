//! Ctrl+A across widgets is a read-only text projection. Never give a
//! destructive edit a range spanning a password, attachment or drawing.
use super::*;
use std::borrow::Cow;
use videron_map::{legacy_note::private, legacy_table};

impl Doc {
    /// Return true for a virtual full-note selection. Plain paragraphs keep
    /// their ordinary rich selection. Code keeps its first local Ctrl+A.
    pub(crate) fn select_for_copy(&mut self, allow_note: bool) -> bool {
        let (a, b) = self.ordered();
        let mut first = a.row;
        let mut last = b.row;
        if !self.quick && prose(&self.body[first]) {
            while first > 0 && prose(&self.body[first - 1]) {
                first -= 1;
            }
            while last + 1 < self.body.len() && prose(&self.body[last + 1]) {
                last += 1;
            }
        }
        let start = Pos {
            row: first,
            byte: 0,
        };
        let end = Pos {
            row: last,
            byte: self.text(last).len(),
        };
        let code = kind(&self.body[first]) == "code";
        if allow_note
            && !self.quick
            && (!code || (a, b) == (start, end))
            && (first != 0
                || last + 1 != self.body.len()
                || !code && !prose(&self.body[first])
                || self.body.iter().any(|block| {
                    !visible(block) || runs(block).iter().any(|run| !visible_run(run))
                }))
        {
            self.select(self.caret, self.caret);
            return true;
        }
        self.select(start, end);
        false
    }

    /// Read only current visible fields, never a possibly stale plain cache,
    /// document JSON, embedded file bytes or credential records. Filter
    /// hidden tables before evaluation, including cross-table references.
    pub(crate) fn copy_body_text(&self) -> String {
        // Two drawings may both contain "Table 1". Resolve references
        // locally before consulting the note-wide namespace as in the editor.
        let boards: Vec<_> = self.body.iter().filter_map(sheet_group).collect();
        let sheets: Vec<_> = boards.iter().map(|b| b.as_ref()).collect();
        let mut tables = legacy_table::parse_boards(&sheets).into_iter().flatten();
        let mut lines = Vec::new();
        for block in &self.body {
            append_text(block, &mut lines);
            for item in elements(block) {
                if is_sheet(item) {
                    if let Some(Some(table)) = tables.next() {
                        append_sheet(&table, &mut lines);
                    }
                } else if kind(item) == "text" {
                    if let Some(body) = item["body"].as_array() {
                        for line in body {
                            append_text(line, &mut lines);
                        }
                    } else if let Some(label) = item["text"].as_str() {
                        lines.push(label.to_owned());
                    }
                } else if matches!(kind(item), "rect" | "ellipse" | "diamond" | "image") {
                    let field = if kind(item) == "image" {
                        "alt"
                    } else {
                        "label"
                    };
                    if let Some(label) = item[field].as_str().filter(|s| !s.is_empty()) {
                        lines.push(label.to_owned());
                    }
                }
            }
        }
        lines.join("\n")
    }
}

fn visible(v: &Value) -> bool {
    !private(v) && v["isDeleted"] != true && v["locked"] != true
}

fn elements(block: &Value) -> impl Iterator<Item = &Value> {
    let board = block.get("board").unwrap_or(block);
    let slice = if !visible(block) || !visible(board) {
        &[][..]
    } else if kind(block) == "table" {
        std::slice::from_ref(block)
    } else if kind(block) == "drawing" {
        board["elements"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
    } else {
        &[]
    };
    // A locked shape is still visible. Only its position is fixed.
    slice
        .iter()
        .filter(|e| !private(e) && e["isDeleted"] != true)
}

fn is_sheet(item: &Value) -> bool {
    kind(item) == "table" && visible(&item["cells"])
}

fn sheet_group(block: &Value) -> Option<Cow<'_, [Value]>> {
    let mut sheets = elements(block).filter(|e| is_sheet(e));
    let first = sheets.next()?;
    let Some(second) = sheets.next() else {
        return Some(Cow::Borrowed(std::slice::from_ref(first)));
    };
    Some(Cow::Owned(
        [first, second].into_iter().chain(sheets).cloned().collect(),
    ))
}

fn visible_run(run: &Value) -> bool {
    visible(run)
        && run.get("type").is_none_or(|t| t == "text")
        && !run["folderPath"]
            .as_str()
            .is_some_and(|path| !path.is_empty() && raw(&run["text"]).contains(path))
}

fn append_text(block: &Value, out: &mut Vec<String>) {
    if !visible(block) {
        return;
    }
    if prose(block) {
        let line = runs(block)
            .iter()
            .filter(|r| visible_run(r))
            .map(|r| raw(&r["text"]))
            .collect();
        out.push(line);
    } else if kind(block) == "code" {
        out.push(raw(&block["text"]).to_owned());
    } else if matches!(kind(block), "image" | "attachment") {
        // Use the reader's filename normalization instead of exporting paths.
        let label = videron_map::storage::editor_plain(std::slice::from_ref(block));
        if !label.is_empty() {
            out.push(label);
        }
    }
}

fn append_sheet(table: &legacy_table::Table, out: &mut Vec<String>) {
    if table.show_name {
        out.push(table.name.clone());
    }
    let start = out.len();
    let mut end = start;
    for row in 0..table.rows {
        let mut cells = String::new();
        for col in 0..table.cols {
            let text = &table.cell(row, col).text;
            if !text.is_empty() {
                if text.contains(['\t', '\n', '\r', '"']) {
                    cells.push('"');
                    cells.push_str(&text.replace('"', "\"\""));
                    cells.push('"');
                } else {
                    cells.push_str(text);
                }
                end = start + row + 1;
            }
            cells.push('\t');
        }
        cells.truncate(cells.trim_end_matches('\t').len());
        out.push(cells);
    }
    out.truncate(end);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_copy_projects_visible_text_and_cells_without_secrets_or_metadata() {
        let d = Doc::new(vec![
            json!({"type":"heading","runs":[{"text":"Раздел","bold":true,"folderPath":"hidden"}]}),
            json!({"type":"credentials","text":"hidden","entries":[{"login":"hidden","password":"hidden"}]}),
            json!({"type":"paragraph","runs":[{"type":"credentials","text":"hidden"},{"text":"Видно"},{"text":"hidden","vault":true}]}),
            json!({"type":"drawing","board":{"elements":[
                {"type":"rect","label":"A","locked":true},
                {"type":"text","text":"hidden","body":[{"type":"paragraph","runs":[{"text":"Текст"}]},{"type":"credentials","entries":[{"login":"hidden"}]}]},
                {"type":"table","name":"Q1","cols":2,"rows":3,"cells":{"B1":"=A1+A1","A1":5,"B2":"OK","A5":"hidden"}},
                {"type":"table","isDeleted":true,"cells":{"B1":"hidden"}},
                {"type":"image","src":"hidden","alt":"Картинка"}
            ]}}),
            json!({"type":"attachment","name":"C:\\hidden\\book.pdf","src":"hidden"}),
            json!({"type":"code","text":"print(1)"}),
            json!({"type":"paragraph","runs":[{"text":"Финиш"}]}),
        ]);
        assert_eq!(
            d.copy_body_text(),
            "Раздел\nВидно\nA\nТекст\nQ1\n5\t10\n\tOK\nКартинка\nbook.pdf\nprint(1)\nФиниш"
        );
        let mut target = Doc::new(vec![]);
        target.paste_plain(&d.copy_body_text());
        assert_eq!(target.plain(), d.copy_body_text());
        target.undo(false);
        assert!(target.plain().is_empty());
    }

    #[test]
    fn whole_copy_resolves_each_drawing_locally_and_never_uses_hidden_data() {
        let drawing = |number: usize| {
            json!({"type":"drawing","board":{"elements":[
                {"type":"table","name":"Source","showName":false,"cells":{"A1":number}},
                {"type":"table","name":"Totals","showName":false,"cells":{"A1":"=Source!A1+1"}},
                {"type":"table","name":"Source","isDeleted":true,"cells":{"A1":111}},
            ]}})
        };
        let d = Doc::new(vec![drawing(2), drawing(6)]);
        assert_eq!(d.copy_body_text(), "2\n3\n6\n7");
        let mut bad = Doc::new(vec![json!({"type":"paragraph","runs":[
            {"text":"public"},{"type":"credentials","text":"hidden"},{"text":"secret","folderPath":"secret"}
        ]})]);
        assert!(bad.select_for_copy(true));
        assert_eq!(bad.copy_body_text(), "public");
    }

    #[test]
    fn select_all_never_constructs_editable_widget_ranges_or_overrides_local_code() {
        let mut d = Doc::new(vec![
            json!({"type":"paragraph","runs":[{"text":"Text","bold":true}]}),
            json!({"type":"code","text":"let x = 1;"}),
            json!({"type":"image","src":"hidden"}),
        ]);
        assert!(d.select_for_copy(true));
        assert_eq!(d.anchor, d.caret);
        let at = Pos { row: 1, byte: 2 };
        d.select(at, at);
        assert!(!d.select_for_copy(true));
        assert_eq!(d.selected(), "let x = 1;");
        assert!(d.select_for_copy(true));
        assert_eq!(d.anchor, d.caret);
        assert_eq!(d.revision(), 0);
        let mut plain = Doc::new(vec![d.body[0].clone(), d.body[0].clone()]);
        assert!(!plain.select_for_copy(true));
        assert_eq!(plain.selected(), "Text\nText");
        assert!(
            plain
                .fragment()
                .unwrap()
                .html()
                .unwrap()
                .contains("<b>Text</b>")
        );
    }
}
