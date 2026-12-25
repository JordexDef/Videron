use super::picker::{Command, Menu};
use super::*;
use crate::{
    library_tools::{Hint, Icon, icon},
    session_panel::control,
};
use videron_map::legacy_table::number_text;

fn label(text: impl Into<SharedString>, pal: Palette) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(pal.muted))
        .truncate()
        .child(text.into())
}
fn line() -> Div {
    div().flex().items_center().gap_2().w_full()
}
fn action(
    id: &'static str,
    cmd: Command,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    control(id, pal, false).on_click(cx.listener(move |v, _, w, cx| v.metric_command(cmd, w, cx)))
}
fn select(d: &Picker, m: Menu, pal: Palette, cx: &mut Context<MapView>) -> Div {
    let (id, caption, empty) = match m {
        Menu::Source => ("metric-source", "Заметка", "Источник недоступен"),
        Menu::Table => ("metric-table", "Таблица", "Выберите таблицу"),
    };
    let name = d
        .selected(m)
        .map(|i| d.select_name(m, i))
        .unwrap_or_else(|| crate::tr_owned(empty));
    let enabled = m == Menu::Source || !d.entries.is_empty();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(label(crate::tr(caption), pal))
        .child(
            control(id, pal, d.menu == Some(m))
                .w_full()
                .bg(rgb(pal.bg))
                .border_1()
                .border_color(rgb(if d.menu == Some(m) {
                    pal.outline[1]
                } else {
                    pal.line
                }))
                .child(div().min_w_0().flex_1().truncate().child(name))
                .child(icon(Icon::Down, pal.muted))
                .when(enabled, |b| {
                    b.on_click(
                        cx.listener(move |v, _, w, cx| v.metric_command(Command::Toggle(m), w, cx)),
                    )
                })
                .when(!enabled, |b| b.opacity(0.55).cursor_default()),
        )
}

fn choice_list(d: &Picker, m: Menu, h: f32, pal: Palette, cx: &mut Context<MapView>) -> AnyElement {
    let count = match m {
        Menu::Source => d.sources.len(),
        Menu::Table => d.entries.len(),
    };
    uniform_list(
        if m == Menu::Source {
            "metric-sources"
        } else {
            "metric-tables"
        },
        count,
        cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
            let Some(d) = v.metrics.picker.as_ref().filter(|d| d.menu == Some(m)) else {
                return vec![];
            };
            range
                .map(|i| {
                    let selected = d.selected(m) == Some(i);
                    control(("select-metric", i), pal, selected)
                        .justify_start()
                        .w_full()
                        .h(px(32.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(d.select_name(m, i)),
                        )
                        .when(selected, |c| c.child(icon(Icon::Check, pal.outline[1])))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.metric_command(Command::Choose(m, i), w, cx)
                        }))
                })
                .collect::<Vec<_>>()
        }),
    )
    .w_full()
    .h(px(h))
    .bg(rgb(pal.bg))
    .rounded_md()
    .into_any_element()
}

fn step(
    id: &'static str,
    txt: &'static str,
    dr: isize,
    dc: isize,
    enabled: bool,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    control(id, pal, false)
        .w(px(25.))
        .h(px(22.))
        .px_0()
        .child(txt)
        .when(!enabled, |b| b.opacity(0.28).cursor_default())
        .when(enabled, |b| {
            b.on_click(
                cx.listener(move |v, _, w, cx| v.metric_command(Command::Move(dr, dc), w, cx)),
            )
        })
}
fn grid(
    d: &Picker,
    entry: &Entry,
    range: Option<&model::Range>,
    width: f32,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> Div {
    let table = &entry.table;
    let (r0, c0) = (d.row, d.col);
    let r1 = table.rows.min(r0 + d.rows);
    let c1 = table.cols.min(c0 + d.cols);
    let tw = (width - 32.) / (c1 - c0).max(1) as f32;
    let side = |n: String, active: bool| {
        div()
            .h(px(24.))
            .w(px(30.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.))
            .text_color(rgb(if active { pal.outline[1] } else { pal.muted }))
            .bg(rgb(pal.panel))
            .child(n)
    };
    let mut surface = div()
        .flex()
        .flex_col()
        .w_full()
        .border_1()
        .border_color(rgb(pal.line))
        .rounded_md()
        .overflow_hidden()
        .bg(rgb(pal.bg))
        .on_scroll(cx.listener(MapView::metric_scroll))
        .child(
            div()
                .flex()
                .child(side(String::new(), false))
                .children((c0..c1).map(|c| {
                    let name = model::address(0, c);
                    side(
                        name.trim_end_matches('1').to_owned(),
                        range.is_some_and(|r| (r.col..=r.end_col).contains(&c)),
                    )
                    .w(px(tw))
                })),
        );
    for row in r0..r1 {
        let row_hot = range.is_some_and(|r| (r.row..=r.end_row).contains(&row));
        let cells = (c0..c1).map(|col| {
            let cell = table.cell(row, col);
            let active = row_hot && range.is_some_and(|r| (r.col..=r.end_col).contains(&col));
            let fg = if active {
                pal.outline[1]
            } else if cell.error {
                pal.outline[3]
            } else {
                pal.text
            };
            div()
                .id(("metric-cell", row * 52 + col))
                .w(px(tw))
                .h(px(24.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .px(px(5.))
                .cursor_crosshair()
                .border_t_1()
                .border_l_1()
                .border_color(rgb(pal.line))
                .text_size(px(12.))
                .text_color(rgb(fg))
                .when(cell.header, |b| {
                    b.bg(rgb(pal.panel)).font_weight(FontWeight::SEMIBOLD)
                })
                .when(active, |b| {
                    b.bg(rgb(pal.outline[1]).opacity(0.16))
                        .border_1()
                        .border_color(rgb(pal.outline[1]).opacity(0.8))
                })
                .when(!active, |b| b.hover(move |b| b.bg(rgb(pal.active))))
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .when(cell.right, |c| c.text_right())
                        .child(cell.text.clone()),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        v.metric_cell(row, col, true, e.modifiers.shift, w, cx);
                    }),
                )
                .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, w, cx| {
                    if e.pressed_button == Some(MouseButton::Left) {
                        v.metric_cell(row, col, false, false, w, cx);
                    }
                }))
        });
        surface = surface.child(
            div()
                .flex()
                .child(side((row + 1).to_string(), row_hot))
                .children(cells),
        );
    }
    let scroll_x = table.cols > d.cols;
    let scroll_y = table.rows > d.rows;
    div().flex().flex_col().gap_1().child(surface).child(
        line()
            .child(
                label(
                    crate::tr(if d.area {
                        "Выберите ячейку с результатом"
                    } else {
                        "Выделите строку или столбец"
                    }),
                    pal,
                )
                .flex_1(),
            )
            .when(scroll_x, |r| {
                r.child(step("metric-prev-col", "←", 0, -1, c0 > 0, pal, cx))
                    .child(step("metric-next-col", "→", 0, 1, c1 < table.cols, pal, cx))
            })
            .when(scroll_y, |r| {
                r.child(step("metric-prev-row", "↑", -1, 0, r0 > 0, pal, cx))
                    .child(step("metric-next-row", "↓", 1, 0, r1 < table.rows, pal, cx))
            }),
    )
}
fn preview(
    d: &Picker,
    choice: &Result<(Binding, Option<usize>), &'static str>,
    pal: Palette,
) -> Div {
    let bar = line().h(px(36.)).rounded_md().bg(rgb(pal.bg)).px_2();
    if let Some(message) = d.error {
        return bar.child(label(crate::tr(message), pal).text_color(rgb(pal.outline[3])));
    }
    let (binding, _) = match choice {
        Ok(b) => b,
        Err(msg) => return bar.child(label(crate::tr(*msg), pal).text_color(rgb(pal.outline[3]))),
    };
    match d.entry().and_then(|e| model::read(binding, d.area, e)) {
        Some(Metric::Series(points)) => {
            let Some((last, change)) = paint::latest(&points) else {
                return bar;
            };
            bar.child(paint::sparkline(&points, 136., 28., pal))
                .child(
                    label(crate::tr("Последнее"), pal)
                        .min_w_0()
                        .flex_1()
                        .text_right(),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal.accent()))
                        .child(number_text(last)),
                )
                .when_some(change.filter(|d| *d != 0.), |d, delta| {
                    let text = number_text(delta.abs());
                    if text == "0" {
                        return d;
                    }
                    // Neutral direction, since higher numbers are not always better.
                    let sign = if delta > 0. { "+" } else { "−" };
                    d.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .rounded_sm()
                            .px_1()
                            .text_size(px(12.))
                            .text_color(rgb(pal.accent()))
                            .bg(rgb(pal.accent()).alpha(0.10))
                            .child(format!("{sign}{text}")),
                    )
                })
        }
        Some(Metric::Progress { value, goal, ratio }) => bar
            .child(div().flex_1().truncate().child(crate::tr_format(
                "{count} из {total}",
                &[
                    ("count", &number_text(value)),
                    ("total", &number_text(goal)),
                ],
            )))
            .child(
                div()
                    .w(px(126.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(rgb(pal.line))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(relative(ratio as f32))
                            .bg(rgb(pal.outline[2])),
                    ),
            )
            .child(
                div()
                    .w(px(42.))
                    .text_right()
                    .child(format!("{}%", (ratio * 100.).round())),
            ),
        None => bar.child(label(
            crate::tr("Здесь пока нет чисел. Данные появятся позже."),
            pal,
        )),
    }
}

impl MapView {
    pub(crate) fn metric_button(
        &self,
        target: Target,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> crate::session_panel::Control {
        let (label, hint, icon_id) = if matches!(target, Target::Note(..)) {
            (
                "График",
                "График из таблицы",
                "lucide/chart-no-axes-combined",
            )
        } else {
            ("Прогресс", "Прогресс из таблицы", "lucide/target")
        };
        let button = control("bind-metric", pal, false);
        #[cfg(feature = "screenshots")]
        let button = crate::library_checks::watch_filter(button.relative(), "bind-metric");
        button
            .text_size(px(13.))
            .child(tab_icon::icon(icon_id, pal.text, 15.))
            .child(crate::tr(label))
            .tooltip(move |_, cx| cx.new(move |_| Hint(hint, pal)).into())
            .on_click(cx.listener(move |v, _, w, cx| v.open_metric(target, w, cx)))
    }
    pub(crate) fn metric_panel(
        &mut self,
        w: &mut Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.dark(w);
        let d = self.metrics.picker.as_mut().unwrap();
        let size = w.viewport_size();
        let width = (f32::from(size.width) - 48.).clamp(280., 406.);
        d.rows = ((f32::from(size.height) - 358.) / 24.).clamp(2., 6.) as usize;
        d.cols = ((width - 32.) / 61.).clamp(3., 6.) as usize;
        d.shift(0, 0);
        let range = d.update_range(cx);
        let choice = d.choice(cx);
        let mut content = div()
            .id("map-metrics")
            .flex()
            .flex_col()
            .w(px(width + 30.))
            .gap(px(12.))
            .p(px(14.))
            .rounded(px(12.))
            .shadow_lg()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .text_color(rgb(pal.text))
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                line()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.))
                            .child(crate::tr(d.area_label())),
                    )
                    .child(label(d.name.clone(), pal).min_w_0().flex_1())
                    .child(
                        action("metric-close", Command::Close, pal, cx)
                            .px_0()
                            .w(px(26.))
                            .child("×"),
                    ),
            );
        if !d.sources.is_empty() {
            content = content.child(line().child(select(d, Menu::Source, pal, cx)).child(select(
                d,
                Menu::Table,
                pal,
                cx,
            )));
        }
        if let Some(m) = d.menu {
            content = content.child(choice_list(d, m, (d.rows as f32 + 1.) * 26., pal, cx));
        } else {
            if let Some(entry) = d.entry() {
                let field_width = if d.area { (width - 8.) / 2. } else { width };
                let mut coords = line();
                for i in 0..=usize::from(d.area) {
                    let caption = if i == 1 {
                        "Цель"
                    } else if d.area {
                        "Ячейка"
                    } else {
                        "Диапазон"
                    };
                    d.fields[i].update(cx, |field, cx| field.resize(field_width - 100., dark, cx));
                    let focus = d.fields[i].read(cx).focus_handle(cx).is_focused(w);
                    let input = d.fields[i].clone();
                    coords = coords.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .h(px(34.))
                            .w(px(field_width))
                            .border_1()
                            .border_color(rgb(if focus { pal.outline[1] } else { pal.line }))
                            .rounded_md()
                            .bg(rgb(pal.bg))
                            .child(
                                label(crate::tr(caption), pal)
                                    .cursor_pointer()
                                    .id(("metric-label", i))
                                    .on_click(cx.listener(move |_, _, w, cx| {
                                        input.update(cx, |f, cx| f.focus_and_select(w, cx));
                                    })),
                            )
                            .child(d.fields[i].clone()),
                    );
                }
                content = content
                    .child(grid(d, entry, range.as_ref(), width, pal, cx))
                    .child(coords);
            }
            content = content.child(preview(d, &choice, pal));
        }
        let footer = line()
            .when(d.saved, |b| {
                b.child(
                    action("metric-unlink", Command::Unlink, pal, cx).child(crate::tr("Отвязать")),
                )
            })
            .child(div().flex_1())
            .child(
                action("metric-cancel", Command::Close, pal, cx).child(crate::tr(
                    if d.sources.is_empty() {
                        "Закрыть"
                    } else {
                        "Отмена"
                    },
                )),
            )
            .when(!d.sources.is_empty() && d.menu.is_none(), |b| {
                b.child(
                    div()
                        .id("metric-apply")
                        .rounded_md()
                        .px_3()
                        .h(px(31.))
                        .flex()
                        .items_center()
                        .bg(rgb(pal.text))
                        .text_color(rgb(pal.bg))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(choice.is_ok(), |b| {
                            b.cursor_pointer().hover(|b| b.opacity(0.9)).on_click(
                                cx.listener(|v, _, w, cx| v.metric_command(Command::Apply, w, cx)),
                            )
                        })
                        .when(choice.is_err(), |b| b.opacity(0.35))
                        .child(crate::tr("Применить")),
                )
            });
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x0000003a))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.metric_command(Command::Close, w, cx)),
            )
            .child(content.child(footer))
            .into_any_element()
    }
}
