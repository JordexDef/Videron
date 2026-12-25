use super::{Cell, MAX_COLS, MAX_ROWS, Preview, Series, extend, parse_all, preview, series};
use serde_json::{Value, json};

#[test]
fn drag_series_non_lossy_decimal_leap_dates_and_month_ends() {
    for (one, two, three) in [
        ("0,1", "0,2", "0,3"),
        ("01", "03", "05"),
        ("2024-02-27", "2024-02-28", "2024-02-29"),
        ("31.01.2024", "29.02.2024", "31.03.2024"),
        ("31.12.2025", "01.01.2026", "02.01.2026"),
    ] {
        let f = series(&[one.into(), two.into()]).unwrap();
        assert_eq!(f(2).unwrap(), three);
    }
}

fn infer(values: &[&str]) -> Option<Series> {
    series(&values.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

#[test]
fn calendar_vocabulary_case_abbreviation_and_wrap_in_both_directions() {
    for (input, prev, next) in [
        (&["Сб", "Вс"][..], "Пт", "Пн"),
        (&["Январь", "Март"], "Ноябрь", "Май"),
        (&["Fri.", "Sat."], "Thu.", "Sun."),
        (&["DECEMBER"], "NOVEMBER", "JANUARY"),
        (&["февр.", "март"], "янв", "апр."),
        (&["ПОНЕДЕЛЬНИК", "ВОСКРЕСЕНЬЕ"], "ВТОРНИК", "СУББОТА"),
        (&["1/2/2024"], "31/1/2024", "2/2/2024"),
        (&["12/31/2024"], "12/30/2024", "01/01/2025"),
        (
            &["2021-02-28", "2022-02-28", "2023-02-28"],
            "2020-02-29",
            "2024-02-29",
        ),
        (&["2023-01-30", "2023-02-28"], "2022-12-30", "2023-03-30"),
    ] {
        let f = infer(input).unwrap();
        assert_eq!(f(-1).unwrap(), prev, "{input:?}");
        assert_eq!(f(input.len() as i32).unwrap(), next, "{input:?}");
    }
}

#[test]
fn exact_decimal_step_and_padding_also_for_large_numbered_labels() {
    for (input, next) in [
        (&["-0.2", "-0.1"][..], "0.0"),
        (&["1,50", "1,75"], "2,00"),
        (&["2", "2.25"], "2.5"),
        (
            &["90071992547409921", "90071992547409922"],
            "90071992547409923",
        ),
        (&["+001", "+003"], "+005"),
        (&["1 000", "2 000"], "3 000"),
        (&["2e2", "3e2"], "400"),
        (&["Этап 007", "Этап 009"], "Этап 011"),
        (&["Q1"], "Q2"),
        (
            &["ID 9999999999999999999999999999999999999999"],
            "ID 10000000000000000000000000000000000000000",
        ),
    ] {
        assert_eq!(
            infer(input).unwrap()(input.len() as i32).unwrap(),
            next,
            "{input:?}"
        );
    }
    assert_eq!(
        infer(&["Этап 007", "Этап 009"]).unwrap()(-1).unwrap(),
        "Этап 005"
    );
}

#[test]
fn unmatched_or_quoted_series_fall_back_to_literal_cycles() {
    for values in [
        &["7"][..],
        &[" 7"],
        &["'01", "'02"],
        &["31.02.2024"],
        &["1", "2", "5"],
        &["x1", "z2"],
        &["Сб", "Вс", "Вт"],
        &["2025-01-01", "2025-01-02", "2025-01-05"],
        &["red", "amber", "green"],
        &["1", "0", "0"],
        &["1e9999", "2e9999"],
    ] {
        assert!(infer(values).is_none(), "{values:?}");
    }
}

#[test]
fn geometric_series_require_three_terms_and_preserve_precision_and_sign() {
    for (input, next, then) in [
        (&["2", "4"][..], "6", "8"),
        (&["2", "4", "8"], "16", "32"),
        (
            &["1000000000000001", "2000000000000002", "4000000000000004"],
            "8000000000000008",
            "16000000000000016",
        ),
        (&["8", "4", "2"], "1", "0.5"),
        (&["-4", "2", "-1"], "0.5", "-0.25"),
        (&["9", "3", "1"], "0.333333333333333", "0.111111111111111"),
    ] {
        let f = infer(input).unwrap();
        let k = input.len() as i32;
        assert_eq!(f(k).unwrap(), next, "{input:?}");
        assert_eq!(f(k + 1).unwrap(), then, "{input:?}");
    }
    assert_eq!(infer(&["2", "4", "8"]).unwrap()(-1).unwrap(), "1");
}

fn sheet(cells: Value) -> Value {
    json!({"board":{"elements":[{"type":"table","name":"Sheet","id":"s","rows":500,"cols":8,"cells":cells}]}})
}

#[test]
fn very_large_and_tiny_ratios_preview_exactly_what_is_saved() {
    let mut block = sheet(json!({"A1":"10","A2":"100","A3":"1000",
        "B1":"0.1","B2":"0.01","B3":"0.001","C1":"2","C2":"-20","C3":"200"}));
    let (a, b, to) = (Cell(0, 0), Cell(2, 2), Cell(499, 2));
    let cache = Preview::default();
    let expected = Some(("-2e499".to_owned(), "-20".to_owned()));
    for _ in 0..64 {
        assert_eq!(cache.at(&block, 0, a, b, to), expected);
    }
    extend(&mut block, 0, a, b, to, false).unwrap();
    let cells = &block["board"]["elements"][0]["cells"];
    assert_eq!(cells["A500"], "1e500");
    assert_eq!(cells["B500"], "1e-500");
    assert_eq!(cells["C500"], "-2e499");
}

#[test]
fn ctrl_repeats_raw_formats_but_freezes_formula_outputs_and_clears_blank_cells() {
    let block = sheet(
        json!({"A3":"001","A4":"002","B3":"2024-01-01","B4":"2024-01-02",
        "C3":"=A3*5","C4":"=A4*5","D3":"=\"007\"","D4":"=\"=2+3\"",
        "E4":"'=literal","E1":"clear","E5":"clear"}),
    );
    for (to, r) in [(Cell(0, 0), 0), (Cell(5, 4), 4)] {
        let mut copy = block.clone();
        extend(&mut copy, 0, Cell(2, 0), Cell(3, 4), to, true).unwrap();
        let elements = &copy["board"]["elements"];
        let cells = &elements[0]["cells"];
        assert_eq!(cells[Cell(r, 0).label()], "001");
        assert_eq!(cells[Cell(r, 1).label()], "2024-01-01");
        assert_eq!(cells[Cell(r, 2).label()], "5");
        assert!(cells[Cell(r, 4).label()].is_null());
        let parsed = parse_all(elements.as_array().unwrap());
        let table = parsed[0].as_ref().unwrap();
        assert_eq!(table.cell(r, 3).text, "007");
        assert_eq!(table.cell(r + 1, 3).text, "=2+3");
        assert_eq!(table.cell(r + 1, 4).text, "=literal");
    }
}

#[test]
fn independent_lanes_across_and_upwards_preserve_aliases_and_reject_invalid_targets() {
    let mut block = sheet(
        json!({"$A$5":"10","a6":"12","a4":"old","B5":"2024-03-31","B6":"2024-04-30",
        "C5":"=A5+$A$1+'Other'::$D5","C6":"=A6+$A$1+'Other'::$D6"}),
    );
    let (a, b) = (Cell(4, 0), Cell(5, 2));
    extend(&mut block, 0, a, b, Cell(2, 0), false).unwrap();
    let cells = &block["board"]["elements"][0]["cells"];
    assert_eq!(cells["A3"], "6");
    assert_eq!(cells["a4"], "8");
    assert!(cells["A4"].is_null());
    assert_eq!(cells["B4"], "2024-02-29");
    assert_eq!(cells["C3"], "=A3+$A$1+'Other'::$D3");
    let mut horizontal = sheet(json!({"D1":"Сб","E1":"Вс","D2":"Этап 007","E2":"Этап 009"}));
    let (a, b) = (Cell(0, 3), Cell(1, 4));
    let preview = Preview::default();
    assert_eq!(
        preview.at(&horizontal, 0, a, b, Cell(0, 2)),
        Some(("Этап 005".into(), "Этап 009".into()))
    );
    assert_eq!(
        preview.at(&horizontal, 0, a, b, Cell(2, 3)),
        Some(("Вс".into(), "Вс".into()))
    );
    extend(&mut horizontal, 0, a, b, Cell(0, 2), false).unwrap();
    assert_eq!(horizontal["board"]["elements"][0]["cells"]["C1"], "Пт");
    assert_eq!(
        horizontal["board"]["elements"][0]["cells"]["C2"],
        "Этап 005"
    );
    assert!(extend(&mut horizontal, 0, a, b, Cell(500, 3), false).is_none());
    horizontal["board"]["elements"][0]["locked"] = true.into();
    assert!(extend(&mut horizontal, 0, a, b, Cell(0, 1), false).is_none());
}

#[test]
fn preview_hides_storage_quotes_and_initializes_each_axis_once() {
    let block = sheet(json!({"A1":"=\"007\"","A2":"=\"=2+3\"","B1":"'=literal"}));
    let p = Preview::default();
    let (a, b) = (Cell(0, 0), Cell(1, 0));
    assert_eq!(p.at(&block, 0, a, b, Cell(2, 0)).unwrap().1, "007");
    assert_eq!(p.at(&block, 0, a, b, Cell(3, 0)).unwrap().1, "=2+3");
    assert!(p.rows.get().is_some());
    assert!(p.cols.get().is_none());
    assert_eq!(
        preview(&block, 0, Cell(0, 1), Cell(0, 1), Cell(0, 2)),
        Some(("=literal".into(), "=literal".into()))
    );
}

#[test]
fn full_size_sheet_fills_26000_cells_and_rejects_oversized_copies_atomically() {
    let mut block = sheet(json!({}));
    let t = &mut block["board"]["elements"][0];
    t["cols"] = MAX_COLS.into();
    for col in 0..MAX_COLS {
        t["cells"][Cell(0, col).label()] = "1".into();
        t["cells"][Cell(1, col).label()] = "2".into();
    }
    let a = Cell(0, 0);
    let b = Cell(1, MAX_COLS - 1);
    let to = Cell(MAX_ROWS - 1, MAX_COLS - 1);
    assert_eq!(extend(&mut block, 0, a, b, to, false), Some((a, to)));
    let cells = &block["board"]["elements"][0]["cells"];
    assert_eq!(cells.as_object().unwrap().len(), 26_000);
    assert_eq!(cells["AZ500"], "500");
    let mut block = sheet(json!({"A1":"ok","B1":"x".repeat(32768)}));
    let old = block.clone();
    assert!(extend(&mut block, 0, a, Cell(0, 1), Cell(MAX_ROWS - 1, 1), true).is_none());
    assert_eq!(old, block);
}

#[test]
fn preview_follows_only_pending_dependencies_including_a_back_reference_from_a_peer() {
    let mut block = sheet(
        json!({"A1":"1","A2":"2","B1":"=A1+'Report'::$A$1","B2":"=A2+'Report'::$A$1",
        "C1":"=SUM(A$1:A1)","C2":"=SUM(A$1:A2)"}),
    );
    block["board"]["elements"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "type":"table","name":"Report","id":"p","rows":5,"cols":1,
            "cells":{"A1":"=SUM('Sheet'::A1:A5)"}
        }));
    for (col, expected, copy) in [(1, "20", "4"), (2, "15", "1")] {
        let p = Preview::default();
        let (a, b, to) = (Cell(0, 0), Cell(1, col), Cell(4, col));
        let got = p.at(&block, 0, a, b, to).unwrap();
        assert_eq!((&*got.0, &*got.1), (expected, copy));
        let axis = p.rows.get().unwrap().as_ref().unwrap();
        assert_eq!(axis.dependencies.borrow().len(), 1);
        assert!(axis.dependencies.borrow().contains_key(&0));
        for (frozen, text) in [(false, expected), (true, copy)] {
            let mut saved = block.clone();
            extend(&mut saved, 0, a, b, to, frozen).unwrap();
            let tables = parse_all(saved["board"]["elements"].as_array().unwrap());
            assert_eq!(tables[0].as_ref().unwrap().cell(4, col).text, text);
        }
    }
}

#[test]
fn horizontal_preview_uses_pending_blanks_and_reverse_steps() {
    let mut block = sheet(json!({"D1":"2","E1":"4","F1":"6","D2":"=D1+E2","F2":"—","B2":"50"}));
    let (a, b, to) = (Cell(0, 3), Cell(1, 5), Cell(1, 0));
    assert_eq!(
        preview(&block, 0, a, b, to),
        Some(("-4".into(), "2".into()))
    );
    assert_eq!(block["board"]["elements"][0]["cells"]["B2"], "50");
    extend(&mut block, 0, a, b, to, false).unwrap();
    let cells = &block["board"]["elements"][0]["cells"];
    assert_eq!(cells["A2"], "=A1+B2");
    assert!(cells["B2"].is_null());
    let tables = parse_all(block["board"]["elements"].as_array().unwrap());
    assert_eq!(tables[0].as_ref().unwrap().cell(1, 0).text, "-4");
}

#[test]
fn fill_expands_the_same_rotated_sheet_used_to_evaluate_preview() {
    let mut block = json!({"board":{"elements":[{
        "type":"table","name":"Итог","rows":2,"cols":2,"w":300,"h":131,"angle":20,
        "cells":{"A1":"1","A2":"2","B1":"=A1+1","B2":"=A2+1"}
    }]}});
    let a = Cell(0, 0);
    let b = Cell(1, 1);
    let last = Cell(4, 1);
    let pred = preview(&block, 0, a, b, last).unwrap();
    assert_eq!(pred.0, "6");
    assert_eq!(pred.1, "2");
    assert_eq!(extend(&mut block, 0, a, b, last, false), Some((a, last)));
    let sheet = &block["board"]["elements"][0];
    assert_eq!(sheet["cells"]["B5"], "=A5+1");
    assert_eq!(sheet["rows"], 5);
    assert_eq!(sheet["cols"], 2);
    assert_eq!(sheet["h"].as_f64(), Some(242.));
    assert_eq!(
        extend(&mut block, 0, a, Cell(0, 1), Cell(0, 5), true),
        Some((a, Cell(0, 5)))
    );
    let sheet = &block["board"]["elements"][0];
    assert_eq!(sheet["cols"], 6);
    assert_eq!(sheet["cells"]["F1"], "2");
}
