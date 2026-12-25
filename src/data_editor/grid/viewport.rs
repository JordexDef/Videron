use super::super::toolbar::{button, watch};
use super::*;
use crate::library_tools::Hint;

const H: f64 = 30.;
const HEAD: f64 = 36.;
const TRACK: f64 = 12.;
struct Axis {
    range: std::ops::Range<usize>,
    extent: f64,
    max: f64,
    offset: f64,
    thumb: f64,
    span: f64,
}
impl Axis {
    fn new(total: usize, step: f64, extent: f64, offset: f64) -> Self {
        let extent = extent.max(1.);
        let length = total as f64 * step;
        let max = (length - extent).max(0.);
        let scroll = offset.clamp(0., max);
        let span = (extent * extent / length.max(1.)).max(26.).min(extent);
        let thumb = if max > 0. {
            scroll / max * (extent - span)
        } else {
            0.
        };
        let range = (scroll / step).floor() as usize
            ..(((scroll + extent) / step).ceil() as usize).min(total);
        Self {
            range,
            extent,
            max,
            offset: scroll,
            thumb,
            span,
        }
    }
    fn reveal(&self, idx: usize, step: f64) -> f64 {
        let at = idx as f64 * step;
        self.offset
            .clamp((at + step - self.extent).min(at), at)
            .clamp(0., self.max)
    }
    fn scroll_to(&self, pt: f64) -> f64 {
        (pt / (self.extent - self.span).max(1.)).clamp(0., 1.) * self.max
    }
}
struct Layout {
    x: Axis,
    y: Axis,
    gutter: f64,
    width: f64,
}
impl Grid {
    fn layout(&self) -> Layout {
        let cols = self.index.as_ref().map_or(0, |t| t.cols());
        let gutter = if self.count() >= 100_000 { 82. } else { 54. };
        let available = (f64::from(f32::from(self.bounds.size.width)) - gutter - TRACK).max(1.);
        let height = f64::from(f32::from(self.bounds.size.height)) - HEAD - TRACK;
        let width = (available / cols.max(1) as f64).floor().clamp(170., 340.);
        Layout {
            gutter,
            width,
            x: Axis::new(cols, width, available, self.view.left),
            y: Axis::new(self.count(), H, height, self.view.top),
        }
    }
    pub(super) fn page(&self) -> usize {
        (self.layout().y.extent / H).floor().max(1.) as usize
    }
    fn prepare(&mut self) -> Layout {
        let g = self.layout();
        let first = self.first();
        if self.reveal {
            self.view.left = g.x.reveal(self.view.col, g.width);
            if !self.header_focus {
                self.view.top = g.y.reveal(self.view.row.saturating_sub(first), H);
            }
            self.reveal = false;
            return self.layout();
        }
        self.view.left = g.x.offset;
        self.view.top = g.y.offset;
        g
    }
    fn drag(&mut self, pt: Point<Pixels>) {
        let g = self.layout();
        match self.drag {
            Some(Drag::Vertical(d)) => {
                self.view.top =
                    g.y.scroll_to(f64::from(f32::from(pt.y - self.bounds.top()) - d) - HEAD)
            }
            Some(Drag::Horizontal(d)) => {
                self.view.left =
                    g.x.scroll_to(f64::from(f32::from(pt.x - self.bounds.left()) - d) - g.gutter)
            }
            None => {}
        }
    }
}
fn place(x: f64, y: f64, width: f64, height: f64) -> Div {
    div()
        .absolute()
        .left(px(x as f32))
        .top(px(y as f32))
        .w(px(width as f32))
        .h(px(height as f32))
        .overflow_hidden()
}
fn base(p: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .size_full()
        .border_r_1()
        .border_b_1()
        .border_color(rgb(p.line))
}

impl Pane {
    fn add_tracks(&self, mut d: Div, g: &Layout, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        for (vertical, a) in [(true, &g.y), (false, &g.x)] {
            if a.max <= 0. {
                continue;
            }
            let (track, thumb) = if vertical {
                (
                    place(g.gutter + g.x.extent, HEAD, TRACK, a.extent),
                    place(3., a.thumb, 6., a.span),
                )
            } else {
                (
                    place(g.gutter, HEAD + g.y.extent, a.extent, TRACK),
                    place(a.thumb, 3., a.span, 6.),
                )
            };
            let (origin, span) = (a.thumb, a.span);
            d = d.child(
                track
                    .occlude()
                    .bg(rgb(p.panel))
                    .child(thumb.rounded_md().bg(rgb(p.muted)).opacity(0.65))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                            let pt = e.position;
                            let g = v.grid.layout();
                            let at = if vertical {
                                f64::from(f32::from(pt.y - v.grid.bounds.top())) - HEAD
                            } else {
                                f64::from(f32::from(pt.x - v.grid.bounds.left())) - g.gutter
                            };
                            let delta = if (origin..=origin + span).contains(&at) {
                                at - origin
                            } else {
                                span / 2.
                            } as f32;
                            v.grid.drag = Some(if vertical {
                                Drag::Vertical(delta)
                            } else {
                                Drag::Horizontal(delta)
                            });
                            v.grid.drag(pt);
                            cx.notify();
                        }),
                    ),
            );
        }
        d
    }
    fn headings(&self, g: &Layout, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let mut head = place(g.gutter, 0., g.x.extent, HEAD).bg(rgb(p.panel));
        for col in g.x.range.clone() {
            let at = col as f64 * g.width - g.x.offset;
            let chosen = self.grid.view.keys.binary_search(&col).is_ok();
            let sorted = self.grid.view.sort.filter(|&(i, _)| i == col);
            let arrow = match sorted {
                Some((_, true)) => "↓",
                Some(_) => "↑",
                None => "↕",
            };
            let focus = self.grid.header_focus && self.grid.view.col == col;
            let title = self.grid.title(col);
            let check = div()
                .id(("compare-key", col))
                .relative()
                .cursor_pointer()
                .h_full()
                .w(px(32.))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .items_center()
                .child(tools::check(p, chosen))
                .tooltip(move |_, cx| {
                    cx.new(move |_| Hint("Сравнивать по этому столбцу", p))
                        .into()
                })
                .on_click(cx.listener(move |v, _, w, cx| {
                    if v.job.is_some() {
                        return;
                    }
                    v.save_cell(cx);
                    v.focus.focus(w, cx);
                    v.grid.toggle(col);
                    cx.notify();
                }));
            let sort = div()
                .id(("sort-col", col))
                .relative()
                .cursor_pointer()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .gap_1()
                .pr_2()
                .hover(move |d| d.bg(rgb(p.active)))
                .child(div().min_w_0().flex_1().truncate().child(title))
                .child(
                    div()
                        .text_color(rgb(if sorted.is_some() {
                            p.outline[1]
                        } else {
                            p.muted
                        }))
                        .child(arrow),
                )
                .on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
                    if v.job.is_some() {
                        return;
                    }
                    v.focus.focus(w, cx);
                    if e.modifiers().control || e.modifiers().platform {
                        v.grid.toggle(col);
                        v.grid.comparing = true;
                        cx.notify();
                    } else {
                        v.sort_column(col, cx);
                    }
                }));
            head = head.child(
                place(at, 0., g.width, HEAD).child(
                    base(p)
                        .font_weight(FontWeight::MEDIUM)
                        .when(focus, |d| d.border_b_2().border_color(rgb(p.outline[1])))
                        .child(watch(check, format!("grid-key-{col}")))
                        .child(watch(sort, format!("grid-sort-{col}"))),
                ),
            );
        }
        head
    }
    fn body_rows(&self, t: &Index, g: &Layout, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let mut data = place(g.gutter, HEAD, g.x.extent, g.y.extent);
        let mut gutter = place(0., HEAD, g.gutter, g.y.extent).bg(rgb(p.panel));
        let at = &self.grid.view;
        for idx in g.y.range.clone() {
            let row = idx + self.grid.first();
            let y = idx as f64 * H - g.y.offset;
            let active = at.row == row && !self.grid.header_focus;
            gutter = gutter.child(
                place(0., y, g.gutter, H).child(
                    base(p)
                        .justify_end()
                        .pr_3()
                        .text_size(px(12.))
                        .text_color(rgb(if active { p.text } else { p.muted }))
                        .when(active, |d| d.bg(rgb(p.active)))
                        .child((idx + 1).to_string()),
                ),
            );
            for col in g.x.range.clone() {
                let x = col as f64 * g.width - g.x.offset;
                let selected = active && at.col == col;
                let cell = base(p)
                    .relative()
                    .px_2()
                    .cursor_default()
                    .when(selected, |d| {
                        d.border_1()
                            .border_color(rgb(p.outline[1]))
                            .bg(rgb(p.active))
                    })
                    .when(!selected, |d| d.hover(move |d| d.bg(rgb(p.panel))))
                    .child(div().truncate().w_full().child(t.preview(row, col)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                            v.pick_cell(row, col, e.click_count >= 2, w, cx);
                        }),
                    );
                #[cfg(feature = "screenshots")]
                let cell = watch(cell, format!("grid-cell-{row}-{col}"));
                data = data.child(place(x, y, g.width, H).child(cell));
            }
        }
        div().child(gutter).child(data).absolute().inset_0()
    }
    fn field_overlay(&self, g: &Layout, cx: &mut Context<Self>) -> Option<Div> {
        let edit = self.grid.editing.as_ref()?;
        let p = self.palette;
        let view = &self.grid.view;
        let x = g.gutter + view.col as f64 * g.width - g.x.offset;
        let y = HEAD + view.row.saturating_sub(self.grid.first()) as f64 * H - g.y.offset;
        let width = g.width.max(264.).min(g.x.extent);
        let height = 74_f64.min(g.y.extent);
        let x = x.min(g.gutter + g.x.extent - width).max(g.gutter);
        let y = y.min(HEAD + g.y.extent - height).max(HEAD);
        let (w, h, dark) = (
            (width as f32 - 16.).max(1.),
            (height as f32 - 8.).max(1.),
            p.bg == DARK.bg,
        );
        if edit.field.read(cx).needs_area(w, h, dark) {
            edit.field.update(cx, |v, cx| v.set_area(w, h, dark, cx));
        }
        Some(
            place(x, y, width, height)
                .px_2()
                .py_1()
                .occlude()
                .bg(rgb(p.bg))
                .border_1()
                .border_color(rgb(p.outline[1]))
                .rounded_md()
                .shadow_md()
                .child(edit.field.clone())
                .on_mouse_down_out(cx.listener(|v, _, _, cx| v.save_cell(cx))),
        )
    }
    pub(in crate::data_editor) fn table_surface(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let panel = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden();
        let Some(t) = self.grid.index.clone().filter(|t| t.rows() > 0) else {
            let message = if let Some(e) = &self.grid.error {
                parse_message(e)
            } else if self.job.is_some() {
                crate::tr_owned("Чтение таблицы…")
            } else {
                crate::tr_owned("Пока нет данных")
            };
            return panel
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(message)
                .when(self.job.is_none(), |d| {
                    d.child(
                        button("grid-fix", p, true)
                            .child(crate::tr(if self.grid.error.is_some() {
                                "Исправить в тексте"
                            } else {
                                "Ввести данные"
                            }))
                            .on_click(cx.listener(|v, _, w, cx| v.to_text(true, w, cx))),
                    )
                })
                .into_any_element();
        };
        let measure = cx.entity();
        let g = self.grid.prepare();
        let mut d = panel
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, _, cx| {
                        measure.update(cx, |v, cx| {
                            if v.grid.bounds != bounds {
                                v.grid.bounds = bounds;
                                v.grid.reveal = true;
                                cx.notify();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _, cx| {
                if v.grid.drag.is_some() && e.pressed_button == Some(MouseButton::Left) {
                    v.grid.drag(e.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, _, _, _| v.grid.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, _| v.grid.drag = None),
            )
            .on_scroll(cx.listener(|v, e: &ScrollEvent, w, cx| {
                if v.grid.editing.is_some() {
                    v.save_cell(cx);
                    v.focus.focus(w, cx);
                }
                let delta = e.delta.pixel_delta(px(H as f32));
                let (x, y) = (f64::from(f32::from(delta.x)), f64::from(f32::from(delta.y)));
                if e.modifiers.shift && x == 0. {
                    v.grid.view.left -= y;
                } else {
                    v.grid.view.top -= y;
                    v.grid.view.left -= x;
                }
                v.grid.reveal = false;
                cx.stop_propagation();
                cx.notify();
            }))
            .child(self.body_rows(&t, &g, cx))
            .child(
                place(0., 0., g.gutter, HEAD)
                    .bg(rgb(p.panel))
                    .child(base(p).text_color(rgb(p.muted)).justify_center().child("#")),
            )
            .child(self.headings(&g, cx));
        if self.grid.count() == 0 {
            d = d.child(
                place(0., HEAD, g.gutter + g.x.extent, g.y.extent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(crate::tr("Есть только заголовки"))
                    .child(
                        button("grid-more", p, true)
                            .child(crate::tr("Ввести данные"))
                            .on_click(cx.listener(|v, _, w, cx| v.to_text(false, w, cx))),
                    ),
            );
        }
        self.add_tracks(d, &g, cx)
            .children(self.field_overlay(&g, cx))
            .into_any_element()
    }
}
