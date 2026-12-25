//! Single paint surface per sheet with one focused input, including for large
//! sheets. Formula evaluation uses the same note-wide engine as the reader.
use super::*;
use crate::editor_doc::Doc;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
pub(super) use videron_map::canvas_model::direct_sheet_block as direct;
use videron_map::{
    canvas_model::remove_direct_item,
    legacy_content::{Item, Kind, project_charts},
    legacy_note::private,
    legacy_table::{Table, parse_boards},
};

pub(super) const DX: f32 = 112.;
const DY: f32 = 33.;
pub(super) const MAX_ROWS: usize = 500;
pub(super) const MAX_COLS: usize = 52;
pub(super) const MAX_PASTE: usize = 8 * 1024 * 1024;
pub(super) const TOO_MUCH: &str = "Скопируйте меньше ячеек за один раз";
pub(super) const OUTSIDE: &str = "Диапазон выходит за пределы таблицы (500 × 52)";

fn remove_item(doc: &mut Doc, row: usize, index: usize) -> bool {
    let Some(mut block) = doc.body.get(row).cloned() else {
        return false;
    };
    if !remove_direct_item(&mut block, index) {
        return false;
    }
    if block["board"]["elements"]
        .as_array()
        .is_some_and(Vec::is_empty)
    {
        doc.remove(row);
    } else {
        doc.update(row, block);
    }
    true
}

pub(super) fn new_table(body: &[Value]) -> Value {
    let names = body
        .iter()
        .flat_map(|b| b["board"]["elements"].as_array().into_iter().flatten())
        .filter_map(|e| e["name"].as_str())
        .map(|s| s.trim().to_lowercase())
        .collect::<HashSet<_>>();
    // A name becomes a persistent formula identifier. Pick it once at
    // creation and keep installed UI packs out of saved document data.
    let prefix = if crate::language_ui::russian() {
        "Таблица"
    } else {
        "Table"
    };
    let (n, name) = (1..)
        .map(|n| (n, format!("{prefix} {n}")))
        .find(|(_, name)| !names.contains(&name.to_lowercase()))
        .unwrap();
    let mut random = [0u8; 16];
    let id = if getrandom::fill(&mut random).is_ok() {
        format!("{:032x}", u128::from_le_bytes(random))
    } else {
        format!("t{n}")
    };
    json!({"type":"drawing","board":{"version":2,"elements":[{
        "type":"table","name":name,"id":id,
        "x":0,"y":0,"w":450,"h":205,"rows":5,"cols":4,"cells":{}
    }]}})
}

#[derive(Default)]
pub(super) struct Sheets {
    #[cfg(feature = "screenshots")]
    expand: Rc<std::cell::RefCell<HashMap<(usize, usize), Point<Pixels>>>>,
    inputs: Vec<(usize, Vec<Value>)>,
    items: HashMap<(usize, usize), Rc<Item>>,
    scroll: HashMap<(usize, usize), ScrollHandle>,
}

fn offsets(t: &Table) -> (f32, f32) {
    let x = if t.show_row_numbers { 30. } else { 0. };
    let y = if t.show_name { 33. } else { 0. } + if t.show_column_letters { 24. } else { 0. };
    (x, y)
}

fn as_item(kind: Kind, width: f32, height: f32) -> Rc<Item> {
    Rc::new(Item {
        position: p(0., 0.),
        size: p(width, height),
        angle: 0.,
        width: 1.,
        roughness: 0.,
        seed: 1,
        stroke: None,
        fill: None,
        style: String::new(),
        fill_style: String::new(),
        label: String::new(),
        label_color: None,
        font: 14.,
        font_family: 2,
        text_images: Vec::new(),
        align: String::new(),
        kind,
    })
}

impl Sheets {
    pub(super) fn refresh(&mut self, body: &[Value]) {
        // Most input in a mixed note changes prose. In that case do not
        // duplicate all table strings or recompute any of their formulas.
        // A direct block keeps original object indices: charts can precede
        // tables, and cell slots must still address the raw board elements.
        // Free drawings contribute peer tables only, not their images.
        let tables = |row: usize| {
            let block = &body[row];
            let direct = direct(block);
            block["board"]["elements"]
                .as_array()
                .into_iter()
                .flatten()
                .take(4096)
                .filter(move |e| direct || e["type"] == "table")
        };
        let rows = (0..body.len().min(4096)).filter(|&row| {
            body[row]["type"] == "drawing"
                && !private(&body[row])
                && !private(&body[row]["board"])
                && tables(row).next().is_some()
        });
        if rows.clone().eq(self.inputs.iter().map(|(row, _)| *row))
            && self
                .inputs
                .iter()
                .all(|(row, values)| tables(*row).eq(values.iter()))
        {
            return;
        }
        let inputs = rows
            .map(|row| (row, tables(row).cloned().collect()))
            .collect::<Vec<(usize, Vec<Value>)>>();
        self.items.clear();
        let data = inputs.iter().map(|(_, a)| a.as_slice()).collect::<Vec<_>>();
        for ((row, elements), sheets) in inputs.iter().zip(parse_boards(&data)) {
            for (index, chart) in project_charts(elements, &sheets) {
                let raw = &elements[index];
                if private(raw) {
                    continue;
                }
                let width = raw["w"].as_f64().unwrap_or(388.).clamp(160., 1600.) as f32;
                let height = raw["h"].as_f64().unwrap_or(226.).clamp(120., 900.) as f32;
                self.items
                    .insert((*row, index), as_item(Kind::Chart(chart), width, height));
            }
            for (sheet, t) in sheets.into_iter().enumerate() {
                if let Some(mut t) = t {
                    let (x, y) = offsets(&t);
                    t.width = x + DX * t.cols as f32;
                    t.height = y + DY * t.rows as f32;
                    let (width, height) = (t.width, t.height);
                    self.items
                        .insert((*row, sheet), as_item(Kind::Table(t), width, height));
                }
            }
        }
        self.scroll.retain(|key, _| {
            self.items
                .get(key)
                .is_some_and(|item| matches!(item.kind, Kind::Table(_)))
        });
        self.inputs = inputs;
    }
    pub(super) fn get(&self, row: usize, sheet: usize) -> Option<&Table> {
        let Kind::Table(t) = &self.items.get(&(row, sheet))?.kind else {
            return None;
        };
        Some(t)
    }
    // Blocks can interleave charts, locked tables and editable tables.
    // Keep the board indices used by the renderer and by Slot::put.
    pub(super) fn edge_cell(
        &self,
        row: usize,
        block: &Value,
        from: Option<usize>,
        back: bool,
    ) -> Option<Slot> {
        if block["locked"] == true || block["board"]["locked"] == true {
            return None;
        }
        let items = block["board"]["elements"].as_array()?;
        let count = items.len().min(4096);
        let cell = |sheet: usize| {
            let raw = &items[sheet];
            let table = self.get(row, sheet)?;
            if raw["locked"] == true || !(raw["cells"].is_object() || raw["cells"].is_null()) {
                return None;
            }
            Some(Slot::Cell {
                sheet,
                r: if back { table.rows - 1 } else { 0 },
                c: if back { table.cols - 1 } else { 0 },
            })
        };
        if back {
            (0..from.unwrap_or(count).min(count)).rev().find_map(cell)
        } else {
            (from.map_or(0, |i| i + 1)..count).find_map(cell)
        }
    }
    pub(super) fn reveal(&self, row: usize, slot: Slot, outer: Option<&ScrollHandle>) {
        let Slot::Cell { sheet, r, c } = slot else {
            return;
        };
        let Some(scroll) = self.scroll.get(&(row, sheet)) else {
            return;
        };
        let Some(t) = self.get(row, sheet) else {
            return;
        };
        let bounds = scroll.bounds().size;
        let old = scroll.offset();
        let (x, y) = offsets(t);
        // Offset zero means that the first cell is visible. Move only if
        // the cursor has crossed the clipped edge while using Tab or Enter.
        let shift = |old: Pixels, start: f32, extent: f32, total: Pixels| {
            if old + px(start) < px(0.) {
                -px(start)
            } else if old + px(start + extent) > total {
                total - px(start + extent)
            } else {
                old
            }
        };
        let cell_y = y + r as f32 * DY;
        let offset = point(
            shift(old.x, x + c as f32 * DX, DX, bounds.width),
            shift(old.y, cell_y, DY, bounds.height),
        );
        scroll.set_offset(offset);
        // Short windows can clip even the sheet's own scroll viewport.
        if let Some(outer) = outer {
            let top = scroll.bounds().top() + offset.y + px(cell_y);
            let view = outer.bounds();
            let delta = (view.top() - top).max(px(0.)) + (view.bottom() - top - px(DY)).min(px(0.));
            if delta != px(0.) {
                let old = outer.offset();
                outer.set_offset(point(
                    old.x,
                    (old.y + delta).clamp(-outer.max_offset().y, px(0.)),
                ));
            }
        }
    }
}

pub(super) fn parse_tsv(
    text: &str,
    max_rows: usize,
    max_cols: usize,
) -> Result<Vec<Vec<String>>, &'static str> {
    if text.len() > MAX_PASTE {
        return Err(TOO_MUCH);
    }
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut input = text.chars().peekable();
    while let Some(c) = input.next() {
        if quoted {
            if c == '"' {
                if input.next_if_eq(&'"').is_some() {
                    word.push('"');
                } else {
                    quoted = false;
                }
            } else {
                word.push(c);
            }
        } else if c == '"' && word.is_empty() {
            quoted = true;
        } else if matches!(c, '\t' | '\n' | '\r') {
            if c == '\r' {
                input.next_if_eq(&'\n');
            }
            if row.len() >= max_cols {
                return Err(OUTSIDE);
            }
            row.push(std::mem::take(&mut word));
            if c != '\t' {
                if rows.len() >= max_rows {
                    return Err(OUTSIDE);
                }
                rows.push(std::mem::take(&mut row));
            }
        } else {
            word.push(c);
        }
    }
    if !row.is_empty() || !word.is_empty() || rows.is_empty() || !text.ends_with(['\n', '\r']) {
        if row.len() >= max_cols || rows.len() >= max_rows {
            return Err(OUTSIDE);
        }
        row.push(word);
        rows.push(row);
    }
    Ok(rows)
}

pub(super) fn paste(
    sheet: &mut Value,
    t: &Table,
    r: usize,
    c: usize,
    text: &str,
) -> Result<(), &'static str> {
    let rows = parse_tsv(text, MAX_ROWS - r, MAX_COLS - c)?;
    paste_matrix(sheet, (t.rows, t.cols), r, c, rows)
}

pub(super) fn paste_matrix(
    sheet: &mut Value,
    size: (usize, usize),
    r: usize,
    c: usize,
    rows: Vec<Vec<String>>,
) -> Result<(), &'static str> {
    let needed = rows.iter().map(Vec::len).max().unwrap_or(0);
    if rows.is_empty() || needed == 0 || r + rows.len() > MAX_ROWS || c + needed > MAX_COLS {
        return Err(OUTSIDE);
    }
    for (key, span, num, span_needed, unit, default) in [
        ("rows", "h", size.0, r + rows.len(), 29., 205.),
        ("cols", "w", size.1, c + needed, 88., 450.),
    ] {
        if span_needed > num {
            sheet[key] = span_needed.into();
            sheet[span] = (sheet[span].as_f64().unwrap_or(default)
                + (span_needed - num) as f64 * unit)
                .into();
        }
    }
    if sheet["cells"].is_null() {
        sheet["cells"] = json!({});
    }
    let cells = sheet["cells"]
        .as_object_mut()
        .ok_or("Некорректные данные в таблице")?;
    // Drop every legacy spelling of the pasted addresses. Keep aliases in
    // untouched columns of short rows when an external TSV is ragged.
    cells.retain(|key, _| {
        if !key.contains('$') && !key.bytes().any(|b| b.is_ascii_lowercase()) {
            return true;
        }
        videron_map::legacy_table::coordinates(key).is_none_or(|(y, x)| {
            y < r || x < c || rows.get(y - r).is_none_or(|line| x - c >= line.len())
        })
    });
    for (y, line) in rows.into_iter().enumerate() {
        for (x, s) in line.into_iter().enumerate() {
            let key = address(r + y, c + x);
            if s.is_empty() {
                cells.remove(&key);
            } else {
                cells.insert(key, s.into());
            }
        }
    }
    Ok(())
}

impl Editor {
    pub(crate) fn is_table_block(block: &Value) -> bool {
        direct(block)
    }

    fn remove_sheet_control(
        &self,
        row: usize,
        index: usize,
        chart: bool,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> crate::session_panel::Control {
        let revision = self.doc.revision();
        let button = control(("direct-remove", row * 4096 + index), pal, false)
            .h(px(24.))
            .child(crate::tr(if chart {
                "Удалить график"
            } else {
                "Удалить таблицу"
            }))
            .on_click(cx.listener(move |v, _, w, cx| {
                if v.doc.revision() != revision || v.expanded_board().is_some() {
                    return;
                }
                if remove_item(&mut v.doc, row, index) {
                    v.widgets.field = None;
                    v.widgets.notice = None;
                    v.focus.focus(w, cx);
                    v.changed(cx);
                } else {
                    v.widgets.notice = Some("Некорректные данные в таблице");
                    cx.notify();
                }
            }));
        #[cfg(feature = "screenshots")]
        let button = crate::library_checks::watch_filter(
            button.relative(),
            format!("direct-remove-{row}-{index}"),
        );
        button
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn sheet_expand_point(&self, row: usize, sheet: usize) -> Option<Point<Pixels>> {
        self.widgets
            .sheets
            .expand
            .borrow()
            .get(&(row, sheet))
            .copied()
    }

    pub(super) fn paste_sheet(
        &mut self,
        row: usize,
        slot: Slot,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let Slot::Cell { sheet, r, c } = slot else {
            return;
        };
        let Some(t) = self.widgets.sheets.get(row, sheet) else {
            return;
        };
        let mut b = self.doc.body[row].clone();
        if let Err(msg) = paste(&mut b["board"]["elements"][sheet], t, r, c, text) {
            self.widgets.notice = Some(msg);
            cx.notify();
            return;
        }
        self.doc.update(row, b);
        self.changed(cx);
    }

    fn grow_table(
        &mut self,
        row: usize,
        sheet: usize,
        columns: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(t) = self.widgets.sheets.get(row, sheet) else {
            return;
        };
        let (key, span, num, limit, unit, default) = if columns {
            ("cols", "w", t.cols, MAX_COLS, 88., 450.)
        } else {
            ("rows", "h", t.rows, MAX_ROWS, 29., 205.)
        };
        if num >= limit {
            return;
        }
        let mut b = self.doc.body[row].clone();
        let elem = &mut b["board"]["elements"][sheet];
        if elem["locked"] == true {
            return;
        }
        elem[key] = (num + 1).into();
        elem[span] = (elem[span].as_f64().unwrap_or(default) + unit).into();
        self.doc.update(row, b);
        self.widgets.sheets.refresh(&self.doc.body);
        self.begin_field(
            row,
            Slot::Cell {
                sheet,
                r: if columns { 0 } else { num },
                c: if columns { num } else { 0 },
            },
            w,
            cx,
        );
        self.changed(cx);
    }

    pub(super) fn table_view(
        &mut self,
        row: usize,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut col = div().w_full().flex().flex_col().gap_2();
        let count = self.doc.body[row]["board"]["elements"]
            .as_array()
            .map_or(0, Vec::len)
            .min(4096);
        for sheet in 0..count {
            let Some(item) = self.widgets.sheets.items.get(&(row, sheet)).cloned() else {
                col = col.child(
                    div()
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("Таблица недоступна")),
                );
                continue;
            };
            let locked = self.doc.body[row]["board"]["elements"][sheet]["locked"] == true;
            if matches!(item.kind, Kind::Chart(_)) {
                let images = std::sync::Arc::new(vec![]);
                let size = item.size;
                let surface = canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| {
                        w.with_content_mask(Some(ContentMask { bounds: b }), |w| {
                            crate::document_paint::draw_item_at(
                                &item,
                                Some((p(0., 0.), p(b.size.width.into(), b.size.height.into()), 0.)),
                                crate::draw::pos(b.origin),
                                1.,
                                &images,
                                pal,
                                w,
                                cx,
                            )
                        });
                    },
                )
                .w_full()
                .h(px(size.y));
                col = col.child(
                    div()
                        .w(px(size.x + 2.))
                        .max_w_full()
                        .border_1()
                        .border_color(rgb(pal.line))
                        .rounded_md()
                        .overflow_hidden()
                        .child(surface)
                        .when(!locked, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .p(px(2.))
                                    .bg(rgb(pal.panel))
                                    .text_size(px(12.))
                                    .child(self.remove_sheet_control(row, sheet, true, pal, cx)),
                            )
                        }),
                );
                continue;
            }
            let Kind::Table(t) = &item.kind else { continue };
            let (cols, rows, dx, dy) = (t.cols, t.rows, t.width, t.height);
            let (x, y) = offsets(t);
            let bounds = Rc::new(Cell::new(Point::<Pixels>::default()));
            let target = bounds.clone();
            let images = std::sync::Arc::new(vec![]);
            let surface = canvas(
                |_, _, _| (),
                move |b, _, w, cx| {
                    bounds.set(b.origin);
                    w.with_content_mask(Some(ContentMask { bounds: b }), |w| {
                        crate::document_paint::draw_item(
                            &item,
                            crate::draw::pos(b.origin),
                            1.,
                            &images,
                            pal,
                            w,
                            cx,
                        )
                    });
                },
            )
            .size_full();
            let mut grid = div()
                .relative()
                .flex_shrink_0()
                .w(px(dx))
                .h(px(dy))
                .child(surface)
                .when(!locked, |d| {
                    d.cursor(CursorStyle::IBeam).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            let pt = e.position - target.get();
                            let (u, vv) = (f32::from(pt.x) - x, f32::from(pt.y) - y);
                            if u < 0. || vv < 0. {
                                return;
                            }
                            let (r, c) = ((vv / DY) as usize, (u / DX) as usize);
                            if r < rows && c < cols {
                                v.begin_field(row, Slot::Cell { sheet, r, c }, w, cx);
                            }
                        }),
                    )
                });
            if let Some(f) = &self.widgets.field
                && f.row == row
                && let Slot::Cell { sheet: index, r, c } = f.slot
                && index == sheet
            {
                grid = grid.child(
                    div()
                        .absolute()
                        .left(px(x + c as f32 * DX))
                        .top(px(y + r as f32 * DY))
                        .w(px(DX))
                        .h(px(DY))
                        .px(px(4.))
                        .border_1()
                        .border_color(rgb(pal.outline[1]))
                        .bg(rgb(pal.bg))
                        .overflow_hidden()
                        .capture_key_down(cx.listener(Self::field_keys))
                        .child(f.input.clone()),
                );
            }
            let token = row * 4096 + sheet;
            let scroll = self.widgets.sheets.scroll.entry((row, sheet)).or_default();
            let frame = div()
                .id(("editor-sheet", token))
                .w_full()
                .h(px(dy.min(384.)))
                .overflow_scroll()
                .track_scroll(scroll)
                .child(grid);
            let expand = control(("editor-expand-sheet", token), pal, false)
                .h(px(24.))
                .child(crate::tr("Развернуть"))
                .on_click(cx.listener(move |v, _, w, cx| {
                    let cell = match &v.widgets.field {
                        Some(ActiveField {
                            row: at,
                            slot:
                                Slot::Cell {
                                    sheet: current,
                                    r,
                                    c,
                                },
                            ..
                        }) if *at == row && *current == sheet => (*r, *c),
                        _ => (0, 0),
                    };
                    let _ = v.expand_table(row, sheet, cell, w, cx);
                }));
            #[cfg(feature = "screenshots")]
            let expand = {
                let targets = self.widgets.sheets.expand.clone();
                expand.relative().child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, _, _| {
                            targets.borrow_mut().insert((row, sheet), b.center());
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            };
            let tools = div()
                .flex()
                .flex_wrap()
                .items_center()
                .when(self.supports_drawings(), |d| d.child(expand))
                .p(px(2.))
                .text_size(px(12.))
                .bg(rgb(pal.panel))
                .text_color(rgb(pal.muted))
                .when(!locked && rows < MAX_ROWS, |d| {
                    d.child(
                        control(("editor-add-row", token), pal, false)
                            .h(px(24.))
                            .child(crate::tr("+ Строка"))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.grow_table(row, sheet, false, w, cx)
                            })),
                    )
                })
                .when(!locked && cols < MAX_COLS, |d| {
                    d.child(
                        control(("editor-add-col", token), pal, false)
                            .h(px(24.))
                            .child(crate::tr("+ Столбец"))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.grow_table(row, sheet, true, w, cx)
                            })),
                    )
                })
                .when(!locked, |d| {
                    d.child(self.remove_sheet_control(row, sheet, false, pal, cx))
                });
            col = col.child(
                div()
                    .w(px(dx + 2.))
                    .max_w_full()
                    .border_1()
                    .border_color(rgb(pal.line))
                    .rounded_md()
                    .overflow_hidden()
                    .child(frame)
                    .when(!locked, |d| d.child(tools)),
            );
        }
        col.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Sheets, Slot, direct, new_table, remove_item};
    use crate::editor_doc::Doc;
    use serde_json::json;

    #[test]
    fn tab_between_tables_uses_real_indices_and_skips_unavailable_cells() {
        let mut block = json!({"type":"drawing","board":{"elements":[
            {"type":"chart","tableId":"a","range":"A1:A2"},
            {"type":"table","id":"a","rows":2,"cols":3},
            {"type":"table","id":"locked","locked":true},
            {"type":"table","id":"hidden","sealed":{}},
            {"type":"table","id":"bad","cells":[]},
            {"type":"table","id":"b","rows":3,"cols":2,"cells":{}}
        ]}});
        let mut sheets = Sheets::default();
        sheets.refresh(std::slice::from_ref(&block));
        let slot = |sheet, r, c| Some(Slot::Cell { sheet, r, c });
        assert!(sheets.edge_cell(0, &block, None, false) == slot(1, 0, 0));
        assert!(sheets.edge_cell(0, &block, Some(1), false) == slot(5, 0, 0));
        assert!(sheets.edge_cell(0, &block, Some(5), true) == slot(1, 1, 2));
        assert!(sheets.edge_cell(0, &block, Some(1), true).is_none());
        assert!(sheets.edge_cell(0, &block, Some(5), false).is_none());
        block["board"]["locked"] = true.into();
        assert!(sheets.edge_cell(0, &block, None, false).is_none());
    }

    #[test]
    fn interleaved_chart_slots_use_local_ids_and_note_wide_formula_values() {
        let mut doc = Doc::new(vec![
            json!({"type":"drawing","board":{"elements":[
                {"type":"chart","id":"before","tableId":"points","chartType":"bar","range":"A1:A2"},
                {"type":"table","id":"points","name":"Amounts","rows":2,"cols":1,
                    "cells":{"A1":"=Rates::A1+1","A2":"7"}},
                {"type":"chart","id":"kept","tableId":"points","locked":true,"range":"A1:A2"},
                {"type":"table","id":"last","name":"Hours","cells":{"A1":"=Amounts::A1"}}
            ]}}),
            json!({"type":"drawing","board":{"elements":[
                {"type":"table","id":"points","name":"Rates","cells":{"A1":"2"}},
                {"type":"chart","id":"unrelated","tableId":"points","range":"A1"}
            ]}}),
        ]);
        let initial = doc.body.clone();
        let mut sheets = Sheets::default();
        sheets.refresh(&doc.body);
        assert!(sheets.get(0, 0).is_none());
        assert_eq!(sheets.get(0, 1).unwrap().cell(0, 0).number, Some(3.));
        assert_eq!(sheets.get(0, 3).unwrap().cell(0, 0).number, Some(3.));
        let Kind::Chart(chart) = &sheets.items[&(0, 0)].kind else {
            panic!()
        };
        assert!(chart.bars);
        assert_eq!(chart.series[0].1, [Some(3.), Some(7.)]);
        let Kind::Chart(other) = &sheets.items[&(1, 1)].kind else {
            panic!()
        };
        assert_eq!(other.series[0].1, [Some(2.)]);
        assert!(!remove_item(&mut doc, 0, 2));
        assert!(!doc.can_undo(false));
        assert!(remove_item(&mut doc, 0, 1));
        assert_eq!(doc.body[1], initial[1]);
        assert_eq!(doc.body[0]["board"]["elements"][1]["cells"]["A1"], "=#REF!");
        sheets.refresh(&doc.body);
        let Kind::Chart(locked) = &sheets.items[&(0, 0)].kind else {
            panic!()
        };
        assert_eq!(locked.message, Some("Исходная таблица удалена"));
        let removed = doc.body.clone();
        doc.undo(false);
        assert!(!doc.can_undo(false));
        assert_eq!(doc.body, initial);
        sheets.refresh(&doc.body);
        assert_eq!(sheets.get(0, 3).unwrap().cell(0, 0).number, Some(3.));
        doc.undo(true);
        assert_eq!(doc.body, removed);
    }

    #[test]
    fn deleting_final_direct_table_and_charts_removes_the_block_in_one_step() {
        let block = json!({"type":"drawing","board":{"version":2,"elements":[
            {"type":"table","name":"Data","id":"a","cells":{"A1":"12"}},
            {"type":"chart","id":"b","tableId":"a","range":"A1"}
        ]}});
        let before = json!({"type":"paragraph","runs":[{"text":"before"}]});
        let after = json!({"type":"paragraph","runs":[{"text":"after"}]});
        let mut doc = Doc::new(vec![before.clone(), block.clone(), after.clone()]);
        let initial = doc.body.clone();
        assert!(remove_item(&mut doc, 1, 0));
        assert_eq!(doc.body, vec![before, after]);
        doc.undo(false);
        assert_eq!(doc.body, initial);
        assert!(!doc.can_undo(false));
        assert!(remove_item(&mut doc, 1, 1));
        assert_eq!(
            doc.body[1]["board"]["elements"].as_array().unwrap().len(),
            1
        );
        assert_eq!(doc.body[1]["board"]["elements"][0]["id"], "a");
        doc.undo(false);
        assert_eq!(doc.body, initial);
        let mut single = Doc::new(vec![block.clone()]);
        assert!(remove_item(&mut single, 0, 0));
        assert_eq!(single.body[0]["type"], "paragraph");
        single.undo(false);
        assert_eq!(single.body, vec![block]);
    }

    #[test]
    fn table_names_keep_their_creation_language_and_remain_unique() {
        let mut language = crate::language_ui::State::default();
        language.start("ru".into());
        let original = new_table(&[]);
        language.start("en".into());
        let mut second = new_table(std::slice::from_ref(&original));
        assert_eq!(second["board"]["elements"][0]["name"], "Table 1");
        second["board"]["elements"][0]["name"] = "  TABLE 1 ".into();
        let body = [original, second];
        assert_eq!(new_table(&body)["board"]["elements"][0]["name"], "Table 2");
        assert_eq!(body[0]["board"]["elements"][0]["name"], "Таблица 1");
        language.start("ru".into());
        assert_eq!(
            new_table(&body)["board"]["elements"][0]["name"],
            "Таблица 2"
        );
        assert_eq!(body[1]["board"]["elements"][0]["name"], "  TABLE 1 ");
    }

    #[test]
    fn paste_matrix_keeps_quotes_and_grows_within_limits() {
        let mut b = new_table(&[]);
        let sheet = &mut b["board"]["elements"][0];
        let t = videron_map::legacy_table::parse(sheet).unwrap();
        super::paste(sheet, &t, 4, 3, "\"x\ty\"\t12\r\n\"a\"\"b\"\t=E5*2\r\n").unwrap();
        assert_eq!(sheet["cells"]["D5"], "x\ty");
        assert_eq!(sheet["cells"]["D6"], "a\"b");
        assert_eq!(sheet["rows"], 6);
        assert_eq!(sheet["cols"], 5);
        assert_eq!(
            videron_map::legacy_table::parse(sheet)
                .unwrap()
                .cell(5, 4)
                .text,
            "24"
        );
        let before = sheet.clone();
        assert!(super::paste(sheet, &t, 499, 51, "x\ny").is_err());
        assert_eq!(*sheet, before);
    }

    #[test]
    fn values_and_links_remain_editable_across_boards() {
        let mut a = new_table(&[]);
        let mut b = new_table(std::slice::from_ref(&a));
        a["board"]["elements"][0]["name"] = "Costs".into();
        let a1 = Slot::Cell {
            sheet: 0,
            r: 0,
            c: 0,
        };
        a1.put(&mut a, "5");
        let a2 = Slot::Cell {
            sheet: 0,
            r: 1,
            c: 0,
        };
        a2.put(&mut a, "7");
        let b1 = Slot::Cell {
            sheet: 0,
            r: 0,
            c: 1,
        };
        b1.put(&mut b, "=SUM(Costs::A1:A2)");
        let mut sheets = Sheets::default();
        sheets.refresh(&[a.clone(), b]);
        assert_eq!(sheets.get(1, 0).unwrap().cell(0, 1).text, "12");
        assert_eq!(a1.value(&a), "5");
        a1.put(&mut a, "");
        assert!(a["board"]["elements"][0]["cells"].get("A1").is_none());
    }
    #[test]
    fn cell_change_and_table_insert_are_two_undo_operations() {
        let mut doc = Doc::new(vec![]);
        let row = doc.insert(new_table(&doc.body));
        assert!(direct(&doc.body[row]));
        let mut raw = doc.body[row].clone();
        let field = Slot::Cell {
            sheet: 0,
            r: 1,
            c: 2,
        };
        field.put(&mut raw, "привет");
        doc.update(row, raw);
        assert_eq!(field.value(&doc.body[row]), "привет");
        doc.undo(false);
        assert!(direct(&doc.body[row]));
        assert_eq!(field.value(&doc.body[row]), "");
        doc.undo(false);
        assert!(!doc.body.iter().any(direct));
        doc.undo(true);
        doc.undo(true);
        assert_eq!(field.value(&doc.body[row]), "привет");
    }
}
