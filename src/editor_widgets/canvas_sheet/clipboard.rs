//! Public TSV contains evaluated values. The native clipboard metadata keeps
//! exact cell text, the original coordinates of each selected axis, and cut mode.
use super::*;
use sheets::{MAX_PASTE, OUTSIDE, TOO_MUCH};
use std::borrow::Cow;
use videron_map::legacy_table::{parse_all, stored_cell};

const FORMAT: &str = "Videron sheet cells v1\n";
const INVALID: &str = "Некорректные данные в таблице";
const SEPARATED: &str = "Для вставки выберите одну начальную ячейку.";
const UNCONFIRMED: &str = "Не удалось записать данные в буфер обмена. Ячейки сохранены.";

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Cells {
    row_indices: Vec<usize>,
    col_indices: Vec<usize>,
    raw: Vec<Vec<String>>,
    cut: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    write_id: Option<[u8; 8]>,
}

impl Cells {
    fn decode(metadata: &str) -> Option<Self> {
        let data = metadata.strip_prefix(FORMAT)?;
        if data.len() > MAX_PASTE {
            return None;
        }
        let cells: Self = serde_json::from_str(data).ok()?;
        let valid = |axis: &[usize], max| {
            axis.last().is_some_and(|&n| n < max) && axis.windows(2).all(|p| p[0] < p[1])
        };
        (valid(&cells.row_indices, MAX_ROWS)
            && valid(&cells.col_indices, MAX_COLS)
            && cells.raw.len() == cells.row_indices.len()
            && cells
                .raw
                .iter()
                .all(|row| row.len() == cells.col_indices.len()))
        .then_some(cells)
    }
}

fn append_tsv(out: &mut String, text: &str) {
    if text.contains(['\t', '\n', '\r', '"']) {
        out.push('"');
        out.push_str(&text.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(text);
    }
}

// GPUI's ClipboardItem::text treats an empty string as absent. A copied
// empty cell is still a valid one-cell matrix that clears its destination.
pub(super) fn plain_text(item: &ClipboardItem) -> Option<Cow<'_, str>> {
    match item.entries() {
        [ClipboardEntry::String(s)] => Some(Cow::Borrowed(s.text())),
        entries
            if entries
                .iter()
                .all(|e| matches!(e, ClipboardEntry::String(_))) =>
        {
            item.text().map(Cow::Owned)
        }
        _ => None,
    }
}

fn copy(board: &Value, state: &Selection, cut: bool) -> Result<ClipboardItem, &'static str> {
    let elements = board["elements"].as_array().ok_or(INVALID)?;
    let table = elements.get(state.index).ok_or(INVALID)?;
    let grid = Grid::of(table).ok_or(INVALID)?;
    if state.extent().1.max(grid.last()) != grid.last() {
        return Err(INVALID);
    }
    let workbook = parse_all(elements);
    let values = workbook[state.index].as_ref().ok_or(INVALID)?;
    let row_indices = state.indices(Rows);
    let col_indices = state.indices(Cols);
    let mut plain = String::new();
    let mut raw = Vec::with_capacity(row_indices.len());
    let mut budget = MAX_PASTE;
    for (i, &r) in row_indices.iter().enumerate() {
        if i > 0 {
            plain.push('\n');
        }
        let mut row = Vec::with_capacity(col_indices.len());
        for (j, &c) in col_indices.iter().enumerate() {
            if j > 0 {
                plain.push('\t');
            }
            let source = match stored_cell(table, r, c) {
                Some(Value::String(s)) => {
                    budget = budget.checked_sub(s.len()).ok_or(TOO_MUCH)?;
                    s.clone()
                }
                Some(Value::Number(n)) => n.to_string(),
                _ => String::new(),
            };
            let shown = values.cell(r, c);
            if let Some(number) = shown.number {
                plain.push_str(&number.to_string());
            } else {
                append_tsv(&mut plain, &shown.text);
            }
            if plain.len() > MAX_PASTE {
                return Err(TOO_MUCH);
            }
            row.push(source);
        }
        raw.push(row);
    }
    // Two consecutive cuts of identical values must still be distinguishable
    // if the second write silently fails and we read the previous clipboard.
    let write_id = if cut {
        let mut id = [0; 8];
        getrandom::fill(&mut id).map_err(|_| UNCONFIRMED)?;
        Some(id)
    } else {
        None
    };
    let cells = Cells {
        row_indices,
        col_indices,
        raw,
        cut,
        write_id,
    };
    let metadata = serde_json::to_string(&cells).map_err(|_| INVALID)?;
    if metadata.len() > MAX_PASTE {
        return Err(TOO_MUCH);
    }
    Ok(ClipboardItem::new_string_with_metadata(
        plain,
        format!("{FORMAT}{metadata}"),
    ))
}

fn paste(
    board: &mut Value,
    state: &Selection,
    text: &str,
    metadata: Option<&str>,
) -> Result<(Cell, Cell), &'static str> {
    let grid = Grid::of(&board["elements"][state.index]).ok_or(INVALID)?;
    let (a, b) = state.extent();
    if b.max(grid.last()) != grid.last() {
        return Err(INVALID);
    }
    if state.ranges().len() > 1 {
        return Err(SEPARATED);
    }
    if text.len() > MAX_PASTE {
        return Err(TOO_MUCH);
    }
    let internal = metadata.and_then(Cells::decode);
    let external;
    let input = if let Some(clip) = &internal {
        &clip.raw
    } else {
        external = sheets::parse_tsv(text, MAX_ROWS - a.0, MAX_COLS - a.1)?;
        &external
    };
    let source = internal.as_ref().filter(|s| !s.cut);
    let repeat =
        !internal.as_ref().is_some_and(|s| s.cut) && input.len() == 1 && input[0].len() == 1;
    let height = if repeat { b.0 - a.0 + 1 } else { input.len() };
    let width = if repeat {
        b.1 - a.1 + 1
    } else {
        input.iter().map(Vec::len).max().ok_or(INVALID)?
    };
    if height > MAX_ROWS - a.0 || width > MAX_COLS - a.1 {
        return Err(OUTSIDE);
    }
    // A small clipboard entry can expand across the whole sheet. Bound the
    // generated values as well, before modifying any cell or growing the grid.
    let mut budget = MAX_PASTE;
    let mut matrix = Vec::with_capacity(height);
    for dy in 0..height {
        let y = if repeat { 0 } else { dy };
        let n = if repeat { width } else { input[y].len() };
        let mut row = Vec::with_capacity(n);
        for dx in 0..n {
            let x = if repeat { 0 } else { dx };
            let raw = &input[y][x];
            let value = if let Some(s) = source
                && raw.starts_with('=')
            {
                operations::copy_formula(
                    raw,
                    Cell(s.row_indices[y], s.col_indices[x]),
                    Cell(a.0 + dy, a.1 + dx),
                )
            } else {
                raw.clone()
            };
            budget = budget.checked_sub(value.len()).ok_or(TOO_MUCH)?;
            row.push(value);
        }
        matrix.push(row);
    }
    paste_cells(board, state.index, a, matrix)?;
    Ok((a, Cell(a.0 + height - 1, a.1 + width - 1)))
}

// GPUI does not report failed writes. Verify both channels before touching
// the source. Windows returns LF and replaces NUL in CF_UNICODETEXT. The raw
// JSON must nevertheless match byte-for-byte, including formulas and CRLF.
fn cleared_cut(
    block: &Value,
    state: &Selection,
    sent: &ClipboardItem,
    received: Option<&ClipboardItem>,
) -> Result<Value, &'static str> {
    let received = received.ok_or(UNCONFIRMED)?;
    if sent.metadata().is_none() || received.metadata() != sent.metadata() {
        return Err(UNCONFIRMED);
    }
    let expected = plain_text(sent).ok_or(UNCONFIRMED)?;
    let actual = plain_text(received).ok_or(UNCONFIRMED)?;
    if expected != actual
        && expected.replace('\0', " ").replace("\r\n", "\n").as_str() != actual.as_ref()
    {
        return Err(UNCONFIRMED);
    }
    let mut next = block.clone();
    operations::apply(&mut next, state, Action::Clear).ok_or(INVALID)?;
    Ok(next)
}

impl Editor {
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_sheet_clipboard(
        &mut self,
        clipboard: Rc<std::cell::RefCell<Option<ClipboardItem>>>,
    ) {
        self.widgets.sheet_clipboard = Some(clipboard);
    }

    pub(super) fn read_sheet_clipboard(&self, cx: &mut Context<Self>) -> Option<ClipboardItem> {
        #[cfg(feature = "screenshots")]
        if let Some(clipboard) = &self.widgets.sheet_clipboard {
            return clipboard.borrow().clone();
        }
        cx.read_from_clipboard()
    }

    fn write_sheet_clipboard(&self, item: ClipboardItem, cx: &mut Context<Self>) {
        #[cfg(feature = "screenshots")]
        if let Some(clipboard) = &self.widgets.sheet_clipboard {
            *clipboard.borrow_mut() = Some(item);
            return;
        }
        cx.write_to_clipboard(item);
    }

    pub(super) fn copy_canvas_cells(&mut self, cut: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.widgets.canvas_table.as_ref() else {
            return;
        };
        let item = match copy(&self.doc.body[0]["board"], state, cut) {
            Ok(item) => item,
            Err(message) => {
                self.widgets.canvas_table.as_mut().unwrap().message = Some(message);
                return;
            }
        };
        if !cut {
            self.write_sheet_clipboard(item, cx);
            return;
        }
        let mut selected = Selection::new(state.index, state.anchor);
        selected.head = state.head;
        selected.axis = state.axis;
        selected.extra.clone_from(&state.extra);
        self.write_sheet_clipboard(item.clone(), cx);

        // Wayland announces clipboard ownership asynchronously. Reading in
        // the key handler would see the previous owner's offer. A new edit,
        // selection or closed editor cancels the deferred removal.
        #[cfg(target_os = "linux")]
        if cx.compositor_name() == "Wayland" {
            #[cfg(feature = "screenshots")]
            if self.widgets.sheet_clipboard.is_some() {
                self.finish_sheet_cut(selected, item, w, cx);
                return;
            }
            let revision = self.doc.revision();
            let sequence = self.widgets.sequence;
            cx.spawn_in(w, async move |view, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(32))
                    .await;
                let _ = view.update_in(cx, |ed, w, cx| {
                    if ed.doc.revision() == revision
                        && ed.widgets.sequence == sequence
                        && ed.widgets.canvas_table.as_ref().is_some_and(|s| {
                            !s.editing
                                && s.name.is_none()
                                && s.index == selected.index
                                && s.anchor == selected.anchor
                                && s.head == selected.head
                                && s.axis == selected.axis
                                && s.extra == selected.extra
                        })
                    {
                        ed.finish_sheet_cut(selected, item, w, cx);
                    }
                });
            })
            .detach();
            return;
        }
        self.finish_sheet_cut(selected, item, w, cx);
    }

    fn finish_sheet_cut(
        &mut self,
        selected: Selection,
        item: ClipboardItem,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let received = self.read_sheet_clipboard(cx);
        let next = match cleared_cut(&self.doc.body[0], &selected, &item, received.as_ref()) {
            Ok(block) => block,
            Err(message) => {
                if let Some(state) = self.widgets.canvas_table.as_mut() {
                    state.message = Some(message);
                    cx.notify();
                }
                return;
            }
        };
        if next == self.doc.body[0] {
            return;
        }
        self.doc.update(0, next);
        self.widgets.cut_selection = Some((self.doc.revision(), Box::new(selected)));
        let mut state = self.widgets.canvas_table.take().unwrap();
        state.drag = Drag::None;
        state.message = None;
        self.changed(cx);
        self.select_cells(state, w, cx);
    }

    pub(super) fn paste_canvas_cells(
        &mut self,
        text: &str,
        metadata: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.widgets.canvas_table.as_mut() else {
            return;
        };
        let mut block = self.doc.body[0].clone();
        let (start, end) = match paste(&mut block["board"], state, text, metadata) {
            Ok(result) => result,
            Err(message) => {
                state.message = Some(message);
                return;
            }
        };
        let mut selected = Selection::new(state.index, start);
        selected.head = end;
        if block != self.doc.body[0] {
            self.doc.update(0, block);
            self.changed(cx);
        }
        self.select_cells(selected, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor_doc::Doc;
    use core::prelude::v1::test;

    fn sheet() -> Value {
        json!({"elements":[
            {"type":"table","name":"Работы","rows":6,"cols":4,
             "cells":{"A1":2,"B1":"=A1+$A$1","C1":"=B1+1","D1":"=C1+1",
                      "A2":"skip","A3":"7","B3":"=A3+$A$1","C3":"=B3+1"}},
            {"type":"table","name":"Итого","cells":{"A1":"='Работы'::D1+3"}}
        ]})
    }

    fn from_clip(
        board: &mut Value,
        target: &Selection,
        item: &ClipboardItem,
    ) -> Result<(Cell, Cell), &'static str> {
        paste(
            board,
            target,
            &plain_text(item).unwrap(),
            item.metadata().map(String::as_str),
        )
    }

    #[test]
    fn copying_an_empty_cell_clears_the_rectangle_including_legacy_aliases() {
        let mut board = sheet();
        board["elements"][0]["cells"]["$a$1"] = "old".into();
        board["elements"][0]["cells"]["a1"] = "another".into();
        let item = copy(&board, &Selection::new(0, Cell(5, 0)), false).unwrap();
        assert_eq!(plain_text(&item).as_deref(), Some(""));
        let mut target = Selection::new(0, Cell(0, 0));
        target.head = Cell(0, 1);
        from_clip(&mut board, &target, &item).unwrap();
        let table = &board["elements"][0];
        assert!(stored_cell(table, 0, 0).is_none());
        assert!(stored_cell(table, 0, 1).is_none());
        assert_eq!(table["cells"]["A2"], "skip");
    }

    #[test]
    fn disjoint_rows_export_computed_values_and_rebase_each_source_row() {
        let mut board = sheet();
        let mut rows = Selection::new(0, Cell(2, 0));
        rows.select_axis(Rows, Grid::of(&board["elements"][0]).unwrap());
        rows.extra.insert(0);
        let item = copy(&board, &rows, false).unwrap();
        assert_eq!(item.text().unwrap(), "2\t4\t5\t6\n7\t9\t10\t");
        let before = board.clone();
        assert_eq!(from_clip(&mut board, &rows, &item), Err(SEPARATED));
        assert_eq!(board, before);
        let target = Selection::new(0, Cell(3, 0));
        assert_eq!(
            from_clip(&mut board, &target, &item),
            Ok((Cell(3, 0), Cell(4, 3)))
        );
        let cells = &board["elements"][0]["cells"];
        assert_eq!(cells["B4"], "=A4+$A$1");
        assert_eq!(cells["B5"], "=A5+$A$1");
        assert_eq!(cells["C5"], "=B5+1");
        assert_eq!(cells["A2"], "skip");
        let peer = copy(&board, &Selection::new(1, Cell(0, 0)), false).unwrap();
        assert_eq!(peer.text().unwrap(), "9");
    }

    #[test]
    fn disjoint_columns_keep_true_source_offsets_and_allow_adjacent_targets() {
        let mut board = sheet();
        let mut cols = Selection::new(0, Cell(0, 3));
        cols.select_axis(Cols, Grid::of(&board["elements"][0]).unwrap());
        cols.extra.insert(1);
        let item = copy(&board, &cols, false).unwrap();
        assert!(item.text().unwrap().starts_with("4\t6\n"));
        assert_eq!(paste(&mut board, &cols, "x", None), Err(SEPARATED));
        cols.extra.insert(2);
        assert_eq!(
            from_clip(&mut board, &cols, &item),
            Ok((Cell(0, 1), Cell(5, 2)))
        );
        assert_eq!(board["elements"][0]["cells"]["C1"], "=B1+1");
        assert_eq!(board["elements"][0]["cells"]["D1"], "=C1+1");
        assert!(board["elements"][0]["cells"]["C3"].is_null());
    }

    #[test]
    fn one_cell_copy_rebases_every_destination_but_external_text_is_literal() {
        let mut board = sheet();
        let item = copy(&board, &Selection::new(0, Cell(0, 1)), false).unwrap();
        let mut target = Selection::new(0, Cell(2, 2));
        target.head = Cell(1, 1);
        assert_eq!(
            from_clip(&mut board, &target, &item),
            Ok((Cell(1, 1), Cell(2, 2)))
        );
        let cells = &board["elements"][0]["cells"];
        assert_eq!(cells["B2"], "=A2+$A$1");
        assert_eq!(cells["C2"], "=B2+$A$1");
        assert_eq!(cells["B3"], "=A3+$A$1");
        assert_eq!(cells["C3"], "=B3+$A$1");
        paste(&mut board, &target, "=A1", None).unwrap();
        for address in ["B2", "C2", "B3", "C3"] {
            assert_eq!(board["elements"][0]["cells"][address], "=A1");
        }
    }

    #[test]
    fn cut_requires_this_write_and_both_channels_before_clearing_anything() {
        let block = json!({"type":"drawing","board":sheet()});
        let selected = Selection::new(0, Cell(0, 1));
        let cut = copy(&block["board"], &selected, true).unwrap();
        let previous_cut = copy(&block["board"], &selected, true).unwrap();
        let plain_only = ClipboardItem::new_string("4".into());
        let damaged = ClipboardItem::new_string_with_metadata(
            "wrong".into(),
            cut.metadata().unwrap().clone(),
        );
        for read in [None, Some(&previous_cut), Some(&plain_only), Some(&damaged)] {
            assert_eq!(cleared_cut(&block, &selected, &cut, read), Err(UNCONFIRMED));
        }
        assert_eq!(block["board"]["elements"][0]["cells"]["B1"], "=A1+$A$1");
    }

    #[test]
    fn confirmed_cut_keeps_disjoint_crlf_and_formulas_even_after_windows_text_normalization() {
        let mut block = json!({"type":"drawing","board":sheet()});
        block["board"]["elements"][0]["cells"]["C1"] = "a\r\nb\tc".into();
        let mut selected = Selection::new(0, Cell(2, 0));
        selected.select_axis(Rows, Grid::of(&block["board"]["elements"][0]).unwrap());
        selected.extra.insert(0);
        let cut = copy(&block["board"], &selected, true).unwrap();
        let windows = ClipboardItem::new_string_with_metadata(
            cut.text().unwrap().replace("\r\n", "\n"),
            cut.metadata().unwrap().clone(),
        );
        for read in [&cut, &windows] {
            let mut next = cleared_cut(&block, &selected, &cut, Some(read)).unwrap();
            let cells = &next["board"]["elements"][0]["cells"];
            assert!(cells["C1"].is_null());
            assert!(cells["B3"].is_null());
            assert_eq!(cells["A2"], "skip");
            from_clip(&mut next["board"], &Selection::new(0, Cell(3, 0)), read).unwrap();
            let pasted = &next["board"]["elements"][0]["cells"];
            assert_eq!(pasted["C4"], "a\r\nb\tc");
            assert_eq!(pasted["B5"], "=A3+$A$1");
        }
    }

    #[test]
    fn cut_moves_one_formula_without_repeating_or_rebasing_and_undo_restores_both_steps() {
        let original = json!({"type":"drawing","board":sheet()});
        let mut block = original.clone();
        let mut doc = Doc::new(vec![original.clone()]);
        let source = Selection::new(0, Cell(0, 1));
        let item = copy(&block["board"], &source, true).unwrap();
        block = cleared_cut(&block, &source, &item, Some(&item)).unwrap();
        assert!(block["board"]["elements"][0]["cells"]["B1"].is_null());
        doc.update(0, block.clone());
        let mut target = Selection::new(0, Cell(1, 1));
        target.head = Cell(2, 2);
        assert_eq!(
            from_clip(&mut block["board"], &target, &item),
            Ok((Cell(1, 1), Cell(1, 1)))
        );
        let cells = &block["board"]["elements"][0]["cells"];
        assert_eq!(cells["B2"], "=A1+$A$1");
        assert!(cells["C2"].is_null());
        assert_eq!(cells["B3"], "=A3+$A$1");
        doc.update(0, block);
        doc.undo(false);
        assert!(doc.body[0]["board"]["elements"][0]["cells"]["B2"].is_null());
        doc.undo(false);
        assert_eq!(doc.body[0], original);
    }

    #[test]
    fn quoted_tsv_preserves_embedded_crlf_tabs_and_quotes_in_both_channels() {
        let mut board = sheet();
        let first = Cell(0, 0);
        let mut range = Selection::new(0, first);
        let tsv = "\"one\r\ntwo\t\"\"three\"\"\"\t2\r\n4\t5\r\n";
        let (_, end) = paste(&mut board, &range, tsv, None).unwrap();
        assert_eq!(end, Cell(1, 1));
        assert_eq!(board["elements"][0]["cells"]["A1"], "one\r\ntwo\t\"three\"");
        range.head = end;
        let item = copy(&board, &range, false).unwrap();
        assert_eq!(
            item.text().unwrap(),
            "\"one\r\ntwo\t\"\"three\"\"\"\t2\n4\t5"
        );
        from_clip(&mut board, &Selection::new(0, Cell(5, 3)), &item).unwrap();
        let table = &board["elements"][0];
        assert_eq!(table["rows"], 7);
        assert_eq!(table["cols"], 5);
        assert_eq!(table["cells"]["D6"], table["cells"]["A1"]);
        assert_eq!(table["cells"]["E7"], "5");
    }

    #[test]
    fn invalid_metadata_uses_plain_text_and_out_of_bounds_paste_is_atomic() {
        let mut board = sheet();
        let at = Selection::new(0, Cell(0, 0));
        for (rows, cols) in [
            (vec![MAX_ROWS], vec![0]),
            (vec![0], vec![0, 0]),
            (vec![], vec![]),
        ] {
            let metadata = format!(
                "{FORMAT}{}",
                json!({
                    "rowIndices":rows,"colIndices":cols,"raw":[["=B1"]],"cut":false
                })
            );
            paste(&mut board, &at, "plain", Some(&metadata)).unwrap();
            assert_eq!(board["elements"][0]["cells"]["A1"], "plain");
        }
        board["elements"][0]["rows"] = MAX_ROWS.into();
        let before = board.clone();
        let edge = Selection::new(0, Cell(MAX_ROWS - 1, 0));
        assert_eq!(paste(&mut board, &edge, "x\ny", None), Err(OUTSIDE));
        assert_eq!(board, before);
        board["elements"][0]["locked"] = true.into();
        assert_eq!(paste(&mut board, &at, "x", None), Err(INVALID));
        assert!(copy(&board, &at, true).is_err());
    }
}
