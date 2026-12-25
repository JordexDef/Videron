//! The filter is a CaptionInput with its own undo stack. Only edits of
//! entries and structural actions belong to the document history.
use super::*;

pub(super) const FOOTER: f32 = 40.;
const KEYS: [&str; 3] = ["resource", "login", "password"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Add,
    Reset,
}

pub(super) struct Button {
    pub row: usize,
    pub action: Action,
    pub focus: FocusHandle,
    _blur: Subscription,
}

fn matches(entry: &Value, query: &str) -> bool {
    if !entry.is_object() {
        return false;
    }
    if query.is_empty() {
        return true;
    }
    let lower = |key: &str| entry[key].as_str().unwrap_or("").to_lowercase();
    let resource = lower("resource");
    let login = lower("login");
    query
        .split_whitespace()
        .all(|word| resource.contains(word) || login.contains(word))
}

pub(super) fn visible(entries: &[Value], query: &str, editing: Option<usize>) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            (editing == Some(i) && item.is_object() || matches(item, query)).then_some(i)
        })
        .collect()
}

// The entry at 'removed' now occupies its former successor's position.
fn neighbor(entries: &[Value], query: &str, removed: usize) -> Option<usize> {
    (removed..entries.len())
        .chain((0..removed).rev())
        .find(|&i| matches(&entries[i], query))
}

fn adjacent(entries: &[Value], query: &str, entry: usize, key: &str, back: bool) -> Option<Slot> {
    let col = KEYS.iter().position(|k| *k == key)?;
    let next = if back && col == 0 {
        (0..entry).rev().find(|&i| matches(&entries[i], query))?
    } else if !back && col == KEYS.len() - 1 {
        (entry + 1..entries.len()).find(|&i| matches(&entries[i], query))?
    } else {
        entry
    };
    let delta = if back { KEYS.len() - 1 } else { 1 };
    Some(Slot::Login {
        entry: next,
        key: KEYS[(col + delta) % KEYS.len()],
    })
}

impl Credentials {
    pub(super) fn query(&self, row: usize, cx: &App) -> String {
        self.search
            .get(&row)
            .map(|field| field.read(cx).as_str().trim().to_lowercase())
            .unwrap_or_default()
    }

    fn filter(&mut self, row: usize, cx: &mut Context<Editor>) -> Entity<CaptionInput> {
        self.search
            .entry(row)
            .or_insert_with(|| {
                let input = cx.new(|cx| {
                    CaptionInput::single_line(String::new(), cx)
                        .compact(166.)
                        .placeholder("Ресурс или логин")
                        .list_navigation()
                });
                cx.observe(&input, |_, _, cx| cx.notify()).detach();
                input
            })
            .clone()
    }

    pub(super) fn button(&self, row: usize) -> Option<&Button> {
        self.button.as_ref().filter(|b| b.row == row)
    }
}

impl Editor {
    pub(super) fn visible_logins(&self, row: usize, entries: &[Value], query: &str) -> Vec<usize> {
        // Keep the entire row (including its buttons) still while editing,
        // even when a changed value no longer matches the original query.
        let editing = self
            .widgets
            .field
            .as_ref()
            .and_then(|f| match f.slot {
                Slot::Login { entry, .. } if f.row == row => Some(entry),
                _ => None,
            })
            .or_else(|| {
                self.widgets
                    .credentials
                    .reveal
                    .as_ref()
                    .filter(|r| r.row == row)
                    .map(|r| r.entry)
            });
        visible(entries, query, editing)
    }

    pub(in crate::editor_widgets) fn next_login(
        &self,
        row: usize,
        entry: usize,
        key: &str,
        back: bool,
        cx: &App,
    ) -> Option<Slot> {
        let entries = self.doc.body[row]["entries"].as_array()?;
        adjacent(
            entries,
            &self.widgets.credentials.query(row, cx),
            entry,
            key,
            back,
        )
    }

    fn focus_login_button(
        &mut self,
        row: usize,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.widgets.field = None;
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, w, |v, _, cx| {
            v.widgets.credentials.button = None;
            cx.notify();
        });
        focus.focus(w, cx);
        self.widgets.credentials.button = Some(Button {
            row,
            action,
            focus,
            _blur: blur,
        });
        cx.notify();
    }

    pub(in crate::editor_widgets) fn focus_add_login(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_login_button(row, Action::Add, w, cx);
    }

    pub(in crate::editor_widgets) fn enter_logins(
        &mut self,
        row: usize,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entries) = self.doc.body[row]["entries"].as_array() else {
            return;
        };
        let query = self.widgets.credentials.query(row, cx);
        let mut visible = entries
            .iter()
            .enumerate()
            .filter(|(_, item)| matches(item, &query));
        if back {
            if let Some((entry, _)) = visible.next_back() {
                self.begin_field(
                    row,
                    Slot::Login {
                        entry,
                        key: "password",
                    },
                    w,
                    cx,
                );
            } else {
                self.focus_body_row(row, w, cx);
            }
        } else if let Some((entry, _)) = visible.next() {
            self.focus_resource(row, entry, w, cx);
        } else {
            self.focus_add_login(row, w, cx);
        }
    }

    fn focus_resource(&mut self, row: usize, entry: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_field(
            row,
            Slot::Login {
                entry,
                key: "resource",
            },
            w,
            cx,
        );
    }

    fn reset_filter(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.widgets.field = None;
        let Some(entries) = self.doc.body[row]["entries"].as_array() else {
            return;
        };
        if entries.len() < 2 {
            self.widgets.credentials.search.remove(&row);
            if let Some(entry) = entries.iter().position(Value::is_object) {
                self.focus_resource(row, entry, w, cx);
            } else {
                self.focus_add_login(row, w, cx);
            }
        } else {
            let filter = self.widgets.credentials.filter(row, cx);
            filter.update(cx, |f, cx| {
                f.set_display_value("", w, cx);
                f.focus_handle(cx).focus(w, cx);
            });
        }
        cx.notify();
    }

    // Child controls use capture so the field and the ordinary editor cannot
    // also consume the same chord. The editor calls this for its focused grip.
    pub(crate) fn login_shortcut(
        &mut self,
        row: usize,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.private
            || self
                .doc
                .body
                .get(row)
                .is_none_or(|b| b["type"] != "credentials")
            || crate::shortcuts::prefers_text(event)
            || crate::shortcuts::shell_key(event)
        {
            return false;
        }
        let k = &event.keystroke;
        let key = crate::shortcuts::key(k);
        // The reveal button returns focus to the editor. Its handle can
        // stay focused even when an arrow moves the caret to another block.
        if self.widgets.credentials.reveal.is_some() {
            self.hide_secret(cx);
            if key == "escape" {
                return true;
            }
        }
        let state = &self.widgets.credentials;
        let search = state.search.get(&row).map(|field| field.read(cx));
        let in_filter = search.is_some_and(|field| field.focus_handle(cx).is_focused(w));
        let action = state
            .button(row)
            .filter(|b| b.focus.is_focused(w))
            .map(|b| b.action);
        if (in_filter && search.is_some_and(CaptionInput::composing))
            || self
                .widgets
                .field
                .as_ref()
                .is_some_and(|f| f.row == row && f.input.read(cx).composing())
        {
            return false;
        }
        let Some(entries) = self.doc.body[row]["entries"].as_array() else {
            return false;
        };
        let has_filter = search.is_some_and(|field| !field.as_str().is_empty());
        if crate::shortcuts::find_mode(k) == Some(false)
            && (entries.len() >= 2 || has_filter || in_filter)
        {
            self.widgets.field = None;
            let field = self.widgets.credentials.filter(row, cx);
            field.update(cx, |f, cx| f.focus_and_select(w, cx));
            cx.notify();
        } else if key == "tab"
            && !k.modifiers.alt
            && (in_filter || action.is_some())
            && self.body_tabs()
        {
            if k.modifiers.shift {
                self.enter_logins(row, true, w, cx);
            } else {
                self.step_body(row, false, w, cx);
            }
        } else if key == "escape" && has_filter {
            self.reset_filter(row, w, cx);
        } else if key == "escape" && (in_filter || action.is_some()) {
            self.focus.focus(w, cx);
            cx.notify();
        } else if key == "enter" && in_filter && k.modifiers == Modifiers::default() {
            let query = state.query(row, cx);
            if !query.is_empty()
                && let Some(i) = entries.iter().position(|item| matches(item, &query))
            {
                self.focus_resource(row, i, w, cx);
            }
        } else if let Some(button) = action {
            match key {
                "enter" | "space" if k.modifiers == Modifiers::default() => {
                    if !event.is_held {
                        match button {
                            Action::Add => self.add_login(row, w, cx),
                            Action::Reset => self.reset_filter(row, w, cx),
                        }
                    }
                }
                "z" | "y" if crate::shortcuts::command(k) => {
                    self.focus.focus(w, cx);
                    self.undo_editor(k.modifiers.shift || key == "y", cx);
                    self.changed(cx);
                }
                _ => return false,
            }
        } else {
            // In particular, leave undo / redo in the filter to CaptionInput.
            return false;
        }
        true
    }

    fn add_login(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.private || session::pending(cx) {
            return;
        }
        let Some(entries) = self.doc.body[row]["entries"].as_array() else {
            return;
        };
        let entry = entries.iter().position(|v| {
            v.is_object()
                && KEYS
                    .iter()
                    .all(|key| v[*key].as_str().unwrap_or("").is_empty())
        });
        self.widgets.credentials.search.remove(&row);
        let entry = entry.unwrap_or_else(|| {
            let mut b = self.doc.body[row].clone();
            let entries = b["entries"].as_array_mut().unwrap();
            let i = entries.len();
            entries.push(json!({"resource":"","login":"","password":""}));
            self.doc.update(row, b);
            self.changed(cx);
            i
        });
        self.focus_resource(row, entry, w, cx);
    }

    pub(super) fn remove_login(
        &mut self,
        row: usize,
        entry: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.private || session::pending(cx) {
            return;
        }
        let mut b = self.doc.body[row].clone();
        let Some(items) = b["entries"]
            .as_array_mut()
            .filter(|items| entry < items.len())
        else {
            return;
        };
        items.remove(entry);
        let query = self.widgets.credentials.query(row, cx);
        let next = neighbor(items, &query, entry);
        let reset = !query.is_empty() && !items.is_empty();
        self.widgets.field = None;
        if !reset && items.len() < 2 {
            self.widgets.credentials.search.remove(&row);
        }
        self.doc.update(row, b);
        self.changed(cx);
        if let Some(i) = next {
            self.focus_resource(row, i, w, cx);
        } else if reset {
            // The search input owns its own history. Focus the reset button
            // so that Ctrl+Z immediately brings back the removed entry.
            self.focus_login_button(row, Action::Reset, w, cx);
        } else {
            self.focus_add_login(row, w, cx);
        }
    }

    pub(super) fn login_footer(
        &mut self,
        row: usize,
        count: (usize, usize),
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (shown, total) = count;
        let content_width = self.content_width();
        let state = &mut self.widgets.credentials;
        let searchable = total >= 2
            || state.search.get(&row).is_some_and(|field| {
                let field = field.read(cx);
                !field.as_str().is_empty() || field.focus_handle(cx).is_focused(w)
            });
        let mut bar = div()
            .id(("login-footer", row))
            .w_full()
            .h(px(FOOTER))
            .block_mouse_except_scroll()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .bg(rgb(p.panel))
            .border_t_1()
            .border_color(rgb(p.line))
            .text_size(px(12.))
            .text_color(rgb(p.muted));
        if searchable {
            let filter = state.filter(row, cx);
            let field = filter.read(cx);
            let focused = field.focus_handle(cx).is_focused(w);
            let query = !field.as_str().trim().is_empty();
            let reset = !field.as_str().is_empty();
            let width = (content_width - 266.).clamp(72., 182.);
            let dark = p.bg == DARK.bg;
            filter.update(cx, |f, cx| f.resize(width, dark, cx));
            let field = div()
                .id("filter")
                .flex()
                .items_center()
                .rounded_md()
                .bg(rgb(p.bg))
                .px_2()
                .border_1()
                .border_color(rgb(if focused && w.last_input_was_keyboard() {
                    p.outline[1]
                } else {
                    p.line
                }))
                .child(filter);
            bar = bar.child(state.target(field, row, 0, "filter"));
            if query {
                bar = bar.child(
                    div()
                        .id("match-count")
                        .role(accesskit::Role::Status)
                        .px_1()
                        .child(format!("{shown} / {total}")),
                );
            }
            if reset {
                let clear = control(("editor-login-end-search", row), p, false)
                    .w(px(26.))
                    .px_0()
                    .role(accesskit::Role::Button)
                    .aria_label(crate::tr("Очистить поиск"))
                    .tooltip(move |_, cx| cx.new(|_| Hint("Очистить поиск", p)).into())
                    .when_some(
                        state.button(row).filter(|b| b.action == Action::Reset),
                        |d, b| {
                            d.track_focus(&b.focus)
                                .bg(rgb(p.active))
                                .border_1()
                                .border_color(rgb(p.outline[1]))
                        },
                    )
                    .child("×")
                    .on_mouse_down(MouseButton::Left, keep_focus)
                    .on_click(cx.listener(move |v, _, w, cx| v.reset_filter(row, w, cx)));
                bar = bar.child(state.target(clear, row, 0, "reset"));
            }
        }
        let add = control(("editor-add-login", row), p, false)
            .role(accesskit::Role::Button)
            .aria_label(crate::tr("Добавить запись"))
            .tooltip(move |_, cx| cx.new(|_| Hint("Добавить запись", p)).into())
            .when_some(
                state.button(row).filter(|b| b.action == Action::Add),
                |d, b| {
                    d.track_focus(&b.focus)
                        .bg(rgb(p.active))
                        .border_1()
                        .border_color(rgb(p.outline[1]))
                },
            )
            .child(if content_width < 390. && searchable {
                SharedString::from("+")
            } else {
                crate::tr("+ Добавить запись")
            })
            .on_mouse_down(MouseButton::Left, keep_focus)
            .on_click(cx.listener(move |v, _, w, cx| v.add_login(row, w, cx)));
        let mut bar = bar
            .child(div().flex_1())
            .child(state.target(add, row, 0, "add"))
            .into_any_element();
        // Prepaint the actual controls at their clamped position. The hit
        // boxes and IME positions then move with the panel on the same frame.
        canvas(
            move |bounds, w, cx| {
                let y = footer_top(
                    bounds.top(),
                    bounds.bottom(),
                    w.content_mask().bounds.bottom(),
                );
                let size = size(bounds.size.width, px(FOOTER));
                bar.prepaint_as_root(point(bounds.left(), y), size.into(), w, cx);
                bar
            },
            |_, mut bar, w, cx| bar.paint(w, cx),
        )
        .absolute()
        .inset_0()
    }
}

fn footer_top(top: Pixels, bottom: Pixels, viewport_bottom: Pixels) -> Pixels {
    (bottom.min(viewport_bottom) - px(FOOTER)).max(top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn entries() -> Vec<Value> {
        vec![
            json!({"resource":"Личная почта","login":"Vika","password":"unique"}),
            json!({"resource":"Форум","login":"vika"}),
            json!({"resource":"Почта","login":"vik"}),
        ]
    }

    #[test]
    fn search_excludes_password_and_holds_only_the_current_row() {
        let mut items = entries();
        assert_eq!(visible(&items, "почта vik", None), [0, 2]);
        assert!(visible(&items, "unique", None).is_empty());
        items[0]["resource"] = "Дом".into();
        assert_eq!(visible(&items, "почта vik", Some(0)), [0, 2]);
        assert_eq!(visible(&items, "почта vik", Some(2)), [2]);
        assert_eq!(visible(&items, "почта vik", None), [2]);
    }

    #[test]
    fn movement_skips_hidden_entries_and_stops_at_the_add_control() {
        let items = entries();
        for (i, key, back, to, next) in [
            (0, "resource", false, 0, "login"),
            (0, "login", false, 0, "password"),
            (0, "password", false, 2, "resource"),
            (2, "resource", true, 0, "password"),
        ] {
            assert!(
                adjacent(&items, "почта", i, key, back)
                    == Some(Slot::Login {
                        entry: to,
                        key: next
                    })
            );
        }
        assert!(adjacent(&items, "форум", 1, "password", false).is_none());
    }

    #[test]
    fn after_removal_prefer_successor_then_predecessor_then_reset() {
        let mut items = entries();
        items.remove(0);
        assert_eq!(neighbor(&items, "почта", 0), Some(1));
        assert_eq!(neighbor(&items, "форум", 1), Some(0));
        items.remove(1);
        assert_eq!(neighbor(&items, "почта", 1), None);
    }

    #[test]
    fn footer_clamps_to_both_edges_of_the_block() {
        assert_eq!(footer_top(px(80.), px(900.), px(700.)), px(660.));
        assert_eq!(footer_top(px(80.), px(600.), px(700.)), px(560.));
        assert_eq!(footer_top(px(690.), px(900.), px(700.)), px(690.));
    }
}
