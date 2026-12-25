//! Replacement ranges are UTF-8 byte offsets in the original block. Captures
//! may be repeated or reordered without changing their inline formatting.
use super::*;

use videron_map::note_find::{ReplacementPart, Row};
pub(crate) type PreparedEdit = (Selection, Vec<ReplacementPart>);

impl Doc {
    pub fn replace_all(&mut self, hits: &[Selection], text: &str) -> bool {
        let literal = [ReplacementPart::Literal(text.to_owned())];
        self.replace_ranges(hits.iter().map(|&hit| (hit, literal.as_slice())))
    }

    pub(crate) fn replace_prepared(&mut self, edits: &[PreparedEdit]) -> bool {
        self.replace_ranges(edits.iter().map(|(hit, parts)| (*hit, parts.as_slice())))
    }

    // Validate all edits before touching the document or either history stack.
    // Rebuild each row once and commit the entire set in a single undo step.
    fn replace_ranges<'a>(
        &mut self,
        edits: impl Iterator<Item = (Selection, &'a [ReplacementPart])>,
    ) -> bool {
        let mut edits = edits.peekable();
        let mut changes = Vec::new();
        let mut focus = None;
        let mut previous = None;
        while let Some(&((start, _), _)) = edits.peek() {
            let at = start.row;
            let Some(block) = self.body.get(at) else {
                return false;
            };
            if previous.is_some_and(|row| row >= at) || (!prose(block) && kind(block) != "code") {
                return false;
            }
            previous = Some(at);
            let text = self.text(at);
            let mut row = Row::new(block, &text);
            while let Some(&((a, b), parts)) = edits.peek()
                && a.row == at
            {
                if b.row != at {
                    return false;
                }
                let Some(byte) = row.edit(a.byte..b.byte, parts) else {
                    return false;
                };
                focus.get_or_insert(Pos { row: at, byte });
                edits.next();
            }
            if let Some(next) = row.finish(block) {
                changes.push(Change::Replace {
                    at,
                    len: 1,
                    blocks: vec![next],
                });
            }
        }
        if changes.is_empty() {
            return false;
        }
        let p = focus.unwrap();
        self.commit(changes, (p, p), None);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ReplacementPart::{Capture, Literal};

    fn p(row: usize, byte: usize) -> Pos {
        Pos { row, byte }
    }

    #[test]
    fn reordered_groups_keep_links_colors_and_code_in_one_history_step() {
        let body = vec![
            json!({"type":"paragraph","listStyle":"task","taskState":"done","indent":2,"runs":[
                {"text":" А","bold":true,"color":"#321321"},
                {"text":"Б","italic":true,"custom":{"level":2}},
                {"text":" "},
                {"text":"да!","href":"https://example.test/"},
                {"text":"  "}
            ]}),
            json!({"type":"credentials","entries":[{"password":"unchanged"}]}),
            json!({"type":"code","language":"rust","text":"let x = 1;"}),
        ];
        let mut d = Doc::new(body.clone());
        d.select(p(0, 10), p(0, 1));
        assert!(d.replace_prepared(&[
            (
                (p(0, 1), p(0, 10)),
                vec![
                    Capture(6..10),
                    Literal(": ".into()),
                    Capture(1..5),
                    Literal("/".into()),
                    Capture(6..10)
                ]
            ),
            (
                (p(2, 4), p(2, 9)),
                vec![Capture(8..9), Literal("=".into()), Capture(4..5)]
            ),
        ]));
        let mut expected = body.clone();
        expected[0]["runs"] = json!([
            {"text":" ","bold":true,"color":"#321321"},
            {"text":"да","href":"https://example.test/"},
            {"text":": А","bold":true,"color":"#321321"},
            {"text":"Б","italic":true,"custom":{"level":2}},
            {"text":"/","bold":true,"color":"#321321"},
            {"text":"да!","href":"https://example.test/"},
            {"text":"  "}
        ]);
        expected[2]["text"] = "let 1=x;".into();
        assert_eq!(d.body, expected);
        let focus = p(0, " да: АБ/да".len());
        assert_eq!((d.anchor, d.caret), (focus, focus));
        d.undo(false);
        assert_eq!(d.body, body);
        assert_eq!((d.anchor, d.caret), (p(0, 10), p(0, 1)));
        assert!(!d.can_undo(false));
        d.undo(true);
        assert_eq!(d.body, expected);
        assert_eq!((d.anchor, d.caret), (focus, focus));
    }

    #[test]
    fn identity_and_invalid_input_leave_format_selection_and_redo_alone() {
        let body = vec![
            json!({"type":"heading","runs":[{"text":"Я","bold":true},{"text":""},{"text":"!","italic":true}]}),
            json!({"type":"code","text":"Я!"}),
            json!({"type":"credentials","entries":[]}),
        ];
        let mut d = Doc::new(body.clone());
        d.select(p(0, 3), p(0, 2));
        d.replace_literal("?");
        d.undo(false);
        let before = d.revision();
        assert!(!d.replace_all(&[(p(0, 0), p(0, 3))], "Я!"));
        assert!(!d.replace_prepared(&[((p(0, 0), p(0, 3)), vec![Capture(0..3)])]));
        let first = ((p(0, 0), p(0, 2)), vec![Literal("Y".into())]);
        for invalid in [
            ((p(1, 0), p(1, 2)), vec![Capture(0..1)]),
            ((p(1, 0), p(1, 2)), vec![Capture(0..3)]),
            ((p(1, 0), p(1, 1)), vec![]),
            ((p(1, 3), p(1, 2)), vec![]),
            ((p(0, 0), p(0, 2)), vec![]),
            ((p(2, 0), p(2, 2)), vec![]),
            ((p(1, 0), p(2, 2)), vec![]),
        ] {
            assert!(!d.replace_prepared(&[first.clone(), invalid]));
        }
        assert_eq!(d.revision(), before);
        assert_eq!(d.body, body);
        assert_eq!((d.anchor, d.caret), (p(0, 3), p(0, 2)));
        d.undo(true);
        assert_eq!(d.text(0), "Я?");
    }

    #[test]
    fn thousands_of_adjacent_matches_rebuild_one_run_once() {
        let original = "я🙂".repeat(10_000);
        let mut d = Doc::new(vec![
            json!({"type":"quote","runs":[{"text":original,"underline":true}]}),
        ]);
        let edits: Vec<_> = (0..original.len())
            .step_by("я🙂".len())
            .map(|i| {
                (
                    (p(0, i), p(0, i + 6)),
                    vec![Capture(i + 2..i + 6), Capture(i..i + 2)],
                )
            })
            .collect();
        assert!(d.replace_prepared(&edits));
        assert_eq!(runs(&d.body[0]).len(), 1);
        assert_eq!(d.body[0]["runs"][0]["underline"], true);
        assert_eq!(d.text(0), "🙂я".repeat(10_000));
        assert_eq!(d.past.len(), 1);
        assert_eq!(d.past[0].changes.len(), 1);
        d.undo(false);
        assert_eq!(d.text(0), original);
    }
}
