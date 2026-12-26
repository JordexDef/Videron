//! Keyboard, pointer, clipboard and native IME input. Native text services
//! address just the active paragraph, in UTF-16. The document uses byte offsets.
use super::*;
use crate::editor_doc::Fragment;
use crate::ink_text::{bytes, caret_motion, utf16, word_stop};
use unicode_segmentation::UnicodeSegmentation;

// Use platform HTML on Windows, macOS and X11. Keep GPUI metadata for
// compositors without a native HTML offer and for the internal paste path.
const HTML_META: &str = "videron-prose-v1:";

#[cfg(windows)]
pub(crate) fn write_selection(text: String, html: Option<String>, _: &mut App) -> bool {
    use clipboard_win::{Clipboard, Setter, Unicode, formats::Html};
    let Ok(_clipboard) = Clipboard::new_attempts(5) else {
        return false;
    };
    let text = text
        .replace('\0', " ")
        .replace("\r\n", "\n")
        .replace('\n', "\r\n");
    // Write plain text first. If it fails Ctrl+X must not delete anything.
    if Unicode.write_clipboard(&text).is_err() {
        return false;
    }
    if let Some(html) = html
        && let Some(format) = Html::new()
    {
        // Setting HTML is additive. If it fails, plain text is still valid.
        let _ = format.write_clipboard(&html);
    }
    true
}

#[cfg(not(windows))]
pub(crate) fn write_selection(text: String, html: Option<String>, cx: &mut App) -> bool {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if crate::native_clipboard::supported(cx)
        && let Some(markup) = html
    {
        return crate::native_clipboard::write(text, markup);
    }
    let item = match html {
        Some(html) => ClipboardItem::new_string_with_metadata(text, format!("{HTML_META}{html}")),
        None => ClipboardItem::new_string(text),
    };
    cx.write_to_clipboard(item);
    true
}

#[cfg(windows)]
pub(super) fn read_selection(cx: &mut Context<Editor>) -> Option<ClipboardItem> {
    use clipboard_win::{Clipboard, Getter, formats::Html, seq_num, size};
    let generation = seq_num();
    let item = cx.read_from_clipboard();
    if let Some(entry) = &item
        && !matches!(entry.entries(), [ClipboardEntry::String(_)])
    {
        return item;
    }
    // GPUI reads after locking and releasing the clipboard. Don't combine
    // formats if another application changed its contents in the meantime.
    let rich = || -> Option<String> {
        let _clipboard = Clipboard::new().ok()?;
        if seq_num()? != generation? {
            return None;
        }
        let format = Html::new()?;
        if size(format.code())?.get() > Fragment::MAX_HTML + 4096 {
            return None;
        }
        let mut html = String::new();
        format.read_clipboard(&mut html).ok()?;
        Some(html)
    };
    let Some(html) = rich() else {
        return item;
    };
    let text = item
        .as_ref()
        .and_then(ClipboardItem::text)
        .or_else(|| Fragment::from_html(&html).map(|f| f.text()))?;
    Some(ClipboardItem::new_string_with_metadata(
        text,
        format!("{HTML_META}{html}"),
    ))
}

#[cfg(not(windows))]
pub(super) fn read_selection(cx: &mut Context<Editor>) -> Option<ClipboardItem> {
    if !crate::session::user_activity(cx) {
        return None;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if crate::native_clipboard::supported(cx)
        && let Some((text, html)) = crate::native_clipboard::read(Fragment::MAX_HTML)
        && let Some(plain) = text.or_else(|| Fragment::from_html(&html).map(|f| f.text()))
    {
        return Some(ClipboardItem::new_string_with_metadata(
            plain,
            format!("{HTML_META}{html}"),
        ));
    }
    cx.read_from_clipboard()
}

fn paste_text(doc: &mut Doc, text: &str, metadata: Option<&str>) {
    let row = doc.caret.row;
    if doc.body[row]["type"] == "paragraph"
        && doc.anchor == doc.caret
        && let Some(code) = crate::editor_code::pasted_code(text, doc.text(row).is_empty())
    {
        doc.insert(code);
        return;
    }
    paste_prose(doc, text, metadata);
}

// Feed entries can accept formatted text but never auto-convert a paste to a code block.
fn paste_prose(doc: &mut Doc, text: &str, metadata: Option<&str>) {
    if doc.body[doc.caret.row]["type"] != "code"
        && let Some(html) = metadata.and_then(|m| m.strip_prefix(HTML_META))
        && let Some(fragment) = Fragment::from_html(html)
        && doc.paste_fragment(fragment)
    {
        return;
    }
    doc.paste_plain(text);
}

impl Editor {
    fn adjacent(&self, key: &str, cmd: bool, deleting: bool) -> Pos {
        let at = self.doc.caret;
        let s = self.doc.text(at.row);
        let forward = matches!(key, "right" | "down" | "end");
        if cmd && matches!(key, "home" | "end") {
            return self.target(if forward { self.doc.body.len() - 1 } else { 0 }, forward);
        }
        let other = || {
            let next = if forward {
                at.row + 1
            } else {
                at.row.saturating_sub(1)
            };
            if next == at.row || next >= self.doc.body.len() {
                return self.target(at.row, forward);
            }
            self.target(next, !forward)
        };
        // A caret can be outside the visible window after scrolling with
        // the mouse. Horizontal moves and Ctrl+Delete need only the text.
        if matches!(key, "left" | "right") {
            let byte = if forward {
                if at.byte == s.len() {
                    return other();
                }
                let rem = &s[at.byte..];
                at.byte
                    + if cmd {
                        word_stop(rem, true, cfg!(target_os = "macos"), deleting)
                    } else {
                        rem.graphemes(true).next().map_or(0, str::len)
                    }
            } else {
                if at.byte == 0 {
                    return other();
                }
                let before = &s[..at.byte];
                if cmd {
                    word_stop(before, false, cfg!(target_os = "macos"), deleting)
                } else {
                    before
                        .grapheme_indices(true)
                        .next_back()
                        .map_or(0, |(i, _)| i)
                }
            };
            return Pos { row: at.row, byte };
        }
        let Some(l) = self.rows.get(&at.row) else {
            // A widget without a text layout has no line boundary. Never
            // expand Command+Delete into a selection in a neighboring block.
            return if matches!(key, "home" | "end") {
                at
            } else {
                other()
            };
        };
        let mut pt = l.at(at.byte);
        match key {
            "home" | "end" => {
                pt.x = if forward {
                    l.bounds.right()
                } else {
                    l.bounds.origin.x
                };
            }
            "up" | "down" => {
                pt.y += l.height * if forward { 1.5 } else { -0.5 };
                if pt.y < l.bounds.origin.y || pt.y >= l.bounds.bottom() {
                    let next = other();
                    if next.row == at.row {
                        return next;
                    }
                    if let Some(sibling) = self.rows.get(&next.row) {
                        pt.y = if forward {
                            sibling.bounds.origin.y
                        } else {
                            sibling.bounds.bottom() - px(1.)
                        };
                        return Pos {
                            row: next.row,
                            byte: sibling.hit(pt),
                        };
                    }
                    return next;
                }
            }
            _ => return at,
        }
        Pos {
            row: at.row,
            byte: l.hit(pt),
        }
    }
    pub(super) fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if crate::shortcuts::prefers_text(e) || crate::shortcuts::shell_key(e) {
            return;
        }
        let key = crate::shortcuts::key(&e.keystroke);
        let m = e.keystroke.modifiers;
        let cmd = crate::shortcuts::command(&e.keystroke);
        if key == "escape" && self.drag.is_some() {
            self.finish_tab_drag(cx);
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.menu.is_some() && self.menu_key(key, e, w, cx) {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.toolbar_focus.is_focused(w) {
            if self.toolbar_key(e, w, cx) {
                w.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if !self.focus.is_focused(w) || self.marked.is_some() {
            return;
        }
        if self.whole_copy.is_some() {
            if cmd && key == "c" && !m.shift {
                if !e.is_held && crate::session::user_activity(cx) {
                    use crate::editor_widgets::plain::Outcome;
                    let text = self.doc.copy_body_text();
                    self.message = if text.trim().is_empty() {
                        Some("Нет текста для копирования")
                    } else if self.widgets.write_plain(text, cx) == Outcome::Failed {
                        Some("Не удалось скопировать")
                    } else {
                        None
                    };
                    cx.notify();
                }
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            // This selection cannot be cut or deleted. Keep a held key from
            // deleting unrelated text or an adjacent widget on auto-repeat.
            if (cmd && matches!(key, "a" | "x")) || matches!(key, "backspace" | "delete") {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            self.whole_copy = None;
            cx.notify();
            if key == "escape" {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
        }
        if (self.is_quick() && self.quick_key(key, cmd, w, cx))
            || self.login_shortcut(self.doc.caret.row, e, w, cx)
            || self.login_grip_key(e, cx)
            || self.block_shortcut(key, e, w, cx)
            || self.sketch_key(key, e, w, cx)
            || self.body_key(key, e, w, cx)
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        let (a, b) = (
            self.doc.anchor.min(self.doc.caret),
            self.doc.anchor.max(self.doc.caret),
        );
        if a == b
            && key == "enter"
            && m == Modifiers::default()
            && let Some(target) = self.doc.run_at(a).and_then(folder::target)
        {
            if !e.is_held {
                self.open_folder(target, cx);
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if a == b
            && tags::opens_tag(e)
            && self.doc.body[a.row]["type"] != "code"
            && let Some((_, tag)) = videron_map::note_tags::block_tag_ranges(
                &self.doc.body[a.row],
                &self.doc.text(a.row),
            )
            .into_iter()
            .find(|(range, _)| range.start <= a.byte && a.byte <= range.end)
        {
            if !e.is_held {
                let anchor = self
                    .rows
                    .get(&a.row)
                    .map(|line| Bounds::new(line.at(a.byte), size(px(1.), line.height)))
                    .unwrap_or(self.viewport);
                cx.emit(OpenTag(tag, anchor));
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        match key {
            "escape" if self.code_menu.take().is_some() => cx.notify(),
            "escape" if a != b => self.select_to(self.doc.caret, false, w, cx),
            "escape" if self.doc.body[a.row]["type"] == "code" => {
                self.doc.leave_code(a.row);
                self.changed(cx);
            }
            "i" if cmd && m.shift && !self.quick => {
                if !e.is_held {
                    self.open_menu(Menu::Insert, w, cx);
                }
            }
            "p" if cmd && m.shift && !self.quick => {
                if !e.is_held {
                    self.open_menu(Menu::Style, w, cx);
                }
            }
            "c" if cmd && m.shift => {
                if !e.is_held {
                    self.open_menu(Menu::Color, w, cx);
                }
            }
            "a" if cmd => {
                self.edit_tab_target();
                if !e.is_held && self.doc.select_for_copy(!self.embedded) {
                    self.whole_copy = Some(cx.on_blur(&self.focus, w, |v, _, cx| {
                        v.whole_copy = None;
                        cx.notify();
                    }));
                }
                cx.notify();
            }
            "c" | "x" if cmd => {
                let text = self.doc.selected();
                if !text.is_empty() {
                    let html = if text.len() <= Fragment::MAX_HTML {
                        self.doc.fragment().and_then(|f| f.html())
                    } else {
                        None
                    };
                    if !write_selection(text, html, cx) {
                        self.message = Some("Буфер обмена занят. Повторите копирование.");
                        cx.notify();
                    } else if key == "x" {
                        self.doc.paste_plain("");
                        self.changed(cx);
                    }
                }
            }
            "v" if cmd => {
                if m.shift {
                    if crate::session::user_activity(cx)
                        && let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                    {
                        self.doc.paste_plain(&text);
                        self.changed(cx);
                    }
                } else if let Some(item) = read_selection(cx) {
                    self.paste(item, w, cx)
                }
            }
            "z" | "y" if cmd => {
                self.undo_editor(m.shift || key == "y", cx);
                self.changed(cx);
            }
            "b" | "i" | "u" if cmd => {
                self.doc.toggle(match key {
                    "b" => "bold",
                    "i" => "italic",
                    _ => "underline",
                });
                self.changed(cx);
            }
            "k" if cmd => self.open_menu(Menu::Link, w, cx),
            _ if crate::shortcuts::find_mode(&e.keystroke).is_some() => self.focus_find(
                crate::shortcuts::find_mode(&e.keystroke) == Some(true),
                w,
                cx,
            ),
            "enter" => {
                if cmd
                    && matches!(
                        self.doc.body[self.doc.caret.row]["listStyle"].as_str(),
                        Some("task" | "task-choice")
                    )
                {
                    self.doc.task(self.doc.caret.row, false);
                } else if cmd && self.doc.body[a.row]["type"] == "code" {
                    self.doc.leave_code(a.row);
                } else if cmd {
                    self.doc.insert_paragraph(self.doc.caret.row + 1);
                } else if m.shift {
                    self.doc.soft_break()
                } else {
                    self.doc.enter()
                }
                self.changed(cx);
            }
            "tab" if self.is_quick() || m.alt || self.drag.is_some() => return,
            "tab" => {
                if self.doc.body[self.doc.caret.row]["type"] == "code" {
                    self.doc.indent_code(m.shift)
                } else {
                    self.doc.indent(m.shift)
                }
                self.changed(cx);
            }
            "backspace" | "delete" => {
                let backward = key == "backspace";
                let direction = if backward { "left" } else { "right" };
                let (motion, word) = caret_motion(direction, m, cfg!(target_os = "macos"));
                let line = matches!(motion, "home" | "end");
                if a == b && (line || word) {
                    if line {
                        self.prepare_navigation(motion, w, cx);
                    }
                    let other = self.adjacent(motion, word, true);
                    self.doc.select(a, other);
                }
                // At a line boundary Command+Delete must not merge blocks.
                if !line || self.doc.anchor != self.doc.caret {
                    self.doc.delete(backward);
                    self.changed(cx);
                }
            }
            "left" | "right" | "up" | "down" | "home" | "end" => {
                let (motion, modified) = caret_motion(key, m, cfg!(target_os = "macos"));
                if matches!(motion, "up" | "down" | "home" | "end") && !modified {
                    self.prepare_navigation(motion, w, cx);
                }
                let to = match motion {
                    "left" if !m.shift && !modified && a != b => a,
                    "right" if !m.shift && !modified && a != b => b,
                    _ => self.adjacent(motion, modified, false),
                };
                self.select_to(to, m.shift, w, cx);
            }
            _ => return,
        }
        w.notify_text_input_changed(&self.focus);
        w.prevent_default();
        cx.stop_propagation();
    }
    pub(super) fn press_text(
        &mut self,
        row: usize,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(line) = self.rows.get(&row) else {
            return;
        };
        let at = Pos {
            row,
            byte: line.hit(e.position),
        };
        let web_byte = if e.modifiers.control || e.modifiers.platform {
            line.glyph(e.position)
        } else {
            None
        };
        self.focus.focus(w, cx);
        self.close_menu();
        self.quick_handle = None;
        self.marked = None;
        cx.stop_propagation();
        let (a, b) = (
            self.doc.anchor.min(self.doc.caret),
            self.doc.anchor.max(self.doc.caret),
        );
        if let Some(byte) = web_byte
            && let Some(run) = self.doc.run_at(Pos { row, byte })
            && run.get("folderPath").is_none()
            && let Some(url) = run["href"].as_str().filter(|s| bar::valid_url(s))
        {
            cx.open_url(url);
            return;
        }
        let activate = e.click_count == 1 && !e.modifiers.shift && !e.modifiers.alt;
        self.stop_prose_drag();
        self.drag = Some(Drag::Select(activate.then_some(e.position)));
        if e.click_count >= 3 {
            self.doc
                .select(self.target(row, false), self.target(row, true));
        } else if e.click_count == 2 {
            let text = self.doc.text(row);
            if let Some((i, t)) = text
                .split_word_bound_indices()
                .find(|(i, t)| at.byte < i + t.len())
            {
                self.doc.select(
                    Pos { row, byte: i },
                    Pos {
                        row,
                        byte: i + t.len(),
                    },
                );
            }
        } else if !e.modifiers.shift && a <= at && at < b {
            self.drag = Some(Drag::Text(at, None))
        } else {
            self.select_to(at, e.modifiers.shift, w, cx);
        }
        cx.notify();
    }
    pub(super) fn drag_motion(
        &mut self,
        e: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sketch_motion(e, cx) || self.login_drag_motion(e, cx) {
            return;
        }
        let Some(drag) = self.drag else { return };
        if !e.dragging() {
            self.stop_prose_drag();
            cx.notify();
            return;
        }
        // The tab strip also tracks a block as the pointer returns from it.
        if !matches!(drag, Drag::Block(..)) {
            cx.stop_propagation();
        }
        self.drag_at(e.position, w, cx);
        self.follow_edge(e.position, w, cx);
    }

    pub(super) fn drag_at(&mut self, pt: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        match drag {
            Drag::Block(from, _) => {
                if self.grip.click.is_some_and(|p| !blocks::near(p, pt)) {
                    self.grip.click = None;
                }
                if let Some((row, _)) = self
                    .positions
                    .iter()
                    .min_by_key(|(_, b)| (b.origin.y - pt.y).max(pt.y - b.bottom()).max(px(0.)))
                {
                    self.drag = Some(Drag::Block(from, *row));
                }
            }
            Drag::Text(start, _) => self.drag = Some(Drag::Text(start, self.hit_text(pt))),
            Drag::Select(start) => {
                if start.is_some_and(|p| !blocks::near(p, pt)) {
                    self.drag = Some(Drag::Select(None));
                }
                if let Some(to) = self.hit_text(pt) {
                    self.select_to(to, true, w, cx);
                    // Pointer scrolling owns the viewport until release.
                    self.reveal = false;
                }
            }
        }
        cx.notify();
    }
    pub(super) fn end_drag(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.sketch_pending() {
            self.finish_sketch(Some(e.position), cx);
            cx.stop_propagation();
            return;
        }
        if self.finish_login_drag(e, cx) {
            return;
        }
        self.edge_pan = None;
        match self.drag.take() {
            Some(Drag::Block(row, to)) => {
                if self.viewport.contains(&e.position) {
                    if self.is_quick() {
                        self.quick_move(row, to, cx);
                    } else if row == to
                        && self
                            .grip
                            .click
                            .take()
                            .is_some_and(|p| blocks::near(p, e.position))
                    {
                        self.show_block_menu(row, true, w, cx);
                    } else if row != to {
                        self.move_from_grip(row, to, cx);
                    }
                }
                cx.notify();
            }
            Some(Drag::Text(_, Some(_))) => {
                // A frame may have scrolled between the last movement and
                // release. Do not commit the stale target under another row.
                let revision = self.doc.revision();
                if self.viewport.contains(&e.position)
                    && let Some(to) = self.hit_text(e.position)
                {
                    self.doc.move_text(to);
                }
                if revision != self.doc.revision() {
                    self.changed(cx);
                } else {
                    cx.notify();
                }
            }
            Some(Drag::Text(at, None)) => self.select_to(at, false, w, cx),
            Some(Drag::Select(Some(start)))
                if self.doc.anchor == self.doc.caret && !e.modifiers.shift && !e.modifiers.alt =>
            {
                let row = self.doc.caret.row;
                let Some(line) = self.rows.get(&row) else {
                    return;
                };
                let run_at = |pt| {
                    let byte = line.glyph(pt)?;
                    self.doc.run_at(Pos { row, byte })
                };
                if blocks::near(start, e.position)
                    && let Some(run) = run_at(start)
                    && let Some(target) = folder::target(run)
                    && run_at(e.position).is_some_and(|up| run["folderPath"] == up["folderPath"])
                {
                    self.open_folder(target, cx);
                } else if let Some(tag) = line.click_tag(start, e.position) {
                    cx.emit(tag);
                } else {
                    return;
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn native_edit(
        &mut self,
        range: Option<Range<usize>>,
        s: &str,
        marked: Option<Option<Range<usize>>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !crate::session::user_activity(cx) || !self.focus.is_focused(w) {
            return;
        }
        if matches!(self.menu, Some(Menu::Block(_) | Menu::Image(_))) {
            return;
        }
        self.grip.focused = None;
        self.quick_handle = None;
        self.quick_status = None;
        let row = self.doc.caret.row;
        let old = self.doc.text(row);
        let previous = self.marked.take().filter(|m| {
            m.row == row
                && m.revision == self.doc.revision()
                && old.is_char_boundary(m.bytes.start)
                && old.is_char_boundary(m.bytes.end)
        });
        let explicit = range.map(|r| bytes(&old, r));
        let continuing = previous
            .as_ref()
            .is_some_and(|m| m.owns_step && explicit.as_ref().is_none_or(|r| *r == m.bytes));
        let composing = marked.is_some() || previous.is_some();
        if let Some(range) = explicit.or_else(|| previous.map(|m| m.bytes)) {
            self.doc.select(
                Pos {
                    row,
                    byte: range.start,
                },
                Pos {
                    row,
                    byte: range.end,
                },
            );
        }
        let start = self.doc.caret.min(self.doc.anchor);
        let revision = self.doc.revision();
        if composing {
            self.doc.replace_composition(s, continuing)
        } else if s.len() > 1 && s.chars().count() > 1 {
            self.doc.replace_literal(s)
        } else {
            self.doc.replace(s)
        }
        self.marked = None;
        if let Some(sel) = marked
            && !s.is_empty()
            && start.row == self.doc.caret.row
            && self.doc.caret.byte == start.byte + s.len()
        {
            self.marked = Some(Preedit {
                bytes: start.byte..self.doc.caret.byte,
                row: start.row,
                revision: self.doc.revision(),
                owns_step: continuing || revision != self.doc.revision(),
            });
            if let Some(r) = sel {
                let r = bytes(s, r);
                self.doc.select(
                    Pos {
                        row: start.row,
                        byte: start.byte + r.start,
                    },
                    Pos {
                        row: start.row,
                        byte: start.byte + r.end,
                    },
                );
            }
        }
        w.notify_text_input_changed(&self.focus);
        self.changed(cx);
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let s = self.doc.text(self.doc.caret.row);
        let range = bytes(&s, r);
        *adjusted = Some(utf16(&s, range.clone()));
        Some(s[range].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (a, b) = (self.doc.anchor, self.doc.caret);
        let anchor = if a.row == b.row { a.byte } else { b.byte };
        Some(UTF16Selection {
            range: utf16(
                &self.doc.text(b.row),
                anchor.min(b.byte)..anchor.max(b.byte),
            ),
            reversed: a > b,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let s = self.doc.text(self.doc.caret.row);
        self.marked
            .as_ref()
            .filter(|m| m.row == self.doc.caret.row && m.revision == self.doc.revision())
            .map(|m| m.bytes.clone())
            .filter(|r| s.is_char_boundary(r.start) && s.is_char_boundary(r.end))
            .map(|r| utf16(&s, r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }
    fn paste(&mut self, item: ClipboardItem, w: &mut Window, cx: &mut Context<Self>) {
        if !crate::session::user_activity(cx) || !self.focus.is_focused(w) {
            return;
        }
        if self.embedded
            && let Some(data) = item.entries().iter().find_map(|e| match e {
                ClipboardEntry::Image(i) => Some(i.bytes.clone()),
                _ => None,
            })
        {
            self.insert_image_bytes(data, cx);
            return;
        }
        if self.embedded || self.is_quick() {
            if let Some(s) = item.text().filter(|s| !s.is_empty()) {
                if self.is_quick() {
                    self.quick_handle = None;
                    self.quick_status = None;
                    paste_prose(&mut self.doc, &s, item.metadata().map(String::as_str));
                } else {
                    // A fenced snippet is safe here. Never deserialize nested
                    // boards or credentials from the app clipboard metadata.
                    paste_text(&mut self.doc, &s, None);
                }
                self.marked = None;
                w.notify_text_input_changed(&self.focus);
                self.changed(cx);
            }
            return;
        }
        if let Some(paths) = item.entries().iter().find_map(|e| {
            if let ClipboardEntry::ExternalPaths(paths) = e {
                Some(paths)
            } else {
                None
            }
        }) {
            self.import_paths(paths.paths(), self.doc.caret.row, cx);
        } else if let Some(img) = item.entries().iter().find_map(|e| {
            if let ClipboardEntry::Image(i) = e {
                Some(i)
            } else {
                None
            }
        }) {
            self.insert_image_bytes(img.bytes.clone(), cx);
        } else if let Some(s) = item.text().filter(|s| !s.is_empty()) {
            paste_text(&mut self.doc, &s, item.metadata().map(String::as_str));
            self.marked = None;
            w.notify_text_input_changed(&self.focus);
            self.changed(cx)
        }
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.native_edit(r, s, None, w, cx)
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.native_edit(r, s, Some(sel), w, cx)
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        b: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.selection_bounds_for_range(r, b, w, cx)
            .first()
            .copied()
            .or_else(|| Some(crate::display::ime_bounds(b, w, cx)))
    }
    fn selection_bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let i = self.doc.caret.row;
        self.rows
            .get(&i)
            .map(|l| l.rects(bytes(&self.doc.text(i), r)))
            .unwrap_or_default()
            .into_iter()
            .map(|b| crate::display::ime_bounds(b, w, cx))
            .collect()
    }
    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let i = self.doc.caret.row;
        let index = self.rows.get(&i)?.hit(crate::display::ime_point(pt, w, cx));
        Some(self.doc.text(i).get(..index)?.encode_utf16().count())
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.edit_tab_target();
        let row = self.doc.caret.row;
        let range = bytes(&self.doc.text(row), r);
        self.doc.select(
            Pos {
                row,
                byte: range.start,
            },
            Pos {
                row,
                byte: range.end,
            },
        );
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.doc.text(self.doc.caret.row).encode_utf16().count())
    }
}
#[cfg(test)]
mod motion_tests {
    use super::{Modifiers, caret_motion, word_stop};

    #[test]
    fn mac_command_moves_to_line_and_document_edges_even_with_shift() {
        for shift in [false, true] {
            let cmd = Modifiers {
                platform: true,
                shift,
                ..Default::default()
            };
            assert_eq!(caret_motion("left", cmd, true), ("home", false));
            assert_eq!(caret_motion("right", cmd, true), ("end", false));
            assert_eq!(caret_motion("up", cmd, true), ("home", true));
            assert_eq!(caret_motion("down", cmd, true), ("end", true));
            let option = Modifiers {
                alt: true,
                shift,
                ..Default::default()
            };
            assert_eq!(caret_motion("left", option, true), ("left", true));
            assert_eq!(caret_motion("right", option, false), ("right", false));
            let ctrl = Modifiers {
                control: true,
                shift,
                ..Default::default()
            };
            assert_eq!(caret_motion("right", ctrl, false), ("right", true));
            assert_eq!(caret_motion("home", ctrl, false), ("home", true));
        }
    }

    #[test]
    fn word_motion_skips_spaces_without_splitting_unicode() {
        let s = "первое  второе";
        assert_eq!(&s[..word_stop(s, true, true, false)], "первое");
        assert_eq!(&s[word_stop(s, true, false, false)..], "второе");
        assert_eq!(&s[word_stop(s, true, false, true)..], "  второе");
        assert_eq!(&s[word_stop(s, false, true, false)..], "второе");
        assert_eq!(word_stop("второе   ", false, false, false), 0);
        assert_eq!(
            word_stop("  e\u{301}", true, true, false),
            "  e\u{301}".len()
        );
        assert_eq!(word_stop("  ", true, true, false), 2);
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::{Doc, json, paste_prose, paste_text};

    #[test]
    fn quick_paste_preserves_marks_and_never_promotes_code_to_a_block() {
        let mut d = Doc::quick(vec![json!({"type":"paragraph","id":"original","runs":[]})]);
        paste_prose(
            &mut d,
            "site\ntwo",
            Some(
                r#"videron-prose-v1:<p><a href="https://example.org"><b>site</b></a></p><p>two</p>"#,
            ),
        );
        assert_eq!(d.text(0), "site\ntwo");
        assert_eq!(d.body[0]["runs"][0]["bold"], true);
        assert_eq!(d.body[0]["runs"][0]["href"], "https://example.org");
        d.undo(false);
        let code = "\x60\x60\x60python\nprint(21)\n\x60\x60\x60";
        paste_prose(&mut d, code, None);
        assert_eq!(d.body.len(), 1);
        assert_eq!(d.body[0]["id"], "original");
        assert_eq!(d.text(0), code);
    }

    #[test]
    fn paste_keeps_code_literal_and_ignores_unknown_metadata() {
        let mut code = Doc::new(vec![
            json!({"type":"code","text":"old","language":"python"}),
        ]);
        paste_text(&mut code, "x", Some("videron-prose-v1:<b>x</b>"));
        assert_eq!(code.text(0), "xold");
        assert_eq!(code.body[0]["language"], "python");
        code.undo(false);
        assert_eq!(code.text(0), "old");
        let mut d = Doc::new(vec![]);
        d.replace("q");
        paste_text(&mut d, "x", Some("unknown-product:<b>x</b>"));
        assert_eq!(d.text(0), "qx");
        assert_ne!(d.body[0]["runs"][0]["bold"], true);
        d.undo(false);
        assert_eq!(d.text(0), "q");
        paste_text(&mut d, "x", Some("videron-prose-v1:<b>x</b>"));
        assert_eq!(d.body[0]["runs"][1]["bold"], true);
        d.undo(false);
        assert_eq!(d.text(0), "q");
    }
}
