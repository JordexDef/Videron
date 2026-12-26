//! Search is local to this editor. Reuse the compiled pattern until the
//! query or its options change. A new document revision only needs a scan.
use super::*;
use regex::Regex;

#[path = "editor_find/job.rs"]
pub(super) mod job;
#[path = "editor_find/pattern.rs"]
mod pattern;
#[path = "editor_find/worker.rs"]
mod worker;

#[derive(Default)]
pub(super) struct Finder {
    pub hits: Vec<(Pos, Pos)>,
    pub options: pattern::Options,
    pub error: Option<&'static str>,
    pub replacement_error: Option<&'static str>,
    query: String,
    scanned_revision: u64,
    pub empty_only: bool,
    pub collapsed: bool,
    pub preserve_case: bool,
    history: crate::find_history::FindHistory,
    // Preserve the initial selection independently of the moving result.
    selection: Option<SelectionScope>,
    pub scoped: bool,
    pattern: Option<Regex>,
    rows: Option<std::sync::Arc<worker::Rows>>,
    running: Option<job::Running<(Pos, Pos)>>,
    replay: Replay,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SelectionScope {
    start: Pos,
    end: Pos,
    suffix: usize,
    revision: u64,
}

// Ctrl+Z normally belongs to the field being edited. While the last action
// was a replacement, route it to that transaction (and only that transaction).
#[derive(Default)]
struct Replay {
    revision: u64,
    undo: usize,
    redo: usize,
    template: String,
}

#[derive(Clone, Copy)]
pub(super) enum Toggle {
    Case,
    Word,
    Regex,
}

impl Toggle {
    pub fn from_key(k: &Keystroke) -> Option<Self> {
        let m = k.modifiers;
        if !m.alt || m.control || m.platform || m.shift {
            return None;
        }
        match crate::shortcuts::physical(k) {
            "w" => Some(Self::Word),
            "r" => Some(Self::Regex),
            "c" => Some(Self::Case),
            _ => None,
        }
    }

    pub fn apply(self, opts: &mut pattern::Options) {
        let flag = match self {
            Self::Case => &mut opts.case_sensitive,
            Self::Word => &mut opts.whole_word,
            Self::Regex => &mut opts.regex,
        };
        *flag = !*flag;
    }
}

impl Finder {
    pub fn remember_selection(&mut self, doc: &Doc) {
        let (start, end) = Self::selection(doc);
        self.selection = (start != end).then(|| SelectionScope {
            start,
            end,
            suffix: doc.text(end.row).len().saturating_sub(end.byte),
            revision: doc.revision(),
        });
    }

    pub fn has_selection(&self) -> bool {
        self.selection.is_some() || self.scoped
    }

    // Owned replacements do not add/remove blocks and never touch the
    // suffix. This also remaps the end when undoing or redoing the batch.
    fn remap_selection(&mut self, doc: &Doc) {
        if self.scoped
            && let Some(s) = &mut self.selection
        {
            let text = doc.text(s.end.row);
            if let Some(byte) = text.len().checked_sub(s.suffix)
                && text.is_char_boundary(byte)
                && (s.start.row != s.end.row || byte >= s.start.byte)
            {
                s.end.byte = byte;
                s.revision = doc.revision();
            }
        }
    }

    pub fn template_changed(&mut self, value: &str) {
        self.replacement_error = None;
        if self.replay.template != value {
            self.replay = Replay::default();
        }
    }

    fn selection(doc: &Doc) -> (Pos, Pos) {
        (doc.anchor.min(doc.caret), doc.anchor.max(doc.caret))
    }

    pub fn current(&self, doc: &Doc) -> Option<usize> {
        self.hits.binary_search(&Self::selection(doc)).ok()
    }

    fn next(&self, doc: &Doc, back: bool) -> Option<usize> {
        let n = self.hits.len();
        if n == 0 {
            return None;
        }
        let pair = Self::selection(doc);
        Some(if back {
            self.hits
                .partition_point(|&h| h < pair)
                .checked_sub(1)
                .unwrap_or(n - 1)
        } else {
            self.hits.partition_point(|&h| h <= pair) % n
        })
    }

    fn replace(&mut self, doc: &mut Doc, all: bool, value: &str) -> bool {
        if self.scanned_revision != doc.revision() {
            self.hits.clear();
            self.error = Some("Повторите поиск");
            return false;
        }
        let targets = if all {
            self.hits.as_slice()
        } else if let Some(i) = self.current(doc).or_else(|| self.next(doc, false)) {
            &self.hits[i..=i]
        } else {
            return false;
        };
        let re = self.pattern.as_ref().filter(|_| self.options.regex);
        match pattern::replace(doc, targets, re, value, self.preserve_case) {
            Err(e) => self.replacement_error = Some(e),
            Ok(false) => {}
            Ok(true) => {
                self.remap_selection(doc);
                self.history.remember_both(&self.query, value);
                self.replay.undo += 1;
                self.replay.redo = 0;
                self.replay.template = value.to_owned();
                self.replay.revision = doc.revision();
                return true;
            }
        }
        false
    }
}

impl Editor {
    pub(super) fn refresh_matches(&mut self, cx: &mut Context<Self>) {
        self.run_find(false, cx);
    }

    fn find_query_current(&self, cx: &App) -> bool {
        self.menu == Some(Menu::Find)
            && self.finder.scanned_revision == self.doc.revision()
            && self
                .query
                .as_ref()
                .is_some_and(|q| q.read(cx).as_str() == self.finder.query)
    }

    fn find_ready(&self, cx: &App) -> bool {
        self.finder.running.is_none() && self.find_query_current(cx) && !crate::session::pending(cx)
    }

    pub(crate) fn find_pending(&self) -> bool {
        self.finder.running.is_some()
            || self
                .board
                .as_ref()
                .and_then(|b| b.find.as_ref())
                .is_some_and(|f| f.pending())
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_find_closed(&self) -> bool {
        self.menu != Some(Menu::Find)
            && self.query.is_none()
            && self.replace.is_none()
            && self.finder.running.is_none()
            && self.finder.rows.is_none()
            && self.finder.pattern.is_none()
            && self.finder.query.is_empty()
            && self.finder.hits.is_empty()
    }

    pub(super) fn observe_find(&self, cx: &mut Context<Self>) {
        cx.observe(self.query.as_ref().unwrap(), |v, q, cx| {
            if v.query.as_ref() == Some(&q) && q.read(cx).as_str() != v.finder.query {
                v.run_find(true, cx);
                cx.notify();
            }
        })
        .detach();
        cx.observe(self.replace.as_ref().unwrap(), |v, f, cx| {
            if v.replace.as_ref() == Some(&f) {
                v.finder.template_changed(f.read(cx).as_str());
                cx.notify();
            }
        })
        .detach();
    }

    pub(super) fn toggle_find(&mut self, option: Toggle, cx: &mut Context<Self>) {
        option.apply(&mut self.finder.options);
        self.finder.pattern = None;
        self.refresh_matches(cx);
        cx.notify();
    }

    pub(super) fn find(&mut self, back: bool, cx: &mut Context<Self>) {
        if !self.find_ready(cx) {
            return;
        }
        self.finder.history.remember(false, &self.finder.query);
        if let Some(i) = self.finder.next(&self.doc, back) {
            let (a, b) = self.finder.hits[i];
            self.doc.select(a, b);
            self.reveal = true;
            cx.notify();
        }
    }

    pub(super) fn replace_matches(&mut self, all: bool, cx: &mut Context<Self>) {
        if !self.find_ready(cx) {
            return;
        }
        let Some(field) = &self.replace else { return };
        let text = field.read(cx).as_str();
        if self.finder.replace(&mut self.doc, all, text) {
            self.changed(cx);
            if !all {
                if let Some(job) = &mut self.finder.running {
                    job.advance = Some((self.doc.anchor, self.doc.caret));
                } else {
                    self.find(false, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn capture_find_history(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &e.keystroke;
        if self.menu == Some(Menu::Find)
            && let (Some(q), Some(r)) = (&self.query, &self.replace)
            && recall_field(&mut self.finder.history, [q, r], e, w, cx)
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.menu != Some(Menu::Find)
            || !crate::shortcuts::command(k)
            || crate::shortcuts::prefers_text(e)
            || !matches!(crate::shortcuts::key(k), "z" | "y")
            || self
                .query
                .iter()
                .chain(&self.replace)
                .any(|f| f.read(cx).composing())
        {
            return;
        }
        let redo = k.modifiers.shift || crate::shortcuts::key(k) == "y";
        let history = &mut self.finder.replay;
        if history.revision != self.doc.revision() || !self.doc.can_undo(redo) {
            return;
        }
        let (from, to) = if redo {
            (&mut history.redo, &mut history.undo)
        } else {
            (&mut history.undo, &mut history.redo)
        };
        if *from == 0 {
            return;
        }
        *from -= 1;
        *to += 1;
        self.doc.undo(redo);
        history.revision = self.doc.revision();
        self.finder.remap_selection(&self.doc);
        self.changed(cx);
        w.prevent_default();
        cx.stop_propagation();
    }
}

// Shared by notes and drawings. Only the focused field may consume a plain
// arrow. Leave composition candidates and selection changes to the platform.
pub(super) fn recall_field(
    history: &mut crate::find_history::FindHistory,
    fields: [&Entity<CaptionInput>; 2],
    e: &KeyDownEvent,
    w: &mut Window,
    cx: &mut Context<Editor>,
) -> bool {
    let k = &e.keystroke;
    if k.modifiers != Modifiers::default()
        || !matches!(k.key.as_str(), "up" | "down")
        || crate::shortcuts::prefers_text(e)
        || fields.iter().any(|f| f.read(cx).composing())
    {
        return false;
    }
    let Some(i) = fields
        .iter()
        .position(|f| f.read(cx).focus_handle(cx).is_focused(w))
    else {
        return false;
    };
    let field = fields[i];
    if let Some(text) = history.recall(i == 1, k.key == "up", field.read(cx).as_str()) {
        field.update(cx, |f, cx| {
            if f.as_str() != text {
                f.set_display_value(&text, w, cx);
            }
            f.focus_and_select(w, cx);
        });
    }
    true
}

fn button(
    id: &'static str,
    p: Palette,
    active: bool,
    label: &'static str,
    tip: &'static str,
) -> crate::session_panel::Control {
    let control = crate::session_panel::control(id, p, active);
    let b = crate::accessible_button(control, id, crate::tr(tip))
        .when(
            matches!(
                id,
                "find-case"
                    | "find-word"
                    | "find-regex"
                    | "find-preserve"
                    | "find-toggle-replace"
                    | "find-scope"
            ),
            |b| b.aria_toggled(active.into()),
        )
        .relative()
        .text_size(px(12.))
        .flex_shrink_0()
        .when(active, |d| {
            d.text_color(rgb(p.outline[1]))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .child(crate::tr(label))
        .tooltip(move |_, cx| cx.new(move |_| crate::library_tools::Hint(tip, p)).into());
    #[cfg(feature = "screenshots")]
    let b = crate::library_checks::watch_filter(b, id);
    b
}

impl Editor {
    pub(super) fn find_scope_button(
        &self,
        cx: &mut Context<Self>,
    ) -> crate::session_panel::Control {
        button(
            "find-scope",
            self.pal,
            self.finder.scoped,
            "В выделении",
            "Искать только в выделенном тексте",
        )
        .on_click(cx.listener(|v, _, _, cx| {
            v.finder.scoped = !v.finder.scoped;
            v.refresh_matches(cx);
            cx.notify();
        }))
    }

    pub(super) fn find_modes(&self, cx: &mut Context<Self>) -> Div {
        let options = self.finder.options;
        let mut row = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .flex_shrink_0();
        for (id, label, tip, active, mode) in [
            (
                "find-case",
                "Aa",
                "Учитывать регистр   Alt+C",
                options.case_sensitive,
                Toggle::Case,
            ),
            (
                "find-word",
                "Слово целиком",
                "Только слова целиком   Alt+W",
                options.whole_word,
                Toggle::Word,
            ),
            (
                "find-regex",
                ".*  Шаблон",
                "Регулярное выражение   Alt+R",
                options.regex,
                Toggle::Regex,
            ),
        ] {
            row = row.child(
                button(id, self.pal, active, label, tip)
                    .on_click(cx.listener(move |v, _, _, cx| v.toggle_find(mode, cx))),
            );
        }
        row
    }

    pub(super) fn find_actions(
        &self,
        field: usize,
        count: usize,
        pos: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.pal;
        let enabled = count > 0 && !self.find_pending() && self.find_query_current(cx);
        let mut row = div()
            .flex()
            .gap_1()
            .w(px(174.))
            .flex_shrink_0()
            .items_center()
            .justify_end();
        if field == 0 {
            let count_text = match pos {
                _ if self.find_pending() => "…".to_owned(),
                Some(i) => format!("{} / {count}", i + 1),
                None if self.finder.error.is_some() || self.finder.query.is_empty() => {
                    String::new()
                }
                None if count == 0 => crate::tr_owned("Нет совпадений"),
                None => count.to_string(),
            };
            row = row.child(
                div()
                    .flex_1()
                    .text_size(px(11.))
                    .text_center()
                    .text_color(rgb(p.muted))
                    .child(count_text),
            );
            row = row.child(
                button(
                    "find-toggle-replace",
                    p,
                    !self.finder.collapsed,
                    if self.finder.collapsed { "▸" } else { "▾" },
                    "Показать или скрыть замену   Ctrl+H",
                )
                .w(px(26.))
                .px_0()
                .text_size(px(16.))
                .on_click(cx.listener(|v, _, w, cx| {
                    v.finder.collapsed = !v.finder.collapsed;
                    let field = if v.finder.collapsed {
                        &v.query
                    } else {
                        &v.replace
                    };
                    if let Some(field) = field {
                        field.read(cx).focus_handle(cx).focus(w, cx);
                    }
                    cx.notify();
                })),
            );
            for (id, label, tip, back) in [
                ("prev-hit", "↑", "Предыдущее совпадение   Shift+F3", true),
                ("next-hit", "↓", "Следующее совпадение   F3", false),
            ] {
                row = row.child(
                    button(id, p, false, label, tip)
                        .text_size(px(15.))
                        .px_1()
                        .when(!enabled, |d| {
                            d.opacity(0.45)
                                .cursor_default()
                                .a11y_synthetic_children(|node| node.parent_node().set_disabled())
                        })
                        .when(enabled, |d| {
                            d.on_click(cx.listener(move |v, _, _, cx| v.find(back, cx)))
                        }),
                );
            }
        } else {
            row = row.child(
                button(
                    "find-preserve",
                    p,
                    self.finder.preserve_case,
                    "AB",
                    "Сохранять регистр при замене",
                )
                .w(px(28.))
                .px_0()
                .on_click(cx.listener(|v, _, _, cx| {
                    v.finder.preserve_case = !v.finder.preserve_case;
                    v.finder.replacement_error = None;
                    cx.notify();
                })),
            );
            for (id, label, tip, all) in [
                (
                    "find-replace",
                    "Заменить",
                    "Заменить совпадение из поля замены",
                    false,
                ),
                (
                    "find-replace-all",
                    "Все",
                    "Заменить все совпадения   Ctrl+Alt+Enter",
                    true,
                ),
            ] {
                row = row.child(
                    button(id, p, false, label, tip)
                        .when(!enabled, |d| {
                            d.opacity(0.45)
                                .cursor_default()
                                .a11y_synthetic_children(|node| node.parent_node().set_disabled())
                        })
                        .when(enabled, |d| {
                            d.on_click(cx.listener(move |v, _, _, cx| v.replace_matches(all, cx)))
                        }),
                );
            }
        }
        row
    }
}

#[cfg(test)]
#[path = "editor_find/tests.rs"]
mod tests;
