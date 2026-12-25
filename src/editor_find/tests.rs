use super::{Doc, Finder, Value, json, pattern};

fn block(s: &str) -> Value {
    json!({"type":"paragraph","runs":[{"text":s}]})
}

fn search(doc: &Doc, needle: &str, regex: bool, whole_word: bool) -> Finder {
    let mut f = Finder {
        options: pattern::Options {
            case_sensitive: false,
            regex,
            whole_word,
        },
        ..Default::default()
    };
    f.refresh(doc, None, needle);
    f
}

#[test]
fn words_keep_original_utf8_offsets_and_retry_alternatives() {
    let s = "кот, КОТЫ, котёнок кот4 кот_а кот\u{301} /кот/ #тег C++ XC++";
    let doc = Doc::new(vec![block(s)]);
    let f = search(&doc, "кот|коты", true, true);
    assert_eq!(f.error, None);
    let matches: Vec<_> = f.hits.iter().map(|(a, b)| &s[a.byte..b.byte]).collect();
    assert_eq!(matches, ["кот", "КОТЫ", "кот"]);
    assert_eq!(search(&doc, "#тег", false, true).hits.len(), 1);
    assert_eq!(search(&doc, "C++", false, true).hits.len(), 1);
    let mut doc = Doc::new(vec![block("K, K, k, kk")]);
    let mut f = search(&doc, "k", false, true);
    assert!(f.replace(&mut doc, true, "✓"));
    assert_eq!(doc.text(0), "✓, ✓, ✓, kk");
}

#[test]
fn invalid_patterns_and_empty_queries_cannot_mutate_or_reuse_hits() {
    let mut doc = Doc::new(vec![block("кот пёс")]);
    let mut f = search(&doc, "кот", true, true);
    assert_eq!(f.hits.len(), 1);
    for input in ["кот(", "кот)|пёс(?:", "[", &"я".repeat(1025)] {
        f.refresh(&doc, None, input);
        assert!(f.error.is_some());
        assert!(f.hits.is_empty());
        assert!(!f.replace(&mut doc, true, "x"));
    }
    for input in ["", "совсем-другое"] {
        f.refresh(&doc, None, input);
        assert!(f.error.is_none());
        assert!(f.hits.is_empty());
        assert!(!f.replace(&mut doc, true, "x"));
    }
    assert_eq!(doc.revision(), 0);
    assert!(!doc.can_undo(false));
}

#[test]
fn multiple_rows_reorder_linked_captures_by_name_and_number() {
    let mut doc = Doc::new(vec![
        json!({"type":"heading","runs":[{"text":"Море","href":"https://example.org"},{"text":" "},{"text":"42","italic":true}]}),
        json!({"type":"code","text":"Море 02\nМоре 03\nНе Море 04","language":"txt"}),
        json!({"type":"credentials","text":"Море 08","entries":[{"password":"Море 07"}]}),
        json!({"type":"image","alt":"Море 05"}),
        block("Море"),
        block(" 06"),
    ]);
    let original = doc.body.clone();
    let mut f = search(&doc, r"^(?<word>Море) (\d+)$", true, true);
    assert_eq!(f.hits.len(), 3);
    assert!(f.replace(&mut doc, true, "$2 $<word>"));
    assert_eq!(doc.text(0), "42 Море");
    assert_eq!(doc.body[0]["runs"][0], original[0]["runs"][2]);
    assert_eq!(doc.body[0]["runs"][1]["href"], "https://example.org");
    assert_eq!(doc.text(1), "02 Море\n03 Море\nНе Море 04");
    assert_eq!(doc.body[2..], original[2..]);
    doc.undo(false);
    assert_eq!(doc.body, original);
    assert!(!doc.can_undo(false));
}

#[test]
fn replacement_has_literal_and_expression_modes_and_checks_context() {
    let mut doc = Doc::new(vec![block("ёж ёжик")]);
    let mut f = search(&doc, r"(?<x>ёж)(ик)?", true, true);
    assert!(f.replace(&mut doc, true, r"${x}=$1/$2:$&:$0:$$\t$9\n"));
    assert_eq!(
        doc.text(0),
        "ёж=ёж/:ёж:ёж:$\t$9\n ёж=ёж/ик:ёжик:ёжик:$\t$9\n"
    );
    doc.undo(false);
    let mut f = search(&doc, "ёж", false, true);
    assert!(f.replace(&mut doc, true, r"$0\n"));
    assert_eq!(doc.text(0), r"$0\n ёжик");
    let mut doc = Doc::new(vec![block("abc")]);
    let mut f = search(&doc, r"(^b)|(b)", true, false);
    assert!(f.replace(&mut doc, true, "$1/$2"));
    assert_eq!(doc.text(0), "a/bc");
}

#[test]
fn backward_selection_single_replace_scope_and_wrap() {
    let mut doc = Doc::new(vec![block("Один"), block("один один")]);
    let mut f = search(&doc, "один", false, false);
    f.refresh(&doc, Some(1), "один");
    assert_eq!(f.hits.len(), 2);
    let (a, b) = f.hits[1];
    doc.select(b, a);
    assert_eq!(f.current(&doc), Some(1));
    assert_eq!(f.next(&doc, false), Some(0));
    assert!(f.replace(&mut doc, false, "два"));
    assert_eq!(doc.text(1), "один два");
    assert_eq!(doc.text(0), "Один");
    doc.undo(false);
    assert_eq!((doc.anchor, doc.caret), (b, a));
}

#[test]
fn huge_expansion_is_rejected_before_publication() {
    let mut doc = Doc::new(vec![block(&"A".repeat(8192))]);
    let mut f = search(&doc, r"(A+)", true, false);
    assert!(!f.replace(&mut doc, true, &"$1".repeat(4097)));
    assert!(f.replacement_error.is_some());
    assert_eq!(doc.revision(), 0);
    assert!(!doc.can_undo(false));
}

#[test]
fn old_offsets_are_never_applied_to_an_edited_document() {
    let mut doc = Doc::new(vec![block("кот")]);
    let mut f = search(&doc, "кот", false, false);
    assert!(f.replace(&mut doc, true, "пёс"));
    assert!(!f.replace(&mut doc, true, "лис"));
    assert_eq!(doc.text(0), "пёс");
    assert!(f.hits.is_empty());
    assert!(f.error.is_some());
}

#[test]
fn anchors_insert_on_utf8_boundaries_including_empty_blocks() {
    let mut doc = Doc::new(vec![
        json!({"type":"paragraph","runs":[{"text":"🍐","bold":true},{"text":"Я","italic":true}]}),
        json!({"type":"paragraph","runs":[]}),
        json!({"type":"code","text":"А\nБ"}),
        json!({"type":"credentials","entries":[{"password":"secret"}]}),
    ]);
    let original = doc.body.clone();
    let mut f = search(&doc, "$", true, false);
    assert!(f.empty_only);
    assert_eq!(f.hits.len(), 4);
    assert!(f.replace(&mut doc, true, "!"));
    assert_eq!(doc.body[0]["runs"][1], json!({"text":"Я!","italic":true}));
    assert_eq!(doc.text(1), "!");
    assert_eq!(doc.text(2), "А!\nБ!");
    assert_eq!(doc.body[3], original[3]);
    doc.undo(false);
    assert_eq!(doc.body, original);
    let mut f = search(&doc, "^", true, false);
    assert!(f.replace(&mut doc, true, "— "));
    assert_eq!(doc.body[0]["runs"][0], json!({"text":"— 🍐","bold":true}));
    assert_eq!(doc.text(2), "— А\n— Б");
    doc.undo(false);
    assert_eq!(doc.body, original);
}
