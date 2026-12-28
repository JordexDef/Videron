use super::*;
use crate::{library_tools::Hint, session_panel::control};

const CODE: &str = if cfg!(windows) {
    "Consolas"
} else {
    "monospace"
};
const LINE: f32 = 20.;
const HEADER_H: f32 = 45.;
const STATUS_H: f32 = 25.;
const SERIES_H: f32 = 40.;
const FOOTER_H: f32 = 46.;

#[derive(Clone, Copy)]
pub(crate) enum Button {
    Previous,
    Next,
    Pin,
    Close,
}

pub(crate) fn glyph(button: Button, tint: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let lines: &[&[(f32, f32)]] = match button {
                Button::Previous => &[&[(10., 3.5), (5.5, 8.), (10., 12.5)]],
                Button::Next => &[&[(6., 3.5), (10.5, 8.), (6., 12.5)]],
                Button::Close => &[&[(4., 4.), (12., 12.)], &[(12., 4.), (4., 12.)]],
                Button::Pin => &[
                    &[
                        (9., 1.5),
                        (14.5, 7.),
                        (13., 7.),
                        (10., 10.),
                        (10., 13.),
                        (3., 6.),
                        (6., 6.),
                        (9., 3.),
                        (9., 1.5),
                    ],
                    &[(6.5, 9.5), (2., 14.)],
                ],
            };
            let mut path = PathBuilder::stroke(px(1.35));
            for line in lines {
                for (i, &(x, y)) in line.iter().enumerate() {
                    let at = bounds.origin + point(px(x), px(y));
                    if i == 0 {
                        path.move_to(at)
                    } else {
                        path.line_to(at)
                    }
                }
            }
            if let Ok(line) = path.build() {
                w.paint_path(line, rgb(tint));
            }
        },
    )
    .size(px(16.))
    .flex_shrink_0()
}

impl Card {
    fn body_top(&self) -> f32 {
        HEADER_H
            + if self.extras.status.is_some() {
                STATUS_H
            } else {
                0.
            }
            + if self.extras.progress { STATUS_H } else { 0. }
            + if self.extras.series { SERIES_H } else { 0. }
    }

    fn series(&self, values: &[Option<f64>], pal: Palette) -> Option<AnyElement> {
        let last = values.iter().flatten().rev().find(|v| v.is_finite())?;
        let text = videron_map::legacy_table::number_text(*last);
        let width = self.size.x - 30.;
        let label = (text.chars().count() as f32 * 7.5 + 6.).clamp(34., width * 0.62);
        Some(
            div()
                .absolute()
                .top(px(self.body_top() - SERIES_H - 3.))
                .left(px(14.))
                .right(px(14.))
                .h(px(32.))
                .flex()
                .gap(px(8.))
                .items_center()
                .child(map_metrics_ui::paint::sparkline(
                    values,
                    width - label - 8.,
                    32.,
                    pal,
                ))
                .child(
                    div()
                        .w(px(label))
                        .text_right()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal.outline[1]))
                        .child(text),
                )
                .into_any_element(),
        )
    }

    pub(super) fn measure(&mut self, width: f32, w: &Window) {
        let f = &self.items[self.index];
        let h = if f.kind == "summary" {
            0.
        } else if let Some(t) = &self.content.table {
            t.rows.len() as f32 * 26. + 2.
        } else if matches!(f.kind, "image" | "drawing") {
            126.
        } else {
            let code = f.kind == "code";
            let run = TextRun {
                len: self.content.text.len(),
                font: font(if code { CODE } else { FONT }),
                color: rgb(0).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let wrap = (width - 30. - if f.task.is_some() { 22. } else { 0. }).max(8.);
            w.text_system()
                .shape_text(
                    self.content.text.clone(),
                    px(if code { 12. } else { 13. }),
                    &[run],
                    Some(px(wrap)),
                    Some(7),
                )
                .unwrap_or_default()
                .iter()
                .map(|line| f32::from(line.size(px(LINE)).height))
                .sum::<f32>()
                .clamp(LINE, LINE * 7.)
        };
        self.content.height = h;
        self.size = p(
            width,
            self.body_top()
                + h
                + if self.items.len() > 1 {
                    FOOTER_H + 9.
                } else {
                    14.
                },
        );
    }
    fn button(&self, b: Button, pal: Palette, cx: &mut Context<MapView>) -> AnyElement {
        let (id, tip, enabled) = match b {
            Button::Previous => ("read-prev", "Предыдущий фрагмент", self.index > 0),
            Button::Next => (
                "read-next",
                "Следующий фрагмент",
                self.index + 1 < self.items.len(),
            ),
            Button::Close => ("read-close", "Закрыть  ·  Esc", true),
            Button::Pin => (
                "read-pin",
                if self.pinned {
                    "Открепить фрагмент"
                } else {
                    "Показывать этот фрагмент при приближении"
                },
                true,
            ),
        };
        let on = matches!(b, Button::Pin) && self.pinned;
        control(id, pal, on)
            .size(px(26.))
            .px_0()
            .flex_shrink_0()
            .child(glyph(b, if on { pal.outline[1] } else { pal.text }))
            .when(enabled, |d| {
                d.tooltip(move |_, cx| cx.new(move |_| Hint(tip, pal)).into())
                    .on_click(cx.listener(move |v, _, w, cx| v.read_control(b, w, cx)))
            })
            .when(!enabled, |d| d.opacity(0.28).cursor_default())
            .into_any_element()
    }
    fn body(&self, pal: Palette, cx: &mut Context<MapView>) -> AnyElement {
        let f = &self.items[self.index];
        let base = div()
            .absolute()
            .top(px(self.body_top()))
            .left(px(14.))
            .right(px(14.))
            .h(px(self.content.height))
            .overflow_hidden()
            .text_color(rgb(pal.text));
        if let Some(table) = &self.content.table {
            return base
                .border_1()
                .border_color(rgb(pal.line))
                .rounded_md()
                .text_size(px(11.))
                .children(table.rows.iter().enumerate().map(|(r, row)| {
                    div()
                        .flex()
                        .h(px(26.))
                        .children(row.iter().enumerate().map(|(c, cell)| {
                            let head =
                                table.header_rows.contains(&r) || table.header_cols.contains(&c);
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(6.))
                                .line_height(px(25.))
                                .truncate()
                                .border_color(rgb(pal.line))
                                .when(r > 0, |d| d.border_t_1())
                                .when(c > 0, |d| d.border_l_1())
                                .when(head, |d| {
                                    d.bg(rgb(pal.active)).font_weight(FontWeight::SEMIBOLD)
                                })
                                .child(cell.clone())
                        }))
                }))
                .into_any_element();
        }
        if matches!(f.kind, "image" | "drawing") {
            return base
                .rounded_md()
                .bg(rgb(pal.bg))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    self.content
                        .picture
                        .as_ref()
                        .and_then(|pic| pic.read(cx).as_ref().map(|c| c.render(pal)))
                        .unwrap_or_else(|| {
                            div()
                                .text_color(rgb(pal.muted))
                                .child(f.display_text(crate::tr_owned).into_owned())
                                .into_any_element()
                        }),
                )
                .into_any_element();
        }
        base.flex()
            .gap_2()
            .when_some(f.task, |d, state| {
                let (mark, color) = match state {
                    "done" => ("✓", pal.outline[2]),
                    "cancelled" => ("×", pal.outline[3]),
                    _ => ("", pal.muted),
                };
                d.child(
                    div()
                        .flex_shrink_0()
                        .size(px(14.))
                        .mt(px(3.))
                        .rounded_sm()
                        .border_1()
                        .border_color(rgb(color))
                        .line_height(px(12.))
                        .text_center()
                        .text_color(rgb(color))
                        .child(mark),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .line_height(px(LINE))
                    .text_size(px(13.))
                    .when(f.kind == "code", |d| d.font_family(CODE).text_size(px(12.)))
                    .when(f.heading, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(f.task == Some("done"), |d| {
                        d.line_through().text_color(rgb(pal.muted))
                    })
                    .child(self.content.text.clone()),
            )
            .into_any_element()
    }
}

impl MapView {
    fn read_control(&mut self, b: Button, w: &mut Window, cx: &mut Context<Self>) {
        if !self.reading_available() || session::pending(cx) {
            return;
        }
        self.focus.focus(w, cx);
        let Some(card) = self.explorer.reading.card.as_mut() else {
            return;
        };
        let store = self.io.store.as_mut().unwrap();
        match b {
            Button::Close => {
                self.dismiss_reading(w, cx);
            }
            Button::Previous | Button::Next => {
                let Some(note) = store.public_note(&card.id) else {
                    return;
                };
                card.index = if matches!(b, Button::Previous) {
                    card.index.saturating_sub(1)
                } else {
                    (card.index + 1).min(card.items.len() - 1)
                };
                card.prepare(note, card.size.x, w, cx);
            }
            Button::Pin => {
                let pref = (!card.pinned).then(|| card.items[card.index].preference());
                match store.set_map_excerpt(&card.id, pref) {
                    Ok(()) => {
                        card.pinned = !card.pinned;
                        self.schedule_save(cx);
                    }
                    Err(msg) => self.notice = Some(msg),
                }
            }
        }
        cx.notify();
    }
    fn read_title(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.reading_available() || session::pending(cx) {
            return;
        }
        let Some(card) = self.explorer.reading.card.take() else {
            return;
        };
        self.explorer.reading.reset();
        let page = self.route_target().map_or(self.idx, |t| t.0);
        if self.maps[page]
            .scene
            .nodes
            .get(card.anchor.index)
            .is_some_and(|n| n.id == card.id && !n.locked)
        {
            let from_map = !self.explorer.routes.open();
            self.clear_routes();
            self.open_reading_fragment(&card.id, &card.items[card.index].path, w, cx);
            if from_map && self.preview_id() == Some(card.id.as_str()) {
                self.start_map_visit(card.anchor.index);
            }
        }
        cx.notify();
    }
    pub(crate) fn reading_card(
        &self,
        view: Pos,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let c = self.explorer.reading.card.as_ref()?;
        let page = self.route_target().map_or(self.idx, |t| t.0);
        let n = self.maps[page].scene.nodes.get(c.anchor.index)?;
        if n.id != c.id || n.locked {
            return None;
        }
        let pos = c.origin + view * 0.5;
        let tint = self.style_preview().icon_tint(n, pal);
        let title = if n.title.is_empty() {
            crate::tr_owned("Без названия")
        } else {
            n.title.clone()
        };
        let head = div()
            .absolute()
            .top(px(9.))
            .left(px(14.))
            .right(px(9.))
            .h(px(26.))
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .id("read-title")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .child(
                        div()
                            .rounded_full()
                            .size(px(7.))
                            .flex_shrink_0()
                            .bg(rgb(tint)),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .hover(move |d| d.text_color(rgb(tint)))
                    .tooltip(move |_, cx| cx.new(move |_| Hint("Открыть заметку", pal)).into())
                    .on_click(cx.listener(|v, _, w, cx| v.read_title(w, cx))),
            )
            .child(c.button(Button::Close, pal, cx));
        let panel = div()
            .id("map-reading")
            .absolute()
            .occlude()
            .left(px(pos.x))
            .top(px(pos.y))
            .w(px(c.size.x))
            .h(px(c.size.y))
            .border_1()
            .border_color(rgb(pal.line))
            .rounded(px(11.))
            .bg(rgb(pal.panel))
            .text_size(px(13.))
            .text_color(rgb(pal.text))
            .shadow_md()
            .cursor_default()
            .opacity(c.opacity)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(cx.listener(|v, e, w, cx| {
                v.read_motion(e, w, cx);
                cx.stop_propagation();
            }))
            .on_scroll(cx.listener(|v, e, w, cx| {
                v.scroll(e, w, cx);
                cx.stop_propagation();
            }))
            .on_pinch(cx.listener(Self::map_pinch))
            .child(head)
            .when_some(c.extras.status, |panel, status| {
                panel.child(
                    div()
                        .absolute()
                        .top(px(HEADER_H - 4.))
                        .left(px(14.))
                        .right(px(14.))
                        .h(px(19.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(12.))
                        .when(c.size.x > 206., |row| {
                            row.child(
                                div()
                                    .text_color(rgb(pal.muted))
                                    .child(crate::tr("Статус задачи")),
                            )
                        })
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(crate::idea_panel::tint(status, pal)))
                                .child(crate::tr(crate::idea_panel::label(status))),
                        ),
                )
            })
            .when_some(self.agent_task_ratio(&c.id), |panel, ratio| {
                let top = HEADER_H - 4.
                    + if c.extras.status.is_some() {
                        STATUS_H
                    } else {
                        0.
                    };
                let percent = map_metrics_ui::paint::percent(ratio);
                panel.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .left(px(14.))
                        .right(px(14.))
                        .h(px(19.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(12.))
                        .when(c.size.x > 206., |d| {
                            d.child(
                                div()
                                    .text_color(rgb(pal.muted))
                                    .child(crate::tr("Прогресс")),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .h(px(4.))
                                .rounded_full()
                                .bg(rgb(pal.line))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .w(relative(percent as f32 / 100.))
                                        .bg(rgb(pal.outline[2])),
                                ),
                        )
                        .child(
                            div()
                                .text_color(rgb(pal.outline[2]))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{percent}%")),
                        ),
                )
            })
            .children(
                self.note_metric(&c.id)
                    .and_then(|values| c.series(values, pal)),
            )
            .when(c.content.height > 0., |panel| panel.child(c.body(pal, cx)))
            .when(c.items.len() > 1, |panel| {
                let foot = div()
                    .absolute()
                    .bottom(px(1.))
                    .left(px(11.))
                    .right(px(11.))
                    .border_t_1()
                    .border_color(rgb(pal.line))
                    .flex()
                    .items_center()
                    .h(px(FOOTER_H - 2.))
                    .child(c.button(Button::Previous, pal, cx))
                    .child(
                        div()
                            .w(px(51.))
                            .text_center()
                            .text_size(px(11.))
                            .text_color(rgb(pal.muted))
                            .child(format!("{} / {}", c.index + 1, c.items.len())),
                    )
                    .child(c.button(Button::Next, pal, cx))
                    .child(div().flex_1())
                    .when(c.pinned, |d| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .mr_1()
                                .text_color(rgb(pal.muted))
                                .child(crate::tr("Закреплено")),
                        )
                    })
                    .child(c.button(Button::Pin, pal, cx));
                panel.child(foot)
            });
        Some(panel.into_any_element())
    }
}
