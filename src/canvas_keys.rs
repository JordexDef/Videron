use super::*;
impl Editor {
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_board_clipboard(
        &mut self,
        clipboard: std::rc::Rc<std::cell::RefCell<String>>,
    ) {
        self.state_mut().test_clipboard = Some(clipboard);
    }

    fn write_board_clipboard(&self, text: String, cx: &mut Context<Self>) {
        #[cfg(feature = "screenshots")]
        if let Some(clipboard) = &self.state().test_clipboard {
            *clipboard.borrow_mut() = text;
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn read_board_clipboard(&self, cx: &mut Context<Self>) -> Option<ClipboardItem> {
        #[cfg(feature = "screenshots")]
        if let Some(clipboard) = &self.state().test_clipboard {
            return Some(ClipboardItem::new_string(clipboard.borrow().clone()));
        }
        super::super::input::read_selection(cx)
    }

    fn copy_board(&mut self, cut: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(copy) = cm::copy_selection(self.scene(), &self.state().selection, cut) else {
            return;
        };
        self.write_board_clipboard(copy.text, cx);
        self.state_mut().sheet_cut = copy.sheet_cut;
        if let Some((board, selection)) = copy.deletion {
            self.finish_edit(w, cx);
            self.commit_board(board, selection, None, cx);
        }
    }
    fn start_board_hand(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.state().space {
            return;
        }
        let blur = cx.on_blur(&self.focus, w, |v, _, cx| v.release_board_hand(cx));
        let active = cx.observe_window_activation(w, |v, w, cx| {
            if !w.is_window_active() {
                v.release_board_hand(cx);
            }
        });
        let s = self.state_mut();
        s.space = true;
        s.hand_watch = Some([blur, active]);
    }

    pub(super) fn release_board_hand(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &mut self.board else { return };
        if !std::mem::take(&mut s.space) {
            return;
        }
        s.hand_watch = None;
        if matches!(s.drag.as_ref().map(|g| &g.kind), Some(Motion::Pan)) {
            s.drag = None;
        }
        cx.notify();
    }

    // Center in world space even when the canvas has been panned or zoomed.
    fn centered_text(
        &mut self,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let mut item = self.styled("text", &[Pos::default()]);
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if item["body"].is_array() && !text.is_empty() {
            item["body"] = Value::Array(
                text.split('\n')
                    .map(|line| json!({"type":"paragraph","runs":[{"text":line}]}))
                    .collect(),
            );
        }
        item["text"] = text.into();
        if item["text"].as_str().is_some_and(|s| !s.is_empty()) {
            frames::fit_text(&mut item, self.pal, w);
        }
        let at = self.state().camera.center - wh(&item) * 0.5;
        item["x"] = at.x.into();
        item["y"] = at.y.into();
        self.append_object(item, cx)
    }

    fn paste_board(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !crate::session::user_activity(cx) {
            return;
        }
        let Some(item) = self.read_board_clipboard(cx) else {
            return;
        };
        if item
            .entries()
            .iter()
            .any(|e| !matches!(e, ClipboardEntry::String(_)))
        {
            self.paste_canvas_media(item.into_entries(), cx);
            return;
        }
        let Some(s) = item
            .text()
            .filter(|s| !s.is_empty() && s.len() <= 24 * 1024 * 1024)
        else {
            return;
        };
        if s.starts_with(cm::COPY_PREFIX) {
            let mut b = self.scene().clone();
            let cam = self.state().camera;
            let extent = pos(self.viewport.bottom_right() - self.viewport.origin);
            let sel = cm::paste_selection(
                &mut b,
                &s,
                cam.center,
                extent,
                cam.zoom,
                &mut self.state_mut().sheet_cut,
            );
            if !sel.is_empty() {
                self.commit_board(b, sel, None, cx);
                return;
            }
            self.widgets.notice = Some("Не удалось вставить объекты");
        } else {
            self.centered_text(&s, w, cx);
        }
    }
    pub(super) fn canvas_find_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::shortcuts::prefers_text(e) || crate::shortcuts::shell_key(e) {
            return;
        }
        let k = &e.keystroke;
        let key = crate::shortcuts::key(k);
        let m = k.modifiers;
        let cmd = crate::shortcuts::command(k);
        if let Some(replace) = crate::shortcuts::find_mode(k) {
            self.open_canvas_find(replace, w, cx);
        } else {
            if matches!(key, "up" | "down")
                && let Some(f) = self.state_mut().find.as_mut()
                && super::super::find::recall_field(
                    &mut f.history,
                    [&f.fields[0], &f.fields[1]],
                    e,
                    w,
                    cx,
                )
            {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            let Some(f) = &self.state().find else { return };
            if f.fields.iter().any(|e| e.read(cx).composing()) {
                return;
            }
            if let Some(option) = Toggle::from_key(k) {
                if !e.is_held {
                    self.toggle_canvas_find(option, cx);
                }
                cx.stop_propagation();
                w.prevent_default();
                return;
            }
            let second = f.expanded && f.fields[1].read(cx).focus_handle(cx).is_focused(w);
            match key {
                "escape" => self.close_canvas_find(true, w, cx),
                "tab" if !cmd && !m.alt => {
                    if !f.expanded {
                        self.open_canvas_find(true, w, cx);
                    } else {
                        f.fields[usize::from(!second)]
                            .read(cx)
                            .focus_handle(cx)
                            .focus(w, cx);
                    }
                }
                "enter" if f.expanded && crate::shortcuts::replace_all(k) => {
                    if !e.is_held {
                        self.replace_on_canvas(true, w, cx);
                    }
                }
                "enter" if second && !m.shift && !cmd && !m.alt => {
                    if !e.is_held {
                        self.replace_on_canvas(false, w, cx);
                    }
                }
                "enter" | "down" | "up" | "f3" if !cmd && !m.alt => {
                    self.find_step(key == "up" || m.shift, cx)
                }
                "z" | "y" if cmd => {
                    let redo = m.shift || key == "y";
                    if !f.owns_undo(redo) {
                        return;
                    }
                    self.undo_from_toolbar(redo, w, cx);
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        w.prevent_default();
    }

    pub(super) fn board_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if crate::shortcuts::prefers_text(e) || crate::shortcuts::shell_key(e) {
            return;
        }
        let k = &e.keystroke;
        if k.modifiers.alt {
            return;
        }
        let key = crate::shortcuts::physical(k);
        let m = k.modifiers;
        let cmd = crate::shortcuts::command(k);
        let s = self.state();
        if let Some(edit) = &s.editing {
            if key == "escape" || key == "enter" && matches!(edit, TextEdit::Caption(..)) {
                self.finish_edit(w, cx);
                cx.stop_propagation();
                w.prevent_default();
                cx.notify();
            }
            return;
        }
        if s.find.is_some() || !self.focus.is_focused(w) {
            return;
        }
        // A workbook has no independent drawing objects. Clipboard and
        // Delete for cells are handled by the focused spreadsheet input.
        if self.is_workbook()
            && !(if cmd {
                matches!(key, "z" | "y" | "=" | "+" | "-" | "0")
            } else {
                matches!(key, "escape" | "f" | "space")
            })
        {
            return;
        }
        if s.chain.is_some() && !cmd {
            match key {
                "escape" => self.state_mut().chain = None,
                "enter" => self.finish_chain(cx),
                "backspace" | "delete" => {
                    if let Some((_, pts)) = &mut self.state_mut().chain {
                        pts.pop();
                        if pts.is_empty() {
                            self.state_mut().chain = None;
                        }
                    }
                }
                _ => return,
            }
        } else if cmd {
            match key {
                "z" | "y" => self.board_undo(m.shift || key == "y", w, cx),
                "a" => self.state_mut().selection = (0..items(self.scene()).len()).collect(),
                "g" => self.board_action(
                    if m.shift {
                        Command::Ungroup
                    } else {
                        Command::Group
                    },
                    w,
                    cx,
                ),
                "d" => self.board_action(Command::Duplicate, w, cx),
                "l" if m.shift => self.board_action(Command::Lock, w, cx),
                "c" | "x" => self.copy_board(key == "x", w, cx),
                "v" => self.paste_board(w, cx),
                "=" | "+" => self.board_zoom(Pos::default(), 1.18),
                "-" => self.board_zoom(Pos::default(), 1. / 1.18),
                "0" => self.state_mut().camera.zoom = 1.,
                _ => return,
            }
        } else {
            match key {
                "escape" => {
                    if s.drag.is_some() {
                        let s = self.state_mut();
                        s.selection = s.drag.take().unwrap().original;
                    } else if s.files {
                        self.state_mut().files = false;
                    } else if s.styles {
                        self.state_mut().styles = false;
                    } else if !s.selection.is_empty() || s.tool != Tool::Select {
                        self.state_mut().selection.clear();
                        self.choose(Tool::Select, w, cx);
                    } else {
                        return;
                    }
                }
                "enter" if s.selection.len() == 1 => self.edit_object(s.selection[0], w, cx),
                "delete" | "backspace" if !e.is_held => self.board_action(Command::Delete, w, cx),
                "space" => self.start_board_hand(w, cx),
                "enter" if s.tool == Tool::Draw("text") && s.selection.is_empty() && !e.is_held => {
                    if let Some(i) = self.centered_text("", w, cx) {
                        self.edit_object(i, w, cx);
                    }
                }
                "f" => self.fit_board(),
                "left" | "right" | "up" | "down" if !s.selection.is_empty() => {
                    let step = if m.shift { 10. } else { 1. };
                    let delta = match key {
                        "left" => p(-step, 0.),
                        "right" => p(step, 0.),
                        "up" => p(0., -step),
                        _ => p(0., step),
                    };
                    let mut b = self.scene().clone();
                    cm::translate(&mut b, &s.selection, delta);
                    self.commit_board(b, s.selection.clone(), None, cx);
                }
                _ => {
                    let tool = match key {
                        "v" => Tool::Select,
                        "h" => Tool::Hand,
                        "r" => Tool::Draw("rect"),
                        "o" => Tool::Draw("ellipse"),
                        "d" => Tool::Draw("diamond"),
                        "p" => Tool::Draw("pen"),
                        "a" => Tool::Draw("arrow"),
                        "l" => Tool::Draw("line"),
                        "s" => Tool::Table,
                        "e" => Tool::Erase,
                        "t" => Tool::Draw("text"),
                        "b" => Tool::Task,
                        _ if !e.is_held && s.drag.is_none() => {
                            let text = k.key_char.as_deref().unwrap_or(&k.key);
                            let mut chars = text.chars();
                            if chars
                                .next()
                                .is_none_or(|c| c.is_control() || c.is_whitespace())
                                || chars.next().is_some()
                            {
                                return;
                            }
                            if let Some(i) = self.centered_text(text, w, cx) {
                                self.edit_object(i, w, cx);
                            }
                            cx.stop_propagation();
                            w.prevent_default();
                            return;
                        }
                        _ => return,
                    };
                    self.choose(tool, w, cx);
                }
            }
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }
}
