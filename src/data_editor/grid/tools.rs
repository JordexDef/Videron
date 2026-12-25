use super::super::toolbar::{button, row, split};
use super::*;
use crate::library_tools::{Hint, Icon, icon};

pub(super) fn check(p: Palette, on: bool) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(15.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(if on { p.outline[1] } else { p.muted }))
        .when(on, |d| {
            d.bg(rgb(p.outline[1])).child(icon(Icon::Check, p.bg))
        })
}
impl Pane {
    pub(in crate::data_editor) fn mode_switch(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let active = self.grid.active;
        let small = self.width < 520.;
        row()
            .gap_0()
            .border_1()
            .border_color(rgb(p.line))
            .rounded_md()
            .p(px(2.))
            .child(
                button("grid-text", p, !active)
                    .h(px(26.))
                    .child(icon(Icon::Data, p.text))
                    .when(!small, |b| b.child(crate::tr("Текст")))
                    .tooltip(move |_, cx| cx.new(move |_| Hint("Показать текст", p)).into())
                    .on_click(cx.listener(|v, _, w, cx| v.to_text(false, w, cx))),
            )
            .child(
                button("grid-table", p, active)
                    .h(px(26.))
                    .child(icon(Icon::Grid, p.text))
                    .when(!small, |b| b.child(crate::tr("Таблица")))
                    .tooltip(move |_, cx| cx.new(move |_| Hint("Показать таблицу", p)).into())
                    .on_click(cx.listener(|v, _, w, cx| v.request_table(w, cx))),
            )
    }
    pub(in crate::data_editor) fn table_tools(&self, bar: Div, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let ready = self.grid.index.is_some() && self.job.is_none();
        let k = self.grid.view.keys.len();
        let wide = self.width >= 805.;
        let label = crate::tr_owned(if wide {
            "Удалить дубликаты"
        } else {
            "Дубликаты"
        });
        bar.child(
            button("grid-header", p, false)
                .gap_2()
                .child(check(p, self.grid.header))
                .child(crate::tr(if wide {
                    "Первая строка — заголовок"
                } else {
                    "Шапка"
                }))
                .tooltip(move |_, cx| {
                    cx.new(move |_| Hint("Исключить первую строку из сортировки и сравнения", p))
                        .into()
                })
                .when(!ready, |b| b.opacity(0.5).cursor_default())
                .when(ready, |b| {
                    b.on_click(cx.listener(|v, _, w, cx| {
                        v.focus.focus(w, cx);
                        v.toggle_header(cx)
                    }))
                }),
        )
        .child(
            button("grid-unique", p, self.grid.comparing)
                .child(if k == 0 {
                    label
                } else {
                    format!("{label} · {k}")
                })
                .when(!ready || self.grid.count() < 2, |b| {
                    b.opacity(0.5).cursor_default()
                })
                .when(ready && self.grid.count() >= 2, |b| {
                    b.on_click(cx.listener(|v, _, w, cx| {
                        v.save_cell(cx);
                        v.focus.focus(w, cx);
                        v.grid.comparing = !v.grid.comparing;
                        cx.notify();
                    }))
                }),
        )
    }
    pub(in crate::data_editor) fn compare_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.grid.comparing {
            return None;
        }
        let p = self.palette;
        let cols = &self.grid.view.keys;
        let label = if cols.is_empty() {
            crate::tr_owned("Все столбцы")
        } else {
            let names = cols
                .iter()
                .take(4)
                .map(|&i| self.grid.title(i))
                .collect::<Vec<_>>()
                .join(", ");
            if cols.len() <= 4 {
                names
            } else {
                crate::tr_format(
                    "{names} и ещё {count}",
                    &[("names", &names), ("count", &(cols.len() - 4).to_string())],
                )
            }
        };
        Some(row().w_full().gap_2().min_h(px(48.)).px_3().py_1()
            .bg(rgb(p.panel)).border_b_1().border_color(rgb(p.line))
            .child(div().min_w_0().flex_1().child(div().truncate().child(crate::tr_format("Сравнить · {label}", &[("label", &label)])))
                .child(div().truncate().text_color(rgb(p.muted)).text_size(px(12.)).child(crate::tr("Отметьте столбцы в шапке. Останется первая строка из совпадающих."))))
            .when(!cols.is_empty()&&self.width>580.,|d|d.child(button("grid-reset",p,false).child(crate::tr("Сбросить выбор"))
                .on_click(cx.listener(|v,_,_,cx|{v.grid.view.keys.clear();cx.notify();}))))
            .child(button("grid-apply",p,true).child(crate::tr("Удалить повторы"))
                .on_click(cx.listener(|v,_,w,cx|{v.focus.focus(w,cx);v.deduplicate(cx);})))
            .child(button("grid-dismiss",p,false).child("×")
                .on_click(cx.listener(|v,_,_,cx|{v.grid.comparing=false;cx.notify();}))))
    }
    pub(in crate::data_editor) fn table_status(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let t = self.grid.index.as_ref();
        let name = if self.language == "tsv" { "TSV" } else { "CSV" };
        let label = if let Some(job) = &self.job {
            crate::tr_owned(job.label)
        } else if self.grid.editing.is_some() {
            crate::tr_owned(
                "Enter — сохранить   ·   Shift+Enter — новая строка   ·   Esc — отменить",
            )
        } else {
            self.status
                .as_ref()
                .map(StatusText::label)
                .unwrap_or_default()
        };
        row()
            .w_full()
            .h(px(34.))
            .px_3()
            .border_t_1()
            .border_color(rgb(p.line))
            .text_size(px(12.))
            .text_color(rgb(p.muted))
            .child(name)
            .when_some(t, |d, t| {
                d.child(split(p)).child(crate::tr_format(
                    "Строк: {rows}   ·   Столбцов: {columns}",
                    &[
                        ("rows", &self.grid.count().to_string()),
                        ("columns", &t.cols().to_string()),
                    ],
                ))
            })
            .when(self.job.is_some(), |d| {
                d.child(crate::activity::inline("grid-progress", p).after(150))
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .ml_2()
                    .truncate()
                    .text_color(rgb(p.text))
                    .child(label),
            )
            .when(self.job.is_some(), |d| {
                d.child(
                    button("grid-cancel", p, false)
                        .child(crate::tr("Отмена"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.cancel(cx);
                        })),
                )
            })
            .when(self.job.is_none() && self.grid.count() > 0, |d| {
                let view = &self.grid.view;
                d.when(self.width > 680. && self.grid.editing.is_none(), |d| {
                    d.child(crate::tr_format(
                        "Стр. {row}   Стлб. {column}",
                        &[
                            ("row", &(view.row + 1 - self.grid.first()).to_string()),
                            ("column", &(view.col + 1).to_string()),
                        ],
                    ))
                    .child(split(p))
                })
                .child(
                    button("grid-source", p, false)
                        .child(crate::tr("Открыть в тексте"))
                        .on_click(cx.listener(|v, _, w, cx| v.to_text(true, w, cx))),
                )
            })
    }
}
