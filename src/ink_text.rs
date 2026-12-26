//! Local draft for map captions and folder names. Changes reach the map on confirmation.
use crate::draw::{DARK, LIGHT};
use crate::editor::{OpenTag, tags};
use gpui::{prelude::*, *};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use zeroize::{Zeroize, Zeroizing};

// This context is present only on the active text path. It lets the shell
// reserve Option+Arrow for editing without disabling history on other views.
pub(crate) const WORD_NAVIGATION: &str = "VideronWordNavigation";

pub(crate) fn owns_word_motion(k: &Keystroke, w: &Window) -> bool {
    cfg!(target_os = "macos")
        && matches!(k.key.as_str(), "left" | "right")
        && k.modifiers.alt
        && !k.modifiers.control
        && !k.modifiers.platform
        && w.context_stack()
            .iter()
            .any(|c| c.contains(WORD_NAVIGATION))
}

// Share the native caret rules between single-line fields and note bodies.
// Shift extends the selection along the same route.
pub(crate) fn caret_motion(key: &str, m: Modifiers, mac: bool) -> (&str, bool) {
    if mac && m.platform && !m.alt && !m.control {
        match key {
            "left" => return ("home", false),
            "right" => return ("end", false),
            "up" => return ("home", true),
            "down" => return ("end", true),
            _ => {}
        }
    }
    let option = mac && m.alt && !m.platform && !m.control && matches!(key, "left" | "right");
    (key, option || (m.control || m.platform) && !m.alt)
}

// The input is the part of the current block on one side of the caret.
// Option+Right lands at the end of the next word. Ctrl+Right on Windows
// lands at the beginning of the next word instead.
pub(crate) fn word_stop(text: &str, forward: bool, mac: bool, deleting: bool) -> usize {
    let mut parts = text.split_word_bound_indices();
    if !forward {
        return parts
            .rfind(|(_, s)| !s.trim().is_empty())
            .map_or(0, |(i, _)| i);
    }
    // Delete a word without also consuming the space after it.
    if mac || deleting {
        parts
            .find(|(_, s)| !s.trim().is_empty())
            .map_or(text.len(), |(i, s)| i + s.len())
    } else {
        parts
            .skip(1)
            .find(|(_, s)| !s.trim().is_empty())
            .map_or(text.len(), |(i, _)| i)
    }
}

const LINE: f32 = 22.;
const MAX_ROWS: usize = 6;

#[path = "ink_password.rs"]
mod peek;
pub(crate) use peek::eye;
const UNDO_DEPTH: usize = 48;

// GPUI's native text services use UTF-16. Shaping and String edits use byte indices.
pub(crate) fn bytes(text: &str, range: Range<usize>) -> Range<usize> {
    let offset = |mut units: usize| {
        for (i, c) in text.char_indices() {
            if units == 0 {
                return i;
            }
            units = units.saturating_sub(c.len_utf16());
        }
        text.len()
    };
    offset(range.start)..offset(range.end.max(range.start))
}

pub(crate) fn utf16(text: &str, range: Range<usize>) -> Range<usize> {
    text[..range.start].encode_utf16().count()..text[..range.end].encode_utf16().count()
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Draft {
    text: String,
    anchor: usize,
    head: usize,
    single_line: bool,
}

impl Draft {
    // The formula bar is one line high, but an existing TSV cell may have
    // embedded tabs and any mixture of CR, LF and CRLF. Keep their byte offsets.
    fn sheet_cell(text: String) -> Self {
        Self {
            head: text.len(),
            text,
            anchor: 0,
            single_line: true,
        }
    }

    fn folder(value: &str) -> Self {
        let mut draft = Self {
            single_line: true,
            ..Self::default()
        };
        draft.replace(0..0, value, None);
        draft.anchor = 0;
        draft
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.head.max(self.anchor)
    }

    fn set(&mut self, to: usize, extend: bool) {
        self.head = to;
        if !extend {
            self.anchor = to;
        }
    }

    fn shortcut_target(&self, key: &str, mods: Modifiers, mac: bool) -> Option<usize> {
        if !self.single_line {
            return None;
        }
        let direction = match key {
            "delete" => "right",
            "backspace" => "left",
            "left" | "right" | "up" | "down" => key,
            _ => return None,
        };
        let deleting = matches!(key, "backspace" | "delete");
        match caret_motion(direction, mods, mac) {
            ("home", _) => Some(0),
            ("end", _) => Some(self.text.len()),
            ("left", true) => Some(word_stop(&self.text[..self.head], false, mac, deleting)),
            ("right", true) => {
                Some(self.head + word_stop(&self.text[self.head..], true, mac, deleting))
            }
            _ => None,
        }
    }

    fn adjacent(&self, forward: bool) -> usize {
        if forward {
            self.head
                + self.text[self.head..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        } else {
            self.text[..self.head]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        }
    }

    fn replace(
        &mut self,
        range: Range<usize>,
        value: &str,
        selected: Option<Range<usize>>,
    ) -> Range<usize> {
        let start = range.start;
        // Native input, clipboard paste and IME updates all pass through here.
        // Keep the entire name so the parent can report a length error.
        let normalize = |s: &str| {
            let s = s.replace("\r\n", "\n");
            if self.single_line {
                s.replace(
                    |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'),
                    " ",
                )
            } else {
                s.replace('\r', "\n")
            }
        };
        let sel = selected.map(|r| {
            // A CRLF may become one character before the composing selection.
            let original = bytes(value, r);
            normalize(&value[..original.start]).len()..normalize(&value[..original.end]).len()
        });
        let value = normalize(value);
        self.text.replace_range(range, &value);
        let sel = sel.unwrap_or(value.len()..value.len());
        self.anchor = start + sel.start;
        self.head = start + sel.end;
        start..start + value.len()
    }
}

// Passwords never enter the cloneable Draft, retained rows or undo history.
// A user-requested peek paints one transient grapheme at a time.
// The platform sees one bullet per grapheme, including during composition.
#[derive(Default)]
struct Password {
    value: Zeroizing<String>,
    // IME text may merge with a preceding grapheme, e.g. a combining accent.
    // Keep its exact byte range until the IME commits or cancels that edit.
    marked: Option<Range<usize>>,
}

impl Password {
    fn replace(
        &mut self,
        draft: &mut Draft,
        range: Range<usize>,
        text: &str,
        composition: Option<Option<Range<usize>>>,
    ) -> Range<usize> {
        const MASK: &str = "•";
        let offset = |index: usize| {
            self.value
                .grapheme_indices(true)
                .nth(index / MASK.len())
                .map_or(self.value.len(), |(i, _)| i)
        };
        let cut = self
            .marked
            .take()
            .unwrap_or_else(|| offset(range.start)..offset(range.end));
        // Build in a pre-sized buffer to avoid leaving old bytes in an
        // allocation discarded by a growing or shrinking String edit.
        let mut next = Zeroizing::new(String::with_capacity(
            self.value.len() - cut.len() + text.len(),
        ));
        next.push_str(&self.value[..cut.start]);
        let keep = |c: &char| !matches!(*c, '\r' | '\n' | '\u{2028}' | '\u{2029}');
        next.extend(text.chars().filter(keep));
        let inserted = cut.start..next.len();
        next.push_str(&self.value[cut.end..]);
        self.value = next;
        if composition.is_some() && !inserted.is_empty() {
            self.marked = Some(inserted.clone());
        }

        draft.text = MASK.repeat(self.value.graphemes(true).count());
        let masked = |end: usize| {
            self.value
                .grapheme_indices(true)
                .take_while(|(i, _)| *i < end)
                .count()
                * MASK.len()
        };
        if let Some(selected) = composition.flatten() {
            let selected = bytes(text, selected);
            let cursor = |i| {
                masked(
                    inserted.start
                        + text[..i]
                            .chars()
                            .filter(keep)
                            .map(char::len_utf8)
                            .sum::<usize>(),
                )
            };
            draft.anchor = cursor(selected.start);
            draft.head = cursor(selected.end);
        } else {
            draft.set(masked(inserted.end), false);
        }
        let end = masked(inserted.end);
        let start = if inserted.is_empty() {
            end
        } else {
            masked(inserted.start + 1) - MASK.len()
        };
        start..end
    }

    fn paste(item: ClipboardItem) -> Zeroizing<String> {
        let len = item
            .entries
            .iter()
            .map(|entry| match entry {
                ClipboardEntry::String(s) => s.text.len(),
                _ => 0,
            })
            .sum();
        let mut value = Zeroizing::new(String::with_capacity(len));
        for entry in item.entries {
            if let ClipboardEntry::String(mut s) = entry {
                value.push_str(&s.text);
                s.text.zeroize();
                s.metadata.zeroize();
            }
        }
        value
    }
}

struct Row {
    start: usize,
    line: ShapedLine,
}

impl Row {
    fn end(&self) -> usize {
        self.start + self.line.text.len()
    }

    fn x(&self, index: usize) -> Pixels {
        self.line
            .x_for_index(index.clamp(self.start, self.end()) - self.start)
    }

    fn hit(&self, x: Pixels) -> (usize, bool) {
        let index = self.start + self.line.closest_index_for_x(x);
        (index, index == self.end())
    }

    // A soft break has two visual positions for the same UTF-8 byte.
    // End and clicks at the right edge belong to the preceding row.
    fn at(rows: &[Self], index: usize, upstream: bool) -> usize {
        if upstream {
            rows.partition_point(|r| r.end() < index)
                .min(rows.len().saturating_sub(1))
        } else {
            rows.partition_point(|r| r.start <= index).saturating_sub(1)
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct TitleHistory {
    value: String,
    caret: usize,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
}

pub struct CaptionInput {
    pub dark: bool,
    width: f32,
    fill_width: bool,
    area_height: Option<f32>,
    caret_upstream: bool,
    placeholder: &'static str,
    max_chars: Option<usize>,
    focus: FocusHandle,
    draft: Draft,
    password: Option<Password>,
    allow_peek: bool,
    peek: Option<(Subscription, Subscription)>,
    marked: Option<Range<usize>>,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    rows: Vec<Row>,
    bounds: Bounds<Pixels>,
    scroll: Point<Pixels>,
    reveal: bool,
    selecting: bool,
    colors: Vec<(Range<usize>, u32)>,
    title_tags: bool,
    search: Option<Range<usize>>,
    tag_press: Option<Point<Pixels>>,
    list_navigation: bool,
    table_cell: bool,
}

impl CaptionInput {
    pub(crate) fn title_history(&self) -> Option<TitleHistory> {
        (self.title_tags
            && self.password.is_none()
            && (!self.undo.is_empty()
                || !self.redo.is_empty()
                || self.draft.head != self.draft.text.len()))
        .then(|| TitleHistory {
            value: self.draft.text.clone(),
            caret: self.draft.head,
            undo: self.undo.clone(),
            redo: self.redo.clone(),
        })
    }

    pub(crate) fn restore_title(&mut self, history: TitleHistory) {
        if self.title_tags && self.password.is_none() && self.draft.text == history.value {
            if self.draft.text.is_char_boundary(history.caret) {
                self.draft.set(history.caret, false);
            }
            self.undo = history.undo;
            self.redo = history.redo;
        }
    }

    pub fn new(value: String, cx: &mut Context<Self>) -> Self {
        let mut draft = Draft::default();
        draft.replace(0..0, &value, None);
        Self::with_draft(draft, cx)
    }

    pub(crate) fn table_cell(value: String, cx: &mut Context<Self>) -> Self {
        let mut input = Self::new(value, cx);
        input.table_cell = true;
        input
    }

    pub(crate) fn sheet_cell(value: String, cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_draft(Draft::sheet_cell(value), cx);
        input.table_cell = true;
        input
    }

    pub fn single_line(value: String, cx: &mut Context<Self>) -> Self {
        Self::with_draft(Draft::folder(&value), cx)
    }

    pub(super) fn password(cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_draft(Draft::folder(""), cx);
        input.password = Some(Password::default());
        input.allow_peek = true;
        input
    }

    pub(crate) fn password_value(value: &str, cx: &mut Context<Self>) -> Self {
        let mut field = Self::password(cx);
        // Inline credentials already have a separate, row-scoped control.
        field.allow_peek = false;
        if let Some(password) = &mut field.password {
            password.replace(&mut field.draft, 0..0, value, None);
        }
        field
    }
    pub(crate) fn secret(&self) -> Option<&str> {
        self.password.as_ref().map(|p| p.value.as_str())
    }
    pub(crate) fn selection_bytes(&self) -> Range<usize> {
        self.draft.selection()
    }

    // Treat a completed phrase like a single normal edit without turning
    // automatic recognition into activity that resets the lock timer.
    pub(crate) fn insert_phrase(
        &mut self,
        range: Range<usize>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(Some(utf16(&self.draft.text, range)), text, None, w, cx);
    }
    pub(crate) fn composing(&self) -> bool {
        self.marked.is_some()
    }
    // Hashtags are active only on the ordinary editor's single-line title.
    pub(crate) fn note_title(mut self) -> Self {
        self.title_tags = self.draft.single_line && self.password.is_none();
        self
    }

    // Let an empty search box delegate Home/End to the result list.
    pub(crate) fn list_navigation(mut self) -> Self {
        self.list_navigation = true;
        self
    }

    fn tags(&self) -> Vec<tags::Tag> {
        if self.title_tags && self.draft.text.contains('#') {
            videron_map::note_tags::tag_ranges(&self.draft.text)
        } else {
            Vec::new()
        }
    }

    // A freshly opened title starts selected for immediate renaming.
    // Entering a search result elsewhere should not look like a second hit.
    pub(crate) fn collapse_for_search(&mut self, cx: &mut Context<Self>) {
        if self.title_tags && self.marked.is_none() && self.draft.anchor != self.draft.head {
            self.draft.head = 0;
            self.draft.anchor = 0;
            self.reveal = true;
            cx.notify();
        }
    }

    pub(crate) fn clear_search(&mut self, cx: &mut Context<Self>) {
        if self.search.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn reveal_search(
        &mut self,
        raw: &str,
        span: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.title_tags || raw.get(span.clone()).is_none() {
            return false;
        }
        // Imported titles may contain CRLF or Unicode separators. Use
        // exactly the same normalization as the title field, not a byte
        // index in a lowercased string.
        let span = if raw == self.draft.text {
            span
        } else {
            let at = |i| Draft::folder(&raw[..i]).text.len();
            at(span.start)..at(span.end)
        };
        if self.draft.text.get(span.clone()).is_none() {
            return false;
        }
        self.focus.focus(w, cx);
        self.draft.set(span.start, false);
        self.updated(false, w, cx);
        self.search = Some(span);
        true
    }

    pub(crate) fn reveal_tag(&mut self, tag: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((span, _)) = self.tags().into_iter().find(|(_, value)| value == tag) else {
            return false;
        };
        self.focus.focus(w, cx);
        self.draft.set(span.start, false);
        self.updated(false, w, cx);
        true
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn tag_point(&self, tag: &str) -> Point<Pixels> {
        let (span, _) = self
            .tags()
            .into_iter()
            .find(|(_, value)| value == tag)
            .unwrap();
        self.fragments(span)[0].center()
    }

    pub(crate) fn limit(mut self, n: usize) -> Self {
        self.max_chars = Some(n);
        self
    }
    pub(crate) fn resize(&mut self, width: f32, dark: bool, cx: &mut Context<Self>) {
        if self.width != width || self.dark != dark {
            self.width = width;
            self.dark = dark;
            self.reveal = true;
            cx.notify();
        }
    }
    pub(crate) fn placeholder(mut self, value: &'static str) -> Self {
        self.placeholder = value;
        self
    }
    pub(super) fn take_password(&mut self) -> Zeroizing<String> {
        self.peek = None;
        let Some(password) = &mut self.password else {
            return Zeroizing::default();
        };
        self.draft = Draft::folder("");
        self.marked = None;
        self.rows.clear();
        self.scroll = Point::default();
        self.selecting = false;
        self.reveal = true;
        std::mem::take(password).value
    }

    fn with_draft(draft: Draft, cx: &mut Context<Self>) -> Self {
        Self {
            dark: true,
            width: 300.,
            fill_width: false,
            area_height: None,
            caret_upstream: false,
            placeholder: "",
            max_chars: None,
            focus: cx.focus_handle(),
            draft,
            password: None,
            allow_peek: false,
            peek: None,
            marked: None,
            undo: Vec::new(),
            redo: Vec::new(),
            rows: Vec::new(),
            bounds: Bounds::default(),
            scroll: Point::default(),
            reveal: true,
            selecting: false,
            colors: Vec::new(),
            title_tags: false,
            search: None,
            tag_press: None,
            list_navigation: false,
            table_cell: false,
        }
    }

    /// Ordered, non-overlapping UTF-8 ranges for the formula bar. Decoration
    /// stays out of the draft, clipboard, and its undo history.
    pub(crate) fn set_colors(&mut self, colors: Vec<(Range<usize>, u32)>) {
        if self.password.is_none() && self.draft.single_line {
            self.colors = colors;
        }
    }

    pub(super) fn needs_area(&self, width: f32, height: f32, dark: bool) -> bool {
        self.width != width || self.area_height != Some(height) || self.dark != dark
    }
    pub(super) fn set_area(&mut self, width: f32, height: f32, dark: bool, cx: &mut Context<Self>) {
        self.width = width;
        self.area_height = Some(height);
        self.dark = dark;
        self.reveal = true;
        cx.notify();
    }

    pub fn compact(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub(crate) fn fill_width(mut self) -> Self {
        self.fill_width = true;
        self
    }
    // File import belongs to the data editor's undo transaction.
    pub(crate) fn set_import_title(&mut self, name: &str, cx: &mut Context<Self>) {
        debug_assert!(self.title_tags && self.password.is_none());
        self.draft = Draft::folder(name);
        self.draft.anchor = self.draft.head;
        self.marked = None;
        self.search = None;
        self.rows.clear();
        self.reveal = true;
        self.redo.clear();
        cx.notify();
    }
    // Programmatic picker updates do not create text undo steps.
    pub fn set_display_value(&mut self, value: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.password.is_some() {
            return;
        }
        self.marked = None;
        self.undo.clear();
        self.redo.clear();
        self.draft = Draft::folder(value);
        self.draft.anchor = self.draft.head;
        self.updated(true, w, cx);
    }
    pub(crate) fn resume_title(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // A newly constructed title selects the full name for renaming. Never
        // overwrite it with the first keystroke after unlocking the session.
        self.draft.set(self.draft.head, false);
        self.focus.focus(w, cx);
        self.updated(false, w, cx);
    }

    pub(crate) fn focus_and_select(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        if self.marked.is_none() {
            self.draft.anchor = 0;
            self.draft.head = self.draft.text.len();
            self.updated(false, w, cx);
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.draft.text
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_title_scroll(&self) -> Pixels {
        self.scroll.x
    }

    pub fn value(&self) -> String {
        self.draft.text.clone()
    }

    fn updated(&mut self, edit: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.search = None;
        self.reveal = true;
        if edit {
            self.caret_upstream = false;
            self.rows.clear();
            w.notify_text_input_changed(&self.focus);
        } else {
            w.notify_text_selection_changed(&self.focus);
        }
        cx.notify();
    }

    fn remember_edit(&mut self) {
        if self.password.is_none() {
            if self.undo.len() == UNDO_DEPTH {
                self.undo.remove(0);
            }
            self.undo.push(self.draft.clone());
            self.redo.clear();
        }
    }

    // A reference pick or function wraps existing cell data, including any
    // tabs and line breaks. Only fresh keyboard input needs normalization.
    pub(crate) fn apply_formula(
        &mut self,
        text: String,
        at: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.table_cell
            || !self.draft.single_line
            || self.composing()
            || !crate::session::user_activity(cx)
        {
            return;
        }
        let edit = text != self.draft.text;
        if edit {
            self.remember_edit();
            self.draft.text = text;
        }
        self.draft.set(at, false);
        self.focus.focus(w, cx);
        self.updated(edit, w, cx);
    }

    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        composition: Option<Option<Range<usize>>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| bytes(&self.draft.text, r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.draft.selection());
        if let Some(max) = self.max_chars
            && self.draft.text[..range.start].chars().count()
                + self.draft.text[range.end..].chars().count()
                + text.chars().count()
                > max
        {
            return;
        }
        if self.marked.is_none() {
            if range.is_empty() && text.is_empty() {
                return;
            }
            self.remember_edit();
        }
        self.dismiss_peek(cx);
        let composing = composition.is_some();
        let inserted = if let Some(password) = &mut self.password {
            if self.marked.as_ref() != Some(&range) {
                password.marked = None;
            }
            password.replace(&mut self.draft, range, text, composition)
        } else {
            self.draft.replace(range, text, composition.flatten())
        };
        self.marked = (composing && !inserted.is_empty()).then_some(inserted);
        self.updated(true, w, cx);
    }

    fn caret_row(&self) -> usize {
        Row::at(&self.rows, self.draft.head, self.caret_upstream)
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_peek(cx);
        if crate::shortcuts::prefers_text(e) || crate::shortcuts::shell_key(e) {
            return;
        }
        if self.marked.is_some() {
            return;
        }
        let key = crate::shortcuts::key(&e.keystroke);
        let mods = e.keystroke.modifiers;
        let cmd = crate::shortcuts::command(&e.keystroke);
        let sel = self.draft.selection();
        let head = self.draft.head;
        if self.title_tags
            && tags::opens_tag(e)
            && sel.is_empty()
            && let Some((span, tag)) = self
                .tags()
                .into_iter()
                .find(|(span, _)| span.start <= head && head <= span.end)
        {
            if !e.is_held {
                let anchor = self.fragments(span).first().copied().unwrap_or(self.bounds);
                cx.emit(OpenTag(tag, anchor));
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if let Some(target) = self
            .draft
            .shortcut_target(key, mods, cfg!(target_os = "macos"))
        {
            if matches!(key, "backspace" | "delete") {
                // Pass a range instead of moving the anchor so Undo restores
                // the original caret. Password drafts contain only bullets.
                let range = sel
                    .is_empty()
                    .then(|| utf16(&self.draft.text, head.min(target)..head.max(target)));
                self.replace_text_in_range(range, "", w, cx);
            } else {
                self.draft.set(target, mods.shift);
                self.updated(false, w, cx);
            }
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        match key {
            // The parent handles Esc and confirmation. Only captions insert a newline.
            "enter"
                if !mods.control
                    && !mods.platform
                    && !self.draft.single_line
                    && (!self.table_cell || mods.shift) =>
            {
                self.replace_text_in_range(None, "\n", w, cx)
            }
            "a" if cmd => {
                self.draft.anchor = 0;
                self.draft.head = self.draft.text.len();
                self.updated(false, w, cx);
            }
            "c" | "x" if cmd => {
                if self.password.is_none() && !sel.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.draft.text[sel].to_owned(),
                    ));
                    if key == "x" {
                        self.replace_text_in_range(None, "", w, cx);
                    }
                }
            }
            "v" if cmd => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, w, cx);
                }
            }
            "z" | "y" if cmd => {
                let (from, to) = if mods.shift || key == "y" {
                    (&mut self.redo, &mut self.undo)
                } else {
                    (&mut self.undo, &mut self.redo)
                };
                if self.password.is_none()
                    && let Some(previous) = from.pop()
                {
                    to.push(std::mem::replace(&mut self.draft, previous));
                    self.marked = None;
                    self.updated(true, w, cx);
                }
            }
            "backspace" | "delete" => {
                if sel.is_empty() {
                    self.draft.anchor = self.draft.adjacent(key == "delete");
                }
                self.replace_text_in_range(None, "", w, cx);
            }
            "up" | "down" if self.draft.single_line => return,
            "home" | "end"
                if self.list_navigation
                    && self.draft.text.is_empty()
                    && !mods.shift
                    && !mods.alt
                    && !cmd =>
            {
                return;
            }
            "left" | "right" | "up" | "down" | "home" | "end" => {
                let row = self.caret_row();
                let (next, upstream) = match key {
                    "left" if !mods.shift && !sel.is_empty() => (sel.start, false),
                    "right" if !mods.shift && !sel.is_empty() => (sel.end, true),
                    "left" | "right" => (self.draft.adjacent(key == "right"), key == "right"),
                    "home" if cmd => (0, false),
                    "end" if cmd => (self.draft.text.len(), false),
                    _ if self.rows.is_empty() => (head, false),
                    "home" => (self.rows[row].start, false),
                    "end" => (self.rows[row].end(), true),
                    "up" if row == 0 => (0, false),
                    "down" if row + 1 == self.rows.len() => (self.draft.text.len(), false),
                    _ => self.rows[if key == "up" { row - 1 } else { row + 1 }]
                        .hit(self.rows[row].x(head)),
                };
                self.caret_upstream = self.area_height.is_some() && upstream;
                self.draft.set(next, mods.shift);
                self.updated(false, w, cx);
            }
            // Let the platform's input method handle printable keys.
            _ => return,
        }
        cx.stop_propagation();
    }

    fn index_at(&self, point: Point<Pixels>) -> Option<(usize, bool)> {
        let local = point - self.bounds.origin + self.scroll;
        let row = (f32::from(local.y) / LINE) as usize;
        self.rows
            .get(row)
            .or_else(|| self.rows.last())
            .map(|r| r.hit(local.x))
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.dismiss_peek(cx);
        self.focus.focus(w, cx);
        if let Some((index, upstream)) = self.index_at(e.position) {
            self.caret_upstream = self.area_height.is_some() && upstream;
            self.selecting = true;
            self.tag_press =
                (self.title_tags && e.click_count == 1 && !e.modifiers.shift && !e.modifiers.alt)
                    .then_some(e.position);
            self.draft.set(index, e.modifiers.shift);
            if e.click_count >= 3 || (self.password.is_some() && e.click_count == 2) {
                let row = &self.rows[self.caret_row()];
                self.draft.anchor = row.start;
                self.draft.head = row.end();
                self.caret_upstream = self.area_height.is_some();
            } else if e.click_count == 2 {
                let at_wrap = self.caret_upstream
                    && self
                        .rows
                        .get(self.caret_row() + 1)
                        .is_some_and(|r| r.start == index);
                let index = index.saturating_sub(usize::from(at_wrap));
                if let Some((i, word)) = self
                    .draft
                    .text
                    .split_word_bound_indices()
                    .find(|(i, word)| *i + word.len() > index)
                {
                    self.draft.anchor = i;
                    self.draft.head = i + word.len();
                }
            }
            self.updated(false, w, cx);
        }
    }

    fn scroll(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.scroll -= e.delta.pixel_delta(px(LINE));
        cx.notify();
    }

    fn fragments(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let origin = self.bounds.origin - self.scroll;
        let mut fragments = Vec::new();
        let first = Row::at(
            &self.rows,
            range.start,
            range.is_empty() && range.start == self.draft.head && self.caret_upstream,
        );
        for (i, row) in self.rows.iter().enumerate().skip(first) {
            if row.start > range.end || (row.start == range.end && !range.is_empty()) {
                break;
            }
            let start = row.x(range.start);
            let end = row.x(range.end)
                + if range.end > row.end() {
                    px(5.)
                } else {
                    px(0.)
                };
            fragments.push(Bounds::new(
                point(origin.x + start, origin.y + px(i as f32 * LINE)),
                size((end - start).max(px(1.5)), px(LINE)),
            ));
            if range.is_empty() {
                break;
            }
        }
        fragments
    }

    fn idle_title(&self, w: &Window) -> bool {
        self.title_tags && !self.focus.is_focused(w) && self.search.is_none()
    }

    fn measure(&mut self, bounds: Bounds<Pixels>, w: &mut Window) -> Vec<Hitbox> {
        let idle_title = self.idle_title(w);
        if (self.title_tags || self.fill_width) && self.bounds.size.width != bounds.size.width {
            self.reveal = true;
        }
        self.bounds = bounds;
        let pal = if self.dark { DARK } else { LIGHT };
        let tags = self.tags();
        let mut start = 0;
        self.rows.clear();
        let display;
        let text = if self.table_cell
            && self.draft.single_line
            && self.draft.text.contains(['\n', '\r', '\t'])
        {
            display = self.draft.text.replace(['\n', '\r', '\t'], " ");
            display.as_str()
        } else {
            self.draft.text.as_str()
        };
        for text in text.split('\n') {
            let run = TextRun {
                len: text.len(),
                font: font(crate::FONT),
                color: rgb(pal.text).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let styled;
            let runs = if !self.colors.is_empty() {
                let mut out = Vec::with_capacity(self.colors.len() * 2 + 1);
                let mut at = 0;
                for (span, color) in &self.colors {
                    if span.start < at || text.get(span.clone()).is_none() {
                        continue;
                    }
                    if span.start > at {
                        out.push(TextRun {
                            len: span.start - at,
                            ..run.clone()
                        });
                    }
                    out.push(TextRun {
                        len: span.len(),
                        color: rgb(*color).into(),
                        ..run.clone()
                    });
                    at = span.end;
                }
                if at < text.len() || out.is_empty() {
                    out.push(TextRun {
                        len: text.len() - at,
                        ..run
                    });
                }
                styled = out;
                &styled
            } else if tags.is_empty() {
                std::slice::from_ref(&run)
            } else {
                styled = tags::decorate(vec![run], &tags, pal);
                &styled
            };
            // A capture field wraps visually. The stored text and the IME's byte
            // offsets still refer to the original paragraph, without soft breaks.
            let system = w.text_system();
            let line = system.shape_line(text.to_owned().into(), px(15.), runs, None);
            let width = (bounds.size.width - px(3.)).max(px(12.));
            if self.area_height.is_some()
                && line.width() > width
                && let Ok(lines) =
                    system.shape_text(line.text.clone(), px(15.), runs, Some(width), None)
                && let Some(hard) = lines.first()
                && !hard.wrap_boundaries.is_empty()
            {
                let mut from = 0;
                for to in hard
                    .wrap_boundaries
                    .iter()
                    .map(|b| hard.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix].index)
                    .chain(std::iter::once(text.len()))
                {
                    if to <= from {
                        continue;
                    }
                    let part = &text[from..to];
                    let run = TextRun {
                        len: part.len(),
                        ..runs[0].clone()
                    };
                    let line = system.shape_line(part.to_owned().into(), px(15.), &[run], None);
                    self.rows.push(Row {
                        start: start + from,
                        line,
                    });
                    from = to;
                }
            } else {
                self.rows.push(Row { start, line });
            }
            start += text.len() + 1;
        }
        let head = self.draft.head;
        let row = self.caret_row();
        let x = self.rows[row].x(head);
        let y = px(row as f32 * LINE);
        if idle_title {
            // The unfocused header identifies the note by its beginning.
            // Recompute the caret offset on focus, including keyboard entry.
            self.scroll.x = px(0.);
            self.reveal = true;
        } else if self.reveal {
            if let Some(span) = &self.search {
                let end = self.rows[row].x(span.end);
                let spare = (bounds.size.width - (end - x)).max(px(0.));
                self.scroll.x = x - spare * 0.5;
            } else {
                self.scroll.x = self.scroll.x.min(x).max(x + px(3.) - bounds.size.width);
            }
            self.scroll.y = self.scroll.y.min(y).max(y + px(LINE) - bounds.size.height);
            self.reveal = false;
        }
        let width = self
            .rows
            .iter()
            .map(|r| r.line.width())
            .max()
            .unwrap_or_default();
        let height = px(self.rows.len() as f32 * LINE);
        self.scroll.x = self
            .scroll
            .x
            .min(width + px(3.) - bounds.size.width)
            .max(px(0.));
        self.scroll.y = self.scroll.y.min(height - bounds.size.height).max(px(0.));
        tags.into_iter()
            .flat_map(|(range, _)| self.fragments(range))
            .map(|rect| w.insert_hitbox(rect, HitboxBehavior::Normal))
            .collect()
    }

    fn paint(&self, bounds: Bounds<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let pal = if self.dark { DARK } else { LIGHT };
        if self.paint_peek(bounds, w, cx) {
            return;
        }
        let head = self.draft.head;
        let row = self.caret_row();
        let x = self.rows[row].x(head);
        let y = px(row as f32 * LINE);
        let origin = bounds.origin - self.scroll;
        if let Some(span) = &self.search {
            let color = rgba((pal.outline[0] << 8) | 62);
            if self.draft.text.trim().is_empty() {
                w.paint_quad(fill(bounds, color));
            } else {
                let width = (self.rows[row].x(span.end) - x).max(px(2.));
                w.paint_quad(fill(
                    Bounds::new(origin + point(x, y), size(width, px(LINE))),
                    color,
                ));
            }
        }
        let selection = self.draft.selection();
        if !selection.is_empty() && (!self.title_tags || self.focus.is_focused(w)) {
            for rect in self.fragments(selection.clone()) {
                w.paint_quad(fill(rect, rgba((pal.highlight << 8) | 62)));
            }
        }
        if let Some(marked) = &self.marked {
            for mut rect in self.fragments(marked.clone()) {
                rect.origin.y += px(LINE - 2.);
                rect.size.height = px(1.);
                w.paint_quad(fill(rect, rgb(pal.highlight)));
            }
        }
        let clipped_title = self.idle_title(w) && self.rows[0].line.width() > bounds.size.width;
        if clipped_title || (self.draft.text.is_empty() && !self.placeholder.is_empty()) {
            let placeholder = if clipped_title {
                SharedString::from("…")
            } else {
                crate::tr(self.placeholder)
            };
            let run = TextRun {
                len: placeholder.len(),
                font: font(crate::FONT),
                color: rgb(pal.muted).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let hint = w
                .text_system()
                .shape_line(placeholder, px(15.), &[run], None);
            if clipped_title {
                // Clip only the paint. Keep the full layout for hit testing,
                // tagged titles and the IME's byte offsets when focus returns.
                let line = &self.rows[0].line;
                let end = line
                    .index_for_x((bounds.size.width - hint.width()).max(px(0.)))
                    .unwrap_or(0);
                let width = line.x_for_index(end);
                let bounds = Bounds::new(origin, size(width, px(LINE)));
                w.with_content_mask(Some(ContentMask { bounds }), |w| {
                    let _ = line.paint(origin, px(LINE), TextAlign::Left, None, w, cx);
                });
                let _ = hint.paint(
                    origin + point(width, px(0.)),
                    px(LINE),
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                );
                return;
            }
            let _ = hint.paint(origin, px(LINE), TextAlign::Left, None, w, cx);
        }
        for (i, row) in self.rows.iter().enumerate() {
            let top = origin.y + px(i as f32 * LINE);
            if top + px(LINE) < bounds.origin.y {
                continue;
            }
            if top >= bounds.bottom() {
                break;
            }
            let _ = row
                .line
                .paint(point(origin.x, top), px(LINE), TextAlign::Left, None, w, cx);
        }
        if selection.is_empty() && self.focus.is_focused(w) {
            let caret = Bounds::new(origin + point(x, y + px(2.)), size(px(1.5), px(LINE - 4.)));
            w.paint_quad(fill(caret, rgb(pal.highlight)));
        }
    }
}

impl Focusable for CaptionInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for CaptionInput {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // An inactive native window can lose field focus without a GPUI blur
        // notification. Never carry the reveal state into a later refocus.
        if self.peek.is_some() && (!self.focus.is_focused(w) || !Self::peek_allowed(w, cx)) {
            self.peek = None;
        }
        // Includes temporary dialogs, search terms and inline renames that
        // were created before a live OS palette change.
        self.dark = crate::display::Display::window(w, cx).dark.get();
        let editor = cx.entity();
        let measure = editor.clone();
        let height = if let Some(value) = self.area_height {
            value
        } else if self.draft.single_line {
            LINE + 6.
        } else {
            self.draft.text.split('\n').take(MAX_ROWS).count().max(2) as f32 * LINE
        };
        div()
            .id(("caption-input", cx.entity_id()))
            .relative()
            .when(self.allow_peek, |d| d.pr(px(28.)))
            .track_focus(&self.focus)
            .when(self.draft.single_line && !self.composing(), |d| {
                d.key_context(WORD_NAVIGATION)
            })
            .when(self.composing(), |d| {
                d.key_context(crate::shortcuts::PREEDIT)
            })
            .when(w.is_a11y_enabled(), |input| {
                use accesskit::Role;
                // A fixed purpose is safe for the system accessibility tree.
                // Neither the draft nor password length is part of the name.
                let (role, label) = if self.password.is_some() {
                    (Role::PasswordInput, "Пароль")
                } else if !self.draft.single_line {
                    (Role::MultilineTextInput, "Текст")
                } else if self.table_cell {
                    (Role::TextInput, "Ячейка")
                } else if self.title_tags {
                    (Role::TextInput, "Название заметки")
                } else if self.placeholder.starts_with("Найти") || self.list_navigation {
                    (Role::SearchInput, "Поиск")
                } else {
                    (Role::TextInput, "Текст")
                };
                let purpose = if self.placeholder.is_empty() {
                    label
                } else {
                    self.placeholder
                };
                input.role(role).aria_label(crate::tr(purpose))
            })
            .cursor(CursorStyle::IBeam)
            .w(px(self.width))
            .when(self.fill_width, |d| d.w_full())
            // The action labels can change while saving, or after a language
            // switch. Use the actual remaining space for the title's caret.
            .when(self.title_tags, |d| d.w_full().max_w(px(360.)))
            .h(px(height))
            .when(self.draft.single_line, |d| d.py(px(3.)))
            .overflow_hidden()
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(Self::scroll))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, w, cx| {
                if this.selecting && e.dragging() {
                    cx.stop_propagation();
                    if let Some((i, upstream)) = this.index_at(e.position) {
                        this.caret_upstream = this.area_height.is_some() && upstream;
                        this.draft.set(i, true);
                        this.updated(false, w, cx);
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| {
                    if let Some(down) = this.tag_press.take()
                        && this.selecting
                        && this.draft.selection().is_empty()
                        && !e.modifiers.shift
                        && !e.modifiers.alt
                    {
                        for (span, tag) in this.tags() {
                            if let Some(rect) = this
                                .fragments(span)
                                .into_iter()
                                .find(|r| r.contains(&down) && r.contains(&e.position))
                            {
                                cx.emit(OpenTag(tag, rect));
                                break;
                            }
                        }
                    }
                    this.selecting = false;
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .child(
                canvas(
                    move |bounds, w, cx| measure.update(cx, |v, _| v.measure(bounds, w)),
                    move |bounds, hits, w, cx| {
                        for hit in hits {
                            w.set_cursor_style(CursorStyle::PointingHand, &hit);
                        }
                        let focus = editor.read(cx).focus.clone();
                        w.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, editor.clone()),
                            cx,
                        );
                        editor.update(cx, |this, cx| this.paint(bounds, w, cx));
                    },
                )
                .size_full(),
            )
            .when(self.allow_peek && !self.draft.text.is_empty(), |d| {
                d.child(self.peek_button(cx))
            })
    }
}

impl EntityInputHandler for CaptionInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = bytes(&self.draft.text, range);
        *adjusted = Some(utf16(&self.draft.text, range.clone()));
        Some(self.draft.text[range].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: utf16(&self.draft.text, self.draft.selection()),
            reversed: self.draft.anchor > self.draft.head,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|r| utf16(&self.draft.text, r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(password) = &mut self.password {
            password.marked = None;
        }
        if self.marked.take().is_some() {
            cx.notify();
        }
    }
    fn paste(&mut self, item: ClipboardItem, w: &mut Window, cx: &mut Context<Self>) {
        if self.password.is_some() {
            let text = Password::paste(item);
            if !text.is_empty() {
                self.replace_text_in_range(None, &text, w, cx);
            }
        } else if let Some(text) = item.text()
            && crate::session::user_activity(cx)
        {
            self.replace(None, &text, None, w, cx);
        }
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::session::user_activity(cx) {
            if self.table_cell
                && self.draft.single_line
                && text == ")"
                && range.is_none()
                && self.marked.is_none()
                && self.draft.anchor == self.draft.head
                && crate::editor_widgets::skip_formula_closing(&self.draft.text, self.draft.head)
            {
                self.draft.set(self.draft.head + 1, false);
                self.updated(false, w, cx);
            } else {
                self.replace(range, text, None, w, cx);
            }
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::session::user_activity(cx) {
            self.replace(range, text, Some(selected), w, cx);
        }
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.fragments(bytes(&self.draft.text, range))
            .into_iter()
            .next()
            .or(Some(bounds))
            .map(|b| crate::display::ime_bounds(b, w, cx))
    }
    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.fragments(bytes(&self.draft.text, range))
            .into_iter()
            .map(|b| crate::display::ime_bounds(b, w, cx))
            .collect()
    }
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.index_at(crate::display::ime_point(point, w, cx))
            .map(|(i, _)| self.draft.text[..i].encode_utf16().count())
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = bytes(&self.draft.text, range);
        self.caret_upstream &= range.end == self.draft.head;
        self.draft.anchor = range.start;
        self.draft.head = range.end;
        self.updated(false, w, cx);
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.draft.text.encode_utf16().count())
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, Password, Row, bytes, utf16};
    use gpui::{ClipboardItem, Modifiers};

    #[test]
    fn line_shortcuts_move_by_word_or_to_the_edge_and_extend_selection() {
        let mut d = Draft::folder("новая   заметка");
        d.set("новая".len(), false);
        let cmd = Modifiers {
            platform: true,
            ..Default::default()
        };
        let option = Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        };
        assert_eq!(d.shortcut_target("left", cmd, true), Some(0));
        assert_eq!(d.shortcut_target("right", cmd, true), Some(d.text.len()));
        assert_eq!(d.shortcut_target("backspace", cmd, true), Some(0));
        assert_eq!(d.shortcut_target("right", option, false), None);
        let next = d.shortcut_target("right", option, true).unwrap();
        d.set(next, option.shift);
        assert_eq!(&d.text[d.selection()], "   заметка");
        assert_eq!(
            d.shortcut_target("left", option, true),
            Some("новая   ".len())
        );
        assert_eq!(d.shortcut_target("up", Modifiers::default(), true), None);
        assert_eq!(Draft::default().shortcut_target("left", cmd, true), None);
    }

    #[test]
    fn word_deletion_preserves_trailing_spaces_and_combining_marks() {
        let mut d = Draft::folder("е\u{301}лка  зелёная");
        d.set(0, false);
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        let next = d.shortcut_target("right", ctrl, false).unwrap();
        let delete = d.shortcut_target("delete", ctrl, false).unwrap();
        assert_eq!(&d.text[next..], "зелёная");
        assert_eq!(&d.text[..delete], "е\u{301}лка");
        d.replace(0..delete, "", None);
        assert_eq!(d.text, "  зелёная");
    }

    #[test]
    fn sheet_cell_edits_preserve_original_line_endings_and_tabs() {
        let original = "first\nsecond\r\nthird\tfourth";
        let mut draft = Draft::sheet_cell(original.to_owned());
        assert_eq!(draft.selection(), 0..original.len());
        draft.set(original.len(), false);
        draft.replace(draft.selection(), "!", None);
        assert_eq!(draft.text, format!("{original}!"));
        draft.replace(0..5, "Первая", None);
        assert_eq!(draft.text, "Первая\nsecond\r\nthird\tfourth!");
        assert_eq!(Draft::folder("a\r\nb").text, "a b");
    }

    #[test]
    fn soft_wrap_caret_preserves_visual_row_but_not_across_newlines() {
        let row = |start, text: &'static str| {
            let mut line = gpui::ShapedLine::default();
            line.text = text.into();
            Row { start, line }
        };
        // "маяк!" wraps before я. A real newline follows !.
        let rows = [row(0, "ма"), row(4, "як!"), row(10, "a")];
        assert_eq!(Row::at(&rows, 4, true), 0);
        assert_eq!(Row::at(&rows, 4, false), 1);
        for upstream in [false, true] {
            assert_eq!(Row::at(&rows, 6, upstream), 1);
            assert_eq!(Row::at(&rows, 9, upstream), 1);
            assert_eq!(Row::at(&rows, 10, upstream), 2);
        }
    }

    #[test]
    fn password_paste_preserves_spaces_and_deletes_whole_graphemes() {
        let mut d = Draft::folder("");
        let mut password = Password::default();
        let paste = Password::paste(ClipboardItem::new_string("  е\u{301}👩‍💻\r\nБ \n".into()));
        password.replace(&mut d, 0..0, &paste, None);
        assert_eq!(d.text, "••••••");
        assert_eq!(password.value.as_str(), "  е\u{301}👩‍💻Б ");
        d.set(bytes(&d.text, 4..4).start, false);
        d.set(d.adjacent(false), true);
        let selection = d.selection();
        password.replace(&mut d, selection, "", None);
        assert_eq!(password.value.as_str(), "  е\u{301}Б ");
        assert_eq!(d.text, "•••••");
        assert_eq!(utf16(&d.text, d.selection()), 3..3);
    }

    #[test]
    fn password_composition_replaces_only_the_marked_text_and_masks_the_selection() {
        let mut d = Draft::folder("");
        let mut password = Password::default();
        password.replace(&mut d, 0..0, "а🌿Б", None);
        let selection = bytes(&d.text, 1..2);
        let marked = password.replace(&mut d, selection, "🍵文", Some(Some(2..3)));
        assert_eq!(d.text, "••••");
        assert_eq!(utf16(&d.text, d.selection()), 2..3);
        assert_eq!(&d.text[marked.clone()], "••");
        let marked = password.replace(&mut d, marked, "漢字", Some(None));
        password.replace(&mut d, marked, "京", None);
        assert_eq!(password.value.as_str(), "а京Б");
        assert_eq!(d.text, "•••");
        assert_eq!(utf16(&d.text, d.selection()), 2..2);
        assert_eq!(password.marked, None);
    }

    #[test]
    fn cancelling_a_combining_ime_mark_keeps_the_base_letter() {
        let mut d = Draft::folder("");
        let mut password = Password::default();
        password.replace(&mut d, 0..0, "e", None);
        let selection = d.selection();
        let marked = password.replace(&mut d, selection, "\u{301}", Some(None));
        assert_eq!(d.text, "•");
        password.replace(&mut d, marked, "", None);
        assert_eq!(password.value.as_str(), "e");
        assert_eq!(d.text, "•");
    }

    #[test]
    fn folder_selects_the_whole_initial_name_and_keeps_long_paste_for_validation() {
        let mut d = Draft::folder("Новая папка 📂");
        assert_eq!(d.selection(), 0..d.text.len());
        let suffix = "я".repeat(85);
        d.replace(
            d.selection(),
            &format!("Идея\r\nДела\rПлан\nДом\u{2028}Архив\u{2029}\t{suffix}"),
            None,
        );
        assert_eq!(d.text, format!("Идея Дела План Дом Архив  {suffix}"));
        assert_eq!(d.selection(), d.text.len()..d.text.len());
    }

    #[test]
    fn folder_composition_maps_native_selection_across_normalized_line_breaks() {
        let mut d = Draft::folder("Я");
        let marked = d.replace(d.selection(), "A\r\n🍵\u{2028}Б", Some(3..5));
        assert_eq!(d.text, "A 🍵 Б");
        assert_eq!(&d.text[d.selection()], "🍵");
        d.replace(marked, "📁\n文", Some(usize::MAX..usize::MAX));
        assert_eq!(d.text, "📁 文");
        assert_eq!(d.selection(), d.text.len()..d.text.len());
    }

    #[test]
    fn native_offsets_map_to_complete_unicode_scalars() {
        let s = "Я🍵\nж";
        for (start, _) in s.char_indices() {
            assert_eq!(bytes(s, utf16(s, start..s.len())), start..s.len());
        }
        assert_eq!(&s[bytes(s, 1..3)], "🍵");
        assert_eq!(&s[bytes(s, 2..usize::MAX)], "\nж");
    }

    #[test]
    fn navigation_and_deletion_preserve_graphemes() {
        let mut d = Draft::default();
        d.replace(0..0, "е\u{301}👩‍💻", None);
        d.set(d.adjacent(false), true);
        assert_eq!(&d.text[d.selection()], "👩‍💻");
        d.replace(d.selection(), "", None);
        assert_eq!(d.adjacent(false), 0);
        d.set(0, false);
        assert_eq!(d.adjacent(true), d.text.len());
    }

    #[test]
    fn composed_selection_is_relative_to_inserted_text() {
        let mut d = Draft::default();
        d.replace(0..0, "Раз\r\nДва", None);
        let marked = d.replace(bytes(&d.text, 4..7), "✍🍵", Some(1..3));
        assert_eq!(&d.text[d.selection()], "🍵");
        d.replace(marked, "Три", None);
        assert_eq!(d.text, "Раз\nТри");
        assert_eq!(d.head, d.text.len());
    }
}
