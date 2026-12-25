use super::*;
use serde_json::json;

fn projection(source: &str, pattern: Option<&Regex>, template: &str) -> String {
    let mut recipe = Template::new(pattern, template, 2)
        .unwrap()
        .preserve_case(true);
    let mut plain = String::new();
    recipe.append(source, 0..source.len(), &mut plain).unwrap();
    let parts = recipe.expand(source, 0..source.len()).unwrap();
    let block = json!({"type":"code","text":source});
    let mut row = Row::new(&block, source);
    assert_eq!(row.edit(0..source.len(), &parts), Some(plain.len()));
    let rich = row.finish(&block).unwrap_or(block);
    assert_eq!(rich["text"], plain);
    plain
}

#[test]
fn preserve_case_matches_the_go_client_and_keeps_literal_syntax() {
    for (source, expected) in [
        ("Кот", "Лис"),
        ("КОТ", "ЛИС"),
        ("кот", "лис"),
        ("кОт", "лИс"),
        ("123", "лИс"),
        ("", "лИс"),
        ("🦊", "лИс"),
        ("日本語", "лИс"),
        ("Кот-2", "Лис"),
        ("#Кот", "лИс"),
        ("#КОТ", "ЛИС"),
    ] {
        assert_eq!(projection(source, None, "лИс"), expected, "{source}");
    }
    assert_eq!(projection("Abc", None, r"$1\nABC"), r"$1\nabc");
    assert_eq!(projection("a", None, "İÖ"), "i\u{307}ö");
    assert_eq!(projection("FOO", None, "straße"), "STRASSE");
    assert_eq!(projection("Cat", None, "ßETA"), "SSeta");
    assert_eq!(projection("𐐀𐐨", None, "𐐨ABC"), "𐐀abc");
    let recipe = Template::new(None, "cat", 2).unwrap().preserve_case(false);
    assert_eq!(recipe.literal(), Some("cat"));
    assert!(!recipe.needs_context());
    let recipe = recipe.preserve_case(true);
    assert_eq!(recipe.literal(), None);
    assert!(recipe.needs_context());
}

#[test]
fn preserve_case_expands_groups_before_contextual_unicode_casing() {
    let re = Regex::new("(.)(.)?").unwrap();
    assert_eq!(projection("ο", Some(&re), "$1Σ"), "ος");
    assert_eq!(projection("α", Some(&re), "$1Σ$1"), "ασα");
    assert_eq!(projection("Аз", Some(&re), "$2$1: $0/$&"), "За: аз/аз");
    assert_eq!(projection("Aa", Some(&re), "$0"), "Aa");
    let words = Regex::new(r"(?<first>\w+) (.+)").unwrap();
    assert_eq!(
        projection("Cat dog", Some(&words), r"${2} $<first>!\t$& $$"),
        "Dog cat!\tcat dog $"
    );
}

#[test]
fn preserve_case_checks_the_total_converted_size_and_utf8_boundaries() {
    let mut recipe = Template::new(None, "İ", 2).unwrap().preserve_case(true);
    recipe.remaining = 5;
    let first = recipe.expand("a", 0..1).unwrap();
    assert_eq!(first, vec![ReplacementPart::Literal("i\u{307}".into())]);
    assert_eq!(recipe.remaining, 2);
    assert_eq!(recipe.expand("b", 0..1), Err(TOO_BIG));
    assert!(recipe.expand("я", 0..1).is_err());
    let re = Regex::new("(a)").unwrap();
    let mut recipe = Template::new(Some(&re), "$1İ", 1)
        .unwrap()
        .preserve_case(true);
    recipe.remaining = 3;
    assert_eq!(recipe.expand("a", 0..1), Err(TOO_BIG));
    for budget in [2, 3] {
        let mut recipe = Template::new(Some(&re), "$1İ", 1)
            .unwrap()
            .preserve_case(true);
        recipe.remaining = budget;
        let mut out = "before".to_owned();
        assert_eq!(recipe.append("a", 0..1, &mut out), Err(TOO_BIG));
        assert_eq!(out, "before");
    }
}
