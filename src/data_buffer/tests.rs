use super::*;

fn reference_lines(s: &str) -> Vec<Range<usize>> {
    let mut at = 0;
    let mut rows = Vec::new();
    while let Some(next) = s[at..].find(['\r', '\n']) {
        let end = at + next;
        rows.push(at..end);
        at = end + if s[end..].starts_with("\r\n") { 2 } else { 1 };
    }
    rows.push(at..s.len());
    rows
}

fn assert_matches(doc: &Buffer, s: &str) {
    doc.0.check();
    assert_eq!(doc.len(), s.len());
    assert_eq!(doc.is_empty(), s.is_empty());
    assert_eq!(doc.text(), s);
    let mut at = 0;
    doc.for_each_chunk(|chunk| {
        assert!(!chunk.is_empty());
        assert_eq!(chunk, &s[at..at + chunk.len()]);
        at += chunk.len();
    });
    assert_eq!(at, s.len());
    assert!(doc.range_eq(0..s.len(), s));
    let rows = reference_lines(s);
    assert_eq!(doc.line_count(), rows.len());
    for (n, r) in rows.iter().enumerate() {
        assert_eq!(doc.line_range(n), *r);
        assert_eq!(doc.line(n), s[r.clone()]);
        assert_eq!(doc.line_of(r.start), n);
        assert_eq!(doc.line_of(r.end), n);
        if let Some(next) = rows.get(n + 1) {
            assert_eq!(doc.newline(n), &s[r.end..next.start]);
            assert_eq!(doc.next(r.end), next.start);
            assert_eq!(doc.prev(next.start), r.end);
        }
    }
}

#[test]
fn mixed_endings_and_utf16_keep_native_and_logical_positions_distinct() {
    let s = "🦀 со\u{0301}н\r\n好\r🔎\n\r\n\nend\r";
    let doc = Buffer::new(s.to_owned());
    assert_matches(&doc, s);
    for (i, c) in s.char_indices() {
        let units = s[..i].encode_utf16().count();
        assert_eq!(doc.byte_to_utf16(i), units);
        assert_eq!(doc.utf16_to_byte(units), i);
        if c.len_utf16() == 2 {
            assert_eq!(doc.utf16_to_byte(units + 1), i);
        }
        for mid in 1..c.len_utf8() {
            assert_eq!(doc.byte_to_utf16(i + mid), units);
            assert_eq!(doc.char_at(i + mid), None);
            assert_eq!(doc.next(i + mid), i + c.len_utf8());
            assert_eq!(doc.prev(i + mid), i);
        }
        let (row, col) = doc.position(i);
        let cursor = i.min(doc.line_end(row));
        assert_eq!(doc.offset(row, col), cursor);
        assert_eq!(col, s[doc.line_start(row)..cursor].chars().count());
        assert_eq!(doc.char_at(i), Some(c));
    }
    assert_eq!(doc.offset(usize::MAX, usize::MAX), s.len());
    assert_eq!(doc.utf16_to_byte(usize::MAX), s.len());
    assert_eq!(doc.byte_to_utf16(usize::MAX), s.encode_utf16().count());
    assert_eq!(doc.line(usize::MAX), "");
    assert_eq!(doc.prev(0), 0);
    assert_eq!(doc.next(usize::MAX), s.len());
}

#[test]
fn edits_at_leaf_joins_recompute_crlf_while_preserving_old_snapshot() {
    // Force a potential rope boundary exactly inside CRLF or after a lone CR.
    let mut s = format!("{}\r\n{}", "a".repeat(4095), "b".repeat(4095));
    let mut doc = Buffer::from(s.as_str());
    assert_matches(&doc, &s);
    let initial = doc.clone();
    assert!(Arc::ptr_eq(&initial.0, &doc.0));
    for (at, repl) in [
        (4096..4096, "𐤀"),
        (4096..4100, ""),
        (4095..4097, "\r"),
        (4096..4096, "\n"),
        (0..8192, ""),
    ] {
        assert!(doc.replace(at.clone(), repl));
        s.replace_range(at, repl);
        assert_matches(&doc, &s);
    }
    assert_eq!(initial.line_count(), 2);
    assert_eq!(initial.line(1), "b".repeat(4095));
    assert_eq!(doc.line_count(), 1);
    assert_eq!(doc.newline(0), "\n");
    assert_eq!(doc.position(0), (0, 0));
    assert!(doc.replace(0..0, "\r\n"));
    assert_matches(&doc, "\r\n");
}

#[test]
fn utf8_crossing_every_sampling_boundary_and_bulk_splice() {
    // The UTF-8 sample at 256, 512… can fall inside any continuation byte.
    let mut source = String::from("a\r\nb");
    let mut doc = Buffer::from(source.as_str());
    let insert = format!("\n{}\r", ("🪴中".repeat(36) + "🚗z").repeat(96));
    assert!(doc.replace(2..2, &insert));
    source.insert_str(2, &insert);
    assert_matches(&doc, &source);
    let mut units = 0;
    let mut col = 0;
    for (byte, c) in source.char_indices() {
        assert_eq!(doc.byte_to_utf16(byte), units);
        assert_eq!(doc.utf16_to_byte(units), byte);
        if c.len_utf16() == 2 {
            assert_eq!(doc.utf16_to_byte(units + 1), byte);
        }
        units += c.len_utf16();
        match c {
            '\r' | '\n' => col = 0,
            _ => {
                let (row, actual) = doc.position(byte);
                assert_eq!(col, actual);
                assert_eq!(doc.offset(row, col), byte);
                col += 1;
            }
        }
    }
}

#[test]
fn horizontal_clipping_in_long_tsv_rows_includes_partial_tabs() {
    for field in ["a\t", "中🧭\t"] {
        let line = field.repeat(10_000);
        let mut doc = Buffer::new(format!("begin\t\r\n{line}\n\t"));
        let start = doc.line_start(1);
        let mut col = 0;
        for (byte, c) in line.char_indices() {
            assert_eq!(doc.display_column(start + byte), col);
            for _ in 0..if c == '\t' { 4 } else { 1 } {
                assert_eq!(doc.display_offset(1, col), start + byte);
                col += 1;
            }
        }
        assert_eq!(doc.display_offset(1, usize::MAX), doc.line_end(1));
        assert_eq!(doc.display_column(doc.len()), 4);
        assert!(doc.replace(start..start, "\t"));
        assert_eq!(doc.display_column(doc.line_end(1)), col + 4);
        assert_eq!(doc.position(doc.line_end(1)).1, line.chars().count() + 1);
    }
}

#[test]
fn replacing_a_stale_or_identical_range_never_creates_a_revision() {
    let mut doc = Buffer::from("ёж🐾");
    let old = doc.clone();
    assert!(!doc.replace(0..1, "!"));
    assert!(!doc.replace(10..10, "!"));
    assert!(!doc.replace(Range { start: 4, end: 2 }, "!"));
    assert!(!doc.replace(0..doc.len(), "ёж🐾"));
    assert!(!doc.replace(4..4, ""));
    assert!(Arc::ptr_eq(&old.0, &doc.0));
    assert!(!doc.range_eq(0..3, "123"));
    assert!(!doc.range_eq(0..8, "12345678"));
    assert!(!doc.is_char_boundary(usize::MAX));
}

#[test]
fn shuffled_edits_keep_the_same_bytes_lines_and_coordinates_as_a_flat_string() {
    let mut state = 123u64;
    let mut random = |n: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((state >> 32) as usize) % n
    };
    let mut text = "abc🌱\n1234\rтест\r\n".repeat(1000);
    let mut doc = Buffer::from(text.as_str());
    for step in 0..2500 {
        let start = match step % 5 {
            0 => 0,
            1 => text.len(),
            _ => text.floor_char_boundary(random(text.len() + 1)),
        };
        let end = text.ceil_char_boundary((start + random(43)).min(text.len()));
        let piece = ["a", "中\n", "Пример\r", "🧭🌊", "", "\r\n", "\n"][random(7)];
        let replacement = piece.repeat(if step % 127 == 0 { 750 } else { random(7) });
        assert_eq!(doc.slice(start..end), text[start..end]);
        assert_eq!(
            doc.replace(start..end, &replacement),
            text[start..end] != replacement
        );
        text.replace_range(start..end, &replacement);
        let i = text.floor_char_boundary(random(text.len() + 1));
        let units = text[..i].encode_utf16().count();
        assert_eq!(doc.byte_to_utf16(i), units);
        assert_eq!(doc.utf16_to_byte(units), i);
        let (row, col) = doc.position(i);
        assert_eq!(doc.offset(row, col), i.min(doc.line_end(row)));
        if step % 127 == 0 {
            assert_matches(&doc, &text);
        }
    }
    assert_matches(&doc, &text);
}

#[test]
fn long_single_line_has_logarithmic_position_queries_and_survives_history_json() {
    let s = "𐤀あB".repeat(100_000);
    let doc = Buffer::from(s.as_str());
    assert_eq!(doc.line_count(), 1);
    assert_eq!(doc.position(s.len()), (0, 300_000));
    assert_eq!(doc.offset(0, 299_999), s.len() - 1);
    assert_eq!(doc.byte_to_utf16(s.len() - 1), 399_999);
    assert_eq!(doc.utf16_to_byte(399_999), s.len() - 1);
    assert!(doc.0.size.chars < s.len());
    let json = serde_json::to_string(&doc).unwrap();
    assert_eq!(json, serde_json::to_string(&s).unwrap());
    let restored: Buffer = serde_json::from_str(&json).unwrap();
    assert_matches(&restored, &s);
}
