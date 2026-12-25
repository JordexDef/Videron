use super::*;
use std::sync::atomic::AtomicBool;

fn parse(text: &str, sep: u8) -> Index {
    Index::parse(text.to_owned(), sep, &AtomicBool::new(false)).unwrap()
}

#[test]
fn quoted_multiline_fields_preserve_byte_ranges_and_positions() {
    let source = "\u{feff}name,details,🧪\r\nальфа,\"one, two\r\n\"\"three\"\"\",x\nlast,\r";
    let table = parse(source, b',');
    assert_eq!((table.rows(), table.cols()), (3, 3));
    assert_eq!(
        table.fields(0).collect::<Vec<_>>(),
        ["name", "details", "🧪"]
    );
    assert_eq!(
        table.fields(1).collect::<Vec<_>>(),
        ["альфа", "one, two\r\n\"three\"", "x"]
    );
    assert_eq!(table.fields(2).collect::<Vec<_>>(), ["last", ""]);
    assert_eq!(table.cell(2, 2), "");
    for (row, col, raw) in [
        (0, 0, "name"),
        (0, 2, "🧪"),
        (1, 1, "\"one, two\r\n\"\"three\"\"\""),
        (2, 1, ""),
    ] {
        let span = table.range(row, col);
        assert_eq!(&source[span.clone()], raw);
        for at in span.start..=span.end {
            assert_eq!(table.at(at), (row, col));
        }
    }
    assert_eq!(table.range(2, 2), source.len() - 1..source.len() - 1);
    assert_eq!(table.at(0), (0, 0));
    assert_eq!(table.at(source.len()), (2, 1));
    assert_eq!(table.ending(0), "\r\n");
    assert_eq!(table.ending(1), "\n");
    assert_eq!(table.ending(2), "\r");
}

#[test]
fn blank_and_missing_records_and_errors_are_distinct() {
    for (source, rows, cols) in [
        ("", 0, 0),
        ("\u{feff}", 0, 0),
        ("\n", 1, 1),
        ("\n\n", 2, 1),
        (",", 1, 2),
        (",\r\n", 1, 2),
        ("\r\r\n", 2, 1),
    ] {
        let table = parse(source, b',');
        assert_eq!((table.rows(), table.cols()), (rows, cols));
        assert_eq!(table.at(0), (0, 0));
        assert_eq!(table.range(rows, cols), source.len()..source.len());
    }
    for (source, row, offset) in [
        ("h\n\"oops", 1, 7),
        ("ok\r\n\"a\"x", 1, 7),
        ("ab\"cd", 0, 2),
        ("\"я\nю\"\nт\"ест", 1, 10),
    ] {
        let err = Index::parse(source.into(), b',', &AtomicBool::new(false)).unwrap_err();
        assert_eq!((err.row, err.offset), (row, offset));
        assert!(err.to_string().contains(&(row + 1).to_string()));
    }
    assert!(Index::parse("a;b".into(), b';', &AtomicBool::new(false)).is_err());
    assert_eq!(
        Index::parse("".into(), b',', &AtomicBool::new(true))
            .unwrap_err()
            .to_string(),
        crate::data_ops::CANCELLED
    );
}

fn check_edit(index: &mut Index, row: usize, col: usize, value: &str) {
    let old = index.clone();
    let mut expected = old.source().to_owned();
    let patch = index.edit(row, col, value).unwrap().unwrap();
    assert_eq!(patch.range, old.range(row, col));
    expected.replace_range(patch.range, &patch.text);
    assert_eq!(index.source(), expected);
    assert_eq!(index.edit(row, col, value), Ok(None));
    let full = parse(&expected, index.separator());
    assert_eq!((index.rows(), index.cols()), (full.rows(), full.cols()));
    assert_eq!(index.offsets, full.offsets);
    assert_eq!(index.jumps, full.jumps);
    for r in 0..index.rows() {
        let row: Vec<_> = full.fields(r).collect();
        for (c, v) in row.iter().enumerate() {
            assert_eq!(index.cell(r, c), *v);
            let range = index.range(r, c);
            assert_eq!(index.at(range.start), (r, c));
            assert_eq!(index.at(range.end), (r, c));
        }
    }
}

#[test]
fn edits_keep_untouched_bytes_and_only_materialize_required_columns() {
    for sep in [b',', b'\t'] {
        let s = char::from(sep);
        let source = format!("\u{feff}Name{s}City{s}Age\r\nАнна\nИван{s}Томск{s}28\rЖеня{s}");
        let mut table = parse(&source, sep);
        assert!(table.edit(4, 2, "1").is_err());
        assert!(table.edit(3, 3, "1").is_err());
        assert_eq!(table.edit(1, 2, ""), Ok(None));
        assert_eq!(table.source(), source);
        check_edit(&mut table, 1, 2, "35");
        assert_eq!(&table.source()[table.record(1)], format!("Анна{s}{s}35"));
        check_edit(&mut table, 1, 1, &format!("X{s}\"Y\"\nZ"));
        assert_eq!(table.cell(1, 1), format!("X{s}\"Y\"\r\nZ"));
        assert_eq!(
            &table.source()[table.range(1, 1)],
            format!("\"X{s}\"\"Y\"\"\r\nZ\"")
        );
        check_edit(&mut table, 1, 1, "обычный");
        assert_eq!(&table.source()[table.range(1, 1)], "\"обычный\"");
        check_edit(&mut table, 3, 2, "35");
        check_edit(&mut table, 0, 0, "\u{feff}new");
        assert!(table.source().starts_with("\u{feff}\"\u{feff}new\""));
        check_edit(&mut table, 0, 2, "");
        check_edit(&mut table, 3, 0, "кавычка \"");
    }
}

#[test]
fn preview_is_bounded_even_for_escaped_quotes_and_utf8() {
    let multi = parse("\"a\r\nb\nc\rd\",end", b',');
    assert_eq!(multi.preview(0, 0), "a↵b↵c↵d");
    assert_eq!(multi.cell(0, 0), "a\r\nb\nc\rd");
    let value = "🧪a\"\"b".repeat(20000);
    let mut table = parse(&format!("\"{value}\",end\nlast"), b',');
    let expected = "🧪a\"b".repeat(20000);
    assert_eq!(
        table.preview(0, 0),
        expected.chars().take(PREVIEW).collect::<String>()
    );
    assert_eq!(table.cell(0, 0), expected);
    assert_eq!(table.preview(0, 1), "end");
    check_edit(&mut table, 0, 0, &"🧪".repeat(8192));
    assert_eq!(table.preview(0, 0), "🧪".repeat(PREVIEW));
    check_edit(&mut table, 0, 0, "x");
    check_edit(&mut table, 1, 0, "");
    assert_eq!(table.source(), "\"x\",end\n\"\"");
}

#[test]
fn wide_rows_and_missing_fields_update_sparse_checkpoints() {
    let header = (0..270)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let mut table = parse(&format!("{header}\nA\n{header}"), b',');
    check_edit(&mut table, 1, 256, "x");
    check_edit(&mut table, 1, 269, "выход");
    check_edit(&mut table, 1, 64, &"\"".repeat(3000));
    check_edit(&mut table, 1, 63, &"x".repeat(5000));
    check_edit(&mut table, 1, 63, "normal");
    check_edit(&mut table, 1, 1, "two\nlines");
    check_edit(&mut table, 0, 36, "строка 👨🏻");
    check_edit(&mut table, 2, 269, "");
}

#[test]
fn cell_edits_use_local_line_ending_before_source_default() {
    let source = "head\r\n\"one\rtwo\"\r\"three\nfour\"\nlast";
    let mut table = parse(source, b',');
    assert_eq!(table.edit(1, 0, "one\ntwo"), Ok(None));
    assert_eq!(table.source(), source);
    check_edit(&mut table, 1, 0, "первая\nвторая");
    assert_eq!(table.cell(1, 0), "первая\rвторая");
    check_edit(&mut table, 2, 0, "первая\r\nвторая");
    assert_eq!(table.cell(2, 0), "первая\nвторая");
    check_edit(&mut table, 3, 0, "a\nb");
    assert_eq!(table.cell(3, 0), "a\r\nb");
}

#[test]
fn encode_obeys_size_limit_after_delimiters_and_escaping() {
    assert_eq!(
        encode("a\"", b',', 2, true, "\n", 7).unwrap(),
        ",,\"a\"\"\""
    );
    assert_eq!(encode("a\"", b',', 2, true, "\n", 6), Err(TOO_LARGE));
    assert_eq!(encode("x\ny", b',', 2, true, "\r\n", 7), Err(TOO_LARGE));
    assert_eq!(encode("abc", b',', 2, false, "\n", 4), Err(TOO_LARGE));
}

#[test]
fn detection_ignores_quoted_and_partial_records() {
    assert_eq!(
        detect("city,notes\r\nRome,\"a\tb\r\nc\"\r\nOslo,\"say \"\"hi\"\"\""),
        Some("csv")
    );
    assert_eq!(detect("city\tnotes\rRome\t\"a, b\"\r\rOslo\t"), Some("tsv"));
    for unclear in [
        "",
        "one, line",
        "alpha\nbeta",
        "a,b\tc\nx,y\tz",
        "a,b,c\nx,y",
    ] {
        assert_eq!(detect(unclear), None);
    }
    let long = "🧪".repeat(4096);
    assert_eq!(detect(&format!("a,b\n1,2\n{long}")), Some("csv"));
    assert_eq!(detect(&format!("a,b\n{long},2")), None);
    assert_eq!(
        detect(&format!("{}another\tformat", "x,y\n".repeat(8))),
        Some("csv")
    );
}
