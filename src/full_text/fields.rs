//! Search visible fields in source order. Never walk arbitrary JSON or use
//! cached summaries in place of a structured body (they can contain old text).
use super::{Budget, Field, Kind, Target};
use crate::{legacy_note::private, legacy_table::coordinates};
use serde_json::Value;

pub(super) fn kind(note: &Value) -> Kind {
    match note["type"].as_str() {
        Some("canvas") => Kind::Canvas,
        Some("data") => Kind::Data,
        Some("quick") => Kind::Quick,
        _ => Kind::Text,
    }
}

/// Only title normalization, tag prefixes and attachment paths can change
/// byte offsets relative to the original source.
pub(super) struct Part<'a> {
    pub target: Target,
    pub text: &'a str,
    pub original: Option<&'a str>,
}

impl<'a> Part<'a> {
    fn new(target: Target, text: &'a str) -> Self {
        Self {
            target,
            text,
            original: None,
        }
    }
}

/// Proof that the borrowed record is searchable. Both entry points check the
/// whole note once, even when title, body and tags are all requested. Nested
/// records are still checked independently as we walk the document.
#[derive(Clone, Copy)]
pub(super) struct Visible<'a>(&'a Value);

impl<'a> Visible<'a> {
    pub(super) fn new(note: &'a Value) -> Option<Self> {
        (!private(note) && note["locked"] != true).then_some(Self(note))
    }
}

pub(super) fn each(
    visible: Visible<'_>,
    scope: Field,
    cursor: Option<Target>,
    budget: &Budget<'_>,
    mut emit: impl FnMut(Part<'_>) -> bool,
) {
    let note = visible.0;
    if matches!(scope, Field::Title | Field::All) && matches!(cursor, None | Some(Target::Title)) {
        let title = crate::legacy_note::display_title(note);
        let raw = note["title"].as_str().unwrap_or_default();
        let original = (!std::ptr::eq(title.as_ref(), raw)).then_some(raw);
        if !emit(Part {
            target: Target::Title,
            text: title.as_ref(),
            original,
        }) {
            return;
        }
    }
    if matches!(scope, Field::Body | Field::All)
        && !matches!(cursor, Some(Target::Tag(_)))
        && !visit(visible, cursor, &mut emit)
    {
        return;
    }
    if matches!(scope, Field::Tags | Field::All) {
        let Some(tags) = note["tags"].as_array() else {
            return;
        };
        let start = if let Some(Target::Tag(i)) = cursor {
            i
        } else {
            0
        };
        for (index, tag) in tags.iter().enumerate().skip(start) {
            if budget.check().is_err() {
                return;
            }
            let Some(tag) = tag.as_str() else {
                continue;
            };
            let text = format!("#{}", tag.trim_start_matches('#'));
            if !emit(Part {
                target: Target::Tag(index),
                text: &text,
                original: Some(tag),
            }) {
                return;
            }
        }
    }
}

/// A false callback stops traversal even inside an embedded board. Only a
/// paragraph split by formatting needs a temporary contiguous string.
fn visit(
    Visible(note): Visible<'_>,
    cursor: Option<Target>,
    emit: &mut impl FnMut(Part<'_>) -> bool,
) -> bool {
    match note["type"].as_str() {
        Some("data") => field(&note["dataText"], Target::Data, emit),
        Some("canvas") => scene(&note["board"], None, cursor, emit),
        None | Some("text" | "quick") => match note.get("body") {
            Some(Value::Array(body)) if !body.is_empty() => blocks(body, None, cursor, emit),
            None | Some(Value::Array(_)) => field(&note["plain"], Target::Plain, emit),
            _ => true,
        },
        _ => true,
    }
}

fn field(value: &Value, target: Target, emit: &mut impl FnMut(Part<'_>) -> bool) -> bool {
    value
        .as_str()
        .is_none_or(|s| s.is_empty() || emit(Part::new(target, s)))
}

fn paragraph(block: &Value, target: Target, emit: &mut impl FnMut(Part<'_>) -> bool) -> bool {
    let Some(runs) = block["runs"].as_array() else {
        return true;
    };
    if let [run] = runs.as_slice() {
        return private(run) || field(&run["text"], target, emit);
    }
    let mut text = String::new();
    for run in runs {
        if private(run) {
            return true;
        }
        let Some(part) = run["text"].as_str() else {
            return true;
        };
        text.push_str(part);
    }
    text.is_empty() || emit(Part::new(target, &text))
}

#[derive(Clone, Copy)]
struct Element {
    block: Option<usize>,
    element: usize,
}

impl Element {
    fn at(self, sub: Option<usize>, cell: Option<(usize, usize)>) -> Target {
        Target::Canvas {
            block: self.block,
            element: self.element,
            sub,
            cell,
        }
    }
}

fn blocks(
    body: &[Value],
    host: Option<Element>,
    cursor: Option<Target>,
    emit: &mut impl FnMut(Part<'_>) -> bool,
) -> bool {
    // Subsequent pages resume directly at the relevant block, avoiding
    // reconstruction of formatted paragraphs that were already scanned.
    let start = match (host, cursor) {
        (None, Some(Target::Block(i) | Target::Canvas { block: Some(i), .. })) => i,
        (
            Some(host),
            Some(Target::Canvas {
                block,
                element,
                sub: Some(i),
                ..
            }),
        ) if host.block == block && host.element == element => i,
        _ => 0,
    };
    body.iter().enumerate().skip(start).all(|(index, block)| {
        if private(block) || block.get("folderPath").is_some() {
            return true;
        }
        let target = host.map_or(Target::Block(index), |e| e.at(Some(index), None));
        match block["type"].as_str() {
            Some("paragraph" | "heading" | "subheading" | "quote") => {
                paragraph(block, target, emit)
            }
            Some("code") => field(&block["text"], target, emit),
            Some("image") => field(&block["alt"], target, emit),
            Some("attachment") => block["name"].as_str().is_none_or(|original| {
                let name = original.rsplit(['/', '\\']).next().unwrap_or_default();
                name.is_empty()
                    || emit(Part {
                        target,
                        text: name,
                        original: Some(original),
                    })
            }),
            Some("drawing") if host.is_none() => scene(
                block.get("board").unwrap_or(block),
                Some(index),
                cursor,
                emit,
            ),
            _ => true,
        }
    })
}

fn scene(
    board: &Value,
    block: Option<usize>,
    cursor: Option<Target>,
    emit: &mut impl FnMut(Part<'_>) -> bool,
) -> bool {
    if private(board) {
        return true;
    }
    let Some(elements) = board["elements"].as_array() else {
        return true;
    };
    let start = match cursor {
        Some(Target::Canvas {
            block: owner,
            element,
            ..
        }) if owner == block => element,
        _ => 0,
    };
    elements.iter().enumerate().skip(start).all(|(element, e)| {
        // A locked shape is still visible. The lock only prevents editing it.
        if private(e) || e.get("folderPath").is_some() || e["isDeleted"] == true {
            return true;
        }
        let host = Element { block, element };
        let target = host.at(None, None);
        match e["type"].as_str() {
            Some("text") => match e.get("body") {
                Some(Value::Array(body)) if !body.is_empty() => {
                    blocks(body, Some(host), cursor, emit)
                }
                None | Some(Value::Array(_) | Value::Null) => field(&e["text"], target, emit),
                _ => true,
            },
            Some("rect" | "ellipse" | "diamond") => field(&e["label"], target, emit),
            Some("image") => field(&e["alt"], target, emit),
            Some("table") => table(e, host, emit),
            _ => true,
        }
    })
}

fn table(sheet: &Value, host: Element, emit: &mut impl FnMut(Part<'_>) -> bool) -> bool {
    if !field(&sheet["name"], host.at(None, None), emit) {
        return false;
    }
    let Some(cells) = sheet["cells"].as_object() else {
        return true;
    };
    let rows = sheet["rows"].as_f64().unwrap_or(5.).clamp(1., 500.) as usize;
    let cols = sheet["cols"].as_f64().unwrap_or(4.).clamp(1., 52.) as usize;
    // Keep sparse sheets sparse. Search literal formulas, without evaluating
    // the workbook or collecting/sorting cells before the first result.
    cells.iter().all(|(key, value)| {
        let Some(cell) = coordinates(key).filter(|&(r, c)| r < rows && c < cols) else {
            return true;
        };
        let target = host.at(None, Some(cell));
        match value {
            Value::Number(n) => emit(Part::new(target, n.as_str())),
            _ => field(value, target, emit),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn collect(note: &Value) -> Vec<String> {
        let mut fields = Vec::new();
        let Some(note) = Visible::new(note) else {
            return fields;
        };
        assert!(visit(note, None, &mut |part| {
            let s = part.text;
            fields.push(s.to_owned());
            true
        }));
        fields
    }

    #[test]
    fn rich_text_and_quick_entries_have_distinct_field_boundaries() {
        let mut note = json!({"title":"skip","tags":["skip"],"plain":"stale","body":[
            {"type":"heading","runs":[{"text":"Про"},{"text":"ект","bold":true}]},
            {"type":"paragraph","runs":[{"text":"Папка","folderPath":"skip"}]},
            {"type":"quote","runs":[{"text":"web","href":"skip"}]},
            {"type":"code","text":"1\n2\n3","language":"skip"},
            {"type":"image","alt":"cover","src":"skip"},
            {"type":"attachment","name":"C:\\private\\report.pdf","data":"skip"}
        ]});
        assert_eq!(kind(&note), Kind::Text);
        assert_eq!(
            collect(&note),
            ["Проект", "Папка", "web", "1\n2\n3", "cover", "report.pdf"]
        );
        note["type"] = "quick".into();
        note["body"] = json!([{"type":"paragraph","runs":[{"text":"a\nb"}]},
                             {"type":"paragraph","runs":[{"text":"c"}]}]);
        assert_eq!(kind(&note), Kind::Quick);
        assert_eq!(collect(&note), ["a\nb", "c"]);
        assert_eq!(collect(&json!({"plain":"legacy"})), ["legacy"]);
    }

    #[test]
    fn data_is_borrowed_in_full_and_stopping_propagates_out_of_nested_tables() {
        let note = json!({"type":"data","plain":"preview","dataText":"1,2\n".repeat(100_000)});
        assert_eq!(kind(&note), Kind::Data);
        assert!(!visit(Visible::new(&note).unwrap(), None, &mut |part| {
            let s = part.text;
            assert!(std::ptr::eq(s, note["dataText"].as_str().unwrap()));
            false
        }));
        let board = json!({"elements":[
            {"type":"text","text":"line"},
            {"type":"text","text":"stale","body":[{"type":"quote","runs":[{"text":"rich"}]}]},
            {"type":"diamond","locked":true,"label":"shape"},
            {"type":"table","name":"Sheet","cols":2,"rows":2,"cells":{
                "A1":17,"C1":"skip","$B$2":"=A1","bad":"skip","A2":{"value":"skip"}}},
            {"type":"image","alt":"image","src":"skip"}
        ]});
        let canvas = json!({"type":"canvas","board":board});
        assert_eq!(kind(&canvas), Kind::Canvas);
        let expected = ["line", "rich", "shape", "Sheet", "17", "=A1", "image"];
        assert_eq!(collect(&canvas), expected);
        let note =
            json!({"body":[{"type":"drawing","board":board},{"type":"code","text":"later"}]});
        let mut count = 0;
        assert!(!visit(Visible::new(&note).unwrap(), None, &mut |part| {
            let s = part.text;
            assert_eq!(s, expected[count]);
            count += 1;
            s != "17"
        }));
        assert_eq!(count, 5);
    }

    #[test]
    fn private_fields_and_cached_summaries_do_not_leak() {
        let mut note = json!({"plain":"skip","body":[
            {"type":"credentials","rows":[{"login":"skip","password":"skip"}],"text":"skip"},
            {"type":"paragraph","runs":[{"text":"a"},{"text":"skip","vault":true},{"text":"b"}]},
            {"type":"code","password":"skip","text":"skip"},
            {"type":"drawing","board":{"elements":[
                {"type":"rect","label":"skip","sealed":"skip"},
                {"type":"text","text":"skip","body":[{"type":"credentials","text":"skip"}]},
                {"type":"text","text":"skip","body":{}},
                {"type":"text","text":"skip","isDeleted":true},
                {"type":"text","body":[{"type":"code","text":"ok"}]}
            ]}},
            {"type":"unknown","text":"skip"}
        ]});
        assert_eq!(collect(&note), ["ok"]);
        note["sealed"] = Value::Null;
        assert!(collect(&note).is_empty());
        assert!(collect(&json!({"locked":true,"plain":"skip"})).is_empty());
        assert!(collect(&json!({"body":{},"plain":"skip"})).is_empty());
    }
}
