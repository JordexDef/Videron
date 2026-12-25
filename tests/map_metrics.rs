//! Renderer-independent parity checks for map-metric-source.js.
use serde_json::{Value, json};
use videron_map::map_metrics::{
    Binding, Metric, address, cell, has_tables, numeric_tables, parse_range, read, source,
    suggested, table_headers, tables,
};

fn table(id: &str, name: &str, cells: Value) -> Value {
    json!({"type":"table","id":id,"name":name,"rows":5,"cols":4,"cells":cells})
}

fn block(id: &str, sheet: Value) -> Value {
    json!({"type":"drawing","mapMetricSource":id,"board":{"elements":[sheet]}})
}

fn canvas(sheet: Value) -> Value {
    json!({"id":"source","type":"canvas","board":{"elements":[sheet]}})
}

fn binding(range: &str) -> Binding {
    Binding {
        source_id: "source".into(),
        table_id: "t".into(),
        range: range.into(),
        ..Default::default()
    }
}

fn resolve(note: &Value, link: &Binding, area: bool) -> Option<Metric> {
    let entries = tables(note);
    let numbers = numeric_tables(note);
    let index = source(&entries, link);
    assert_eq!(index, source(&numbers, link));
    let i = index?;
    let value = read(link, area, &entries[i]);
    assert_eq!(value, read(link, area, &numbers[i]));
    value
}

#[test]
fn series_preserves_zero_gaps_and_numeric_precision_without_serializing_values() {
    let source = canvas(table(
        "t",
        "Series",
        json!({"A1":"0","A3":"=A1+4","A4":"=1/0","A5":"text","B1":"1,25","C1":"=1/3","D1":"'10"}),
    ));
    let before = source.clone();
    let link = binding("A5:A1");
    assert_eq!(
        resolve(&source, &link, false),
        Some(Metric::Series(vec![Some(0.), None, Some(4.), None, None]))
    );
    assert_eq!(
        resolve(&source, &binding("B1:D1"), false),
        Some(Metric::Series(vec![Some(1.25), Some(1. / 3.), None]))
    );
    assert!(resolve(&source, &binding("A4:A5"), false).is_none());
    assert_eq!(
        serde_json::to_value(link).unwrap(),
        json!({"sourceId":"source","tableId":"t","range":"A5:A1"})
    );
    assert_eq!(source, before);
    let entries = tables(&source);
    assert_eq!(cell(&entries[0], 0, 1), "1,25");
    assert_eq!(cell(&entries[0], 1, 1), "");
    assert!(cell(&entries[0], 3, 0).starts_with('#'));
}

#[test]
fn progress_follows_the_original_block_after_reordering_and_peer_formula_edits() {
    let mut source = json!({"id":"source","body":[
        block("sheet",table("t","Total",json!({"B2":"=SUM('Input'::A1:A2)*2"}))),
        block("other",table("t","Input",json!({"A1":"6","A2":"8"})))
    ]});
    let mut link = Binding {
        block_id: Some("sheet".into()),
        goal: Some(50.),
        ..binding("B2")
    };
    let expected = |value, ratio| {
        Some(Metric::Progress {
            value,
            goal: 50.,
            ratio,
        })
    };
    assert_eq!(resolve(&source, &link, true), expected(28., 0.56));
    source["body"].as_array_mut().unwrap().reverse();
    source["title"] = "Changed".into();
    source["body"][0]["board"]["elements"][0]["cells"]["A2"] = "40".into();
    assert_eq!(resolve(&source, &link, true), expected(92., 1.));
    source["body"][0]["board"]["elements"][0]["cells"]["A2"] = "-10".into();
    assert_eq!(resolve(&source, &link, true), expected(-8., 0.));
    for goal in [
        None,
        Some(0.),
        Some(-1.),
        Some(f64::INFINITY),
        Some(f64::NAN),
    ] {
        link.goal = goal;
        assert!(resolve(&source, &link, true).is_none());
    }
    link.goal = Some(50.);
    source["body"].as_array_mut().unwrap().remove(0);
    assert!(resolve(&source, &link, true).is_none());
}

#[test]
fn ambiguous_ids_never_silently_change_source_and_body_indices_include_non_drawings() {
    let mut source = json!({"id":"source","body":[
        {"type":"paragraph","runs":[]},
        block("copy",table("t","Total",json!({"A1":"99"}))),
        block("sheet",table("t","Total",json!({"A1":"25"})))
    ]});
    let link = Binding {
        block_id: Some("sheet".into()),
        ..binding("A1")
    };
    assert!(resolve(&source, &binding("A1"), false).is_none());
    assert_eq!(
        resolve(&source, &link, false),
        Some(Metric::Series(vec![Some(25.)]))
    );
    assert_eq!(tables(&source)[1].block, Some(2));
    source["body"][1]["mapMetricSource"] = "sheet".into();
    assert!(resolve(&source, &link, false).is_none());
    source["body"][1]["mapMetricSource"] = "copy".into();
    source["body"].as_array_mut().unwrap().pop();
    assert!(resolve(&source, &link, false).is_none());
    assert_eq!(
        resolve(&source, &binding("A1"), false),
        Some(Metric::Series(vec![Some(99.)]))
    );
}

#[test]
fn duplicate_names_are_scoped_to_one_board_and_the_first_table_with_an_id_wins() {
    let mut source = canvas(table("t", "Total", json!({"A1":"10"})));
    let board = source["board"]["elements"].as_array_mut().unwrap();
    board.push(table("t", "Ignored", json!({"A1":"100"})));
    board.push(table("b", "Total", json!({"A1":"='Total'::A1+3"})));
    board.push(table("c", "Other", json!({"A1":"='Total 2'::A1*2"})));
    let entries = tables(&source);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[1].table.name, "Total 2");
    assert_eq!(entries[2].table.cell(0, 0).number, Some(26.));
    let metadata = table_headers(&source);
    assert_eq!(entries.len(), metadata.len());
    for (entry, header) in entries.iter().zip(metadata) {
        assert_eq!(entry.table_id, header.table_id);
        assert_eq!(entry.table.name, header.table.name);
        assert_eq!(entry.table.rows, header.table.rows);
        assert_eq!(entry.table.cols, header.table.cols);
        assert!(cell(&header, 0, 0).is_empty());
    }
    assert_eq!(source["board"]["elements"][2]["name"], "Total");
    assert!(
        resolve(
            &source,
            &Binding {
                block_id: Some("x".into()),
                ..binding("A1")
            },
            false
        )
        .is_none()
    );
}

#[test]
fn stale_plaintext_in_a_protected_source_is_never_projected() {
    let original =
        json!({"id":"source","body":[block("sheet",table("t","Total",json!({"A1":"99"})))]});
    assert!(has_tables(&original));
    for path in ["", "/body/0", "/body/0/board", "/body/0/board/elements/0"] {
        let mut v = original.clone();
        v.pointer_mut(path).unwrap()["sealed"] = "do not read".into();
        assert!(!has_tables(&v));
        assert!(tables(&v).is_empty());
    }
    let mut v = original;
    v["body"][0]["type"] = "credentials".into();
    assert!(!has_tables(&v));
    assert!(tables(&v).is_empty());
}

#[test]
fn ranges_are_normalized_and_checked_against_dimensions() {
    let mut note = canvas(table("t", "T", json!({})));
    let entries = tables(&note);
    let t = &entries[0].table;
    assert_eq!(parse_range(" $C$2: a2 ", t, false).unwrap().text, "A2:C2");
    assert_eq!(parse_range("D5:D5", t, false).unwrap().text, "D5");
    assert!(parse_range("B1:B1", t, true).is_none());
    assert!(parse_range("B1:B2", t, true).is_none());
    assert!(parse_range("D5", t, true).is_some());
    for r in [
        "A1:A6", "B2:A1", "A1:", ":A1", "A1:A1:A1", "A0", "E1", "AB0", "A+1", "a$001", "",
    ] {
        assert!(parse_range(r, t, false).is_none(), "{r}");
    }
    note["board"]["elements"][0]["rows"] = 500.into();
    note["board"]["elements"][0]["cols"] = 52.into();
    let entries = tables(&note);
    assert_eq!(address(499, 51), "AZ500");
    assert!(address(500, 51).is_empty());
    assert!(address(499, 52).is_empty());
    assert_eq!(
        parse_range("az500:AZ1", &entries[0].table, false)
            .unwrap()
            .text,
        "AZ1:AZ500"
    );
}

#[test]
fn suggested_ranges_skip_headers_and_prefer_vertical_on_ties() {
    let mut sheet = table(
        "t",
        "Series",
        json!({"A1":"1","A2":"2","A3":"3","B1":"4","B2":"=0","B5":"6","D2":"8"}),
    );
    sheet["headerRows"] = json!([0]);
    sheet["headerCols"] = json!([0]);
    let e = tables(&canvas(sheet.clone()));
    assert_eq!(suggested(&e[0], true), "B2");
    assert_eq!(suggested(&e[0], false), "B2:B5");
    sheet["cells"]["C2"] = "5".into();
    let e = tables(&canvas(sheet));
    assert_eq!(suggested(&e[0], false), "B2:D2");
    let e = tables(&canvas(table("t", "T", json!({"A1":"=1/0"}))));
    assert_eq!(suggested(&e[0], true), "A1");
    assert_eq!(suggested(&e[0], false), "A1:A5");
}
