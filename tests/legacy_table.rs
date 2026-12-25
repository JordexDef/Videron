use serde_json::{Value, json};
use videron_map::legacy_table::{column, parse, parse_all};

#[test]
fn old_text_and_canvas_notes_show_the_same_totals_as_the_js_workbook() {
    let source: Value =
        serde_json::from_str(include_str!("../fixtures/journal/Videron.space")).unwrap();
    let notes = &source["space"]["notes"];
    let plan = parse(&notes[0]["body"][3]["board"]["elements"][0]).unwrap();
    assert_eq!(plan.name, "Маршрут");
    assert_eq!((plan.width, plan.height), (384., 168.));
    assert!(plan.show_name && !plan.show_row_numbers && !plan.show_column_letters);
    assert_eq!(plan.cell(0, 0).text, "Участок");
    assert!(plan.cell(0, 1).header);
    assert!(!plan.cell(3, 1).header);
    assert!(plan.cell(3, 1).right);
    assert_eq!(plan.cell(3, 1).text, "18");
    let tables = parse_all(notes[1]["board"]["elements"].as_array().unwrap());
    assert_eq!(tables.iter().flatten().count(), 1);
    let stock = tables[5].as_ref().unwrap();
    assert_eq!(stock.name, "Запасы");
    assert!(stock.show_name && stock.show_row_numbers && stock.show_column_letters);
    assert_eq!(stock.cell(3, 1).text, "10");
}

#[test]
fn sparse_table_keeps_coordinates_empty_headers_and_original_text() {
    let t = parse(&json!({
        "type":"table","name":"  Расходы  ","rows":1000,"cols":1100,
        "showName":false,"headerCols":[0,0,-1],"headerRows":[1,1,700],
        "cells":{"$az$500":1.5,"AA2":"Март","A1":"'003","b1":0,
                 "A2":" =SUM(A1:B1)", "A3":null, "BA1":"ignored","A0":"bad","A501":9}
    }))
    .unwrap();
    assert_eq!((t.rows, t.cols), (500, 52));
    assert_eq!(t.name, "Расходы");
    assert!(!t.show_name);
    assert_eq!(column(26), "AA");
    assert_eq!(column(51), "AZ");
    assert_eq!(column(52), "");
    assert_eq!(t.cell(499, 51).text, "1,5");
    assert_eq!(t.cell(1, 26).text, "Март");
    assert_eq!(t.cell(0, 0).text, "003");
    assert!(!t.cell(0, 0).right);
    assert_eq!(t.cell(0, 1).text, "0");
    assert_eq!(t.cell(1, 0).text, " =SUM(A1:B1)");
    assert!(t.cell(2, 0).header && t.cell(1, 5).header && !t.cell(0, 3).header);
    assert_eq!(t.cell(usize::MAX, 0).text, "");
    assert!(parse(&json!({"type":"table","sealed":{},"cells":{"A1":"secret"}})).is_none());
    assert!(parse(&json!({"type":"credentials","cells":{"A1":"secret"}})).is_none());
}

// Cases also exercised in the Go client's tests/table-engine.test.mjs.
// Here the expected strings include the view's ru numeric formatting.
#[test]
fn local_formula_values_match_desktop_display() {
    let samples = [
        ("=2 + 3*4", "14"),
        ("=-(2+3)^2", "-25"),
        ("=2^3^2", "512"),
        ("=8/2/2", "2"),
        ("=2^-3", "0,125"),
        ("=200*15%", "30"),
        ("=1,25*2", "2,5"),
        ("=ABS(-2,75)", "2,75"),
        ("=ROUND(-1.005,2)", "-1,01"),
        ("=ROUND(1234,-2)", "1\u{a0}200"),
        ("=ОКРУГЛ(1,45;1)", "1,5"),
        ("=SUM(1,2,3)", "6"),
        ("=SUM(\"a;b\",1,2)", "3"),
        ("-123456789012.5", "-123\u{a0}456\u{a0}789\u{a0}013"),
        ("999999999999.5", "1\u{a0}000\u{a0}000\u{a0}000\u{a0}000"),
        ("1.345678901235", "1,34567890124"),
        ("0.00009999999999995", "0,0001"),
        ("1.12e-8", "1,12E-8"),
        ("=СУММ(3,5;2,5)", "6"),
        ("=SUM(2,ABS(-1.5),3)", "6,5"),
        ("=AVERAGE(12,24,0)", "12"),
        ("=MIN(5,2)", "2"),
        ("=MAX(-2,-9)", "-2"),
        ("=COUNT(1,\"skip\",2)", "2"),
        ("1\u{202f}234,5", "1\u{a0}234,5"),
        (" +1.2E-2 ", "0,012"),
        ("'001", "001"),
        ("'=A1", "=A1"),
        ("a string", "a string"),
        ("'1 000", "1 000"),
        ("1 23", "1 23"),
        ("   ", "   "),
        ("=SUM()", "0"),
        ("=ABS(2,3;4)", "#VALUE!"),
        ("=AVERAGE()", "#DIV/0!"),
        ("=1e399", "#NUM!"),
        ("=1/0", "#DIV/0!"),
        ("=2+", "#ERROR!"),
        ("=4^10000", "#NUM!"),
        ("=0.1+0.2", "0,3"),
        ("=2/3", "0,666666666667"),
        ("=1e-8", "1E-8"),
        ("1e15", "1E15"),
        ("=1e-7", "0,0000001"),
        ("=10^14", "100\u{a0}000\u{a0}000\u{a0}000\u{a0}000"),
    ];
    let mut raw = json!({"type":"table","rows":samples.len(),"cells":{}});
    for (r, (s, _)) in samples.iter().enumerate() {
        raw["cells"][format!("A{}", r + 1)] = json!(*s)
    }
    let t = parse(&raw).unwrap();
    for (r, (s, expected)) in samples.iter().enumerate() {
        let v = t.cell(r, 0);
        assert_eq!(v.text, *expected, "{s}");
        assert_eq!(v.error, expected.starts_with('#'), "{s}");
    }
}

#[test]
fn qualified_ranges_blanks_cross_sheet_cycles_and_unsupported_references() {
    let sheets = parse_all(&[
        json!({"type":"table","name":"Plan d'été","cells":{
            "A1":"10","B1":"0","A2":"ignored","B2":30,"C1":"='Итог'::C2+5",
            "C2":"=SUM(Итог::D4:D5)","C3":"=A4+B4","A5":"=COUNT(Итог!A5:B5)"}}),
        json!({"type":"pen"}),
        json!({"type":"table","name":"Итог","cells":{
            "A1":"=SUM('PLAN D''ÉTÉ'::B2:A1)","A2":"=СРЗНАЧ('Plan d''été'::A1:B2)",
            "B1":"=COUNT('Plan d''été'::A1:B2)","B2":"=MIN('Plan d''été'::A1:B2)",
            "C2":"=A1/B1","C3":"=Третья таблица::B1^2","D3":"=ZZ1","A4":"=D3 + 2",
            "D4":"='Plan d''été'!C2","A5":"=1/0","B5":"=99"}}),
        json!({"type":"table","name":"Третья таблица","cells":{
            "B1":"-4","B2":"=FOO(1)","B3":"=SUM(B1:B2)","B4":"=external::A2","B5":"=$B$1"}}),
    ]);
    let first = sheets[0].as_ref().unwrap();
    assert_eq!(first.cell(0, 2).text, "18,3333333333");
    assert_eq!(first.cell(1, 2).text, "#CYCLE!");
    assert_eq!(first.cell(2, 2).text, "0");
    assert_eq!(first.cell(4, 0).text, "1");
    assert!(sheets[1].is_none());
    let t = sheets[2].as_ref().unwrap();
    assert_eq!(t.cell(0, 0).text, "40");
    assert_eq!(t.cell(1, 0).text, "13,3333333333");
    assert_eq!(t.cell(0, 1).text, "3");
    assert_eq!(t.cell(1, 1).text, "0");
    assert_eq!(t.cell(2, 2).text, "16");
    assert_eq!(t.cell(2, 3).text, "#REF!");
    assert_eq!(t.cell(3, 0).text, "#REF!");
    assert_eq!(t.cell(3, 3).text, "#CYCLE!");
    let last = sheets[3].as_ref().unwrap();
    assert_eq!(last.cell(1, 1).text, "=FOO(1)");
    assert_eq!(last.cell(2, 1).text, "=SUM(B1:B2)");
    assert_eq!(last.cell(3, 1).text, "=external::A2");
    assert_eq!(last.cell(4, 1).text, "-4");
}

#[test]
fn bounded_formula_work_and_nonrecursive_cell_dependencies() {
    let mut raw = json!({"type":"table","rows":500,"cols":52,"cells":{}});
    let key = |i: usize| format!("{}{}", column(i % 52), i / 52 + 1);
    for i in 0..3199 {
        raw["cells"][key(i)] = json!(format!("={}+1", key(i + 1)))
    }
    raw["cells"][key(3199)] = json!(1);
    raw["cells"]["A100"] = json!(format!("={}0", "-".repeat(200)));
    raw["cells"]["A101"] = json!(format!("=SUM({}1)", "A1:AZ500,".repeat(1000)));
    raw["cells"]["A102"] = json!(format!("={}", "9".repeat(33000)));
    let t = parse(&raw).unwrap();
    assert_eq!(t.cell(0, 0).text, "3\u{a0}200");
    assert_eq!(t.cell(99, 0).text, "#NUM!");
    assert!(t.cell(100, 0).text.starts_with("=SUM("));
    assert_eq!(t.cell(101, 0).text, "#NUM!");
}

#[test]
fn separate_drawings_share_names_without_confusing_duplicate_sheet_ids() {
    let a = [
        json!({"type":"table","name":"Работа","id":"same","cells":{"A1":5,"A2":"=Работа::A1+Ставка::A1"}}),
        json!({"type":"image"}),
    ];
    let b = [
        json!({"type":"table","name":"Работа","id":"same","cells":{"A1":8,"A2":"=Работа::A1+Ставка::A1"}}),
    ];
    let c = [json!({"type":"table","name":"Ставка","cells":{"A1":12,"A2":"=Работа::A1"}})];
    let pages = videron_map::legacy_table::parse_boards(&[&a, &[], &b, &c]);
    assert_eq!(pages[0][0].as_ref().unwrap().cell(1, 0).text, "17");
    assert!(pages[0][1].is_none());
    assert!(pages[1].is_empty());
    assert_eq!(pages[2][0].as_ref().unwrap().cell(1, 0).text, "20");
    assert_eq!(pages[3][0].as_ref().unwrap().cell(1, 0).text, "=Работа::A1");
}

#[test]
fn all_boards_in_one_note_share_the_cell_limit() {
    let sheet = json!({"type":"table","rows":500,"cols":52});
    let first = vec![sheet.clone(); 4];
    let last = [sheet, json!({"type":"table","cells":{"A1":"visible"}})];
    let pages = videron_map::legacy_table::parse_boards(&[&first, &last]);
    assert_eq!(pages[0].iter().flatten().count(), 4);
    assert!(pages[1][0].is_none());
    assert_eq!(pages[1][1].as_ref().unwrap().cell(0, 0).text, "visible");
}

#[test]
fn preview_reads_only_dependencies_and_keeps_unrelated_and_private_sheets_out() {
    use videron_map::legacy_table::{preview_cell, stored_cell};
    let mut elements = vec![
        json!({"type":"table","name":"Plan","rows":500,"cols":52,
        "cells":{"$a$1":7, "B1":"=A1+A1", "C1":"=C1", "$aZ$500":"=A1"}}),
        json!({"type":"table","name":"Extra","cells":{"A1":"=Plan::B1+1"}}),
        json!({"type":"table","name":"Private","sealed":true,"cells":{"A1":"hidden"}}),
    ];
    for i in 2..=500 {
        elements[0]["cells"][format!("C{i}")] = format!("=C{}", i - 1).into();
    }
    assert_eq!(stored_cell(&elements[0], 499, 51).unwrap(), "=A1");
    assert_eq!(stored_cell(&elements[0], usize::MAX, 0), None);
    let mut reads = Vec::new();
    let value = preview_cell(&elements, 0, 0, 3, |r, c| {
        reads.push((r, c));
        (c == 3).then(|| "=Extra::A1+B1".into())
    });
    assert_eq!(value.as_deref(), Some("29"));
    reads.sort();
    assert_eq!(reads, [(0, 0), (0, 1), (0, 3)]);
    assert!(preview_cell(&elements, 2, 0, 0, |_, _| panic!()).is_none());
    assert!(preview_cell(&elements, 0, 500, 51, |_, _| panic!()).is_none());
    assert!(elements[0]["cells"].get("D1").is_none());
    assert_eq!(
        preview_cell(&elements, 0, 499, 2, |_, _| None).unwrap(),
        parse_all(&elements)[0].as_ref().unwrap().cell(499, 2).text
    );
}
