//! Keep the document transaction separate from the shared matcher.
use crate::editor_doc::{Doc, Pos, PreparedEdit};
use regex::Regex;
pub(super) use videron_map::note_find::Options;
use videron_map::note_find::{ReplacementPart, Template};

pub(super) fn replace(
    doc: &mut Doc,
    hits: &[(Pos, Pos)],
    pattern: Option<&Regex>,
    template: &str,
    preserve_case: bool,
) -> Result<bool, &'static str> {
    if hits.is_empty() {
        return Ok(false);
    }
    let mut recipe = Template::new(pattern, template, hits.len())?.preserve_case(preserve_case);
    if let Some(literal) = recipe.literal() {
        return Ok(doc.replace_all(hits, literal));
    }
    let mut edits = Vec::<PreparedEdit>::with_capacity(hits.len());
    for group in hits.chunk_by(|(a, _), (b, _)| a.row == b.row) {
        let row = group[0].0.row;
        if row >= doc.body.len() {
            return Err("Повторите поиск");
        }
        let text = recipe.needs_context().then(|| doc.text(row));
        for &(start, end) in group {
            if end.row != row {
                return Err("Повторите поиск");
            }
            let span = start.byte..end.byte;
            let source = text.as_deref().unwrap_or_default();
            let parts = recipe.expand(source, span.clone())?;
            if preserve_case
                && let [ReplacementPart::Literal(value)] = parts.as_slice()
                && source.get(span) == Some(value.as_str())
            {
                continue;
            }
            edits.push(((start, end), parts));
        }
    }
    Ok(doc.replace_prepared(&edits))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn hit(row: usize, s: &str) -> (Pos, Pos) {
        (Pos { row, byte: 0 }, Pos { row, byte: s.len() })
    }

    #[test]
    fn preserve_case_reorders_unicode_captures_keeps_runs_and_undoes_once() {
        let body = vec![
            json!({"type":"paragraph","listStyle":"task","taskState":"done","runs":[
                {"text":"İ","bold":true}, {"text":"z ","color":"#404040"},
                {"text":"ß","href":"https://example.test"}, {"text":"eta","italic":true}
            ]}),
            json!({"type":"credentials","entries":[{"password":"unchanged"}]}),
            json!({"type":"code","text":"КОТ ПЁС","language":"txt"}),
        ];
        let mut doc = Doc::new(body.clone());
        let re = Regex::new(r"(?<first>\w+) (\w+)").unwrap();
        let hits = [hit(0, "İz ßeta"), hit(2, "КОТ ПЁС")];
        assert!(replace(&mut doc, &hits, Some(&re), "$2 $<first>!", true).unwrap());
        assert_eq!(doc.text(0), "SSeta i\u{307}z!");
        assert_eq!(doc.caret.byte, doc.text(0).len());
        assert_eq!(doc.body[0]["taskState"], "done");
        assert_eq!(
            doc.body[0]["runs"],
            json!([
                {"text":"SS","href":"https://example.test"},
                {"text":"eta","italic":true},
                {"text":" i\u{307}","bold":true},
                {"text":"z","color":"#404040"},
                {"text":"!","bold":true}
            ])
        );
        assert_eq!(doc.body[1], body[1]);
        assert_eq!(doc.text(2), "ПЁС КОТ!");
        doc.undo(false);
        assert_eq!(doc.body, body);
        assert!(!doc.can_undo(false));
        doc.undo(true);
        assert_eq!(doc.text(0), "SSeta i\u{307}z!");
    }

    #[test]
    fn preserve_case_ignores_unchanged_styled_matches_and_rejects_stale_hits() {
        let body = vec![
            json!({"type":"heading","runs":[{"text":"КО","bold":true},{"text":"Т","italic":true}]}),
            json!({"type":"code","text":"КОТ!"}),
        ];
        let mut doc = Doc::new(body.clone());
        assert!(!replace(&mut doc, &[hit(0, "КОТ")], None, "кот", true).unwrap());
        assert_eq!(doc.body, body);
        assert!(!doc.can_undo(false));
        assert!(replace(&mut doc, &[hit(0, "КОТ"), hit(7, "КОТ")], None, "пёс", true).is_err());
        assert_eq!(doc.body, body);
        assert!(
            replace(
                &mut doc,
                &[hit(0, "КОТ"), hit(1, "КОТ!")],
                None,
                "кот",
                true
            )
            .unwrap()
        );
        assert_eq!(doc.caret.row, 1);
        assert_eq!(doc.body[0], body[0]);
        doc.undo(false);
        assert_eq!(doc.body, body);
    }
}
