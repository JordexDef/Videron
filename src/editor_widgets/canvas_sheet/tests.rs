use super::{
    Cell, Grid, Selection,
    fill_series::extend,
    operations::{Action, Axis::*, apply, copy_formula},
};
use crate::editor_doc::Doc;
use serde_json::{Value, json};

fn document() -> Value {
    json!({"type":"drawing","presentation":"drawing","board":{"elements":[
        {"type":"rect","id":"X"},
        {"type":"table","name":"Работы","id":"r","rows":5,"cols":4,"headerRows":[1,4],
            "cells":{"A1":"12","B1":"8","C1":"=SUM(A1,B1)","B2":"2","A3":"hello","A5":"17","D4":"=SUM($A$2:A5)"}},
        {"type":"table","name":"Итого","cells":{"A1":"=SUM('Работы'::A1:A5)","B1":"=A1+A3"}},
        {"type":"chart","tableId":"r","range":"A1:C5"}
    ]}})
}
#[test]
fn shift_peer_formulas_headers_and_chart_as_one_edit() {
    let original = document();
    let mut next = original.clone();
    let mut doc = Doc::new(vec![original.clone()]);
    let s = Selection::new(1, Cell(1, 0));
    assert_eq!(
        apply(&mut next, &s, Action::Insert(Rows, 1, 2)),
        Some(Cell(1, 0))
    );
    let elements = &next["board"]["elements"];
    assert_eq!(elements[0], original["board"]["elements"][0]);
    assert_eq!(elements[1]["headerRows"], json!([3, 6]));
    assert_eq!(elements[1]["rows"], 7);
    assert_eq!(elements[1]["cells"]["D6"], "=SUM($A$4:A7)");
    assert_eq!(elements[1]["cells"]["B4"], "2");
    assert_eq!(elements[2]["cells"]["A1"], "=SUM('Работы'::A1:A7)");
    assert_eq!(elements[2]["cells"]["B1"], "=A1+A3");
    assert_eq!(elements[3]["range"], "A1:C7");
    doc.update(0, next.clone());
    doc.undo(false);
    assert_eq!(doc.body[0], original);
    doc.undo(true);
    assert_eq!(doc.body[0], next);
}
#[test]
fn disjoint_rows_delete_clip_reference_ranges_and_keep_untouched_columns() {
    let mut b = document();
    let g = Grid::of(&b["board"]["elements"][1]).unwrap();
    let mut s = Selection::new(1, Cell(1, 0));
    s.select_axis(Rows, g);
    s.extra.insert(4);
    apply(&mut b, &s, Action::Delete(Rows)).unwrap();
    let elements = &b["board"]["elements"];
    assert_eq!(elements[1]["rows"], 3);
    assert_eq!(elements[1]["headerRows"], json!([]));
    assert_eq!(elements[1]["cells"]["A2"], "hello");
    assert_eq!(elements[1]["cells"]["D3"], "=SUM($A$2:A3)");
    assert_eq!(elements[2]["cells"]["A1"], "=SUM('Работы'::A1:A3)");
    assert_eq!(elements[3]["range"], "A1:C3");
}
#[test]
fn visible_axes_and_headers_hit_matching_cell_and_clear_only_selection() {
    let mut b = document();
    let mut s = Selection::new(1, Cell(0, 1));
    s.head = Cell(1, 2);
    apply(&mut b, &s, Action::Header(Cols)).unwrap();
    for key in ["showName", "showRowNumbers", "showColumnLetters"] {
        apply(&mut b, &s, Action::Toggle(key)).unwrap();
    }
    apply(&mut b, &s, Action::Clear).unwrap();
    let t = &b["board"]["elements"][1];
    let g = Grid::of(t).unwrap();
    assert_eq!((g.x, g.y), (0., 0.));
    assert_eq!(g.cell(videron_map::p(g.dx + 2., g.dy + 2.)), Cell(1, 1));
    assert_eq!(t["headerCols"], json!([1, 2]));
    assert_eq!(t["cells"]["A1"], "12");
    assert!(t["cells"]["B1"].is_null());
    assert!(t["cells"]["C1"].is_null());
    assert!(t["cells"]["B2"].is_null());
}
#[test]
fn drag_down_up_and_across_with_ctrl_copy_and_relative_references() {
    let mut b = document();
    assert_eq!(
        super::fill_series::preview(&b, 1, Cell(0, 0), Cell(0, 1), Cell(0, 3)),
        Some(("0".into(), "8".into()))
    );
    extend(&mut b, 1, Cell(0, 0), Cell(0, 1), Cell(0, 3), false).unwrap();
    assert_eq!(b["board"]["elements"][1]["cells"]["D1"], "0");
    extend(&mut b, 1, Cell(0, 0), Cell(0, 1), Cell(0, 3), true).unwrap();
    assert_eq!(b["board"]["elements"][1]["cells"]["C1"], "12");
    assert_eq!(b["board"]["elements"][1]["cells"]["D1"], "8");
    extend(&mut b, 1, Cell(0, 1), Cell(1, 1), Cell(3, 1), false).unwrap();
    assert_eq!(b["board"]["elements"][1]["cells"]["B4"], "-10");
    extend(&mut b, 1, Cell(2, 1), Cell(3, 1), Cell(0, 1), false).unwrap();
    assert_eq!(b["board"]["elements"][1]["cells"]["B1"], "8");
    assert_eq!(
        copy_formula("=A1+$B$2+'Май'::$C3", Cell(0, 0), Cell(2, 1)),
        "=B3+$B$2+'Май'::$C5"
    );
}
#[test]
fn prevent_insert_at_grid_limit_and_locked_mutation() {
    let mut b = document();
    let s = Selection::new(1, Cell(0, 0));
    let before = b.clone();
    assert_eq!(apply(&mut b, &s, Action::Insert(Cols, 0, 49)), None);
    assert_eq!(before, b);
    b["board"]["elements"][1]["locked"] = true.into();
    assert!(apply(&mut b, &s, Action::Clear).is_none());
    assert_eq!(b["board"]["elements"][1]["cells"]["A1"], "12");
}

#[test]
fn structural_edits_keep_qualified_refs_valid_or_replace_the_entire_range() {
    let mut block = json!({"board":{"elements":[
        {"type":"table","name":"  Май ","rows":5,"cols":4},
        {"type":"table","name":"Итого","cells":{
            "A1":"=SUM('Май'::$A1:B2,'Май'::B1,A1)",
            "B1":"=SUM('Май'::A1:'Май'::B2)"
        }}
    ]}});
    let mut s = Selection::new(0, Cell(0, 0));
    apply(&mut block, &s, Action::Insert(Rows, 0, 1)).unwrap();
    let cells = &block["board"]["elements"][1]["cells"];
    assert_eq!(cells["A1"], "=SUM('Май'::$A2:B3,'Май'::B2,A1)");
    assert_eq!(cells["B1"], "=SUM('Май'::A2:'Май'::B3)");
    s.anchor = Cell(1, 0);
    s.head = Cell(2, 0);
    apply(&mut block, &s, Action::Delete(Rows)).unwrap();
    let cells = &block["board"]["elements"][1]["cells"];
    assert_eq!(cells["A1"], "=SUM(#REF!,#REF!,A1)");
    assert_eq!(cells["B1"], "=SUM(#REF!)");
    assert_eq!(
        copy_formula("=SUM('Май'::$A1:B2,'Май'::B3)", Cell(1, 0), Cell(0, 0)),
        "=SUM(#REF!,'Май'::B2)"
    );
}

#[test]
fn formula_input_undo_and_redo_stay_in_one_document_change() {
    let source = document();
    let mut doc = Doc::new(vec![source.clone()]);
    let first = "=SUM('Работы'::A1:B2)";
    let second = "=SUM('Работы'::A1:B2,'Работы'::C1)";
    // The active field observer receives changes for native undo and redo
    // just like ordinary typing, all in the same focus session.
    for text in ["=SUM()", first, second, first, second] {
        let mut next = doc.body[0].clone();
        next["board"]["elements"][2]["cells"]["A1"] = json!(text);
        doc.edit_canvas_value(next, 7);
    }
    let complete = doc.body[0].clone();
    assert_eq!(complete["board"]["elements"][2]["cells"]["A1"], second);
    doc.undo(false);
    assert_eq!(doc.body[0], source);
    doc.undo(true);
    assert_eq!(doc.body[0], complete);
}

#[test]
fn delete_entire_axis_preserves_a_blank_position_and_undo_restores_peer_references() {
    for (rows, cols) in [(1usize, 1usize), (5, 4)] {
        for axis in [Rows, Cols] {
            let last = Cell(rows - 1, cols - 1).label();
            let mut original = document();
            let elements = &mut original["board"]["elements"];
            elements[1] = json!({"id":"r","name":"Работы","type":"table","angle":13,
                "rows":rows,"cols":cols,"w":355,"h":270,"headerRows":[0],"headerCols":[0],
                "cells":{"A1":"12"}});
            elements[1]["cells"][&last] = "end".into();
            elements[2]["cells"]["A1"] = format!("=SUM('Работы'::A1:{last})").into();
            elements[3]["range"] = format!("A1:{last}").into();
            let grid = Grid::of(&elements[1]).unwrap();
            let mut selection = Selection::new(1, grid.last());
            selection.head = Cell(0, 0);
            selection.select_axis(axis, grid);

            let mut cleared = original.clone();
            apply(
                &mut cleared,
                &selection,
                selection.erase_action("backspace"),
            )
            .unwrap();
            let t = &cleared["board"]["elements"][1];
            assert_eq!(t["rows"], rows);
            assert_eq!(t["cols"], cols);
            assert_eq!(t["cells"], json!({}));
            assert_eq!(t["headerRows"], json!([0]));
            assert_eq!(t["headerCols"], json!([0]));
            assert_eq!(
                cleared["board"]["elements"][2],
                original["board"]["elements"][2]
            );
            assert_eq!(
                cleared["board"]["elements"][3],
                original["board"]["elements"][3]
            );

            let mut deleted = original.clone();
            let focus = apply(&mut deleted, &selection, selection.erase_action("delete")).unwrap();
            assert_eq!(focus, Cell(0, 0));
            let elements = &deleted["board"]["elements"];
            let t = &elements[1];
            assert_eq!(t["rows"], if axis == Rows { 1 } else { rows });
            assert_eq!(t["cols"], if axis == Cols { 1 } else { cols });
            assert_eq!(t["cells"], json!({}));
            assert_eq!(
                t[if axis == Rows {
                    "headerRows"
                } else {
                    "headerCols"
                }],
                json!([])
            );
            assert_eq!(
                t[if axis == Rows {
                    "headerCols"
                } else {
                    "headerRows"
                }],
                json!([0])
            );
            assert_eq!(elements[2]["cells"]["A1"], "=SUM(#REF!)");
            assert_eq!(elements[2]["cells"]["B1"], "=A1+A3");
            assert_eq!(elements[3]["range"], "#REF!");

            let mut doc = Doc::new(vec![original.clone()]);
            doc.update(0, deleted.clone());
            doc.undo(false);
            assert_eq!(doc.body[0], original);
            doc.undo(true);
            assert_eq!(doc.body[0], deleted);
            let serialized = serde_json::to_vec(&doc.body).unwrap();
            let reopened = Doc::new(serde_json::from_slice(&serialized).unwrap());
            let sheet = &reopened.body[0]["board"]["elements"][1];
            assert_eq!(axis.length(Grid::of(sheet).unwrap()), 1);
            assert_eq!(sheet["cells"], json!({}));
        }
    }
}

#[test]
fn stale_axis_delete_rejects_indexes_past_the_end_without_touching_cells() {
    let mut block = document();
    let mut selection = Selection::new(1, Cell(0, 0));
    selection.select_axis(Rows, Grid::of(&block["board"]["elements"][1]).unwrap());
    selection.extra.insert(5);
    assert_eq!(apply(&mut block, &selection, Action::Delete(Rows)), None);
    assert_eq!(block, document());
}
