use super::{Doc, Pos, depth, kind, list, raw, runs};
use serde_json::{Value, json};

#[test]
fn toolbar_and_typing_share_marks_at_run_edges_and_across_reversed_ranges() {
    let mut d = Doc::new(vec![json!({"type":"paragraph","runs":[
        {"text":"α","bold":true,"color":"#123abc","href":"https://example.com"},
        {"text":"β","italic":true,"color":"#234abc","href":"https://example.com"},
        {"text":"γ","folderPath":"C:/Docs"}
    ]})]);
    d.select(p(0, 2), p(0, 2));
    assert!(d.active("bold") && d.active("href"));
    assert!(!d.active("italic"));
    assert_eq!(d.text_color(), Some("#123abc"));
    d.select(p(0, 4), p(0, 2));
    assert!(d.active("italic") && d.active("href"));
    assert_eq!(d.text_color(), Some("#234abc"));
    d.select(p(0, 4), p(0, 4));
    assert!(d.active("italic") && !d.active("href") && !d.active("folderPath"));
    d.mark("color", "#123456".into());
    assert_eq!(d.text_color(), Some("#123456"));
    assert_eq!(d.inherited(), json!({"italic":true,"color":"#123456"}));
    d.select(p(0, 6), p(0, 6));
    assert!(!d.active("folderPath"));
    assert!(d.text_color().is_none());
}

#[test]
fn formatting_reads_borrow_the_run_and_preserve_unknown_marks() {
    let mut d = Doc::new(vec![json!({"type":"paragraph","runs":[
        {"text":"a".repeat(65_536),"color":"#abcdef","custom":{"keep":true}}
    ]})]);
    d.select(p(0, 65_536), p(0, 65_536));
    let color = d.body[0]["runs"][0]["color"].as_str().unwrap();
    assert_eq!(d.text_color().unwrap().as_ptr(), color.as_ptr());
    assert_eq!(
        d.inherited(),
        json!({"color":"#abcdef","custom":{"keep":true}})
    );
}

#[test]
fn preedit_revisions_restore_original_format_and_selection_in_one_undo() {
    let initial =
        json!({"type":"paragraph","runs":[{"text":"слово","bold":true,"color":"#eeeeee"}]});
    let mut d = Doc::new(vec![initial.clone()]);
    let from = Pos { row: 0, byte: 0 };
    let end = Pos {
        row: 0,
        byte: "слово".len(),
    };
    d.select(end, from);
    d.replace_composition("´", false);
    for stage in ["e", "é", "漢字"] {
        d.select(from, d.caret);
        d.replace_composition(stage, true);
    }
    assert_eq!(d.text(0), "漢字");
    let result = d.body.clone();
    d.undo(false);
    assert_eq!(d.body, [initial]);
    assert_eq!((d.anchor, d.caret), (end, from));
    assert!(!d.can_undo(false));
    d.undo(true);
    assert_eq!(d.body, result);
}

#[test]
fn indent_code_keeps_direction_boundaries_and_next_paragraph() {
    let mut d = Doc::new(vec![
        json!({"type":"code","text":"α\nβ\nγ"}),
        paragraph("after"),
    ]);
    d.select(p(0, 6), p(0, 0));
    d.indent_code(false);
    assert_eq!(d.text(0), "\tα\n\tβ\nγ");
    assert_eq!((d.anchor, d.caret), (p(0, 8), p(0, 1)));
    d.indent_code(true);
    assert_eq!(d.text(0), "α\nβ\nγ");
    assert_eq!((d.anchor, d.caret), (p(0, 6), p(0, 0)));
    d.undo(false);
    assert_eq!(d.text(0), "\tα\n\tβ\nγ");
    d.leave_code(0);
    assert_eq!(d.caret, p(1, 0));
    assert_eq!(d.body.len(), 2);
}

fn p(row: usize, byte: usize) -> Pos {
    Pos { row, byte }
}
fn paragraph(text: &str) -> Value {
    json!({"type":"paragraph","runs":[{"text":text}]})
}
fn caret(d: &mut Doc, row: usize, byte: usize) {
    d.select(p(row, byte), p(row, byte))
}
fn valid(d: &Doc) {
    assert!(!d.body.is_empty());
    for pos in [d.anchor, d.caret] {
        assert!(pos.row < d.body.len());
        assert!(d.text(pos.row).is_char_boundary(pos.byte));
    }
}

#[test]
fn extension_append_undoes_only_the_suffix_and_rejects_stale_text() {
    let mut d = Doc::new(vec![]);
    assert!(d.extension_append(vec![paragraph("First")]));
    assert_eq!(d.plain(), "First");
    d.undo(false);
    assert_eq!(d.body, [super::paragraph()]);
    d.undo(true);
    let before = d.body.clone();
    let mut proposed = before.clone();
    proposed.extend([super::paragraph(), paragraph("Мир")]);
    assert!(d.extension_append(proposed.clone()));
    assert_eq!(d.caret, p(2, "Мир".len()));
    assert_eq!(d.plain(), "First\n\nМир");
    assert!(!d.extension_append(vec![paragraph("Stale"), paragraph("More")]));
    d.undo(false);
    assert_eq!(d.body, before);
    d.undo(true);
    assert_eq!(d.body, proposed);
}

#[test]
fn backwards_format_preserves_opaque_fields_and_undo_selection() {
    let body = vec![
        json!({"type":"heading","attr":12,"runs":[{"text":"Мир","extra":"A"}]}),
        paragraph("Hi!"),
    ];
    let mut d = Doc::new(body.clone());
    d.select(p(1, 2), p(0, "М".len()));
    assert_eq!(d.selected(), "ир\nHi");
    d.toggle("bold");
    d.toggle("italic");
    d.mark("color", json!("#abcdef"));
    d.mark("href", json!("https://example.test/"));
    d.style("quote");
    assert!(d.active("italic") && d.active("href"));
    assert_eq!(d.body[0]["attr"], 12);
    assert_eq!(runs(&d.body[0])[0], json!({"text":"М","extra":"A"}));
    assert_eq!(
        runs(&d.body[0])[1],
        json!({"text":"ир","extra":"A","bold":true,"italic":true,"color":"#abcdef","href":"https://example.test/"})
    );
    assert_eq!(runs(&d.body[1])[1], json!({"text":"!"}));
    for _ in 0..5 {
        d.undo(false)
    }
    assert_eq!(d.body, body);
    assert_eq!(d.selected(), "ир\nHi");
    assert!(!d.can_undo(false));
    d.undo(true);
    assert!(d.active("bold"));
    d.toggle("bold");
    assert!(!d.active("bold") && !d.can_undo(true));
}

#[test]
fn typing_coalesces_until_a_format_change_or_cursor_move() {
    let mut d = Doc::new(vec![]);
    d.toggle("bold");
    for s in ["Я", "!", "!"] {
        d.replace(s)
    }
    assert_eq!(runs(&d.body[0]), &[json!({"text":"Я!!","bold":true})]);
    d.toggle("bold");
    d.replace("?");
    d.undo(false);
    assert_eq!(d.plain(), "Я!!");
    d.undo(false);
    assert_eq!(d.plain(), "");
    d.undo(true);
    assert_eq!(d.plain(), "Я!!");
    caret(&mut d, 0, 1);
    assert_eq!(d.caret, p(0, 0));
    d.replace("Й");
    d.undo(false);
    assert_eq!(d.plain(), "Я!!");
}

#[test]
fn paste_soft_break_split_join_and_grapheme_delete() {
    let mut d = Doc::new(vec![paragraph("abc"), paragraph("XYZ")]);
    d.select(p(0, 1), p(1, 2));
    d.replace("🎶\r\n\n👩‍🎤");
    assert_eq!(d.plain(), "a🎶\n\n👩‍🎤Z");
    d.delete(true);
    assert_eq!(d.plain(), "a🎶\n\nZ");
    d.delete(true);
    assert_eq!(d.plain(), "a🎶\nZ");
    d.soft_break();
    assert_eq!(d.text(1), "\nZ");
    d.style("heading");
    d.enter();
    assert_eq!(d.text(2), "Z");
    assert_eq!(kind(&d.body[2]), "paragraph");
    d.delete(true);
    assert_eq!(kind(&d.body[1]), "heading");
    assert_eq!(d.text(1), "\nZ");
    d.delete(false);
    assert_eq!(d.plain(), "a🎶\n\n");
    valid(&d);
}

#[test]
fn list_shortcuts_numbering_parent_and_task_outcomes() {
    for (prefix, style, state) in [
        ("-", "bullet", ""),
        ("+", "bullet", ""),
        ("*", "bullet", ""),
        ("1.", "decimal", ""),
        ("1)", "parenthesis", ""),
        ("[]", "task", ""),
        ("[ ]", "task", ""),
        ("[X]", "task", "done"),
        ("- [x]", "task", "done"),
        ("[-]", "task-choice", "cancelled"),
    ] {
        let mut d = Doc::new(vec![]);
        d.replace(prefix);
        d.replace(" ");
        assert_eq!(list(&d.body[0]), style);
        assert_eq!(raw(&d.body[0]["taskState"]), state);
        assert_eq!(d.plain(), "");
        d.undo(false);
        assert_eq!(d.plain(), prefix);
    }
    let mut d = Doc::new(vec![]);
    d.style("decimal");
    d.replace("Parent");
    d.enter();
    d.indent(false);
    d.style("task-choice");
    d.replace("Child");
    d.task(1, true);
    d.enter();
    assert_eq!(d.markers(), ["1.", "☒", "☐"]);
    d.enter();
    assert_eq!(d.markers(), ["1.", "☒", "2."]);
    assert_eq!(depth(&d.body[2]), 0);
    d.delete(true);
    assert_eq!(list(&d.body[2]), "");
    d.task(1, false);
    caret(&mut d, 1, 0);
    d.enter();
    assert_eq!(d.markers(), ["1.", "☐", "☑", ""]);
    assert_eq!(d.text(2), "Child");
    d.task(2, false);
    assert_eq!(d.markers()[2], "☐");
    d.task(2, true);
    d.style("task");
    assert_eq!(d.markers()[2], "☐");
}

#[test]
fn checklist_toggle_respects_reverse_selection_and_existing_task_outcomes() {
    let original = vec![
        json!({"type":"paragraph","listStyle":"task-choice","taskState":"cancelled",
               "runs":[{"text":"ok","italic":true}]}),
        paragraph(""),
        json!({"type":"heading","runs":[{"text":"abc","bold":true}]}),
        paragraph("untouched"),
    ];
    let mut doc = Doc::new(original.clone());
    doc.select(p(3, 0), p(0, 1));
    doc.toggle_checklist();
    assert_eq!(doc.body[0], original[0]);
    assert_eq!(list(&doc.body[1]), "task");
    assert_eq!(list(&doc.body[2]), "task");
    assert_eq!(doc.body[3], original[3]);
    assert_eq!((doc.anchor, doc.caret), (p(3, 0), p(0, 1)));
    let checked = doc.body.clone();
    doc.toggle_checklist();
    for (i, row) in doc.body.iter().enumerate() {
        assert_eq!(kind(row), "paragraph");
        assert!(list(row).is_empty() && row.get("taskState").is_none());
        assert_eq!(row["runs"], original[i]["runs"]);
    }
    doc.undo(false);
    assert_eq!(doc.body, checked);
    doc.undo(false);
    assert_eq!(doc.body, original);
}

#[test]
fn divider_enter_reuses_existing_text_or_inserts_a_single_paragraph() {
    let rule = json!({"type":"divider"});
    let mut doc = Doc::new(vec![rule.clone(), paragraph("next")]);
    caret(&mut doc, 0, 0);
    doc.enter();
    assert_eq!(doc.caret, p(1, 0));
    assert_eq!(doc.body.len(), 2);
    let mut doc = Doc::new(vec![rule.clone(), rule]);
    caret(&mut doc, 0, 0);
    doc.enter();
    assert_eq!(doc.caret, p(1, 0));
    assert_eq!(kind(&doc.body[1]), "paragraph");
    doc.undo(false);
    assert_eq!(doc.body.len(), 2);
    caret(&mut doc, 1, 0);
    doc.enter();
    assert_eq!(doc.caret, p(2, 0));
    assert_eq!(kind(&doc.body[2]), "paragraph");
    doc.undo(false);
    assert_eq!(doc.body.len(), 2);
}

// The previous implementation also serves as a simple ordering oracle.
fn reference_move(body: &mut Vec<Value>, from: usize, to: usize) {
    let block = body.remove(from);
    body.insert(to, block);
}

#[test]
fn move_every_pair_preserves_widgets_selection_and_one_step_undo() {
    let body = vec![
        paragraph("Тираж"),
        json!({"type":"drawing","board":{"elements":[{"type":"table","cells":{"A1":"=B1"}}]}}),
        json!({"type":"code","language":"python","text":"print(1)"}),
        json!({"type":"image","src":"cover.png"}),
        json!({"type":"paragraph","runs":[{"text":"End","bold":true,"custom":42}]}),
    ];
    for from in 0..body.len() {
        for to in 0..body.len() {
            let mut expected = body.clone();
            reference_move(&mut expected, from, to);
            let mut d = Doc::new(body.clone());
            let byte = d.text(from).chars().next().map_or(0, char::len_utf8);
            caret(&mut d, from, byte);
            let before = d.caret;
            d.move_block(from, to);
            assert_eq!(d.body, expected, "move {from} -> {to}");
            assert_eq!(d.caret, p(to, before.byte));
            assert_eq!(d.at_initial_state(), from == to);
            d.undo(false);
            assert!(d.at_initial_state());
            assert_eq!(d.body, body);
            assert_eq!((d.anchor, d.caret), (before, before));
            d.undo(true);
            assert_eq!(d.body, expected);
        }
    }
}

#[test]
#[ignore = "timing sample, run in isolation with --release"]
fn measure_block_moves() {
    use std::{hint::black_box, time::Instant};

    // Nanoseconds per complete round trip. No fixture construction, JSON
    // comparisons or per-operation timer calls inside the measured loop.
    fn median(pairs: usize, mut round_trip: impl FnMut()) -> f64 {
        let mut samples = [0.; 9];
        for _ in 0..2 * pairs {
            round_trip();
        }
        for t in &mut samples {
            let start = Instant::now();
            for _ in 0..pairs {
                round_trip();
            }
            *t = start.elapsed().as_nanos() as f64 / pairs as f64;
        }
        samples.sort_by(f64::total_cmp);
        samples[4]
    }

    for (n, pairs) in [(32, 4096), (10_000, 512)] {
        let original: Vec<_> = (0..n).map(|i| paragraph(&format!("Row {i}"))).collect();
        for (from, to) in [(0, 1), (n - 1, n - 2), (0, n - 1)] {
            // Same allocation for both algorithms. Make the intermediate
            // order observable so the compiler cannot cancel the inverse.
            let mut body = original.clone();
            let old = median(pairs, || {
                reference_move(&mut body, from, to);
                black_box(&body);
                reference_move(&mut body, to, from);
                black_box(&body);
            });
            assert_eq!(body, original);
            let new = median(pairs, || {
                super::move_in_place(&mut body, from, to);
                black_box(&body);
                super::move_in_place(&mut body, to, from);
                black_box(&body);
            });
            assert_eq!(body, original);

            // Report the real command pair separately: it includes creating
            // a history entry, changing the selection and reversing the edit.
            let mut d = Doc::new(body);
            caret(&mut d, from, 1);
            let command = median(pairs, || {
                d.move_block(from, to);
                black_box(&d);
                d.undo(false);
                black_box(&d);
            });
            assert_eq!(d.body, original);
            assert_eq!(d.caret, p(from, 1));
            assert!(d.at_initial_state());
            eprintln!(
                "{n} blocks {from}->{to}, ns/pair: remove_insert={old:.1} in_place={new:.1} move_undo={command:.1}"
            );
        }
    }
}

#[test]
fn block_insertion_reorder_removal_and_code_input_are_atomic() {
    let original = vec![paragraph("left-right")];
    let mut d = Doc::new(original.clone());
    d.select(p(0, 4), p(0, 5));
    assert_eq!(d.insert(json!({"type":"divider"})), 1);
    assert_eq!(d.plain(), "left\n\nright");
    d.delete(true);
    assert_eq!(d.plain(), "left\nright");
    d.undo(false);
    d.undo(false);
    assert_eq!(d.body, original);
    d.insert(json!({"type":"code","language":"rust","text":"x"}));
    d.enter();
    d.replace("y");
    assert_eq!(d.text(1), "x\ny");
    assert_eq!(d.body[1]["language"], "rust");
    let body = d.body.clone();
    d.move_block(1, 2);
    assert_eq!(d.text(2), "x\ny");
    d.remove(2);
    assert_eq!(d.plain(), "left\nright");
    d.undo(false);
    d.undo(false);
    assert_eq!(d.body, body);
    d.undo(true);
    d.undo(true);
    assert_eq!(d.plain(), "left\nright");
    valid(&d);
    let mut r = Doc::new(vec![]);
    r.replace("---");
    r.enter();
    assert_eq!(kind(&r.body[0]), "divider");
    assert_eq!(r.text(1), "");
    r.undo(false);
    assert_eq!(r.plain(), "---");
}

#[test]
fn selection_stops_before_media_and_secrets_stay_out_of_plaintext() {
    let mut d = Doc::new(vec![
        paragraph("before"),
        json!({"type":"credentials","alt":"private","entries":[{"password":"secret"}]}),
        paragraph("after"),
        json!({"type":"attachment","name":"C:\\tmp\\doc.txt","data":"private"}),
        json!({"type":"drawing","board":{"elements":[{"type":"table","name":"table","cells":{"A1":"total","B1":"123"}},{"type":"pen","label":"private"}]}}),
    ]);
    assert_eq!(d.plain(), "before\n\nafter\ndoc.txt\ntable\ntotal\n123");
    d.select(p(0, 0), p(4, 100));
    assert_eq!(d.selected(), "before");
    d.replace("new");
    d.select(p(2, 5), p(0, 0));
    assert_eq!(d.selected(), "after");
    d.replace("end");
    assert_eq!(d.body[1]["entries"][0]["password"], "secret");
    d.update(3, json!({"type":"image","alt":"pic","src":"private"}));
    assert_eq!(d.plain(), "new\n\nend\npic\ntable\ntotal\n123");
    d.undo(false);
    assert_eq!(d.body[3]["data"], "private");
}

#[test]
fn move_text_before_or_after_selection_preserves_links_as_one_step() {
    for target in [p(0, 0), p(1, 4), p(2, 1)] {
        let mut d = Doc::new(vec![paragraph("abcd"), paragraph("efgh"), paragraph("xy")]);
        d.select(p(0, 2), p(1, 2));
        d.link("https://example.test/", "");
        let body = d.body.clone();
        let rev = d.revision();
        d.move_text(p(0, 3));
        assert_eq!(d.revision(), rev);
        d.move_text(target);
        assert_eq!(d.selected(), "cd\nef");
        assert!(d.active("href"));
        let moved = d.body.clone();
        d.undo(false);
        assert_eq!(d.body, body);
        d.undo(true);
        assert_eq!(d.body, moved);
        valid(&d)
    }
}

#[test]
fn replace_all_inherits_run_style_and_undoes_code_and_prose_together() {
    let body = vec![
        json!({"type":"paragraph","runs":[{"text":"aя","italic":true},{"text":"!я!"},{"text":"я!b","bold":true}]}),
        json!({"type":"code","language":"go","text":"я! c я!"}),
    ];
    let mut d = Doc::new(body.clone());
    let hits = [
        (p(0, 1), p(0, 4)),
        (p(0, 4), p(0, 7)),
        (p(0, 7), p(0, 10)),
        (p(1, 0), p(1, 3)),
        (p(1, 6), p(1, 9)),
    ];
    d.replace_all(&hits, "x");
    assert_eq!(d.text(0), "axxxb");
    assert_eq!(runs(&d.body[0])[0], json!({"text":"ax","italic":true}));
    assert_eq!(runs(&d.body[0])[2], json!({"text":"xb","bold":true}));
    assert_eq!(d.text(1), "x c x");
    assert_eq!(d.caret, p(0, 2));
    d.undo(false);
    assert_eq!(d.body, body);
    d.replace_all(&hits, "");
    assert_eq!(d.plain(), "ab\n c ");
    d.undo(false);
    assert_eq!(d.body, body);
}

#[test]
fn first_media_is_preserved_and_enter_reuses_following_text() {
    let media = json!({"type":"image","src":"untouched"});
    let mut d = Doc::new(vec![media.clone()]);
    d.enter();
    assert_eq!(d.caret, p(1, 0));
    assert_eq!(d.body.len(), 2);
    d.replace("after");
    let revision = d.revision();
    caret(&mut d, 0, 0);
    d.enter();
    assert_eq!(d.revision(), revision);
    assert_eq!(d.caret, p(1, 0));
    d.insert_paragraph(0);
    d.replace("before");
    assert_eq!(d.plain(), "before\n\nafter");
    assert_eq!(d.body[1], media);
    d.undo(false);
    d.undo(false);
    assert_eq!(d.body[0], media);
    assert_eq!(d.text(1), "after");
    d.insert_paragraph(usize::MAX);
    assert_eq!(d.caret, p(2, 0));
}

#[test]
fn link_fields_preserve_styles_reverse_selection_and_paragraph_boundaries() {
    let code = Doc::new(vec![
        json!({"type":"code","text":"x","runs":[{"text":"old metadata","folderPath":"/tmp"}]}),
    ]);
    assert!(code.run_at(p(0, 0)).is_none());
    assert_eq!(code.link_fields(), ("", String::new()));
    let path = r"D:\Shared\Data";
    let original = vec![
        json!({"type":"paragraph","runs":[{"text":"a"},{"text":"Ш","bold":true,"folderPath":path},{"text":"аг","italic":true,"folderPath":path},{"text":"b"}]}),
        json!({"type":"heading","runs":[{"text":"Next","color":"#11AA33"}]}),
    ];
    let mut d = Doc::new(original.clone());
    caret(&mut d, 0, "aШ".len());
    assert_eq!(d.link_fields(), (path, "Шаг".into()));
    assert_eq!(d.anchor, d.caret);
    assert_eq!(d.revision(), 0);
    caret(&mut d, 0, "aШаг".len());
    assert_eq!(d.link_fields(), ("", String::new()));
    d.select(p(1, 2), p(0, 1));
    assert_eq!(d.link_fields(), ("", String::new()));
    d.link("https://example.test", "do not insert");
    assert_eq!(d.text(0), "aШагb");
    assert_eq!(d.text(1), "Next");
    assert_eq!(runs(&d.body[0])[1]["bold"], true);
    assert_eq!(runs(&d.body[0])[2]["italic"], true);
    assert!(runs(&d.body[0])[2].get("folderPath").is_none());
    assert_eq!(runs(&d.body[1])[0]["href"], "https://example.test");
    assert_eq!(runs(&d.body[1])[0]["color"], "#11AA33");
    assert!(runs(&d.body[1])[1].get("href").is_none());
    d.undo(false);
    assert_eq!(d.body, original);
}

#[test]
fn editing_a_link_replaces_the_whole_mark_and_typing_after_is_plain() {
    let mut d = Doc::new(vec![]);
    d.folder_link(r"C:\work\Project\", "");
    assert_eq!(d.text(0), "Project");
    assert_eq!(
        d.run_at(p(0, 0)).unwrap()["folderPath"],
        r"C:\work\Project\"
    );
    d.replace("!");
    assert_eq!(runs(&d.body[0])[1], json!({"text":"!"}));
    d.select(p(0, 0), p(0, 3));
    d.toggle("bold");
    caret(&mut d, 0, 4);
    d.link("https://example.test/", "");
    let parts = runs(&d.body[0]);
    assert_eq!(
        parts[0],
        json!({"text":"Pro","bold":true,"href":"https://example.test/"})
    );
    assert_eq!(
        parts[1],
        json!({"text":"ject","href":"https://example.test/"})
    );
    assert_eq!(parts[2], json!({"text":"!"}));
    d.undo(false);
    assert!(runs(&d.body[0])[1]["folderPath"].is_string());
    d.insert_paragraph(1);
    d.replace("-");
    d.replace_literal(" ");
    assert_eq!(d.text(1), "- ");
    assert_eq!(list(&d.body[1]), "");
}

#[test]
fn typing_in_different_fields_of_one_block_never_merges_history() {
    let make = |a: &str, b: &str| json!({"type":"drawing","board":{"elements":[{"type":"table","cells":{"A1":a,"B1":b}}]}});
    let mut d = Doc::new(vec![make("", "")]);
    d.update_field(0, make("a", ""), 1);
    d.update_field(0, make("ab", ""), 1);
    d.update_field(0, make("abc", ""), 1);
    d.update_field(0, make("abc", "x"), 2);
    d.update_field(0, make("abc", "xy"), 2);
    d.undo(false);
    assert_eq!(d.body[0], make("abc", ""));
    d.undo(false);
    assert_eq!(d.body[0], make("", ""));
    d.undo(true);
    assert_eq!(d.body[0], make("abc", ""));
    d.undo(true);
    assert_eq!(d.body[0], make("abc", "xy"));
}

#[test]
fn byte_navigation_matches_flat_text_for_split_unicode_and_code() {
    let blocks = [
        json!({"type":"paragraph","runs":[{"text":"Я"},{"text":""},{"text":"🚲","bold":true},{"text":"e\u{301}"}]}),
        json!({"type":"code","text":"a\n🦀Ж"}),
        json!({"type":"credentials","text":"hidden","runs":[{"text":"hidden"}]}),
    ];
    for block in blocks {
        let mut doc = Doc::new(vec![block]);
        let text = doc.text(0);
        for a in 0..=text.len() + 2 {
            for b in 0..=text.len() + 2 {
                doc.select(p(0, a), p(0, b));
                let at = |i: usize| text.floor_char_boundary(i.min(text.len()));
                assert_eq!(doc.anchor.byte, at(a));
                assert_eq!(doc.caret.byte, at(b));
                assert_eq!(doc.selected(), &text[at(a.min(b))..at(a.max(b))]);
            }
        }
        doc.select(p(0, usize::MAX), p(0, 0));
        assert_eq!(doc.selected(), text);
    }
}

#[test]
fn replacing_a_rich_fragment_preserves_unknown_fields_and_field_order() {
    let block = json!({"id":"p","runs":[{"foreign":[1],"text":"a🙂z","bold":true}],"type":"paragraph","future":42});
    let mut doc = Doc::new(vec![block.clone()]);
    doc.select(p(0, 1), p(0, 5));
    doc.replace_literal("б");
    let mut expected = block.clone();
    expected["runs"][0]["text"] = "aбz".into();
    assert_eq!(doc.body[0].to_string(), expected.to_string());
    doc.undo(false);
    assert_eq!(doc.body[0].to_string(), block.to_string());
    assert_eq!(doc.selected(), "🙂");
}

#[test]
fn outdent_matches_enter_and_backspace_and_preserves_a_reversed_selection() {
    for gesture in 0..3 {
        let mut d = Doc::new(vec![
            json!({"type":"paragraph","listStyle":"decimal","runs":[{"text":"Parent"}]}),
            json!({"type":"paragraph","listStyle":"task-choice","indent":1,"runs":[]}),
            paragraph("After"),
        ]);
        caret(&mut d, 1, 0);
        let original = d.body.clone();
        let lift = |d: &mut Doc| match gesture {
            0 => d.enter(),
            1 => d.delete(true),
            _ => d.indent(true),
        };
        lift(&mut d);
        assert_eq!(d.markers(), ["1.", "2.", ""]);
        lift(&mut d);
        assert_eq!(d.markers(), ["1.", "", ""]);
        assert_eq!(d.text(2), "After");
        d.undo(false);
        d.undo(false);
        assert_eq!(d.body, original);
    }
    let mut d = Doc::new(vec![
        json!({"type":"paragraph","listStyle":"decimal","runs":[{"text":"one"}]}),
        json!({"type":"paragraph","listStyle":"bullet","indent":1,"runs":[{"text":"two"}]}),
        json!({"type":"paragraph","listStyle":"task","indent":1,"runs":[{"text":"three"}]}),
        json!({"type":"paragraph","listStyle":"decimal","runs":[{"text":"four"}]}),
    ]);
    let original = d.body.clone();
    d.select(p(3, 0), p(0, 0));
    d.indent(true);
    assert_eq!(d.markers(), ["", "1.", "2.", "3."]);
    assert_eq!(d.body[3], original[3]);
    assert_eq!((d.anchor, d.caret), (p(3, 0), p(0, 0)));
    d.undo(false);
    assert_eq!(d.body, original);
}

#[test]
fn nested_switch_keeps_parents_and_resets_on_style_or_paragraph() {
    let rows = [
        ("decimal", 0),
        ("bullet", 1),
        ("task", 1),
        ("decimal", 0),
        ("parenthesis", 0),
        ("parenthesis", 0),
        ("paragraph", 0),
        ("parenthesis", 0),
        ("decimal", 0),
    ];
    let mut d = Doc::new(rows.iter().map(|_| paragraph("x")).collect());
    for (i, (style, depth)) in rows.into_iter().enumerate() {
        caret(&mut d, i, 0);
        d.style(style);
        for _ in 0..depth {
            d.indent(false)
        }
    }
    assert_eq!(
        d.markers(),
        ["1.", "•", "☐", "2.", "1)", "2)", "", "1)", "1."]
    );
}

#[test]
fn shortcuts_ignore_unfinished_infix_and_composing_markers() {
    for prefix in ["-", "1.", "1)", "[-]"] {
        let mut d = Doc::new(vec![]);
        d.replace(prefix);
        assert_eq!(list(&d.body[0]), "");
        assert_eq!(d.text(0), prefix);
        d.replace_composition(" ", false);
        assert_eq!(list(&d.body[0]), "");
        assert_eq!(d.text(0), format!("{prefix} "));
        let mut d = Doc::new(vec![paragraph("ab")]);
        caret(&mut d, 0, 1);
        d.replace(prefix);
        d.replace(" ");
        assert_eq!(d.text(0), format!("a{prefix} b"));
        assert_eq!(list(&d.body[0]), "");
    }
}

#[test]
fn trailing_widgets_leave_an_editable_paragraph_after_reload() {
    for name in ["image", "attachment", "drawing", "table"] {
        let mut d = Doc::new(vec![paragraph("intro")]);
        caret(&mut d, 0, 5);
        let widget = json!({"type":name, "id":"a"});
        assert_eq!(d.insert(widget.clone()), 1);
        assert_eq!(d.caret, p(2, 0));
        d.replace("end");
        let body = serde_json::from_slice(&serde_json::to_vec(&d.body).unwrap()).unwrap();
        let reloaded = Doc::new(body);
        assert_eq!(reloaded.body[1], widget);
        assert_eq!(reloaded.text(2), "end");
        d.undo(false);
        d.undo(false);
        assert_eq!(d.body, [paragraph("intro")]);
    }
}

#[test]
fn imported_drawing_is_one_reversible_append_after_multiple_gestures() {
    let source = vec![
        paragraph("before"),
        json!({"type":"code","language":"auto","text":"original","extra":{"id":17}}),
    ];
    let mut doc = Doc::new(source.clone());
    doc.replace("new ");
    let previous = doc.body.clone();
    let row = previous.len();
    let selection = (p(0, 5), p(0, 1));
    doc.select(selection.0, selection.1);
    let mut scene = json!({"version":1,"elements":[{"type":"rect","x":1}]});
    assert!(doc.preview_imported_scene(row, Some(&scene)));
    assert_eq!(doc.body.len(), row + 1);
    assert_eq!(doc.body[row]["board"], scene);
    assert_eq!(doc.past.len(), 1);
    assert!(doc.preview_imported_scene(row, None));
    assert_eq!(doc.body, previous);
    // Child redo, then one more edit to the very same block.
    assert!(doc.preview_imported_scene(row, Some(&scene)));
    scene["elements"][0]["x"] = 42.into();
    assert!(doc.preview_imported_scene(row, Some(&scene)));
    doc.finish_imported_scene(row);
    let mut expected = previous.clone();
    expected.push(json!({
        "type":"drawing","presentation":"drawing","sourceFormat":"excalidraw","board":scene
    }));
    assert_eq!(doc.body, expected);
    assert_eq!((doc.anchor, doc.caret), selection);
    assert_eq!(doc.past.len(), 2);

    let mut reopened = Doc::new(doc.body.clone());
    assert!(reopened.resume_history(doc, |_| None));
    reopened.undo(false);
    assert_eq!(reopened.body, previous);
    assert_eq!((reopened.anchor, reopened.caret), selection);
    reopened.undo(false);
    assert_eq!(reopened.body, source);
    reopened.undo(true);
    reopened.undo(true);
    assert_eq!(reopened.body, expected);
    assert_eq!((reopened.anchor, reopened.caret), selection);
}

#[test]
fn untouched_or_fully_undone_import_preserves_parent_redo() {
    let original = vec![paragraph("source")];
    let mut doc = Doc::new(original.clone());
    doc.replace("edit ");
    let redone = doc.body.clone();
    doc.undo(false);
    let row = doc.body.len();
    let revision = doc.revision();
    assert!(!doc.preview_imported_scene(row, None));
    doc.finish_imported_scene(row);
    assert_eq!(doc.revision(), revision);
    assert!(doc.can_undo(true));

    let scene = json!({"version":1,"elements":[]});
    assert!(doc.preview_imported_scene(row, Some(&scene)));
    assert!(doc.preview_imported_scene(row, None));
    doc.finish_imported_scene(row);
    assert_eq!(doc.body, original);
    assert!(doc.at_initial_state());
    doc.undo(true);
    assert_eq!(doc.body, redone);
}
