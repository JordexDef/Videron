use super::*;
use crate::library_tools::Hint;

impl Selection {
    pub(in crate::editor_widgets) fn formula_position_changed(&mut self) {
        self.active_function = 0;
        self.dismissed = false;
        if self.menu == Menu::Functions {
            self.menu = Menu::Main;
        }
    }

    fn toggle_functions(&mut self) {
        self.active_function = 0;
        self.dismissed = self.menu == Menu::Functions;
        self.menu = if self.dismissed {
            Menu::Main
        } else {
            Menu::Functions
        };
    }

    fn formula_help(&self, input: &CaptionInput) -> Option<formula::Help> {
        let catalog = self.menu == Menu::Functions;
        if self.name.is_some()
            || self.menu == Menu::More
            || self.dismissed
            || input.composing()
            || (!catalog && !self.editing)
        {
            return None;
        }
        formula::Help::new(
            input.as_str(),
            input.selection_bytes(),
            catalog,
            !self.editing,
        )
    }
}

fn chart_location(board: &Value, source: usize) -> Option<Pos> {
    use videron_map::canvas_model::bounds;
    let (a, b) = bounds(board, &[source])?;
    let boxes = (0..board["elements"].as_array()?.len())
        .filter_map(|j| bounds(board, &[j]))
        .collect::<Vec<_>>();
    let candidates = [
        p(b.x + 30., a.y),
        p(a.x, b.y + 30.),
        p(a.x - 418., a.y),
        p(a.x, a.y - 256.),
    ];
    candidates
        .into_iter()
        .find(|pos| {
            boxes.iter().all(|(lo, hi)| {
                pos.x + 396. <= lo.x
                    || pos.x >= hi.x + 8.
                    || pos.y + 234. <= lo.y
                    || pos.y >= hi.y + 8.
            })
        })
        .or_else(|| {
            Some(p(
                boxes.iter().map(|(_, b)| b.x).fold(b.x, f32::max) + 30.,
                a.y,
            ))
        })
}

// Delimiters in sheet names, quoted strings, and nested calls are data, not
// argument separators for the function containing the caret. ROUND already
// has two arguments even if the caret is still in the first one.
enum Slot {
    Outside,
    Insert(&'static str),
    Full(std::ops::Range<usize>),
}

fn slot(text: &str, caret: usize) -> Slot {
    let mut calls = Vec::new();
    let mut semi = false;
    for (pos, ch) in formula::unquoted(text) {
        if ch == ';' {
            semi = true;
        } else if pos < caret {
            match ch {
                '(' => calls.push(pos),
                ')' => {
                    calls.pop();
                }
                _ => {}
            }
        }
    }
    let Some(open) = calls.pop() else {
        return Slot::Outside;
    };
    let function = text[..open]
        .trim_end()
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default()
        .to_uppercase();
    let separator = if semi { ";" } else { "," };
    let abs = match function.as_str() {
        "" => return Slot::Outside,
        "ABS" => true,
        "ROUND" | "ОКРУГЛ" => false,
        _ => return Slot::Insert(separator),
    };
    let mut depth = 0;
    let mut multiple = false;
    let mut bounds = open + 1..text.len();
    for (offset, ch) in formula::unquoted(&text[open + 1..]) {
        let i = open + 1 + offset;
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => {
                bounds.end = i;
                break;
            }
            ')' => depth -= 1,
            ',' | ';' if depth == 0 => {
                if ch == ','
                    && (abs || semi)
                    && i > 0
                    && text.as_bytes()[i - 1].is_ascii_digit()
                    && text.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit)
                {
                    continue;
                }
                multiple = true;
                if i < caret {
                    bounds.start = i + 1;
                } else {
                    bounds.end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    if abs || multiple {
        let body = &text[bounds.clone()];
        bounds.start += body.len() - body.trim_start().len();
        bounds.end = bounds.start + body.trim().len();
        Slot::Full(bounds)
    } else {
        Slot::Insert(separator)
    }
}

// Replace a whole qualified range, never just the trailing address of a
// previous pick. This also covers a caret inside a quoted sheet name.
fn adjacent_reference(text: &str, caret: usize, inserting: bool) -> Option<std::ops::Range<usize>> {
    for (first, second) in references::ranges(text) {
        let mut span = first.range;
        if let Some(last) = second {
            span.end = last.range.end;
        }
        if span.start > caret {
            break;
        }
        if span.start < caret && caret < span.end
            || !inserting && (span.start == caret || span.end == caret)
        {
            return Some(span);
        }
    }
    None
}

// Insert a reference at the caret. Separate arguments only in a function,
// preserving a hand-typed operator before the new reference.
fn pick(text: &str, mut range: std::ops::Range<usize>, reference: &str) -> (String, usize) {
    range.start = range.start.max(1);
    range.end = range.end.max(range.start);
    let mut leading = "";
    let mut trailing = "";
    if range.is_empty() {
        let left = text[..range.start].trim_end();
        let right = text[range.end..].trim_start();
        let slot = slot(text, range.start);
        if let Some(span) = adjacent_reference(text, left.len(), matches!(slot, Slot::Insert(_))) {
            range = span;
        } else if let Slot::Full(span) = slot {
            // A full scalar argument is replaced, never concatenated. Keep
            // an unfinished expression such as A1+ intact at the caret.
            let operand = |ch: char| ch.is_alphanumeric() || matches!(ch, ')' | '%' | '"');
            if !span.is_empty()
                && (left.ends_with(operand)
                    || right.starts_with(|c: char| {
                        c.is_alphanumeric() || matches!(c, '"' | '(' | '$' | '\'' | '+' | '-' | '.')
                    }))
            {
                range = span;
            }
        } else if let Slot::Insert(sep) = slot {
            if left.ends_with(|c: char| c.is_alphanumeric() || matches!(c, ')' | '%' | '"')) {
                leading = sep
            }
            if right
                .starts_with(|c: char| c.is_alphanumeric() || matches!(c, '(' | '$' | '\'' | '"'))
            {
                trailing = sep
            }
        }
    }
    let out = format!(
        "{}{leading}{reference}{trailing}{}",
        &text[..range.start],
        &text[range.end..]
    );
    (out, range.start + leading.len() + reference.len())
}

impl Editor {
    pub(super) fn pick_cell_reference(
        &mut self,
        reference: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(f) = &self.widgets.field else { return };
        f.input.update(cx, |field, cx| {
            let text = field.as_str();
            if !text.starts_with('=') || field.composing() {
                return;
            }
            let (next, caret) = pick(text, field.selection_bytes(), reference);
            field.apply_formula(next, caret, w, cx);
        });
    }

    fn add_function(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = &self.widgets.field else { return };
        let Some(state) = self.widgets.canvas_table.as_mut() else {
            return;
        };
        let input = f.input.read(cx);
        let Some((next, caret)) = state
            .formula_help(input)
            .and_then(|h| h.apply(input.as_str(), index))
        else {
            return;
        };
        state.formula_position_changed();
        state.editing = true;
        f.input
            .update(cx, |field, cx| field.apply_formula(next, caret, w, cx));
        cx.notify();
    }

    fn function_keys(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(f) = &self.widgets.field else {
            return false;
        };
        let Some(state) = self.widgets.canvas_table.as_mut() else {
            return false;
        };
        let Some(help) = state.formula_help(f.input.read(cx)) else {
            return false;
        };
        let n = help.items.len();
        let active = state.active_function;
        match key {
            "escape" => {
                state.menu = Menu::Main;
                state.dismissed = true;
            }
            _ if n == 0 => return false,
            "up" => state.active_function = (active + n - 1) % n,
            "down" => state.active_function = (active + 1) % n,
            "home" if state.menu == Menu::Functions => state.active_function = 0,
            "end" if state.menu == Menu::Functions => state.active_function = n - 1,
            "tab" | "enter" => self.add_function(active, w, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn rename_canvas_sheet(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = &mut self.widgets.canvas_table else {
            return;
        };
        let name = self.doc.body[0]["board"]["elements"][state.index]["name"]
            .as_str()
            .unwrap_or("Table");
        let input = cx.new(|cx| CaptionInput::single_line(name.to_owned(), cx).limit(80));
        input.read(cx).focus_handle(cx).focus(w, cx);
        state.name = Some(input);
        state.menu = Menu::Main;
        state.drag = Drag::None;
        cx.notify();
    }
    fn submit_sheet_name(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = &mut self.widgets.canvas_table else {
            return;
        };
        let Some(input) = &state.name else { return };
        let name = input.read(cx).value();
        let (i, cell) = (state.index, state.anchor);
        if save && self.doc.body[0]["board"]["elements"][i]["name"] != name.trim() {
            let mut block = self.doc.body[0].clone();
            if !videron_map::canvas_model::rename_table(&mut block["board"], i, &name) {
                state.message = Some("Задайте уникальное имя");
                cx.notify();
                return;
            }
            self.doc.update(0, block);
            self.changed(cx);
        }
        self.select_cells(Selection::new(i, cell), w, cx);
    }
    fn sheet_keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if crate::shortcuts::prefers_text(e) || crate::shortcuts::shell_key(e) {
            return;
        }
        let key = crate::shortcuts::key(&e.keystroke);
        let m = e.keystroke.modifiers;
        let cmd = crate::shortcuts::command(&e.keystroke);
        if !cmd
            && !m.shift
            && !m.alt
            && matches!(
                key,
                "escape" | "up" | "down" | "home" | "end" | "tab" | "enter"
            )
            && self.function_keys(key, w, cx)
        {
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let Some(f) = &self.widgets.field else { return };
        let Some(state) = self.widgets.canvas_table.as_ref() else {
            return;
        };
        let i = state.index;
        let Some(g) = self.table_grid(i) else { return };
        let input = state.name.as_ref().unwrap_or(&f.input).read(cx);
        if input.composing() {
            return;
        }
        let edit = state.editing;
        if state.name.is_some() {
            if !matches!(key, "enter" | "escape") {
                return;
            }
            self.submit_sheet_name(key == "enter", w, cx);
        } else {
            match key {
                "escape" => {
                    if state.menu != Menu::Main {
                        self.widgets.canvas_table.as_mut().unwrap().menu = Menu::Main;
                    } else if edit {
                        let cell = state.anchor;
                        if self.doc.cancel_canvas_value(self.widgets.sequence) {
                            self.changed(cx);
                        }
                        self.select_cells(Selection::new(i, cell), w, cx);
                    } else {
                        self.close_canvas_sheet(w, cx)
                    }
                }
                "f2" | "enter" if !edit && !cmd && !m.shift && !m.alt => {
                    f.input.update(cx, |field, cx| {
                        let n = field.value().encode_utf16().count();
                        field.set_selected_text_range(n..n, w, cx);
                    });
                    self.widgets.canvas_table.as_mut().unwrap().editing = true;
                }
                "f3" if m.shift && !cmd && !m.alt => self
                    .widgets
                    .canvas_table
                    .as_mut()
                    .unwrap()
                    .toggle_functions(),
                "space" if !edit && m.shift != cmd && !m.alt => {
                    let axis = if m.shift { Rows } else { Cols };
                    if state.axis != Some(axis) {
                        let (first, last) = state.extent();
                        let mut next = Selection::new(i, first);
                        next.head = last;
                        next.select_axis(axis, g);
                        self.select_cells(next, w, cx);
                    }
                }
                "home" | "end" if !edit => {
                    let mut cell = state.head;
                    cell.1 = if key == "home" { 0 } else { g.last().1 };
                    if cmd {
                        cell.0 = if key == "home" { 0 } else { g.last().0 };
                    }
                    if m.shift {
                        self.widgets.canvas_table.as_mut().unwrap().extend(cell, g);
                    } else {
                        self.select_cells(Selection::new(i, cell), w, cx);
                    }
                }
                // Each pick is one CaptionInput replacement with its own
                // caret and undo step. Only dispatch to Doc after leaving the
                // field, when the whole editing sequence becomes one step.
                "z" | "y" if cmd && edit => return,
                "z" | "y" if cmd => {
                    let redo = m.shift || key == "y";
                    let cut = self
                        .widgets
                        .cut_selection
                        .take()
                        .filter(|(revision, _)| !redo && *revision == self.doc.revision());
                    self.close_canvas_sheet(w, cx);
                    self.undo_editor(redo, cx);
                    self.changed(cx);
                    if let Some((revision, selected)) = cut
                        && revision != self.doc.revision()
                    {
                        self.select_cells(*selected, w, cx);
                    }
                }
                "a" if cmd && !edit => {
                    let mut selection = Selection::new(i, Cell(0, 0));
                    selection.head = g.last();
                    self.select_cells(selection, w, cx);
                }
                "c" | "x" if cmd && !edit => {
                    self.copy_canvas_cells(key == "x", w, cx);
                }
                "v" if cmd => {
                    let Some(item) = self.read_sheet_clipboard(cx) else {
                        return;
                    };
                    let Some(text) = clipboard::plain_text(&item) else {
                        return;
                    };
                    if edit && !text.contains(['\r', '\n', '\t']) {
                        return;
                    }
                    self.paste_canvas_cells(&text, item.metadata().map(String::as_str), w, cx);
                }
                "delete" | "backspace" if !edit => {
                    if !cmd && !m.shift && !m.alt {
                        self.table_action(state.erase_action(key), w, cx);
                    }
                }
                "left" | "right" if edit => return,
                "left" | "right" | "up" | "down" if !edit => {
                    let next = state.arrow(
                        &self.doc.body[0]["board"]["elements"][i],
                        g,
                        key,
                        cmd,
                        m.shift,
                    );
                    let target = next.reveal_target();
                    self.reveal_sheet_cell(i, target.0, target.1);
                    self.select_cells(next, w, cx);
                }
                "up" | "down" | "enter" | "tab" => {
                    let mut next = state.head;
                    let back = key == "up" || (m.shift && matches!(key, "enter" | "tab"));
                    match key {
                        "tab" => {
                            let n = (next.0 * g.cols + next.1)
                                .saturating_add_signed(if back { -1 } else { 1 })
                                .min(g.cols * g.rows - 1);
                            next = Cell(n / g.cols, n % g.cols)
                        }
                        _ => next.0 = next.0.saturating_add_signed(if back { -1 } else { 1 }),
                    }
                    next = next.min(g.last());
                    self.select_cells(Selection::new(i, next), w, cx)
                }
                _ => return,
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn make_chart(&mut self, bars: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_workbook() {
            return;
        }
        let Some(s) = self.widgets.canvas_table.as_ref() else {
            return;
        };
        let (a, b) = s.extent();
        if a == b || s.ranges().len() > 1 {
            return;
        }
        let mut next = self.doc.body[0].clone();
        let board = &mut next["board"];
        let t = &board["elements"][s.index];
        let Some(id) = t["id"].as_str().filter(|v| !v.is_empty()) else {
            return;
        };
        let source = s.index;
        let Some(Pos { x, y }) = chart_location(board, source) else {
            return;
        };
        let chart = json!({"type":"chart","tableId":id, "chartType":if bars{"bar"}else{"line"}, "range":a.range(b),"x":x, "y":y,"w":388,"h":226});
        if let Some(i) = videron_map::canvas_model::append(board, chart) {
            self.close_canvas_sheet(w, cx);
            self.doc.update(0, next);
            self.changed(cx);
            self.select_board_chart(source, i);
        }
    }

    pub(crate) fn canvas_sheet_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.widgets.canvas_table.as_ref()?;
        let i = state.index;
        let g = self.table_grid(i)?;
        let pal = self.pal;
        let (a, b) = state.extent();
        let ranges = state.ranges();
        let name = state.name.is_some();
        let input = state
            .name
            .as_ref()
            .unwrap_or(&self.widgets.field.as_ref()?.input)
            .clone();
        let raw = input.read(cx).value();
        let width = (self.width - 468.).clamp(128., 480.);
        let dark = pal.bg == DARK.bg;
        let stamp = (self.doc.revision(), dark);
        // Resolve once for both the caption and the painted cells. Pointer
        // motion and caret blinking leave this projection unchanged.
        let colors = if !name && state.references.stamp != Some(stamp) {
            let highlights = state.highlights(&self.doc.body[0]["board"]["elements"], &raw, dark);
            let refs = &mut self.widgets.canvas_table.as_mut()?.references;
            refs.stamp = Some(stamp);
            refs.visible = highlights.visible;
            Some(highlights.spans)
        } else {
            None
        };
        input.update(cx, |field, cx| {
            if let Some(colors) = colors {
                field.set_colors(colors);
            }
            field.resize(width, dark, cx)
        });
        let state = self.widgets.canvas_table.as_ref()?;
        let menu = state.menu;
        let help = state.formula_help(input.read(cx));
        let row = || {
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .items_center()
                .gap_1()
                .px_1()
        };
        let field = div()
            .flex()
            .items_center()
            .min_w_0()
            .px_2()
            .rounded_md()
            .h(px(28.))
            .bg(rgb(pal.bg))
            .border_1()
            .border_color(rgb(pal.outline[0]))
            .capture_any_mouse_down(cx.listener(|v, e: &MouseDownEvent, _, cx| {
                if e.button == MouseButton::Left
                    && let Some(s) = v.widgets.canvas_table.as_mut()
                {
                    s.editing = true;
                    cx.notify();
                }
            }))
            .child(input);
        let button = |id: &'static str, label: &'static str, on: bool| {
            control(id, pal, on).h(px(26.)).child(crate::tr(label))
        };
        let mut main = row()
            .child(
                div()
                    .px_2()
                    .max_w(px(210.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if name {
                        crate::tr_owned("Название")
                    } else {
                        navigation::range_text(&ranges, ", ")
                    }),
            )
            .when(!name, |d| {
                let fx = button("fx", "ƒx", menu == Menu::Functions)
                    .tooltip(move |_, cx| cx.new(|_| Hint("Функции   Shift+F3", pal)).into())
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(s) = &mut v.widgets.canvas_table {
                            s.toggle_functions();
                            cx.notify();
                        }
                    }));
                #[cfg(feature = "screenshots")]
                let fx = crate::library_checks::watch_filter(fx.relative(), "sheet-functions");
                d.child(fx)
            })
            .child(field);
        if name {
            main = main
                .child(
                    button("sheet-rename-save", "Готово", true)
                        .on_click(cx.listener(|v, _, w, cx| v.submit_sheet_name(true, w, cx))),
                )
                .child(
                    button("sheet-rename-stop", "Отмена", false)
                        .on_click(cx.listener(|v, _, w, cx| v.submit_sheet_name(false, w, cx))),
                );
        } else {
            main = main
                .child(
                    button("sheet-add-row", "+ Строка", false).on_click(cx.listener(
                        move |v, _, w, cx| v.table_action(Action::Insert(Rows, g.rows, 1), w, cx),
                    )),
                )
                .child(
                    button("sheet-add-col", "+ Столбец", false).on_click(cx.listener(
                        move |v, _, w, cx| v.table_action(Action::Insert(Cols, g.cols, 1), w, cx),
                    )),
                )
                .child(
                    button("sheet-more", "Ещё ▾", menu == Menu::More).on_click(cx.listener(
                        |v, _, _, cx| {
                            if let Some(s) = &mut v.widgets.canvas_table {
                                s.menu = if s.menu == Menu::More {
                                    Menu::Main
                                } else {
                                    Menu::More
                                }
                            }
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button("sheet-done", "Готово", false)
                        .on_click(cx.listener(|v, _, w, cx| v.close_canvas_sheet(w, cx))),
                );
        }
        let mut bar = div()
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .py_1()
            .gap_1()
            .text_size(px(12.))
            .text_color(rgb(pal.text))
            .bg(rgb(pal.panel))
            .border_b_1()
            .border_color(rgb(pal.line))
            .capture_key_down(cx.listener(Self::sheet_keys))
            // The preview reads the window's current modifiers, even when
            // the pointer is stationary while Ctrl/Cmd changes.
            .when(matches!(state.drag, Drag::Fill(_)), |bar| {
                bar.on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
            })
            .child(main);
        if !name && menu == Menu::More {
            let t = &self.doc.body[0]["board"]["elements"][i];
            let mut controls = row().child(
                button("sheet-name", "Переименовать", false)
                    .on_click(cx.listener(|v, _, w, cx| v.rename_canvas_sheet(w, cx))),
            );
            for (j, (label, action, active)) in [
                ("Строка выше", Action::Insert(Rows, a.0, 1), false),
                ("Строка ниже", Action::Insert(Rows, b.0 + 1, 1), false),
                ("Столбец слева", Action::Insert(Cols, a.1, 1), false),
                ("Столбец справа", Action::Insert(Cols, b.1 + 1, 1), false),
                (
                    "Заголовок строки",
                    Action::Header(Rows),
                    operations::has_header(t, Rows, a.0),
                ),
                (
                    "Заголовок столбца",
                    Action::Header(Cols),
                    operations::has_header(t, Cols, a.1),
                ),
                (
                    "Название",
                    Action::Toggle("showName"),
                    t["showName"] != false,
                ),
                (
                    "Номера строк",
                    Action::Toggle("showRowNumbers"),
                    t["showRowNumbers"] != false,
                ),
                (
                    "Буквы столбцов",
                    Action::Toggle("showColumnLetters"),
                    t["showColumnLetters"] != false,
                ),
                ("Очистить", Action::Clear, false),
                (
                    if a.0 == b.0 {
                        "Удалить строку"
                    } else {
                        "Удалить строки"
                    },
                    Action::Delete(Rows),
                    false,
                ),
                (
                    if a.1 == b.1 {
                        "Удалить столбец"
                    } else {
                        "Удалить столбцы"
                    },
                    Action::Delete(Cols),
                    false,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let item = control(("sheet-action", j), pal, active)
                    .h(px(25.))
                    .child(crate::tr(label))
                    .on_click(cx.listener(move |v, _, w, cx| v.table_action(action, w, cx)));
                #[cfg(feature = "screenshots")]
                let item =
                    crate::library_checks::watch_filter(item.relative(), format!("sheet-act-{j}"));
                controls = controls.child(item);
            }
            bar = bar.child(controls);
        } else if let Some(help) = help {
            let mut list = div().flex().flex_col().w_full().max_w(px(455.)).px_1();
            if let Some(hint) = help.hint {
                list = list.child(
                    div()
                        .px_2()
                        .text_color(rgb(pal.muted))
                        .child(hint.signature(help.separator)),
                );
            }
            for (j, function) in help.items.into_iter().enumerate() {
                let active = j == state.active_function;
                let entry = control(("sheet-fn", j), pal, active)
                    .h(px(26.))
                    .w_full()
                    .justify_start()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .child(
                        div()
                            .flex_shrink_0()
                            .w(px(177.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(function.signature(help.separator)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(!active, |d| d.text_color(rgb(pal.muted)))
                            .child(crate::tr(function.description)),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| v.add_function(j, w, cx)));
                #[cfg(feature = "screenshots")]
                let entry = crate::library_checks::watch_filter(
                    entry.relative(),
                    format!("sheet-fn-{}", function.name),
                );
                list = list.child(entry);
            }
            bar = bar.child(list);
        }
        if !name
            && menu == Menu::Main
            && !state.editing
            && (a != b || state.axis.is_some())
            && let Some(videron_map::legacy_content::Block::Drawing(d)) =
                self.canvas_page().and_then(|p| p.document.blocks.first())
            && let Some(videron_map::legacy_content::Kind::Table(t)) =
                d.items.get(i).map(|item| &item.kind)
        {
            use videron_map::legacy_table::number_text;
            let (sum, count) = state.statistics(t);
            let target = state.total_target(&self.doc.body[0]["board"]["elements"][i]);
            let revision = self.doc.revision();
            let mut stats = row();
            for (id, function, label, value) in [
                ("sheet-sum", "SUM", "Сумма {value}", Some(sum)),
                (
                    "sheet-average",
                    "AVERAGE",
                    "Среднее {value}",
                    (count > 0).then(|| sum / count as f64),
                ),
                ("sheet-count", "COUNT", "Чисел {value}", Some(count as f64)),
            ] {
                let enabled = target.is_some() && value.is_some();
                let text = value.map(number_text).unwrap_or_else(|| "—".into());
                let result = control(id, pal, false)
                    .h(px(25.))
                    .child(crate::tr_format(label, &[("value", &text)]))
                    .when(!enabled, |b| b.cursor_default().text_color(rgb(pal.muted)))
                    .when(enabled, |b| {
                        b.on_click(cx.listener(move |v, _, w, cx| {
                            if v.doc.revision() == revision && v.active_canvas_sheet() == Some(i) {
                                v.sheet_total(function, w, cx);
                            }
                        }))
                    });
                #[cfg(feature = "screenshots")]
                let result = crate::library_checks::watch_filter(result.relative(), id);
                stats = stats.child(result);
            }
            if !self.is_workbook()
                && ranges.len() == 1
                && a != b
                && count > 0
                && self.doc.body[0]["board"]["elements"][i]["id"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            {
                stats = stats
                    .child(
                        button("chart-line", "Линейный график", false)
                            .on_click(cx.listener(|v, _, w, cx| v.make_chart(false, w, cx))),
                    )
                    .child(
                        button("chart-bar", "Столбчатая диаграмма", false)
                            .on_click(cx.listener(|v, _, w, cx| v.make_chart(true, w, cx))),
                    );
            }
            bar = bar.child(stats)
        }
        if let Some(message) = state.message {
            bar = bar.child(div().child(crate::tr(message)))
        }
        #[cfg(feature = "screenshots")]
        let bar = crate::library_checks::watch_filter(bar.relative(), "sheet-bar");
        Some(bar.into_any_element())
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn formula_pick_uses_entire_qualified_range_and_ignores_quoted_delimiters() {
        let reference = "'Проект (; O''Neil'::A1:B2";
        let (sum, caret) = super::pick("=SUM()", 5..5, reference);
        let (again, cursor) = super::pick(&sum, caret..caret, "'Другой'::C3");
        assert_eq!(again, format!("=SUM({reference},'Другой'::C3)"));
        assert_eq!(&again[cursor..], ")");
        assert_eq!(
            super::pick(&sum, 5..5, "A1").0,
            format!("=SUM(A1,{reference})")
        );

        let abs = format!("=ABS({reference})");
        assert_eq!(super::pick(&abs, caret..caret, "B1").0, "=ABS(B1)");
        let bare = format!("={reference}");
        let end = bare.len();
        assert_eq!(super::pick(&bare, end..end, "'Take'::C4").0, "='Take'::C4");
        assert_eq!(super::pick(&bare, 2..2, "B1").0, "=B1");
    }

    #[test]
    fn formula_pick_replaces_filled_scalar_slots_without_concatenating_numbers() {
        for (marked, expected) in [
            ("=ABS(-12|)", "=ABS(B1)"),
            ("=ABS( -1,2|5 )", "=ABS( B1 )"),
            ("=ROUND(1|,2)", "=ROUND(B1,2)"),
            ("=ROUND(A1,|2)", "=ROUND(A1,B1)"),
            ("=ROUND(3.5, 2|)", "=ROUND(3.5, B1)"),
            ("=ОКРУГЛ(1,5|; 0)", "=ОКРУГЛ(B1; 0)"),
            ("=ROUND(SUM(A1,A2),2|)", "=ROUND(SUM(A1,A2),B1)"),
            ("=ROUND('A;B'::A1,2|)", "=ROUND('A;B'::A1,B1)"),
            ("=ABS(2+|)", "=ABS(2+B1)"),
            ("=ROUND(7|)", "=ROUND(7,B1)"),
            ("=ROUND(SUM(2|),0)", "=ROUND(SUM(2,B1),0)"),
        ] {
            let at = marked.find('|').unwrap();
            let (out, caret) = super::pick(&marked.replace('|', ""), at..at, "B1");
            assert_eq!(out, expected, "{marked}");
            assert!(out[..caret].ends_with("B1"));
        }
    }

    #[test]
    fn formula_click_inserts_comma_or_preserves_user_operator() {
        assert_eq!(super::pick("=SUM(A1)", 7..7, "B1").0, "=SUM(A1,B1)");
        assert_eq!(super::pick("=SUM(A1+)", 8..8, "B1").0, "=SUM(A1+B1)");
        assert_eq!(super::pick("=ABS(A1)", 7..7, "B1").0, "=ABS(B1)");
        assert_eq!(super::pick("=SUM(A1;C1)", 10..10, "B1").0, "=SUM(A1;C1;B1)");
    }
}
