//! Picking cells keeps the formula bar bound to its original table. Only
//! the pointer coordinates and range highlight belong to the target table.
use super::*;
use std::{cell::OnceCell, collections::HashMap};

// Match the evaluator, including the fallback used by imported, untitled sheets.
pub(super) fn sheet_name(table: &Value) -> String {
    cm::table_name(table).chars().take(80).collect()
}

// The trailing address of a range inherits the leading qualifier. Consume
// the pair before resolving, so a failed lookup never binds to the owner.
pub(super) fn ranges(
    text: &str,
) -> impl Iterator<Item = (cm::FormulaReference<'_>, Option<cm::FormulaReference<'_>>)> {
    let mut tokens = cm::formula_tokens(text).peekable();
    std::iter::from_fn(move || {
        let first = tokens.next()?;
        let second = tokens.next_if(|next| text[first.range.end..next.range.start].trim() == ":");
        Some((first, second))
    })
}

// The table name index lives only as long as this cell selection. Rebuilding
// it during every pointer move would scan unrelated strokes on a large board.
#[derive(Default)]
pub(super) struct Targets {
    names: OnceCell<HashMap<String, Option<usize>>>,
    pub(super) stamp: Option<(u64, bool)>,
    pub(super) visible: Vec<(usize, Cell, Cell)>,
}

pub(super) fn color(ordinal: usize, dark: bool) -> u32 {
    let palette = if dark {
        [0x89b1ff, 0xf5ae63, 0xee90e0, 0x83cc96, 0x71d2db, 0xd3a6ff]
    } else {
        [0x2d5aaf, 0x9a460b, 0x9e347d, 0x2b703e, 0x0b646c, 0x7042a0]
    };
    palette[ordinal % palette.len()]
}

#[derive(Default)]
pub(super) struct Highlights {
    pub(super) visible: Vec<(usize, Cell, Cell)>,
    pub(super) spans: Vec<(std::ops::Range<usize>, u32)>,
}

impl Targets {
    fn resolve(&self, elements: &Value, name: &str) -> Option<usize> {
        self.names
            .get_or_init(|| {
                let mut names = HashMap::new();
                for (index, el) in elements.as_array().into_iter().flatten().enumerate() {
                    if el["type"] == "table"
                        && !["sealed", "vault", "password"]
                            .iter()
                            .any(|key| el.get(*key).is_some())
                    {
                        names
                            .entry(sheet_name(el).to_lowercase())
                            .and_modify(|n| *n = None)
                            .or_insert(Some(index));
                    }
                }
                names
            })
            .get(&name.to_lowercase())
            .copied()
            .flatten()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Pick {
    pub(super) sheet: usize,
    pub(super) start: Cell,
    pub(super) end: Cell,
    pub(super) revision: u64,
}

impl Pick {
    pub(super) fn address(self, elements: &Value, source: usize) -> Option<String> {
        let grid = Grid::geometry(&elements[self.sheet])?;
        let last = self.start.max(self.end);
        if last.min(grid.last()) != last {
            return None;
        }
        let range = self.start.min(self.end).range(last);
        if source == self.sheet {
            return Some(range);
        }
        let name = sheet_name(&elements[self.sheet]);
        Some(format!("'{}'::{range}", name.replace('\'', "''")))
    }
}

impl Selection {
    pub(super) fn highlights(&self, elements: &Value, text: &str, dark: bool) -> Highlights {
        let mut highlights = Highlights::default();
        let mut identities = HashMap::new();
        for (first, second) in ranges(text).take(128) {
            let index = match first.sheet.as_deref() {
                None => self.index,
                Some(name) => {
                    let Some(index) = self.references.resolve(elements, name) else {
                        continue;
                    };
                    index
                }
            };
            let Some(a) = operations::coordinates(first.cell) else {
                continue;
            };
            let b = if let Some(last) = &second {
                if let Some(name) = last.sheet.as_deref()
                    && self.references.resolve(elements, name) != Some(index)
                {
                    continue;
                }
                let Some(cell) = operations::coordinates(last.cell) else {
                    continue;
                };
                cell
            } else {
                a
            };
            if let Some(g) = Grid::geometry(&elements[index])
                && a.max(b).min(g.last()) == a.max(b)
            {
                let key = (index, a.min(b), a.max(b));
                let ordinal = *identities.entry(key).or_insert_with(|| {
                    highlights.visible.push(key);
                    highlights.visible.len() - 1
                });
                let end = second.map_or(first.range.end, |r| r.range.end);
                highlights
                    .spans
                    .push((first.range.start..end, color(ordinal, dark)));
            }
        }
        highlights
    }
}

impl Editor {
    pub(crate) fn begin_canvas_reference(
        &mut self,
        index: usize,
        local: Pos,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(s), Some(f)) = (&mut self.widgets.canvas_table, &self.widgets.field) else {
            return false;
        };
        if !s.editing || s.name.is_some() {
            return false;
        }
        let input = f.input.read(cx);
        if input.composing() || !input.value().starts_with('=') {
            return false;
        }
        let elements = &self.doc.body[0]["board"]["elements"];
        let Some(g) = Grid::geometry(&elements[index]) else {
            return false;
        };
        let corner = g.corner(g.last());
        if local.x < g.x || local.y < g.y || local.x > corner.x || local.y > corner.y {
            return false;
        }
        s.message = None;
        s.drag = Drag::None;
        if index != s.index && {
            let name = sheet_name(&elements[index]);
            name.chars().any(char::is_control)
                || s.references.resolve(elements, &name) != Some(index)
        } {
            s.message = Some("Для ссылки задайте таблице уникальное имя");
        } else {
            let cell = g.cell(local);
            s.drag = Drag::Reference(Pick {
                sheet: index,
                start: cell,
                end: cell,
                revision: self.doc.revision(),
            });
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Cell, Grid, Pick, Selection, cm};
    use serde_json::json;

    #[test]
    fn reversed_rotated_range_matches_legacy_formula_evaluator() {
        let mut elements = json!([
            {"type":"table","name":"Итого","cells":{"C3":"4"}},
            {"type":"rect"},
            {"type":"table","name":"  O'Neil (2)  ","angle":-31,"x":55,"y":170,
             "locked":true,"rows":3,"cols":2,"showName":false,"showRowNumbers":false,
             "cells":{"A1":"9","A2":"10","B2":"-2","A3":"50"}}
        ]);
        let target = &elements[2];
        let grid = Grid::geometry(target).unwrap();
        let hit = |cell| {
            let at = (grid.origin(cell) + grid.corner(cell)) * 0.5;
            grid.cell(cm::local_point(target, cm::world_point(target, at)))
        };
        let pick = Pick {
            sheet: 2,
            start: hit(Cell(1, 1)),
            end: hit(Cell(0, 0)),
            revision: 0,
        };
        let address = pick.address(&elements, 0).unwrap();
        assert_eq!(address, "'O''Neil (2)'::A1:B2");
        assert_eq!(pick.address(&elements, 2).unwrap(), "A1:B2");
        let text = format!("=SUM({address},C3)");
        let selection = Selection::new(0, Cell(0, 0));
        assert_eq!(
            selection.highlights(&elements, &text, false).visible,
            vec![(2, Cell(0, 0), Cell(1, 1)), (0, Cell(2, 2), Cell(2, 2))]
        );
        elements[0]["cells"]["A1"] = json!(text);
        let parsed = videron_map::legacy_table::parse_all(elements.as_array().unwrap());
        assert_eq!(parsed[0].as_ref().unwrap().cell(0, 0).number, Some(21.));
    }

    #[test]
    fn repeated_ranges_reuse_the_same_color_across_table_and_formula() {
        let elements = json!([{"type":"table","name":"One"},{"type":"table","name":"Май"}]);
        let s = Selection::new(0, Cell(0, 0));
        let text = r#"=SUM('Май'::A1:B2,A1,Май!$B$2:A1,"C3",'One'::A1)"#;
        for dark in [false, true] {
            let marks = s.highlights(&elements, text, dark);
            assert_eq!(marks.visible.len(), 2);
            let tokens = marks
                .spans
                .iter()
                .map(|(r, c)| (&text[r.clone()], *c))
                .collect::<Vec<_>>();
            let a = super::color(0, dark);
            let b = super::color(1, dark);
            assert_ne!(a, b);
            assert_eq!(
                tokens,
                vec![
                    ("'Май'::A1:B2", a),
                    ("A1", b),
                    ("Май!$B$2:A1", a),
                    ("'One'::A1", b)
                ]
            );
        }
    }

    #[test]
    fn invalid_or_missing_sheet_never_highlights_its_range_end_on_owner() {
        let elements = json!([
            {"type":"table","name":"One"},
            {"type":"table","name":"Two"},
            {"type":"table","name":"Two","sealed":{}},
            {"type":"table","name":"Copy"},
            {"type":"table","name":"copy"}
        ]);
        let s = Selection::new(0, Cell(0, 0));
        assert_eq!(s.references.resolve(&elements, "COPY"), None);
        let formula =
            r#"=SUM("A3",Copy!A1:B3,'Missing'::A1:B2,Two!A1:One!B1,Two!A1:A30,$B$2,tWo!$A$2:B3)"#;
        assert_eq!(
            s.highlights(&elements, formula, true).visible,
            vec![(0, Cell(1, 1), Cell(1, 1)), (1, Cell(1, 0), Cell(2, 1))]
        );
        assert_eq!(s.highlights(&elements, "=A1", true).visible.len(), 1);
    }
}
