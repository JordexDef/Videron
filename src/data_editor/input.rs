use super::*;
use crate::ink_text::bytes;

fn word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}
// Double-click, word navigation and auto-indent must not copy a long
// physical line (minified JSON, wide TSV) just to inspect a few characters.
fn scan(doc: &Buffer, mut at: usize, limit: usize, mut accept: impl FnMut(char) -> bool) -> usize {
    const WINDOW: usize = 1024;
    let forward = at < limit;
    while at != limit {
        let span = if forward {
            let mut end = limit.min(at + WINDOW);
            while !doc.is_char_boundary(end) {
                end -= 1;
            }
            at..end
        } else {
            let mut start = limit.max(at.saturating_sub(WINDOW));
            while !doc.is_char_boundary(start) {
                start += 1;
            }
            start..at
        };
        let chunk = doc.slice(span);
        if chunk.is_empty() {
            break;
        }
        let mut chars = chunk.chars();
        while let Some(c) = if forward {
            chars.next()
        } else {
            chars.next_back()
        } {
            if !accept(c) {
                return at;
            }
            if forward {
                at += c.len_utf8();
            } else {
                at -= c.len_utf8();
            }
        }
    }
    at
}

fn word_move(doc: &Buffer, at: usize, right: bool) -> usize {
    let line = doc.line_range(doc.line_of(at));
    if right {
        if at >= line.end {
            return doc.next(at);
        }
        let end = scan(doc, at, line.end, word);
        scan(doc, end, line.end, |c| !word(c))
    } else {
        if at <= line.start {
            return doc.prev(at);
        }
        let start = scan(doc, at.min(line.end), line.start, |c| !word(c));
        scan(doc, start, line.start, word)
    }
}

fn unindent(line: &str) -> usize {
    if line.starts_with('\t') {
        1
    } else {
        line.bytes().take(4).take_while(|&b| b == b' ').count()
    }
}

fn follows_cr(doc: &Buffer, at: usize) -> bool {
    at > 0 && doc.char_at(at - 1) == Some('\r')
}

// Removing the last character between standalone CR and LF must keep two
// logical line breaks. The extra CR turns the second terminator into CRLF.
fn empty_replacement(doc: &Buffer, range: &Range<usize>) -> &'static str {
    if !range.is_empty()
        && follows_cr(doc, range.start)
        && doc.char_at(range.end) == Some('\n')
        && doc.char_at(range.start) != Some('\n')
        && !follows_cr(doc, range.end)
    {
        "\r"
    } else {
        ""
    }
}

// One pass over physical line breaks. A per-row rope lookup and temporary
// allocation would dominate a multi-megabyte selection.
fn indent_rows(
    doc: &Buffer,
    range: Range<usize>,
    extra: usize,
    back: bool,
    cancel: &AtomicBool,
) -> Option<data_ops::Change> {
    let source = doc.slice(range.clone());
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len() + extra);
    let mut changed = false;
    let mut start = 0;
    for end in memchr::memchr2_iter(b'\r', b'\n', bytes).chain(std::iter::once(bytes.len())) {
        // The LF of a CRLF has already been copied.
        if end < start {
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let line = &source[start..end];
        if back {
            let n = unindent(line);
            changed |= n != 0;
            out.push_str(&line[n..]);
            // If de-indenting produced a blank row, keep two separators.
            if n > 0
                && n == line.len()
                && (out.ends_with('\r') || out.is_empty() && follows_cr(doc, range.start))
                && (bytes.get(end) == Some(&b'\n')
                    || end == bytes.len() && doc.char_at(range.end) == Some('\n'))
            {
                // Use CRLF for the following row, except at the trailing
                // selection boundary where CR would split a CRLF pair.
                out.push(if end == bytes.len() { '\n' } else { '\r' });
            }
        } else {
            changed = true;
            out.push_str("    ");
            out.push_str(line);
        }
        if end == bytes.len() {
            break;
        }
        start = end
            + if bytes[end..].starts_with(b"\r\n") {
                2
            } else {
                1
            };
        out.push_str(&source[end..start]);
    }
    changed.then_some(data_ops::Change { range, text: out })
}

impl Pane {
    fn before(&self, at: usize) -> Option<char> {
        if at == 0 {
            None
        } else {
            self.buffer.char_at(self.buffer.prev(at))
        }
    }
    pub(super) fn word_at(&self, i: usize) -> Selection {
        let doc = &self.buffer;
        let row = doc.line_range(doc.line_of(i));
        if i < row.end
            && let Some(n) = doc.char_at(i)
            && (word(n) || n.is_whitespace())
        {
            let same = |c: char| if word(n) { word(c) } else { c.is_whitespace() };
            Selection {
                anchor: scan(doc, i, row.start, same),
                head: scan(doc, i, row.end, same),
            }
        } else {
            Selection {
                anchor: i,
                head: doc.next(i),
            }
        }
    }
    fn step(&mut self, key: &str, cmd: bool) -> usize {
        let i = self.selection.head;
        if matches!(key, "up" | "down" | "pageup" | "pagedown") {
            let row = self.buffer.line_of(i);
            let n = if key.starts_with("page") {
                self.page_size()
            } else {
                1
            };
            let goal = if key.ends_with("up") {
                row.saturating_sub(n)
            } else {
                (row + n).min(self.buffer.line_count() - 1)
            };
            let col = *self
                .column
                .get_or_insert_with(|| self.buffer.display_column(i));
            return self.buffer.display_offset(goal, col);
        }
        self.column = None;
        match key {
            "home" if cmd => 0,
            "end" if cmd => self.buffer.len(),
            "home" => self.buffer.line_start(self.buffer.line_of(i)),
            "end" => self.buffer.line_end(self.buffer.line_of(i)),
            _ if cmd => word_move(&self.buffer, i, key == "right"),
            "right" => self.buffer.next(i),
            _ => self.buffer.prev(i),
        }
    }

    fn indent(&mut self, back: bool, cx: &mut Context<Self>) {
        let range = self.selection.range();
        if range.is_empty() && !back {
            self.insert("    ", cx);
            return;
        }
        let initial = self.buffer.line_of(range.start);
        let last = self
            .buffer
            .line_of(range.end.saturating_sub(usize::from(!range.is_empty())));
        let start = self.buffer.line_start(initial);
        let end = self.buffer.line_end(last);
        if initial == last {
            // Make a single-line indentation an edit of at most four bytes.
            let (edit, replacement) = if back {
                let prefix = self.buffer.slice(start..self.buffer.offset(initial, 4));
                let stop = start + unindent(&prefix);
                if stop == start {
                    return;
                }
                let edit = start..stop;
                let repl = empty_replacement(&self.buffer, &edit);
                (edit, repl)
            } else {
                (start..start, "    ")
            };
            let mut after = if range.is_empty() {
                Selection::at(start + range.start.saturating_sub(edit.end))
            } else {
                Selection {
                    anchor: start,
                    head: if back {
                        end - edit.len()
                    } else {
                        end + replacement.len()
                    },
                }
            };
            if self.selection.head < self.selection.anchor {
                std::mem::swap(&mut after.anchor, &mut after.head);
            }
            self.apply(edit, replacement.to_owned(), None, after, cx);
            return;
        }
        let extra = if back { 0 } else { (last - initial + 1) * 4 };
        if self.buffer.len() + extra > MAX {
            self.status = Some("Документ превышает 32 МиБ".into());
            return;
        }
        let span = start..end;
        if span.len() > 256 * 1024 {
            self.work(
                "Изменение отступов…",
                move |doc, cancel| {
                    Ok(indent_rows(&doc, span, extra, back, cancel).map(|change| {
                        actions::ResultEdit {
                            import: None,
                            change,
                            language: None,
                            select: true,
                            preserve: false,
                            message: "Отступы изменены".into(),
                        }
                    }))
                },
                cx,
            );
        } else if let Some(change) =
            indent_rows(&self.buffer, span, extra, back, &AtomicBool::new(false))
        {
            let mut after = Selection {
                anchor: start,
                head: start + change.text.len(),
            };
            if self.selection.head < self.selection.anchor {
                std::mem::swap(&mut after.anchor, &mut after.head);
            }
            self.apply(change.range, change.text, None, after, cx);
        }
    }
    fn enter(&mut self, cx: &mut Context<Self>) {
        let selection = self.selection.range();
        let i = selection.start;
        let row = self.buffer.line_of(i);
        let left = self.buffer.line_start(row);
        let indent = scan(&self.buffer, left, i, |c| matches!(c, ' ' | '\t'));
        // Match this row's ending, without joining two independent separators.
        let mut text = String::from(match self.buffer.newline(row) {
            "\n" if follows_cr(&self.buffer, i) => "\r\n",
            "\r" if self.buffer.char_at(selection.end) == Some('\n') => "\r\n",
            ending => ending,
        });
        text.push_str(&self.buffer.slice(left..indent));
        if !matches!(self.language.as_str(), "text" | "csv" | "tsv") {
            let last = scan(&self.buffer, i, left, char::is_whitespace);
            if last > left && matches!(self.before(last), Some('{' | '[' | '(' | ':')) {
                text.push_str("    ");
            }
        }
        self.insert(&text, cx);
    }
    fn delete_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if range.is_empty() {
            return;
        }
        let after = Selection::at(range.start);
        let text = empty_replacement(&self.buffer, &range).to_owned();
        // Keep the original cursor intact until apply has recorded its position.
        self.apply(range, text, None, after, cx);
    }
    pub(super) fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !session::user_activity(cx) {
            return;
        }
        if crate::shortcuts::prefers_text(e) || crate::shortcuts::shell_key(e) {
            return;
        }
        let k = &e.keystroke;
        if self.grid.active {
            if self.table_key(k, w, cx) {
                cx.notify();
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        let cmd = crate::shortcuts::command(k);
        let key = crate::shortcuts::key(k);
        if cmd
            || matches!(
                key,
                "left"
                    | "right"
                    | "up"
                    | "down"
                    | "home"
                    | "end"
                    | "pageup"
                    | "pagedown"
                    | "escape"
            )
        {
            self.last_typed = None;
        }
        let shift = k.modifiers.shift;
        if self.marked.is_some() && self.focus.is_focused(w)
            || self.dialog.is_some()
                && (self.query.read(cx).composing() || self.replacement.read(cx).composing())
        {
            return;
        }
        if self.terminal_key(e, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if key == "escape" {
            if self.menu.take().is_some() || self.cancel(cx) {
            } else if self.dialog.is_some() {
                self.close_find(w, cx);
            } else if !self.selection.range().is_empty() {
                self.column = None;
                self.selection = Selection::at(self.selection.head);
            } else {
                return;
            }
        } else if cmd && !shift && matches!(key, "f" | "h" | "g") {
            if key == "g" {
                self.goto(w, cx);
            } else {
                self.find(key == "h", w, cx);
            }
        } else if self.dialog.is_some() && key == "enter" && !self.focus.is_focused(w) {
            if self.dialog == Some(Dialog::Line) {
                self.apply_line(w, cx);
            } else if self.dialog == Some(Dialog::Replace) && crate::shortcuts::replace_all(k) {
                if !e.is_held {
                    self.replace_hit(true, cx);
                }
            } else if self.replacement.read(cx).focus_handle(cx).is_focused(w) {
                if !e.is_held {
                    self.replace_hit(cmd, cx);
                }
            } else {
                self.move_hit(shift, cx);
            }
        } else if self.dialog.is_some() && key == "tab" && !self.focus.is_focused(w) {
            if self.dialog == Some(Dialog::Replace)
                && self.query.read(cx).focus_handle(cx).is_focused(w)
            {
                self.replacement.read(cx).focus_handle(cx).focus(w, cx);
            } else {
                self.query.read(cx).focus_handle(cx).focus(w, cx);
            }
        } else if key == "f3" && self.dialog.is_some() {
            self.move_hit(shift, cx);
        } else if !self.focus.is_focused(w) {
            return;
        } else {
            self.menu = None;
            let selected = self.selection.range();
            match key {
                "a" if cmd => {
                    self.column = None;
                    self.selection = Selection {
                        anchor: 0,
                        head: self.buffer.len(),
                    }
                }
                "z" | "y" if cmd => self.undo(shift || key == "y", cx),
                "c" | "x" if cmd => {
                    let cut = key == "x";
                    if !selected.is_empty() {
                        let text = self.buffer.slice(selected.clone()).into_owned();
                        if crate::editor::write_selection(text, None, cx) {
                            if cut {
                                self.delete_range(selected, cx);
                            }
                        } else {
                            self.status = Some("Буфер обмена недоступен".into());
                        }
                    }
                }
                "v" if cmd => {
                    if let Some(item) = cx.read_from_clipboard() {
                        self.paste(item, w, cx);
                    }
                }
                "tab" => self.indent(shift, cx),
                "enter" => self.enter(cx),
                "backspace" | "delete" => {
                    let range = if selected.is_empty() {
                        let head = self.selection.head;
                        let other = self.step(
                            if key == "delete" { "right" } else { "left" },
                            cmd || k.modifiers.alt,
                        );
                        head.min(other)..head.max(other)
                    } else {
                        selected
                    };
                    self.delete_range(range, cx);
                }
                "left" | "right" | "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                    let by_word = cmd || k.modifiers.alt;
                    let next = if !shift
                        && !by_word
                        && !selected.is_empty()
                        && matches!(key, "left" | "right")
                    {
                        self.column = None;
                        if key == "left" {
                            selected.start
                        } else {
                            selected.end
                        }
                    } else {
                        self.step(key, by_word)
                    };
                    self.selection.head = next;
                    if !shift {
                        self.selection.anchor = next;
                    }
                }
                _ => return,
            }
            self.reveal = true;
            w.notify_text_input_changed(&self.focus);
        }
        cx.notify();
        cx.stop_propagation();
        w.prevent_default();
    }
    fn to_bytes(&self, r: Range<usize>) -> Range<usize> {
        self.buffer.utf16_to_byte(r.start)..self.buffer.utf16_to_byte(r.end)
    }
    fn editable_range(&self, r: Range<usize>) -> Range<usize> {
        let mut r = self.to_bytes(r);
        let inside = |i| self.buffer.char_at(i) == Some('\n') && follows_cr(&self.buffer, i);
        let collapsed = r.is_empty();
        if inside(r.start) {
            r.start -= 1;
        }
        if collapsed {
            r.end = r.start;
        } else if inside(r.end) {
            r.end += 1;
        }
        r
    }
    fn units(&self, r: Range<usize>) -> Range<usize> {
        self.buffer.byte_to_utf16(r.start)..self.buffer.byte_to_utf16(r.end)
    }
    fn native(
        &mut self,
        range: Option<Range<usize>>,
        s: &str,
        selection: Option<Option<Range<usize>>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(w) || !session::user_activity(cx) {
            return;
        }
        if self.grid.active {
            return;
        }
        // Merge only contiguous native keystrokes. Pasting, replacing a
        // selection, composing text and crossing a line are independent edits.
        let typed = range.is_none()
            && selection.is_none()
            && self.marked.is_none()
            && self.selection.range().is_empty()
            && s.chars()
                .next()
                .is_some_and(|c| !c.is_control() && c.len_utf8() == s.len());
        let join = typed
            && self
                .last_typed
                .take()
                .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(650))
            && self.history.back.back().is_some_and(|e| {
                e.at + e.inserted.len() == self.selection.head && e.inserted.len() < 4096
            });
        let prev = self.marked.take();
        let r = range
            .map(|r| self.editable_range(r))
            .or_else(|| prev.clone())
            .unwrap_or_else(|| self.selection.range());
        let a = r.start;
        let after = if let Some(Some(sel)) = selection.clone() {
            let at = bytes(s, sel);
            Selection {
                anchor: a + at.start,
                head: a + at.end,
            }
        } else {
            Selection::at(a + s.len())
        };
        let same =
            prev.as_ref() == Some(&r)
                && self.history.back.back().is_some_and(|e| {
                    e.at == r.start && self.buffer.range_eq(r.clone(), &e.inserted)
                });
        let text = if s.is_empty() {
            empty_replacement(&self.buffer, &r)
        } else {
            s
        };
        let applied = self.apply(r, text.into(), None, after, cx);
        if applied && typed {
            self.last_typed = Some(std::time::Instant::now());
            if join && self.history.back.len() >= 2 {
                // Both edits are insertions. Their combined byte weight is unchanged.
                let last = self.history.back.pop_back().unwrap();
                let previous = self.history.back.back_mut().unwrap();
                previous.inserted.push_str(&last.inserted);
                previous.after = last.after;
            }
        }
        if applied && same && self.history.back.len() >= 2 {
            // A sequence of marked IME updates is one undo step.
            let last = self.history.back.pop_back().unwrap();
            let original = self.history.back.back_mut().unwrap();
            self.history.weight -= last.removed.len() + original.inserted.len();
            original.inserted = last.inserted;
            original.after = last.after;
        }
        if selection.is_some() && !s.is_empty() && self.buffer.range_eq(a..a + s.len(), s) {
            self.marked = Some(a..a + s.len());
        }
        w.notify_text_input_changed(&self.focus);
    }
    pub(super) fn brackets(&self) -> [Option<usize>; 2] {
        let pos = self.selection.head;
        let pairs = b"()[]{}";
        let which = |c: char| pairs.iter().position(|&b| char::from(b) == c);
        let (i, k) = if let Some(k) = self.buffer.char_at(pos).and_then(which) {
            (pos, k)
        } else if let Some(k) = self.before(pos).and_then(which) {
            (self.buffer.prev(pos), k)
        } else {
            return [None, None];
        };
        let forward = k % 2 == 0;
        let a = if forward {
            i + 1
        } else {
            self.buffer.byte_to_utf16(i).saturating_sub(16384)
        };
        let bytes = if forward {
            a..self
                .buffer
                .utf16_to_byte(self.buffer.byte_to_utf16(i) + 16384)
        } else {
            self.buffer.utf16_to_byte(a)..i
        };
        let part = self.buffer.slice(bytes.clone());
        let mut level = 0;
        for n in 0..part.len() {
            let j = if forward { n } else { part.len() - n - 1 };
            let b = part.as_bytes()[j];
            if b == pairs[k] {
                level += 1;
            }
            if b == pairs[k ^ 1] {
                if level == 0 {
                    return [Some(i), Some(bytes.start + j)];
                }
                level -= 1;
            }
        }
        [Some(i), None]
    }
}
impl EntityInputHandler for Pane {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.to_bytes(r);
        *adjusted = Some(self.units(r.clone()));
        Some(self.buffer.slice(r).into_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.units(self.selection.range()),
            reversed: self.selection.head < self.selection.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|r| self.units(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }
    fn paste(&mut self, item: ClipboardItem, w: &mut Window, cx: &mut Context<Self>) {
        if !session::user_activity(cx) || !self.focus.is_focused(w) {
            return;
        }
        if self.grid.active {
            if let Some(s) = item.text() {
                self.patch_cell(&s, cx);
            }
            return;
        }
        for entry in item.entries() {
            if let ClipboardEntry::ExternalPaths(files) = entry
                && let Some(file) = files.paths().first()
            {
                self.file(file.clone(), cx);
                return;
            }
        }
        if let Some(s) = item.text().filter(|s| !s.is_empty()) {
            self.insert(&s, cx);
            w.notify_text_input_changed(&self.focus);
        }
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.native(r, s, None, w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.native(r, s, Some(sel), w, cx);
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        b: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.caret_bounds(self.buffer.utf16_to_byte(r.start))
            .or(Some(b))
            .map(|b| crate::display::ime_bounds(b, w, cx))
    }
    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.hit(crate::display::ime_point(pt, w, cx))
            .map(|pos| self.buffer.byte_to_utf16(pos))
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let r = self.editable_range(r);
        self.column = None;
        self.selection = Selection {
            anchor: r.start,
            head: r.end,
        };
        self.reveal = true;
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.buffer.byte_to_utf16(self.buffer.len()))
    }
}
#[cfg(test)]
mod tests {
    use super::{Buffer, empty_replacement, indent_rows, word_move};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn word_steps_cross_utf8_windows_without_splitting_crlf() {
        let token = "Поле_9汉".repeat(900);
        let text = format!("{token} ... 🔎 token\r\nfinish");
        let doc = Buffer::from(text.as_str());
        let next = text.find("token").unwrap();
        let cr = text.find('\r').unwrap();
        assert_eq!(word_move(&doc, 0, true), next);
        assert_eq!(word_move(&doc, next, false), 0);
        assert_eq!(word_move(&doc, next, true), cr);
        assert_eq!(word_move(&doc, cr, true), cr + 2);
        assert_eq!(word_move(&doc, cr + 2, false), cr);
        assert_eq!(word_move(&doc, cr, false), next);
        assert_eq!(word_move(&doc, doc.len(), false), cr + 2);
    }

    #[test]
    fn indent_multiline_is_reversible_and_cancellable() {
        let text = "строка\r\n\t2\r\r3\n\nчетыре";
        let doc = Buffer::from(text);
        let cancel = AtomicBool::new(false);
        let indented =
            indent_rows(&doc, 0..doc.len(), 4 * doc.line_count(), false, &cancel).unwrap();
        assert_eq!(
            indented.text,
            "    строка\r\n    \t2\r    \r    3\n    \n    четыре"
        );
        let next = Buffer::from(indented.text.as_str());
        let restored = indent_rows(&next, 0..next.len(), 0, true, &cancel).unwrap();
        assert_eq!(restored.text, text);
        assert!(indent_rows(&doc, 0..doc.len(), 0, true, &AtomicBool::new(true)).is_none());
    }

    #[test]
    fn deleting_content_does_not_merge_standalone_cr_and_lf() {
        let mut doc = Buffer::from("a\r    \nb");
        let deindent = indent_rows(&doc, 0..doc.len(), 0, true, &AtomicBool::new(false)).unwrap();
        assert_eq!(deindent.text, "a\r\r\nb");
        let gap = doc.line_range(1);
        assert!(doc.replace(gap.clone(), empty_replacement(&doc, &gap)));
        assert_eq!(doc.text(), deindent.text);
        assert_eq!(doc.position(gap.start), (1, 0));
        assert_eq!(doc.line_count(), 3);
        let line_break = gap.start..doc.next(gap.start);
        assert_eq!(empty_replacement(&doc, &line_break), "");
    }
}
