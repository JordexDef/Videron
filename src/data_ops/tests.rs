use super::Operation::*;
use super::*;
use std::fmt::Write;

fn apply(source: &str, selection: Range<usize>, op: Operation) -> String {
    let mut result = source.to_owned();
    if let Some(change) = transform(source, selection, op, &AtomicBool::new(false)).unwrap() {
        assert_ne!(&source[change.range.clone()], change.text);
        result.replace_range(change.range, &change.text);
    }
    result
}

#[test]
fn same_text_and_cancelled_work_have_distinct_results() {
    for op in [Ascending, Descending, Unique, NonEmpty, Trim] {
        assert_eq!(transform("", 0..0, op, &AtomicBool::new(false)), Ok(None));
        assert_eq!(
            transform("  ", 0..0, op, &AtomicBool::new(true)),
            Err(CANCELLED)
        );
    }
    assert_eq!(
        transform("Я", 0..1, Ascending, &AtomicBool::new(false)),
        Err(INVALID)
    );
    assert_eq!(
        transform("test", 0..9, Ascending, &AtomicBool::new(false)),
        Err(INVALID)
    );
}

#[test]
fn selection_expands_to_whole_physical_lines() {
    let source = "top\r\n z\ra\nend";
    assert_eq!(line_span(source, 6..10).unwrap(), 5..10);
    assert_eq!(line_span(source, 6..9).unwrap(), 5..10);
    assert_eq!(line_span(source, 5..6).unwrap(), 5..8);
    assert_eq!(line_span(source, 6..6).unwrap(), 0..source.len());
    assert_eq!(line_span(source, 4..5).unwrap(), 0..5);
    assert_eq!(line_span(source, 2..4).unwrap(), 0..5);
    assert_eq!(apply(source, 6..8, Trim), "top\r\nz\ra\nend");
    assert_eq!(
        apply("z\r\nb\r\na\r\nc", 3..9, Ascending),
        "z\r\na\r\nb\r\nc"
    );
    assert_eq!(apply("я\nβ\nβ\nф", 3..9, Unique), "я\nβ\nф");
}

#[test]
fn natural_keys_and_stability_match_the_frontend() {
    let source = "файл10\r\nфайл2\r\nфайл02\r\nфайл1\r\n";
    assert_eq!(
        apply(source, 0..0, Ascending),
        "файл1\r\nфайл2\r\nфайл02\r\nфайл10\r\n"
    );
    assert_eq!(
        apply(source, 0..0, Descending),
        "файл10\r\nфайл2\r\nфайл02\r\nфайл1\r\n"
    );
    assert_eq!(apply("c\r\nb\ra\n", 0..0, Ascending), "a\r\nb\rc\n");
    assert_eq!(
        apply("ё\nЕ\nЁ\nе\nItem10\nitem2\nЖ", 0..0, Ascending),
        "е\nЕ\nё\nЁ\nЖ\nitem2\nItem10"
    );
    assert_eq!(
        apply(
            "a10000000000000000000000000000\na11\na1b3\na1b2",
            0..0,
            Ascending
        ),
        "a1b2\na1b3\na11\na10000000000000000000000000000"
    );
}

#[test]
fn exact_first_occurrence_and_eof_state_are_retained() {
    for (input, expected) in [
        (" a\na\na\n a\n\n\n", " a\na\n\n"),
        ("a\r\nb\nc\ra", "a\r\nb\nc"),
        ("a\r\nb\na\rc\n", "a\r\nb\nc\n"),
        ("\n\n", "\n"),
        ("A\na\nA", "A\na"),
    ] {
        assert_eq!(apply(input, 0..0, Unique), expected);
    }
    assert_eq!(apply(" a \r\n\t\nb\r c  ", 0..0, Trim), "a\r\n\nb\rc");
    assert_eq!(apply(" \r\n\t\r a \n  ", 0..0, NonEmpty), " a ");
    assert_eq!(apply("\rfirst\r\rlast\r", 0..0, NonEmpty), "first\rlast\r");
    assert_eq!(apply("\r\n\t\n \r", 0..0, NonEmpty), "");
    assert_eq!(
        apply("\u{feff} 🐋 a  b\u{a0}\n\u{85}", 0..0, Trim),
        "🐋 a  b\n\u{85}"
    );
}

#[test]
fn cr_and_lf_around_empty_values_do_not_fuse() {
    assert_eq!(apply("a\r  \nb", 0..0, Trim), "a\r\r\nb");
    assert_eq!(apply("a\ra\n\nb", 0..0, Unique), "a\r\r\nb");
    assert_eq!(apply("\ra\n\nb", 0..0, Ascending), "\r\r\na\nb");
    // The pair of breaks can straddle the edited range too.
    assert_eq!(apply("a\r  \nb", 2..3, Trim), "a\r\r\nb");
    assert_eq!(apply("a\r  \n\nb", 2..3, NonEmpty), "a\r\r\nb");
}

#[test]
fn fixed_file_extensions_do_not_change_numeric_order_or_collapse_equal_ids() {
    let source = (0..10000)
        .rev()
        .map(|n| format!("файл-{:05}.txt", n / 2))
        .collect::<Vec<_>>()
        .join("\n");
    let sorted = apply(&source, 0..0, Ascending);
    assert!(sorted.starts_with("файл-00000.txt\nфайл-00000.txt\nфайл-00001.txt"));
    assert_eq!(apply(&sorted, 0..0, Descending), source);
    let sample = "x".repeat(511);
    assert_eq!(
        apply(&format!("{sample}\r\na\rb\n"), 0..0, Ascending),
        format!("a\r\nb\r{sample}\n")
    );
}

#[test]
fn sorted_ids_match_a_stable_reference_across_radix_passes_and_fallback() {
    let mut rows: Vec<_> = (0..18001u64)
        .map(|i| {
            let n = (i * 991) % 997;
            format!("заказ-{}{n}", if i % 3 == 0 { "" } else { "0" })
        })
        .collect();
    for variant in 0..3 {
        if variant == 1 {
            rows[84] = "заказ-999999999999999".into();
        }
        if variant == 2 {
            rows[924] = "заказ-12345678901234567890".into();
            rows[84] = "ложка".into();
        }
        let source = rows.join("\r");
        for op in [Ascending, Descending] {
            let mut reference = rows.clone();
            reference.sort_by_key(|s| {
                let key = s
                    .strip_prefix("заказ-")
                    .map(|n| n.parse::<u64>().unwrap())
                    .unwrap_or(u64::MAX);
                if op == Descending { !key } else { key }
            });
            assert_eq!(apply(&source, 0..0, op), reference.join("\r"));
        }
    }
    let mut sequence = String::new();
    for n in (0..8192).rev() {
        writeln!(&mut sequence, "x{}", n * 256).unwrap();
    }
    assert!(apply(&sequence, 0..0, Ascending).starts_with("x0\nx256\nx512\n"));
}
