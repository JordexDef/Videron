use super::*;
use crate::library_tools::{Hint, Icon, icon};
pub(super) fn watch<T: ParentElement>(el: T, _id: impl Into<String>) -> T {
    #[cfg(feature = "screenshots")]
    return crate::library_checks::watch_filter(el, _id);
    #[cfg(not(feature = "screenshots"))]
    el
}
pub(super) fn button(id: &'static str, p: Palette, on: bool) -> crate::session_panel::Control {
    watch(control(id, p, on).relative().gap_1(), id)
}
pub(super) fn row() -> Div {
    div().flex().gap_1().items_center().flex_shrink_0()
}
pub(super) fn split(p: Palette) -> Div {
    div().mx_1().w(px(1.)).h(px(17.)).bg(rgb(p.line))
}
impl Pane {
    fn file_button(&self, cx: &mut Context<Self>) -> crate::session_panel::Control {
        button("data-file", self.palette, false)
            .child(crate::tr("Вставить файл…"))
            .on_click(cx.listener(|v, _, w, cx| {
                v.focus.focus(w, cx);
                v.pick(cx);
            }))
    }
    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let wide = self.width >= 685. || (self.language == "python" && self.width >= 640.);
        let label = FORMATS
            .iter()
            .find(|f| f.0 == self.language)
            .map_or("Текст", |f| f.1);
        let toggle = |v: &mut Self, kind: Menu, w: &mut Window, cx: &mut Context<Self>| {
            v.focus.focus(w, cx);
            v.menu = if v.menu == Some(kind) {
                None
            } else {
                Some(kind)
            };
            cx.notify();
        };
        let mut tools = row()
            .w_full()
            .h(px(44.))
            .bg(rgb(p.bg))
            .justify_center()
            .border_b_1()
            .border_color(rgb(p.line))
            .when(
                matches!(self.language.as_str(), "text" | "csv" | "tsv"),
                |d| d.child(self.mode_switch(cx)).child(split(p)),
            );
        tools = if self.grid.active {
            self.table_tools(tools, cx)
        } else {
            tools
                .child(
                    button("data-lang", p, self.menu == Some(Menu::Format))
                        .gap_2()
                        .child(icon(Icon::Data, p.muted))
                        .child(crate::tr(label))
                        .child(icon(Icon::Down, p.muted))
                        .on_click(cx.listener(move |v, _, w, cx| toggle(v, Menu::Format, w, cx))),
                )
                .child(split(p))
                .child(
                    button("data-lines", p, self.menu == Some(Menu::Lines))
                        .child(crate::tr(if wide { "Строки" } else { "Ещё" }))
                        .child(icon(Icon::Down, p.muted))
                        .on_click(cx.listener(move |v, _, w, cx| toggle(v, Menu::Lines, w, cx))),
                )
                .when(wide, |d| d.child(self.file_button(cx)))
        };
        tools = tools.when(!self.grid.active || self.width >= 695., |d| {
            d.child(split(p)).child(
                button("data-find", p, self.dialog.is_some())
                    .child(crate::tr("Найти"))
                    .tooltip(move |_, cx| {
                        cx.new(move |_| Hint("Найти и заменить · Ctrl+F", p)).into()
                    })
                    .on_click(cx.listener(|v, _, w, cx| v.find(false, w, cx))),
            )
        });
        if self.language == "python" {
            tools = tools.child(split(p)).child(self.run_button(cx));
        }
        for (redo, id, tip) in [
            (false, "data-undo", "Отменить · Ctrl+Z"),
            (true, "data-redo", "Повторить · Ctrl+Y"),
        ] {
            let replay = self
                .history
                .placements
                .replay(self.history.back.len(), redo);
            let enabled = replay.is_some()
                || if redo {
                    !self.history.forward.is_empty()
                } else {
                    !self.history.back.is_empty()
                };
            tools = tools.child(
                button(id, p, false)
                    .w(px(30.))
                    .px_0()
                    .child(icon(
                        Icon::History(redo),
                        if enabled { p.text } else { p.muted },
                    ))
                    .when(!enabled, |d| d.opacity(0.45).cursor_default())
                    .tooltip(move |_, cx| cx.new(move |_| Hint(tip, p)).into())
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.focus.focus(w, cx);
                        if let Some(event) = replay {
                            cx.emit(event);
                        } else {
                            v.undo(redo, cx);
                        }
                    })),
            );
        }
        tools
    }
    fn menu_box(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kind = self.menu?;
        let p = self.palette;
        let formats = kind == Menu::Format;
        let size = if formats { 178. } else { 258. };
        let narrow = self.width < 685.;
        let offset = if formats {
            if narrow { 163. } else { 215. }
        } else if narrow {
            48.
        } else {
            98.
        };
        let mut d = div()
            .id("data-options")
            .absolute()
            .occlude()
            .top(px(self.chrome.top() + 40.))
            .left(px((self.width * 0.5
                - offset
                - if kind == Menu::Separator { 125. } else { 0. })
            .clamp(4., (self.width - size - 5.).max(4.))))
            .w(px(size))
            .max_h(relative(0.83))
            .overflow_y_scroll()
            .bg(rgb(p.panel))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.line))
            .shadow_lg()
            .p_1()
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.menu = None;
                cx.notify();
            }));
        if kind == Menu::Separator {
            d = d.child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .child(crate::tr("Чем разделены столбцы?")),
            );
            for (id, lang, label) in [
                ("grid-csv", "csv", "Запятая · CSV"),
                ("grid-tsv", "tsv", "Табуляция · TSV"),
            ] {
                d = d.child(
                    button(id, p, false)
                        .w_full()
                        .justify_start()
                        .child(crate::tr(label))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.focus.focus(w, cx);
                            v.show_table(lang, cx);
                        })),
                );
            }
        } else if formats {
            for (i, (lang, label)) in FORMATS.iter().copied().enumerate() {
                let active = self.language == lang;
                let b = control(("data-format", i), p, active)
                    .relative()
                    .justify_between()
                    .w_full()
                    .child(crate::tr(label))
                    .when(active, |b| b.child(icon(Icon::Check, p.text)))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.menu = None;
                        v.focus.focus(w, cx);
                        v.apply(0..0, String::new(), Some(lang.into()), v.selection, cx);
                    }));
                d = d.child(watch(b, format!("data-format-{lang}")));
            }
        } else {
            if narrow {
                d = d.child(self.file_button(cx).w_full().justify_start());
            }
            d = d.child(
                div()
                    .px_2()
                    .py_2()
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .child(crate::tr(if self.selection.range().is_empty() {
                        "Весь документ"
                    } else {
                        "Выделенные строки"
                    })),
            );
            for (i, (op, label)) in actions::LINES.iter().copied().enumerate() {
                let b = control(("data-op", i), p, false)
                    .relative()
                    .w_full()
                    .justify_start()
                    .child(crate::tr(label))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.focus.focus(w, cx);
                        v.transform(op, cx);
                    }));
                d = d.child(watch(b, format!("data-op-{i}")));
            }
        }
        Some(d.into_any_element())
    }
    fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let (r, c) = self.buffer.position(self.selection.head);
        let job = self.job.as_ref();
        let label = job
            .map(|j| crate::tr_owned(j.label))
            .or_else(|| self.status.as_ref().map(StatusText::label))
            .unwrap_or_default();
        row()
            .h(px(32.))
            .w_full()
            .px_3()
            .border_t_1()
            .border_color(rgb(p.line))
            .text_size(px(12.))
            .text_color(rgb(p.muted))
            .child(crate::tr_format(
                "Строк: {count}",
                &[("count", &self.buffer.line_count().to_string())],
            ))
            .child(split(p))
            .when(job.is_some(), |d| {
                d.child(crate::activity::inline("rows-progress", p).after(150))
            })
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when(job.is_some(), |d| {
                d.child(
                    button("data-cancel", p, false)
                        .child(crate::tr("Отмена"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.cancel(cx);
                        })),
                )
            })
            .child(
                button("data-goto", p, false)
                    .child(crate::tr_format(
                        "Стр. {row}   Стлб. {column}",
                        &[
                            ("row", &(r + 1).to_string()),
                            ("column", &(c + 1).to_string()),
                        ],
                    ))
                    .tooltip(move |_, cx| {
                        cx.new(move |_| Hint("Перейти к строке · Ctrl+G", p)).into()
                    })
                    .on_click(cx.listener(|v, _, w, cx| v.goto(w, cx))),
            )
    }
    fn search_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let mode = self.dialog?;
        let line = mode == Dialog::Line;
        let p = self.palette;
        let width = (self.width - 430.).clamp(95., 360.);
        let field = |e: &Entity<CaptionInput>, cx: &mut Context<Self>| {
            e.update(cx, |v, cx| v.resize(width, p.bg == DARK.bg, cx));
            div()
                .w(px(width + 12.))
                .px_1()
                .py_1()
                .bg(rgb(p.bg))
                .border_1()
                .border_color(rgb(p.line))
                .rounded_md()
                .child(e.clone())
        };
        let mut d = row().justify_center().flex_wrap();
        if line {
            d = d.child(crate::tr("Строка или строка:столбец"));
        } else {
            d = d.child(
                button("data-toggle", p, mode == Dialog::Replace)
                    .child(crate::tr("Заменить"))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.dialog = Some(if v.dialog == Some(Dialog::Replace) {
                            Dialog::Find
                        } else {
                            Dialog::Replace
                        });
                        v.query.read(cx).focus_handle(cx).focus(w, cx);
                        cx.notify();
                    })),
            );
        }
        d = d.child(field(&self.query, cx));
        if line {
            d = d.child(
                button("data-jump", p, true)
                    .child(crate::tr("Перейти"))
                    .on_click(cx.listener(|v, _, w, cx| v.apply_line(w, cx))),
            );
        } else {
            for (i, (id, name, on, tip)) in [
                ("data-case", "Aa", self.search.exact, "Учитывать регистр"),
                (
                    "data-whole",
                    "ab",
                    self.search.whole,
                    "Только слова целиком",
                ),
                (
                    "data-regex",
                    ".*",
                    self.search.expression,
                    "Регулярное выражение",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                d = d.child(
                    button(id, p, on)
                        .px_1()
                        .child(name)
                        .tooltip(move |_, cx| cx.new(move |_| Hint(tip, p)).into())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            match i {
                                0 => v.search.exact = !on,
                                1 => v.search.whole = !on,
                                _ => v.search.expression = !on,
                            }
                            v.refresh_search(true, cx);
                            cx.notify();
                        })),
                );
            }
            d = d.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .child(self.search.label()),
            );
            for (prev, id, label) in [(true, "data-prev", "↑"), (false, "data-next", "↓")] {
                d = d.child(
                    button(id, p, false)
                        .child(label)
                        .on_click(cx.listener(move |v, _, _, cx| v.move_hit(prev, cx))),
                );
            }
        }
        d = d.child(
            button("data-find-close", p, false)
                .child("×")
                .on_click(cx.listener(|v, _, w, cx| v.close_find(w, cx))),
        );
        let mut bar = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .py_1()
            .bg(rgb(p.panel))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(d);
        if mode == Dialog::Replace {
            bar = bar.child(
                row()
                    .justify_center()
                    .flex_wrap()
                    .child(field(&self.replacement, cx))
                    .child(
                        button("data-replace", p, false)
                            .child(crate::tr("Заменить"))
                            .on_click(cx.listener(|v, _, _, cx| v.replace_hit(false, cx))),
                    )
                    .child(
                        button("data-all", p, false)
                            .child(crate::tr("Заменить все"))
                            .on_click(cx.listener(|v, _, _, cx| v.replace_hit(true, cx))),
                    ),
            );
        }
        Some(bar)
    }
}
impl Render for Pane {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.grid.active
            && self.grid.index.is_none()
            && self.grid.error.is_none()
            && self.job.is_none()
        {
            self.build_table(None, cx);
        }
        let p = self.palette;
        div()
            .id("data-editor")
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(p.bg))
            .text_color(rgb(p.text))
            .text_size(px(13.))
            .overflow_hidden()
            .track_focus(&self.focus)
            .when(self.composing_text() && self.focus.is_focused(w), |d| {
                d.key_context(crate::shortcuts::PREEDIT)
            })
            .on_key_down(cx.listener(Self::key))
            .on_drop(cx.listener(|v, files: &ExternalPaths, w, cx| {
                cx.stop_propagation();
                if !v.grid.active
                    && let Some(path) = files.paths().first()
                    && session::user_activity(cx)
                {
                    v.focus.focus(w, cx);
                    v.file(path.clone(), cx);
                }
            }))
            .when(!self.chrome.active(), |d| d.child(self.tools(cx)))
            .when(self.grid.active, |d| {
                d.children(self.compare_bar(cx))
                    .child(self.table_surface(cx))
                    .child(self.table_status(cx))
            })
            .when(!self.grid.active, |d| {
                d.children(self.search_bar(cx))
                    .child(self.surface(cx))
                    .child(self.status_bar(cx))
            })
            .children(self.terminal.clone())
            .children(self.chrome.overlay(|| self.tools(cx).into_any_element()))
            .children(self.menu_box(cx))
    }
}
