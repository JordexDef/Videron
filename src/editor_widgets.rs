//! Embedded controls for ordinary notes. All durable changes go through Doc
//! so that undo, autosave and the lock screen see the same version.
use crate::{
    draw::{DARK, Palette},
    editor::Editor,
    ink_text::CaptionInput,
    session,
    session_panel::control,
};
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::rc::Rc;
use videron_map::{legacy_table::column, p};

#[cfg(feature = "screenshots")]
mod checks;
#[cfg(feature = "screenshots")]
pub(crate) use checks::sketch_check;
mod canvas_sheet;
pub(crate) use canvas_sheet::{Grid as CanvasGrid, Growth as SheetGrowth, skip_formula_closing};
mod credentials;
mod media;
pub(crate) mod plain;
mod sheets;
mod sketch;

#[derive(Default)]
pub(super) struct Widgets {
    pub(crate) notice: Option<&'static str>,
    pub(crate) generation: u64,
    revision: Option<u64>,
    field: Option<ActiveField>,
    sequence: u64,
    sheets: sheets::Sheets,
    canvas_table: Option<canvas_sheet::Selection>,
    cut_selection: Option<(u64, Box<canvas_sheet::Selection>)>,
    #[cfg(feature = "screenshots")]
    sheet_clipboard: Option<Rc<std::cell::RefCell<Option<ClipboardItem>>>>,
    media: media::Media,
    pen: sketch::Pen,
    pub(crate) sketch_unwritten: std::cell::Cell<bool>,
    credentials: credentials::Credentials,
    #[cfg(feature = "screenshots")]
    plain_writer: Option<Box<dyn FnMut(&str) -> bool>>,
}

impl Widgets {
    pub(crate) fn editing_field(&self) -> bool {
        self.field.is_some()
    }
    pub(crate) fn deactivate(&mut self, cx: &mut App) {
        self.suspend();
        self.media.clear(cx);
    }

    // Suspend imports and focused inputs while the underlying text is hidden.
    // Keep decoded previews so the scroll range survives a round trip.
    pub(crate) fn suspend(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.revision = None;
        self.notice = None;
        self.field = None;
        self.credentials = Default::default();
        self.sheets = Default::default();
        self.canvas_table = None;
        self.cut_selection = None;
        self.pen.leave();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Cell { sheet: usize, r: usize, c: usize },
    Login { entry: usize, key: &'static str },
}

struct ActiveField {
    row: usize,
    slot: Slot,
    input: Entity<CaptionInput>,
    revision: u64,
    _watch: Subscription,
}

fn address(r: usize, c: usize) -> String {
    format!("{}{}", column(c), r + 1)
}

// Use the same key that was read, including for legacy absolute addresses.
fn cell_key(sheet: &Value, r: usize, c: usize) -> String {
    let a = address(r, c);
    if sheet["cells"].get(&a).is_some() {
        return a;
    }
    sheet["cells"]
        .as_object()
        .and_then(|cells| {
            cells
                .keys()
                .find(|k| k.len() <= 7 && k.replace('$', "").eq_ignore_ascii_case(&a))
        })
        .cloned()
        .unwrap_or(a)
}

impl Slot {
    fn value(self, block: &Value) -> String {
        let v = match self {
            Slot::Cell { sheet, r, c } => {
                let t = &block["board"]["elements"][sheet];
                &t["cells"][cell_key(t, r, c)]
            }
            Slot::Login { entry, key } => &block["entries"][entry][key],
        };
        match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        }
    }
    fn put(self, block: &mut Value, value: &str) {
        match self {
            Slot::Cell { sheet, r, c } => {
                let t = &mut block["board"]["elements"][sheet];
                let key = cell_key(t, r, c);
                if value.is_empty() {
                    if let Some(cells) = t["cells"].as_object_mut() {
                        cells.remove(&key);
                    }
                } else if t["cells"].is_object() || t["cells"].is_null() {
                    t["cells"][key] = value.into();
                }
            }
            Slot::Login { entry, key } => {
                if block["entries"][entry].is_object() {
                    block["entries"][entry][key] = value.into();
                }
            }
        }
    }
}

impl Editor {
    #[cfg(feature = "screenshots")]
    pub(crate) fn widget_input(&self) -> Option<Entity<CaptionInput>> {
        self.widgets.field.as_ref().map(|f| f.input.clone())
    }

    pub(crate) fn prepare_widgets(&mut self, pal: Palette, w: &mut Window, cx: &mut Context<Self>) {
        let rev = self.doc.revision();
        self.widgets.pen.sync(rev, self.doc.caret.row);
        if let Some(f) = &self.widgets.field {
            let field = f.input.read(cx);
            let focus = field.focus_handle(cx);
            if rev != f.revision || (!focus.is_focused(w) && !self.canvas_name_focused(w, cx)) {
                if focus.is_focused(w) {
                    self.focus.focus(w, cx);
                }
                self.widgets.field = None;
                self.widgets.canvas_table = None;
            } else if field.dark != (pal.bg == DARK.bg) {
                f.input.update(cx, |v, cx| {
                    v.dark = pal.bg == DARK.bg;
                    cx.notify();
                });
            }
        }
        if self.widgets.revision == Some(rev) {
            return;
        }
        self.widgets.revision = Some(rev);
        self.widgets.credentials.clear_if_stale(&self.doc.body, rev);
        // The canvas media projection already computes all peer formulas.
        if !self.is_canvas() {
            self.widgets.sheets.refresh(&self.doc.body);
        }
        self.prepare_media(cx);
    }

    pub(crate) fn insert_widget(
        &mut self,
        kind: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.widgets.notice = None;
        self.widgets.field = None;
        self.focus.focus(w, cx);
        let b = match kind {
            "code" => json!({"type":"code","language":"auto","text":self.doc.selected()}),
            "divider" => json!({"type":"divider"}),
            "drawing" => {
                json!({"type":"drawing","presentation":"drawing","board":{"version":2,"elements":[]}})
            }
            "table" => sheets::new_table(&self.doc.body),
            "credentials" if self.private => {
                json!({"type":"credentials","entries":[{"resource":"","login":"","password":""}]})
            }
            "credentials" => {
                cx.emit(crate::editor::ProtectCredentials);
                cx.notify();
                return;
            }
            "image" | "file" => {
                self.pick_file(kind == "image", cx);
                return;
            }
            _ => return,
        };
        let row = self.doc.insert(b);
        self.changed(cx);
        if kind == "drawing" {
            self.begin_sketch(row, w, cx);
        } else if kind == "code" {
            let at = crate::editor_doc::Pos {
                row,
                byte: self.doc.text(row).len(),
            };
            self.doc.select(at, at);
        } else if kind == "table" {
            self.begin_field(
                row,
                Slot::Cell {
                    sheet: 0,
                    r: 0,
                    c: 0,
                },
                w,
                cx,
            );
        } else if kind == "credentials" {
            self.begin_field(
                row,
                Slot::Login {
                    entry: 0,
                    key: "resource",
                },
                w,
                cx,
            );
        }
    }

    pub(crate) fn widget(
        &mut self,
        row: usize,
        pal: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block = &self.doc.body[row];
        match block["type"].as_str() {
            Some("divider") => {
                let active = self.doc.caret.row == row && self.focus.is_focused(w);
                div()
                    .id(("editor-divider", row))
                    .py(px(12.))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            v.resume(w, cx);
                            let at = crate::editor_doc::Pos { row, byte: 0 };
                            v.doc.select(at, at);
                            w.notify_text_selection_changed(&v.focus);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .h(px(1.))
                            .bg(rgb(if active { pal.outline[1] } else { pal.line })),
                    )
                    .into_any_element()
            }
            Some("drawing") if sheets::direct(block) => self.table_view(row, pal, cx),
            Some("drawing") => self.sketch_view(row, pal, cx),
            Some("credentials") if self.private => self.credentials_view(row, pal, w, cx),
            Some("image" | "attachment") => self.media_view(row, pal, cx),
            _ => div()
                .py_2()
                .text_size(px(13.))
                .text_color(rgb(pal.muted))
                .child(crate::tr("Блок недоступен для редактирования"))
                .into_any_element(),
        }
    }

    pub(crate) fn enter_tab_widget(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let block = &self.doc.body[row];
        if sheets::direct(block) {
            if let Some(slot) = self.widgets.sheets.edge_cell(row, block, None, false) {
                self.begin_field(row, slot, w, cx);
            }
        } else if self.private && block["type"] == "credentials" {
            self.enter_logins(row, false, w, cx);
        } else {
            return false;
        }
        true
    }

    fn begin_field(&mut self, row: usize, slot: Slot, w: &mut Window, cx: &mut Context<Self>) {
        let Some(block) = self.doc.body.get(row) else {
            return;
        };
        if let Slot::Cell { sheet, .. } = slot {
            let t = &block["board"]["elements"][sheet];
            if t["locked"] == true
                || !t.is_object()
                || (!t["cells"].is_null() && !t["cells"].is_object())
            {
                return;
            }
        }
        if let Slot::Login { entry, .. } = slot {
            self.widgets.credentials.scroll_to = Some((row, entry));
        }
        let value = zeroize::Zeroizing::new(slot.value(block));
        let at = crate::editor_doc::Pos { row, byte: 0 };
        self.doc.select(at, at);
        let outer = (self.body_tabs() && w.last_input_was_keyboard()).then_some(&self.scroll);
        self.widgets.sheets.reveal(row, slot, outer);
        let input = cx.new(|cx| match slot {
            Slot::Login {
                key: "password", ..
            } => CaptionInput::password_value(&value, cx).fill_width(),
            Slot::Login { .. } => CaptionInput::single_line(value.to_string(), cx).fill_width(),
            Slot::Cell { .. } => {
                CaptionInput::sheet_cell(value.to_string(), cx).compact(sheets::DX - 12.)
            }
        });
        input.update(cx, |field, _| field.dark = self.pal.bg == DARK.bg);
        self.widgets.sequence = self.widgets.sequence.wrapping_add(1);
        let sequence = self.widgets.sequence;
        // Focus and selection changes also trigger observe. Only write edits.
        let current = |f: &CaptionInput| {
            zeroize::Zeroizing::new(f.secret().map(str::to_owned).unwrap_or_else(|| f.value()))
        };
        let mut last = current(input.read(cx));
        let position = |f: &CaptionInput| (f.selection_bytes(), f.composing());
        let mut last_position = position(input.read(cx));
        let watch = cx.observe(&input, move |v, input, cx| {
            let Some(f) = v.widgets.field.as_ref() else {
                return;
            };
            if input != f.input || v.doc.revision() != f.revision {
                return;
            }
            let (row, slot) = (f.row, f.slot);
            let Some(block) = v.doc.body.get(row) else {
                return;
            };
            let text = current(input.read(cx));
            if let Some(state) = v.widgets.canvas_table.as_mut() {
                let next_position = position(input.read(cx));
                if next_position != last_position || last != text {
                    last_position = next_position;
                    state.formula_position_changed();
                    if last == text {
                        cx.notify();
                    }
                }
            }
            if last == text {
                return;
            }
            let mut next = block.clone();
            slot.put(&mut next, &text);
            if let Some(state) = v.widgets.canvas_table.as_mut() {
                state.editing = true;
                v.doc.edit_canvas_value(next, sequence);
            } else {
                v.doc.update_field(row, next, sequence);
            }
            last = text;
            if let Some(f) = v.widgets.field.as_mut() {
                f.revision = v.doc.revision();
            }
            v.changed(cx);
        });
        input.read(cx).focus_handle(cx).focus(w, cx);
        self.widgets.field = Some(ActiveField {
            row,
            slot,
            input,
            revision: self.doc.revision(),
            _watch: watch,
        });
        cx.notify();
    }

    fn field_keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = &self.widgets.field else { return };
        if f.input.read(cx).composing() {
            return;
        }
        let (row, slot) = (f.row, f.slot);
        if crate::shortcuts::prefers_text(e) || crate::shortcuts::shell_key(e) {
            return;
        }
        let key = crate::shortcuts::key(&e.keystroke);
        let cmd = crate::shortcuts::command(&e.keystroke);
        let m = e.keystroke.modifiers;
        match key {
            "escape" if self.body_tabs() && matches!(slot, Slot::Cell { .. }) => {
                self.widgets.field = None;
                self.focus_body_row(row, w, cx);
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            "escape" => {}
            "z" | "y" if cmd => {
                self.undo_editor(m.shift || key == "y", cx);
                self.changed(cx);
            }
            "v" if cmd && matches!(slot, Slot::Cell { .. }) => {
                let Some(text) = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .filter(|s| s.contains(['\t', '\n', '\r']))
                else {
                    return;
                };
                self.paste_sheet(row, slot, &text, cx);
            }
            "tab" if m.alt => return,
            "tab" | "enter" | "up" | "down" => {
                let back = m.shift || key == "up";
                if let Some(next) = self.next_slot(row, slot, key == "tab", back, cx) {
                    self.begin_field(row, next, w, cx);
                } else if matches!(slot, Slot::Login { .. }) && !back {
                    self.focus_add_login(row, w, cx);
                } else if key == "tab" && self.body_tabs() {
                    self.widgets.field = None;
                    self.step_body(row, back, w, cx);
                } else {
                    self.widgets.field = None;
                    self.focus.focus(w, cx);
                    cx.notify();
                }
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            _ => return,
        }
        self.widgets.field = None;
        self.focus.focus(w, cx);
        w.prevent_default();
        cx.notify();
        cx.stop_propagation();
    }

    fn next_slot(&self, row: usize, slot: Slot, tab: bool, back: bool, cx: &App) -> Option<Slot> {
        let step = if back { -1 } else { 1 };
        match slot {
            Slot::Cell { sheet, r, c } => {
                let t = self.widgets.sheets.get(row, sheet)?;
                let idx = (r * t.cols + c).checked_add_signed(if tab {
                    step
                } else {
                    step * t.cols as isize
                });
                if let Some(idx) = idx.filter(|&i| i < t.cols * t.rows) {
                    Some(Slot::Cell {
                        sheet,
                        r: idx / t.cols,
                        c: idx % t.cols,
                    })
                } else if tab && self.body_tabs() {
                    self.widgets
                        .sheets
                        .edge_cell(row, &self.doc.body[row], Some(sheet), back)
                } else {
                    None
                }
            }
            Slot::Login { entry, key } => self.next_login(row, entry, key, back, cx),
        }
    }
}
