//! An address from global search is relative to the original field. Resolve
//! it against the open document before moving the caret or expanding a board.
use super::*;
use videron_map::{
    canvas_find::{self, Field, Hit},
    full_text::{Location, Target},
    legacy_note::private,
};

fn plain_position(doc: &Doc, mut offset: usize) -> Option<Pos> {
    // Editor::ordinary_body splits the legacy plain field on LF, including
    // blank and trailing lines. Avoid reconstructing the entire note.
    for (row, block) in doc.body.iter().enumerate() {
        let text = block["runs"][0]["text"].as_str()?;
        if offset <= text.len() {
            return text
                .is_char_boundary(offset)
                .then_some(Pos { row, byte: offset });
        }
        offset -= text.len() + 1;
    }
    None
}

fn text_positions(doc: &Doc, location: &Location) -> Option<(Pos, Pos)> {
    let span = &location.range;
    match location.field {
        Target::Plain if span.start <= span.end => Some((
            plain_position(doc, span.start)?,
            plain_position(doc, span.end)?,
        )),
        Target::Block(row) if doc.body.get(row).is_some_and(editable) => {
            doc.text(row).get(span.clone())?;
            Some((
                Pos {
                    row,
                    byte: span.start,
                },
                Pos {
                    row,
                    byte: span.end,
                },
            ))
        }
        _ => None,
    }
}

fn media_text(block: &Value) -> Option<&str> {
    match block["type"].as_str()? {
        "image" => block["alt"].as_str(),
        "attachment" | "table" => block["name"].as_str(),
        _ => None,
    }
}

enum CanvasMatch {
    Content(Hit),
    // Image alt text and sheet names have no glyphs on the board.
    Object(usize),
}

fn canvas_match(scene: &Value, location: &Location) -> Option<CanvasMatch> {
    let Target::Canvas {
        element: index,
        sub,
        cell,
        ..
    } = location.field
    else {
        return None;
    };
    let object = scene["elements"].get(index)?;
    if private(scene)
        || private(object)
        || object["isDeleted"] == true
        || object.get("folderPath").is_some()
    {
        return None;
    }
    let kind = object["type"].as_str()?;
    let field = match (kind, sub, cell) {
        ("table", None, Some((r, c))) => Field::Cell(r, c),
        ("text", Some(row), None) => {
            let item = object["body"].get(row)?;
            if private(item) || item.get("folderPath").is_some() {
                return None;
            }
            if let Some(text) = media_text(item) {
                text.get(location.range.clone())?;
                return Some(CanvasMatch::Object(index));
            }
            Field::Body(row)
        }
        ("text", None, None) => Field::Text,
        ("rect" | "ellipse" | "diamond", None, None) => Field::Label,
        ("table" | "image", None, None) => {
            media_text(object)?.get(location.range.clone())?;
            return Some(CanvasMatch::Object(index));
        }
        _ => return None,
    };
    let hit = Hit {
        index,
        field,
        range: location.range.clone(),
        read_only: true,
    };
    canvas_find::source(scene, &hit)?.get(hit.range.clone())?;
    Some(CanvasMatch::Content(hit))
}

impl Editor {
    /// Returns true if the actual matching text is displayed. The host
    /// provides a snippet for metadata such as an image description.
    pub(crate) fn jump_to_search(
        &mut self,
        location: &Location,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.clear_destination(cx);
        if location.field != Target::Title {
            self.title
                .update(cx, |field, cx| field.collapse_for_search(cx));
        }
        let mut visible = true;
        match location.field {
            Target::Title => {
                self.finish_inline(cx);
                self.resume(w, cx);
                if !self.title.update(cx, |field, cx| {
                    field.reveal_search(&self.name, location.range.clone(), w, cx)
                }) {
                    return false;
                }
                self.mark_destination(None, None, cx);
            }
            Target::Data if self.data.is_some() => {
                return self
                    .data
                    .as_ref()
                    .unwrap()
                    .update(cx, |v, cx| v.jump(location.range.clone(), w, cx));
            }
            Target::Plain | Target::Block(_) if !self.is_canvas() => {
                if let Some((start, end)) = text_positions(&self.doc, location) {
                    self.reveal_destination(start.row, Some(start.byte..start.byte), w, cx);
                    if let Some(target) = self.destination.as_mut() {
                        target.end = Some(end);
                    }
                } else if let Target::Block(row) = location.field
                    && self
                        .doc
                        .body
                        .get(row)
                        .and_then(media_text)
                        .and_then(|s| s.get(location.range.clone()))
                        .is_some()
                {
                    self.jump_to_reading_block(row, w, cx);
                    visible = false;
                } else {
                    return false;
                }
            }
            Target::Canvas {
                block,
                element,
                cell,
                ..
            } => {
                let scene = match block {
                    Some(row) if !self.is_canvas() => {
                        let Some(record) = self
                            .doc
                            .body
                            .get(row)
                            .filter(|r| r["type"] == "drawing" && !private(r))
                        else {
                            return false;
                        };
                        record.get("board").unwrap_or(record)
                    }
                    None if self.is_canvas() => &self.doc.body[0]["board"],
                    _ => return false,
                };
                let Some(found) = canvas_match(scene, location) else {
                    return false;
                };
                visible = matches!(found, CanvasMatch::Content(_));
                if let Some(row) = block {
                    self.jump_to_reading_block(row, w, cx);
                    // A standalone sheet has its own workbook view. The workbook
                    // includes sibling sheets, so its indices differ from the
                    // original element indices in each drawing.
                    let found = if Self::is_table_block(&self.doc.body[row]) {
                        let Some(index) =
                            self.expand_table(row, element, cell.unwrap_or((0, 0)), w, cx)
                        else {
                            return false;
                        };
                        match found {
                            CanvasMatch::Object(_) => CanvasMatch::Object(index),
                            CanvasMatch::Content(hit) => CanvasMatch::Content(Hit { index, ..hit }),
                        }
                    } else {
                        self.expand_drawing(row, w, cx);
                        found
                    };
                    let Some(child) = self.expanded_board() else {
                        // Unsupported legacy drawings can still be shown in place.
                        return false;
                    };
                    child.update(cx, |v, cx| v.show_board_match(location, found, w, cx));
                    self.mark_destination(None, None, cx);
                } else {
                    self.show_board_match(location, found, w, cx);
                    return visible;
                }
            }
            // Tag metadata, quick notes and data files have their own viewer.
            _ => return false,
        }
        if let Some(target) = &mut self.destination {
            target.search = Some(location.clone());
        }
        visible
    }

    fn show_board_match(
        &mut self,
        location: &Location,
        found: CanvasMatch,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (index, hit) = match found {
            CanvasMatch::Object(i) => (i, None),
            CanvasMatch::Content(hit) => (hit.index, Some(hit)),
        };
        self.focus_board_fragment(Some(index), None, w, cx);
        self.resume(w, cx);
        self.mark_destination(None, None, cx);
        if let Some(target) = &mut self.destination {
            target.search = Some(location.clone());
            target.hit = hit;
        }
        self.reveal = true;
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_search_location(&self) -> Option<Location> {
        self.destination.as_ref()?.search.clone()
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_search_visible(&self) -> bool {
        let Some(target) = &self.destination else {
            return false;
        };
        let Some(row) = target.row else {
            return false;
        };
        let Some(bounds) = self.positions.get(&row) else {
            return false;
        };
        let viewport = if self.windowed.list.is_some() {
            self.viewport
        } else {
            self.scroll.bounds()
        };
        if let Some(layout) = self.rows.get(&row) {
            let y = layout.at(self.doc.caret.byte).y;
            return y >= viewport.top() - px(1.) && y + layout.height <= viewport.bottom() + px(1.);
        }
        bounds.intersects(&viewport)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CanvasMatch, Doc, Editor, Field, Location, Pos, Target, canvas_match, json, plain_position,
        text_positions,
    };

    #[test]
    fn block_address_preserves_utf8_across_formatting_and_code_lines() {
        let doc = Doc::new(vec![
            json!({"type":"paragraph","runs":[{"text":"🚢 ма"}, {"text":"як","bold":true}]}),
            json!({"type":"code","text":"# раз\nмаяк\nмаяк"}),
            json!({"type":"credentials","text":"маяк"}),
        ]);
        let addr = |i, range| {
            text_positions(
                &doc,
                &Location {
                    field: Target::Block(i),
                    range,
                },
            )
        };
        for (row, start) in [(0, "🚢 ".len()), (1, "# раз\nмаяк\n".len())] {
            let end = start + "маяк".len();
            assert_eq!(
                addr(row, start..end),
                Some((Pos { row, byte: start }, Pos { row, byte: end }))
            );
            assert_eq!(addr(row, start + 1..end), None);
            assert_eq!(addr(row, end..end + 3), None);
        }
        assert!(addr(2, 0..0).is_none());
        assert!(addr(3, 0..0).is_none());
        assert!(doc.at_initial_state());
    }

    #[test]
    fn legacy_plain_offsets_include_blank_lines_and_multiline_results() {
        let doc = Doc::new(Editor::ordinary_body(
            &json!({"plain":"🪶\n\nпуть\nдомой\n"}),
        ));
        let range = "🪶\n\n".len().."🪶\n\nпуть\nдом".len();
        let loc = Location {
            field: Target::Plain,
            range,
        };
        assert_eq!(
            text_positions(&doc, &loc),
            Some((
                Pos { row: 2, byte: 0 },
                Pos {
                    row: 3,
                    byte: "дом".len()
                }
            ))
        );
        assert_eq!(
            plain_position(&doc, "🪶\n\nпуть\nдомой\n".len()),
            Some(Pos { row: 4, byte: 0 })
        );
        assert_eq!(plain_position(&doc, 1), None);
        assert_eq!(plain_position(&doc, usize::MAX), None);
    }

    #[test]
    fn canvas_address_preserves_exact_source_in_inline_and_standalone_boards() {
        let scene = json!({"elements":[
            {"type":"rect","label":"код","locked":true},
            {"type":"table","name":"Листы","rows":500,"cols":52,"cells":{"AZ500":"=SUM(B1:C1)"}},
            {"type":"text","body":[{"type":"paragraph","runs":[{"text":"код"}]},{"type":"code","text":"код"}]},
            {"type":"text","text":"код"},
            {"type":"image","alt":"код"},
            {"type":"text","text":"код","isDeleted":true},
            {"type":"text","text":"код","sealed":"test"},
        ]});
        for block in [None, Some(4)] {
            let addr = |element, sub, cell| {
                canvas_match(
                    &scene,
                    &Location {
                        field: Target::Canvas {
                            block,
                            element,
                            sub,
                            cell,
                        },
                        range: 0.."код".len(),
                    },
                )
            };
            for (index, sub, cell, expected) in [
                (0, None, None, Field::Label),
                (1, None, Some((499, 51)), Field::Cell(499, 51)),
                (2, Some(1), None, Field::Body(1)),
                (3, None, None, Field::Text),
            ] {
                let Some(CanvasMatch::Content(hit)) = addr(index, sub, cell) else {
                    panic!("missing {index}")
                };
                assert_eq!(hit.index, index);
                assert_eq!(hit.field, expected);
                assert_eq!(hit.range, 0.."код".len());
            }
            assert!(matches!(addr(1, None, None), Some(CanvasMatch::Object(1))));
            assert!(matches!(addr(4, None, None), Some(CanvasMatch::Object(4))));
            assert!(addr(1, None, Some((500, 51))).is_none());
            assert!(addr(2, Some(3), None).is_none());
            assert!(addr(5, None, None).is_none());
            assert!(addr(6, None, None).is_none());
        }
    }
}
