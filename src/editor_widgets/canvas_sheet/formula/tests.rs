use super::{FUNCTIONS, Help, skip_closing};

fn at(marked: &str, catalog: bool) -> Option<Help> {
    let pos = marked.find('|').unwrap();
    Help::new(&marked.replace('|', ""), pos..pos, catalog, false)
}

fn insert(marked: &str, catalog: bool, name: &str) -> String {
    let help = at(marked, catalog).unwrap_or_else(|| panic!("no help for {marked}"));
    let index = help.items.iter().position(|f| f.name == name).unwrap();
    let (mut value, caret) = help.apply(&marked.replace('|', ""), index).unwrap();
    value.insert(caret, '|');
    value
}

#[test]
fn formula_catalog_names_are_unique_and_accepted_by_the_workbook() {
    let help = at("=SUM(A1,|B1)", true).unwrap();
    let names = |help: &Help| help.items.iter().map(|f| f.name).collect::<Vec<_>>();
    assert_eq!(
        names(&help),
        ["SUM", "AVERAGE", "MIN", "MAX", "COUNT", "ABS", "ROUND"]
    );
    assert_eq!(
        help.items[6].signature(help.separator),
        "ROUND(число, [разряды])"
    );
    assert_eq!(
        names(&at("=с|", false).unwrap()),
        ["СУММ", "СРЗНАЧ", "СЧЁТ"]
    );
    assert_eq!(names(&at("=a|", false).unwrap()), ["AVERAGE", "ABS"]);
    for (aliases, description) in FUNCTIONS {
        for &name in aliases {
            let item = at(&format!("={}|", name.to_lowercase()), false)
                .unwrap()
                .items[0];
            assert_eq!(item.name, name);
            assert_eq!(item.description, description);
            let table = serde_json::json!({"type":"table","cells":{"A1":format!("={name}(5)")}});
            let sheet = videron_map::legacy_table::parse(&table).unwrap();
            assert_eq!(
                sheet.cell(0, 0).number,
                Some(if aliases[0] == "COUNT" { 1. } else { 5. }),
                "{name}"
            );
        }
    }
}

#[test]
fn formula_completion_protects_literals_qualifiers_ranges_and_cell_addresses() {
    for marked in [
        "s|",
        " =s|",
        "=|",
        "=\"x+s|",
        "=\"x\"\"+s|\"",
        "='Bob''s +s|",
        "='my s| table'!A1",
        "=s|!A1",
        "=s| total::",
        "=s|::",
        "=sales::s|",
        "='T'!s|",
        "=A1:s|",
        "=$s|",
        "=s|$1",
        "=s|1",
        "=s.|",
        "=A1 s|",
        "=1s|",
        "=A1+s|2x",
        "=С|вод 2025::A1",
        "=SUM(\"торт (с|\")",
        "=SUM('лист ; (с|')",
    ] {
        assert!(at(marked, false).is_none(), "{marked}");
    }
    assert!(Help::new("=sum", 2..4, false, false).is_none());
    assert!(at(&format!("={}+s|", "1".repeat(32_768)), false).is_none());
}

#[test]
fn formula_completion_reuses_existing_arguments_and_moves_inside_the_call() {
    for (marked, name, expected) in [
        ("=2+r|ound (A1,2)*4", "ROUND", "=2+ROUND (|A1,2)*4"),
        ("=a|bs", "AVERAGE", "=AVERAGE(|)"),
        ("=s|um(", "SUM", "=SUM(|"),
        ("=1+(-av|*4)", "AVERAGE", "=1+(-AVERAGE(|)*4)"),
        ("=MAX(0,s|)", "SUM", "=MAX(0,SUM(|))"),
        ("=МАКС(0;ср|)", "СРЗНАЧ", "=МАКС(0;СРЗНАЧ(|))"),
        ("=ABS('S 1'!A1)+сче|", "СЧЕТ", "=ABS('S 1'!A1)+СЧЕТ(|)"),
        ("=1+счё|", "СЧЁТ", "=1+СЧЁТ(|)"),
    ] {
        assert_eq!(insert(marked, false, name), expected);
    }
}

#[test]
fn formula_catalog_wraps_whole_cells_and_selected_fragments() {
    for (source, expected) in [
        ("", "=SUM()"),
        ("  +1,25e-2 ", "=SUM(+1.25e-2)"),
        ("а\"б", "=SUM(\"а\"\"б\")"),
        ("текст\r\nвторой\tряд", "=SUM(\"текст\r\nвторой\tряд\")"),
        ("=A1*B2", "=SUM(A1*B2)"),
        ("=SUM(A1;2)", "=SUM(SUM(A1;2))"),
    ] {
        let help = Help::new(source, 0..source.len(), true, true).unwrap();
        assert_eq!(
            help.apply(source, 0),
            Some((expected.into(), expected.len() - 1))
        );
    }
    let source = "=СУММ(A1)+B2*C3";
    let span = source.find("B2").unwrap()..source.len();
    let help = Help::new(source, span, true, false).unwrap();
    assert_eq!(help.apply(source, 0).unwrap().0, "=СУММ(A1)+SUM(B2*C3)");
    for (marked, expected) in [
        ("=2+s|", "=2+SUM(|)"),
        ("=A1:B|2+3", "=SUM(A1:B2|)+3"),
        ("='O''N|eil'::A1:$B$2+3", "=SUM('O''Neil'::A1:$B$2|)+3"),
        ("=ABS(A1)|+2", "=SUM(ABS(A1)|)+2"),
        ("=ROUND(|,2)", "=ROUND(SUM(|),2)"),
        ("=ROUND(A1,2|)", "=ROUND(A1,SUM(2|))"),
        ("=ОКРУГЛ(1,4|5;2)", "=ОКРУГЛ(SUM(1,45|);2)"),
        ("=1+2.3e-|4", "=1+SUM(2.3e-4|)"),
        ("=A1+\"x\"\"y|\"", "=A1+SUM(\"x\"\"y\"|)"),
        ("=A1+#RE|F!", "=A1+SUM(#REF!|)"),
    ] {
        assert_eq!(insert(marked, true, "SUM"), expected);
    }
}

#[test]
fn formula_signature_follows_innermost_call_and_real_argument_separator() {
    for (marked, expected) in [
        ("=SUM(ABS((|A1)), 3)", "ABS(число)"),
        ("=SUM(ABS(A1)|, 3)", "SUM(значение, …)"),
        ("=SUM(ROUND(ABS(1,5);|2);A1)", "ROUND(число; [разряды])"),
        ("=ROUND(|A1,2)", "ROUND(число, [разряды])"),
        ("=ОКРУГЛ(|)", "ОКРУГЛ(число; [разряды])"),
        ("=SUM('Totals (;2026)'!A1,|)", "SUM(значение, …)"),
        ("=SUM(ABS(1,2)|)", "SUM(значение; …)"),
        ("=SUM(\";\"\";\",|)", "SUM(значение, …)"),
    ] {
        let help = at(marked, false).unwrap();
        assert!(help.items.is_empty());
        assert_eq!(
            help.hint.unwrap().signature(help.separator),
            expected,
            "{marked}"
        );
    }
    for marked in [
        "=SUM(A1)|",
        "=SUM(\"(|\")",
        "='s|um'!A1",
        "=|(A1)",
        "=unknown(|)",
    ] {
        assert!(at(marked, false).is_none(), "{marked}");
    }
}

#[test]
fn formula_only_skips_a_balanced_unquoted_closing_parenthesis() {
    let can_skip = |marked: &str| skip_closing(&marked.replace('|', ""), marked.find('|').unwrap());
    for marked in [
        "=SUM(1|)",
        "=SUM('tmp ) sheet'::A1;ABS(1|))",
        "=SUM(\"(\"\"\"|)",
    ] {
        assert!(can_skip(marked), "{marked}");
    }
    for marked in [
        "=SUM((1|)",
        "=SUM(\"|)\")",
        "=A1+1|)",
        "=(1)|",
        "=1|2",
        "sum(1|)",
        "=SUM(1|))",
    ] {
        assert!(!can_skip(marked), "{marked}");
    }
}
