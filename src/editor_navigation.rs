//! A keyboard stop is distinct from an insertion point. In particular,
//! passing through a list or code sample must never indent it.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum BodyTab {
    Block { row: usize, origin: (Pos, Pos) },
    // Only an edit entered from the Tab route returns to it on Escape.
    // Direct edits keep the usual Escape / Ctrl+Enter command for code.
    Editing(usize),
}

pub(super) fn indents(block: &Value) -> bool {
    block["type"] == "code" || block["listStyle"].as_str().is_some_and(|s| !s.is_empty())
}

impl Editor {
    pub(crate) fn body_tabs(&self) -> bool {
        !self.embedded
            && !self.quick
            && !self.chrome.active()
            && !self.is_canvas()
            && self.data.is_none()
            && self.inline.is_none()
    }

    pub(crate) fn body_focus(&self, w: &Window) -> Option<usize> {
        match self.body_tab {
            Some(BodyTab::Block { row, .. })
                if row == self.doc.caret.row && self.focus.is_focused(w) =>
            {
                Some(row)
            }
            _ => None,
        }
    }

    // Text normally scrolls to the caret. A tab stop also includes the
    // code header or a widget with no text layout at all.
    pub(super) fn reveal_tab_row(&mut self, row: usize, rect: Bounds<Pixels>, w: &mut Window) {
        if !self.reveal || self.body_focus(w) != Some(row) {
            return;
        }
        let view = self.viewport;
        // Keep the bottom status label clear of the active block.
        let bottom = view.bottom() - px(46.).min(view.size.height * 0.25);
        let tall = rect.size.height > bottom - view.top();
        if view.size.height <= px(0.) || tall && self.doc.caret.byte != 0 {
            return;
        }
        self.reveal = false;
        let shift = if rect.top() < view.top() || tall {
            view.top() - rect.top()
        } else if rect.bottom() > bottom {
            bottom - rect.bottom()
        } else {
            return;
        };
        self.windowed.scroll(&self.scroll, shift);
        w.request_animation_frame();
    }

    pub(super) fn edit_tab_target(&mut self) {
        if let Some(BodyTab::Block { row, .. } | BodyTab::Editing(row)) = self.body_tab {
            self.body_tab = (row == self.doc.caret.row && indents(&self.doc.body[row]))
                .then_some(BodyTab::Editing(row));
        }
    }

    pub(crate) fn focus_body(&mut self, last: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.body_tabs() {
            self.resume(w, cx);
            return;
        }
        let row = if last { self.doc.body.len() - 1 } else { 0 };
        self.focus_body_row(row, w, cx);
    }

    pub(crate) fn focus_body_row(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        // Retain a possibly reversed selection for a round trip through the
        // surrounding blocks. Moving focus itself creates no history entry.
        let origin = match self.body_tab {
            Some(BodyTab::Block { origin, .. }) => origin,
            _ => (self.doc.anchor, self.doc.caret),
        };
        self.resume(w, cx);
        let (anchor, caret) = if row == origin.1.row {
            origin
        } else {
            let start = Pos { row, byte: 0 };
            (start, start)
        };
        self.doc.select(anchor, caret);
        self.clear_destination(cx);
        self.body_tab = Some(BodyTab::Block { row, origin });
        self.reveal = true;
        w.notify_text_selection_changed(&self.focus);
    }

    pub(crate) fn step_body(
        &mut self,
        row: usize,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(next) = row.checked_add_signed(if back { -1 } else { 1 })
            && next < self.doc.body.len()
        {
            self.focus_body_row(next, w, cx);
            return;
        }
        if let Some(BodyTab::Block {
            origin: (anchor, caret),
            ..
        }) = self.body_tab.take()
        {
            self.doc.select(anchor, caret);
        }
        if back {
            self.focus_toolbar(true, w, cx);
        } else {
            self.title.read(cx).focus_handle(cx).focus(w, cx);
            cx.notify();
        }
    }

    pub(super) fn body_key(
        &mut self,
        key: &str,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(key, "tab" | "enter" | "escape")
            || !self.body_tabs()
            || self.drag.is_some()
            || self.menu.is_some()
        {
            return false;
        }
        let row = self.doc.caret.row;
        let m = e.keystroke.modifiers;
        let focused = self.body_focus(w).is_some();
        match key {
            "tab" if !m.alt && (focused || !indents(&self.doc.body[row])) => {
                self.step_body(row, m.shift, w, cx);
            }
            "enter" if focused && m == Modifiers::default() => {
                if indents(&self.doc.body[row]) {
                    self.edit_tab_target();
                    cx.notify();
                } else {
                    return self.enter_tab_widget(row, w, cx);
                }
            }
            "escape"
                if self.code_menu.is_none() && focused && self.doc.anchor == self.doc.caret =>
            {
                self.resume(w, cx)
            }
            "escape"
                if self.code_menu.is_none()
                    && self.doc.anchor == self.doc.caret
                    && matches!(self.body_tab, Some(BodyTab::Editing(i)) if i == row) =>
            {
                self.focus_body_row(row, w, cx);
            }
            _ => return false,
        }
        true
    }
}
