use super::*;
impl Pane {
    pub(super) fn pick_cell(
        &mut self,
        row: usize,
        col: usize,
        edit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_cell(cx);
        self.focus.focus(w, cx);
        self.grid.header_focus = false;
        self.grid.view.row = row;
        self.grid.view.col = col;
        self.grid.reveal = true;
        self.grid.clamp();
        if edit {
            // A single-height grid row cannot show a multi-line field.
            // Jump to its complete quoted source, using the current row order.
            // Enter and F2 still open the in-cell editor for all field types.
            if self
                .grid
                .position()
                .is_some_and(|range| self.buffer.slice(range).contains(['\r', '\n']))
            {
                self.to_text(true, w, cx);
            } else {
                self.start_cell(None, w, cx);
            }
        }
        cx.notify();
    }
    fn start_cell(&mut self, initial: Option<&str>, w: &mut Window, cx: &mut Context<Self>) {
        if self.grid.count() == 0 || self.job.is_some() || self.grid.editing.is_some() {
            return;
        }
        let Some(t) = &self.grid.index else { return };
        let v = &self.grid.view;
        let text = initial.map_or_else(|| t.cell(v.row, v.col).into_owned(), str::to_owned);
        let field = cx.new(|cx| CaptionInput::table_cell(text, cx));
        let focus = field.read(cx).focus_handle(cx);
        let blur = cx.on_blur(&focus, w, |v, _, cx| v.save_cell(cx));
        self.grid.header_focus = false;
        self.grid.reveal = true;
        self.grid.editing = Some(Editing {
            field: field.clone(),
            _blur: blur,
        });
        if initial.is_none() {
            field.update(cx, |v, cx| v.focus_and_select(w, cx));
        } else {
            focus.focus(w, cx);
        }
        cx.notify();
    }
    pub(crate) fn save_cell(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.grid.editing.take() {
            let text = editor.field.read(cx).value();
            self.patch_cell(&text, cx);
            cx.notify();
        }
    }
    pub(in crate::data_editor) fn patch_cell(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.grid.header_focus || self.grid.count() == 0 || self.job.is_some() {
            return;
        }
        let Some(t) = self.grid.index.as_mut() else {
            return;
        };
        let before = self.grid.view.clone();
        let change = match Arc::make_mut(t).edit(before.row, before.col, text) {
            Ok(Some(change)) => change,
            Ok(None) => return,
            Err(e) => {
                self.status = Some(e.into());
                cx.notify();
                return;
            }
        };
        let after = Selection::at(change.range.start + change.text.len());
        if self.apply(change.range, change.text, None, after, cx) {
            self.grid.view.sort = None;
            if let Some(edit) = self.history.back.back_mut() {
                edit.grid = Some(Box::new([before, self.grid.view.clone()]));
            }
        } else {
            self.grid.index = None;
        }
    }
    fn move_cell(&mut self, key: &str, cmd: bool, shift: bool, cx: &mut Context<Self>) {
        if self.grid.count() == 0 {
            return;
        }
        let Some(t) = &self.grid.index else { return };
        let first = self.grid.first();
        let end = t.rows() - 1;
        let right = t.cols() - 1;
        let page = self.grid.page();
        let v = &mut self.grid.view;
        let header = self.grid.header_focus;
        match key {
            "home" => {
                v.col = 0;
                if cmd {
                    v.row = first;
                    self.grid.header_focus = false;
                }
            }
            "end" => {
                v.col = right;
                if cmd {
                    v.row = end;
                    self.grid.header_focus = false;
                }
            }
            "left" => v.col = if cmd { 0 } else { v.col.saturating_sub(1) },
            "right" => v.col = if cmd { right } else { (v.col + 1).min(right) },
            "up" if v.row == first && !cmd => self.grid.header_focus = true,
            "up" => {
                v.row = if cmd {
                    first
                } else {
                    v.row.saturating_sub(1).max(first)
                }
            }
            "down" if header => self.grid.header_focus = false,
            "down" => v.row = if cmd { end } else { (v.row + 1).min(end) },
            "pageup" => {
                v.row = v.row.saturating_sub(page).max(first);
                self.grid.header_focus = false;
            }
            "pagedown" => {
                v.row = (v.row + page).min(end);
                self.grid.header_focus = false;
            }
            "tab" if shift && v.col == 0 && v.row > first => {
                v.row -= 1;
                v.col = right;
            }
            "tab" if shift => v.col = v.col.saturating_sub(1),
            "tab" if v.col == right && v.row < end => {
                v.row += 1;
                v.col = 0;
            }
            "tab" => v.col = (v.col + 1).min(right),
            _ => return,
        }
        self.grid.reveal = true;
        cx.notify();
    }
    pub(in crate::data_editor) fn table_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let cmd = crate::shortcuts::command(k);
        let shift = k.modifiers.shift;
        let key = crate::shortcuts::key(k);
        if self
            .grid
            .editing
            .as_ref()
            .is_some_and(|e| e.field.read(cx).composing())
        {
            return false;
        }
        if cmd && !shift && matches!(key, "f" | "h" | "g") {
            self.to_text(false, w, cx);
            if key == "g" {
                self.goto(w, cx)
            } else {
                self.find(key == "h", w, cx)
            }
            return true;
        }
        if self.grid.editing.is_some() {
            match key {
                "escape" => {
                    self.grid.editing = None;
                    self.focus.focus(w, cx);
                }
                "enter" | "tab" => {
                    self.save_cell(cx);
                    self.focus.focus(w, cx);
                    self.move_cell(
                        if key == "enter" { "down" } else { "tab" },
                        false,
                        shift,
                        cx,
                    );
                }
                "s" if cmd => {
                    self.save_cell(cx);
                    self.focus.focus(w, cx);
                    return false;
                }
                _ => return false,
            }
            return true;
        }
        if key == "escape" {
            if self.job.is_some() {
                self.cancel(cx);
            } else if self.grid.comparing {
                self.grid.comparing = false;
            } else if self.grid.header_focus {
                self.grid.header_focus = false;
            } else {
                return false;
            }
            return true;
        }
        if cmd && matches!(key, "z" | "y") {
            self.undo(shift || key == "y", cx);
            return true;
        }
        if self.grid.index.is_none() {
            return false;
        }
        let col = self.grid.view.col;
        match key {
            "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "tab" => {
                self.move_cell(key, cmd, shift, cx)
            }
            "enter" | "space" if self.grid.header_focus => self.sort_column(col, cx),
            _ if self.grid.header_focus => return false,
            "f2" | "enter" => self.start_cell(None, w, cx),
            "c" if cmd => {
                if let Some(t) = &self.grid.index
                    && self.grid.count() > 0
                    && !crate::editor::write_selection(
                        t.cell(self.grid.view.row, col).into_owned(),
                        None,
                        cx,
                    )
                {
                    self.status = Some("Буфер обмена недоступен".into());
                }
            }
            "v" if cmd => {
                if let Some(s) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.patch_cell(&s, cx);
                }
            }
            "backspace" | "delete" => self.patch_cell("", cx),
            _ if !cmd && !k.modifiers.alt => {
                let Some(s) = k
                    .key_char
                    .as_deref()
                    .filter(|s| !s.is_empty() && !s.contains(char::is_control))
                else {
                    return false;
                };
                self.start_cell(Some(s), w, cx);
            }
            _ => return false,
        }
        true
    }
}
