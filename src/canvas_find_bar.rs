use super::*;

fn button(
    id: &'static str,
    tip: &'static str,
    pal: Palette,
    on: bool,
    enabled: bool,
) -> crate::session_panel::Control {
    let toggle = matches!(
        id,
        "canvas-case"
            | "canvas-word"
            | "canvas-regex"
            | "canvas-preserve"
            | "canvas-toggle-replace"
            | "canvas-scope"
    );
    let button = crate::accessible_button(control(id, pal, on), id, crate::tr(tip))
        .when(toggle, |b| b.aria_toggled(on.into()))
        .relative()
        .flex_shrink_0()
        .tooltip(move |_, cx| cx.new(|_| Hint(tip, pal)).into())
        .when(!enabled, |d| d.opacity(0.45).cursor(CursorStyle::Arrow));
    #[cfg(feature = "screenshots")]
    let button = crate::library_checks::watch_filter(button, id);
    button
}

impl Editor {
    pub(super) fn canvas_find_bar(
        &self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let f = self.state().find.as_ref()?;
        let pal = self.pal;
        let wide = self.width >= 740.;
        let stacked = self.width < 560.;
        let modes_width = if stacked {
            0.
        } else if wide {
            232.
        } else {
            114.
        };
        let tail = if wide { 286. } else { 241. };
        let width = (self.width - tail - modes_width - 26.).clamp(90., 354.);
        let total = width + tail + modes_width;
        let mut modes = div().flex().gap_1().items_center().flex_shrink_0();
        for (id, label, tip, mode, on) in [
            (
                "canvas-case",
                "Aa",
                "Учитывать регистр   Alt+C",
                Toggle::Case,
                f.options.case_sensitive,
            ),
            (
                "canvas-word",
                if wide || stacked {
                    "Слово целиком"
                } else {
                    "ab"
                },
                "Только слова целиком   Alt+W",
                Toggle::Word,
                f.options.whole_word,
            ),
            (
                "canvas-regex",
                if wide || stacked {
                    ".*  Шаблон"
                } else {
                    ".*"
                },
                "Регулярное выражение   Alt+R",
                Toggle::Regex,
                f.options.regex,
            ),
        ] {
            modes = modes.child(
                button(id, tip, pal, on, true)
                    .text_size(px(12.))
                    .when(on, |d| {
                        d.text_color(rgb(pal.outline[1]))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(crate::tr(label))
                    .on_click(cx.listener(move |v, _, _, cx| v.toggle_canvas_find(mode, cx))),
            );
        }
        let mut modes = Some(modes);
        let input = |field: &Entity<CaptionInput>, cx: &mut Context<Self>| {
            field.update(cx, |v, cx| v.resize(width - 18., pal.bg == DARK.bg, cx));
            let focus = field.read(cx).focus_handle(cx).is_focused(w);
            div()
                .w(px(width))
                .h(px(32.))
                .flex_shrink_0()
                .px_2()
                .flex()
                .items_center()
                .rounded_md()
                .border_1()
                .border_color(rgb(if f.error.is_some() && *field == f.fields[0] {
                    pal.search
                } else if focus {
                    pal.highlight
                } else {
                    pal.line
                }))
                .bg(rgb(pal.bg))
                .child(field.clone())
        };
        let row = || div().flex().gap_1().items_center().justify_between();
        let hits = f.hits.len();
        let nav = hits > 0;
        let single = !f.overflow && f.hits.get(f.active).is_some_and(|h| !h.read_only);
        let all = !f.overflow && f.editable > 0;
        let count = if f.pending() {
            "…".into()
        } else if f.query.is_empty() || f.error.is_some() {
            String::new()
        } else if !nav {
            if wide {
                crate::tr_owned("Не найдено")
            } else {
                "0".into()
            }
        } else {
            format!(
                "{} / {}{}",
                f.active + 1,
                hits,
                if f.overflow { "+" } else { "" }
            )
        };
        let first = row()
            .child(input(&f.fields[0], cx))
            .when(!stacked, |d| d.child(modes.take().unwrap()))
            .child(
                div()
                    .flex_1()
                    .text_center()
                    .text_size(px(12.))
                    .text_color(rgb(pal.muted))
                    .child(count),
            )
            .child(
                button("canvas-previous", "Назад   Shift+Enter", pal, false, nav)
                    .child("↑")
                    .when(nav, |d| {
                        d.on_click(cx.listener(|v, _, _, cx| v.find_step(true, cx)))
                    }),
            )
            .child(
                button("canvas-next", "Далее   Enter", pal, false, nav)
                    .child("↓")
                    .when(nav, |d| {
                        d.on_click(cx.listener(|v, _, _, cx| v.find_step(false, cx)))
                    }),
            )
            .child(
                button(
                    "canvas-toggle-replace",
                    "Показать или скрыть замену   Ctrl+H",
                    pal,
                    f.expanded,
                    true,
                )
                .child(crate::tr("Замена"))
                .on_click(cx.listener(|v, _, w, cx| {
                    if let Some(f) = v.state_mut().find.as_mut()
                        && f.expanded
                    {
                        f.expanded = false;
                        f.fields[0].read(cx).focus_handle(cx).focus(w, cx);
                        cx.notify()
                    } else {
                        v.open_canvas_find(true, w, cx)
                    }
                })),
            )
            .child(
                button(
                    "canvas-find-close",
                    "Закрыть и вернуться   Esc",
                    pal,
                    false,
                    true,
                )
                .child("×")
                .on_click(cx.listener(|v, _, w, cx| v.close_canvas_find(true, w, cx))),
            );
        let mut rows = div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(total))
            .child(first)
            .children(modes);
        if f.expanded {
            rows = rows.child(
                row()
                    .child(input(&f.fields[1], cx))
                    .child(
                        button(
                            "canvas-preserve",
                            "Сохранять регистр при замене",
                            pal,
                            f.preserve_case,
                            true,
                        )
                        .w(px(30.))
                        .px_0()
                        .text_size(px(12.))
                        .child("AB")
                        .when(f.preserve_case, |d| {
                            d.text_color(rgb(pal.outline[1]))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(f) = v.state_mut().find.as_mut() {
                                f.preserve_case = !f.preserve_case;
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl_2()
                            .text_size(px(11.))
                            .text_color(rgb(pal.muted))
                            .truncate()
                            .when(f.options.regex && wide, |d| {
                                d.child(crate::tr("Группы  $1, $2    ·    Всё совпадение  $0"))
                            }),
                    )
                    .child(
                        button(
                            "canvas-replace",
                            "Заменить текущее совпадение   Enter",
                            pal,
                            false,
                            single,
                        )
                        .child(crate::tr("Заменить"))
                        .when(single, |d| {
                            d.on_click(cx.listener(|v, _, w, cx| v.replace_on_canvas(false, w, cx)))
                        }),
                    )
                    .child(
                        button(
                            "canvas-replace-all",
                            "Заменить все доступные совпадения   Ctrl+Alt+Enter",
                            pal,
                            all,
                            all,
                        )
                        .child(crate::tr_format(
                            "Заменить все ({count})",
                            &[("count", &f.editable.to_string())],
                        ))
                        .when(all, |d| {
                            d.on_click(cx.listener(|v, _, w, cx| v.replace_on_canvas(true, w, cx)))
                        }),
                    ),
            );
        }
        rows = rows.child(
            div()
                .h(px(18.))
                .flex()
                .items_center()
                .gap_2()
                .when(f.cells.is_some() || !f.selection.is_empty(), |d| {
                    d.child(
                        button(
                            "canvas-scope",
                            if f.cells.is_some() {
                                "Искать только в выбранных ячейках"
                            } else {
                                "Искать только в выбранных объектах"
                            },
                            pal,
                            f.scoped,
                            true,
                        )
                        .h(px(18.))
                        .text_size(px(11.))
                        .child(crate::tr(if f.cells.is_some() {
                            "В ячейках"
                        } else {
                            "В выделении"
                        }))
                        .on_click(cx.listener(|v, _, _, cx| v.toggle_canvas_scope(cx))),
                    )
                })
                .text_size(px(12.))
                .text_color(rgb(if f.error.is_some() || f.overflow {
                    pal.search
                } else {
                    pal.muted
                }))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(f.status(self.scene())),
        );
        Some(
            div()
                .flex()
                .justify_center()
                .flex_shrink_0()
                .py_1()
                .bg(rgb(pal.panel))
                .border_b_1()
                .border_color(rgb(pal.line))
                .child(rows)
                .into_any_element(),
        )
    }
}
