use super::*;

const COLORS: [(u32, &str); 7] = [
    (0xbabdc3, "Серебро"),
    (0xa9c6ed, "Голубой"),
    (0xb5abde, "Сиреневый"),
    (0xdc9ab5, "Розовый"),
    (0xda998f, "Коралловый"),
    (0xdcbd91, "Песочный"),
    (0x98bbc5, "Ледяной"),
];
const SHAPES: [(Shape, &str); 6] = [
    (Shape::Circle, "Круг"),
    (Shape::Square, "Квадрат"),
    (Shape::Diamond, "Ромб"),
    (Shape::Triangle, "Треугольник"),
    (Shape::Pentagon, "Пятиугольник"),
    (Shape::Hexagon, "Шестиугольник"),
];

fn row() -> Div {
    div()
        .flex()
        .items_center()
        .w_full()
        .flex_shrink_0()
        .gap(px(6.))
}

fn labelled(label: &'static str, pal: Palette) -> Div {
    row().h(px(32.)).child(
        div()
            .w(px(66.))
            .flex_shrink_0()
            .text_color(rgb(pal.muted))
            .child(crate::tr(label)),
    )
}

fn choice(
    id: impl Into<ElementId>,
    pal: Palette,
    active: bool,
    cx: &mut Context<MapView>,
    update: impl Fn(&mut Dialog, &mut Window, &mut Context<MapView>) + 'static,
) -> crate::session_panel::Control {
    control(id, pal, active)
        .border_1()
        .border_color(rgb(if active { pal.highlight } else { pal.line }))
        .px(px(5.))
        .on_click(cx.listener(move |v, _, w, cx| {
            v.focus.focus(w, cx);
            if let Some(d) = &mut v.note_style {
                update(d, w, cx);
                cx.notify();
            }
        }))
}

fn slider(d: &Dialog, radius: f32, pal: Palette, cx: &mut Context<MapView>) -> Div {
    let fraction = ((radius - MIN as f32) / (MAX - MIN) as f32).clamp(0., 1.);
    let track = d.track.clone();
    let ink = if d.style.radius.is_some() {
        pal.highlight
    } else {
        pal.muted
    };
    labelled("Размер", pal)
        .child(
            choice("size-auto", pal, d.style.radius.is_none(), cx, |d, _, _| {
                d.style.radius = None
            })
            .w(px(51.))
            .child(crate::tr("Авто"))
            .tooltip(move |_, cx| cx.new(move |_| Hint("По объёму содержимого", pal)).into()),
        )
        .child(
            div()
                .id("size-diameter")
                .relative()
                .flex_1()
                .mx(px(7.))
                .h(px(28.))
                .cursor(CursorStyle::ResizeLeftRight)
                .child(
                    canvas(|_, _, _| (), move |b, _, _, _| track.set(b))
                        .absolute()
                        .inset_0(),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(12.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgb(pal.line)),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .w(relative(fraction))
                        .top(px(12.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgb(ink)),
                )
                .child(
                    div()
                        .absolute()
                        .left(relative(fraction))
                        .ml(px(-6.))
                        .top(px(8.))
                        .size(px(12.))
                        .rounded_full()
                        .bg(rgb(ink)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, e: &MouseDownEvent, w, cx| {
                        v.focus.focus(w, cx);
                        if let Some(d) = v.note_style.as_mut() {
                            d.dragging = true;
                            d.pointer(pos(e.position), true, cx);
                        }
                        cx.stop_propagation();
                    }),
                ),
        )
        .child(
            div()
                .w(px(54.))
                .text_right()
                .text_color(rgb(pal.text))
                .child(format!("{} px", (radius * 2.).round() as u32)),
        )
}

fn colors(d: &Dialog, inherited: u32, pal: Palette, cx: &mut Context<MapView>) -> Div {
    let value = d.style.color;
    let custom = value.is_some_and(|c| !COLORS.iter().any(|(rgb, _)| *rgb == c));
    let code = value.unwrap_or(inherited);
    labelled("Цвет", pal)
        .child(
            choice("tint-auto", pal, value.is_none(), cx, |d, _, _| {
                d.style.color = None
            })
            .w(px(51.))
            .child(crate::tr("Авто"))
            .tooltip(move |_, cx| cx.new(move |_| Hint("Цвет папки или сетки", pal)).into()),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_between()
                .children(COLORS.into_iter().enumerate().map(|(i, (c, label))| {
                    choice(
                        ("note-color", i),
                        pal,
                        value == Some(c),
                        cx,
                        move |d, _, _| d.style.color = Some(c),
                    )
                    .rounded_full()
                    .size(px(26.))
                    .px_0()
                    .when(value != Some(c), |d| d.border_color(transparent_black()))
                    .child(div().rounded_full().size(px(18.)).bg(rgb(c)))
                    .tooltip(move |_, cx| cx.new(move |_| Hint(label, pal)).into())
                }))
                .child(
                    control("tint-custom", pal, custom)
                        .size(px(26.))
                        .px_0()
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(if custom { pal.highlight } else { pal.line }))
                        .when(custom, |b| {
                            b.child(div().rounded_full().size(px(18.)).bg(rgb(code)))
                        })
                        .when(!custom, |b| b.text_size(px(16.)).child("+"))
                        .tooltip(move |_, cx| {
                            cx.new(move |_| Hint("Свой цвет или HEX-код", pal)).into()
                        })
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.open_sampler(code, true, w, cx)),
                        ),
                ),
        )
}

fn icon_grid(
    d: &Dialog,
    width: f32,
    height: f32,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> AnyElement {
    if d.results.is_empty() {
        return row()
            .h(px(height))
            .justify_center()
            .text_color(rgb(pal.muted))
            .child(crate::tr("Значки не найдены"))
            .into_any_element();
    }
    let entity = cx.entity();
    let rows = d.results.len().div_ceil(COLS);
    let list = uniform_list("note-icon-options", rows, move |range, _, cx| {
        let v = entity.read(cx);
        let Some(d) = &v.note_style else {
            return Vec::new();
        };
        let selected = d.selected();
        range
            .map(|line| {
                let mut cells = div()
                    .w(px(width))
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .pr(px(6.));
                for col in 0..COLS {
                    let i = line * COLS + col;
                    let Some(&symbol) = d.results.get(i) else {
                        cells = cells.child(div().flex_1());
                        continue;
                    };
                    let active = Some(symbol.id) == selected;
                    let target = entity.clone();
                    let button = control(("style-sticker", i), pal, active)
                        .flex_1()
                        .h(px(31.))
                        .px_0()
                        .border_1()
                        .border_color(rgb(if active || d.cursor == Some(i) {
                            pal.highlight
                        } else {
                            pal.line
                        }))
                        .child(tab_icon::icon(
                            symbol.id,
                            if active { pal.highlight } else { pal.text },
                            17.,
                        ))
                        .tooltip(move |_, cx| cx.new(move |_| Hint(symbol.ru, pal)).into())
                        .on_click(move |_, w, cx| {
                            target.update(cx, |v, cx| {
                                v.focus.focus(w, cx);
                                if let Some(d) = v.note_style.as_mut() {
                                    d.set_icon(Some(symbol.id));
                                    d.cursor = None;
                                    cx.notify();
                                }
                            })
                        });
                    cells = cells.child(button);
                }
                cells
            })
            .collect()
    })
    .track_scroll(&d.scroll)
    .h(px(height))
    .w_full();
    let range = rows as f32 * 36. - height;
    let thumb = (height * height / (range + height)).max(15.);
    let offset = -f32::from(d.scroll.0.borrow().base_handle.offset().y);
    let top = (height - thumb) * (offset / range.max(1.)).clamp(0., 1.);
    div()
        .relative()
        .flex_shrink_0()
        .h(px(height))
        .child(list)
        .when(rows as f32 * 36. > height, |d| {
            d.child(
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.))
                    .rounded_full()
                    .bg(rgb(pal.line))
                    .child(
                        div()
                            .absolute()
                            .top(px(top))
                            .h(px(thumb))
                            .w_full()
                            .rounded_full()
                            .bg(rgb(pal.muted)),
                    ),
            )
        })
        .into_any_element()
}

// Keep the familiar centred position when the marker is already clear.
// Use the largest possible radius, independent of slider input, so the
// panel and pointer targets never chase the changing silhouette.
fn panel_left(window: f32, width: f32, target: Option<(f32, f32)>) -> f32 {
    let middle = ((window - width) * 0.5).max(0.);
    let Some((x, radius)) = target else {
        return middle;
    };
    let gap = radius + 24.;
    let margin = 12_f32.min(middle);
    if x >= window * 0.5 {
        (x - gap - width).clamp(margin, middle)
    } else {
        (x + gap).clamp(middle, (window - width - margin).max(middle))
    }
}

#[cfg(test)]
mod tests {
    use super::panel_left;

    #[test]
    fn leave_the_target_clear_when_possible_and_stay_inside_narrow_windows() {
        let w = 452.;
        assert_eq!(panel_left(1400., w, None), 474.);
        assert_eq!(panel_left(1400., w, Some((120., 80.))), 474.);
        for x in [640., 700., 760.] {
            let left = panel_left(1400., w, Some((x, 98.)));
            assert!(left >= 12. && left + w <= 1388.);
            assert!(left >= x + 122. || left + w <= x - 122.);
        }
        assert_eq!(panel_left(560., w, Some((250., 90.))), 96.);
        assert_eq!(panel_left(560., w, Some((320., 90.))), 12.);
    }
}

impl MapView {
    pub(crate) fn style_panel_layout(&self, w: &Window) -> (f32, f32) {
        let window = viewport(w).x;
        let width = (window - 24.).clamp(366., 452.);
        let target = self.note_style.as_ref().and_then(|d| {
            if self.idx != FOLDERS + d.page
                || self.listing()
                || self.show_tiles()
                || self.preview.is_some()
                || !d.current(self)
            {
                return None;
            }
            let scene = self.scene();
            let node = &scene.nodes[d.index];
            let at = scene.camera.screen(node.pos);
            let half = self.extent(w) * 0.5;
            let radius =
                scene.clamp_radius(node, node.auto_radius.max(MAX as f32)) * scene.camera.zoom;
            (at.x.abs() <= half.x + radius && at.y.abs() <= half.y + radius)
                .then(|| (self.center(w).x + at.x, radius))
        });
        (panel_left(window, width, target), width)
    }

    pub(crate) fn style_panel(
        &mut self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.note_style.as_ref().is_none_or(|d| !d.current(self)) {
            self.note_style = None;
            self.color_edit = None;
            return div().into_any_element();
        }
        let (left, width) = self.style_panel_layout(w);
        let height = f32::from(w.viewport_size().height);
        let grid_h = (height - 478.).clamp(74., 146.);
        let d = self.note_style.as_mut().unwrap();
        let query = d.field.read(cx).value();
        if query != d.query {
            if d.query.is_empty() {
                d.pack = "";
            }
            d.query = query;
            d.refill();
        }
        d.field.update(cx, |field, cx| {
            field.resize(width - 274., pal.bg == DARK.bg, cx)
        });
        let scene = &self.maps[FOLDERS + d.page].scene;
        let node = &scene.nodes[d.index];
        let pinned = node.pinned || scene.seated(node);
        let locked = node.locked;
        let label = crate::protected_title::label("style-mask", locked, pal.text, || {
            if node.title.is_empty() {
                crate::tr_owned("Без названия")
            } else {
                node.title.clone()
            }
        });
        let radius = node.styled_radius(d.style);
        let mut sample = d.sample(self.color_edit.as_ref());
        sample.color = sample.color.or(node.inherited_tint);
        let preview = row()
            .h(px(84.))
            .border_1()
            .border_color(rgb(pal.line))
            .rounded_md()
            .bg(rgb(pal.bg))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| {
                        draw::preview(
                            w,
                            cx,
                            pos(b.center()),
                            15. + (radius - MIN as f32) * 0.27,
                            sample,
                            locked,
                            pinned,
                            pal,
                        )
                    },
                )
                .w(px(90.))
                .h_full()
                .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pr_2()
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .when(locked, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(pal.muted))
                                .child(crate::tr("Оформление видно без пароля")),
                        )
                    })
                    .when(!locked && scene.seated(node), |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(pal.muted))
                                .child(crate::tr("В сетке размер ограничен ячейкой")),
                        )
                    }),
            );
        let shapes = labelled("Форма", pal).children(SHAPES.into_iter().enumerate().map(
            |(i, (shape, name))| {
                let active = shape == d.style.shape;
                choice(("style-shape", i), pal, active, cx, move |d, _, _| {
                    d.style.shape = shape
                })
                .flex_1()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, w, _| {
                            draw::symbol(
                                w,
                                pos(b.center()),
                                9.,
                                shape,
                                if active { pal.active } else { pal.panel },
                                if active { pal.highlight } else { pal.text },
                                1.4,
                            );
                        },
                    )
                    .size(px(21.)),
                )
                .tooltip(move |_, cx| cx.new(move |_| Hint(name, pal)).into())
            },
        ));
        let badge_row = labelled("Метки", pal).children(
            [
                (BadgeSize::Small, "Мелкие"),
                (BadgeSize::Normal, "Обычные"),
                (BadgeSize::Large, "Крупные"),
                (BadgeSize::Hidden, "Скрыть"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (mode, name))| {
                choice(
                    ("badge-size", i),
                    pal,
                    d.style.badge_size == mode,
                    cx,
                    move |d, _, _| d.style.badge_size = mode,
                )
                .text_size(px(12.))
                .flex_1()
                .child(crate::tr(name))
            }),
        );
        let slots = row()
            .children(
                [
                    (Slot::Left, "Слева"),
                    (Slot::Center, "В центре"),
                    (Slot::Right, "Справа"),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (slot, name))| {
                    choice(
                        ("icon-slot", i),
                        pal,
                        d.slot == slot,
                        cx,
                        move |d, w, cx| d.choose_slot(slot, w, cx),
                    )
                    .text_size(px(12.))
                    .flex_1()
                    .child(crate::tr(name))
                }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .rounded_md()
                    .bg(rgb(pal.bg))
                    .border_1()
                    .border_color(rgb(if d.field.read(cx).focus_handle(cx).is_focused(w) {
                        pal.highlight
                    } else {
                        pal.line
                    }))
                    .px_1()
                    .child(d.field.clone()),
            );
        let packs = row()
            .children(
                [("", "Все"), ("lucide", "Lucide"), ("phosphor", "Phosphor")]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (pack, name))| {
                        choice(("icon-pack", i), pal, d.pack == pack, cx, move |d, _, _| {
                            d.pack = pack;
                            d.refill()
                        })
                        .text_size(px(12.))
                        .h(px(26.))
                        .child(crate::tr(name))
                    }),
            )
            .child(div().flex_1())
            .child(
                choice(
                    "clear-sticker",
                    pal,
                    d.selected().is_none(),
                    cx,
                    |d, _, _| d.set_icon(None),
                )
                .h(px(26.))
                .text_size(px(12.))
                .child(crate::tr(if d.slot == Slot::Center {
                    "Без значка"
                } else {
                    "Авто"
                })),
            );
        let header = row()
            .h(px(30.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::tr("Внешний вид заметки")),
            )
            .child(
                control("style-close", pal, false)
                    .text_size(px(20.))
                    .text_color(rgb(pal.muted))
                    .child("×")
                    .on_click(cx.listener(|v, _, w, cx| v.close_style(false, w, cx))),
            );
        let footer = row()
            .pt_2()
            .border_t_1()
            .border_color(rgb(pal.line))
            .child(
                choice("style-reset", pal, false, cx, |d, w, cx| {
                    d.style = Appearance::default();
                    d.choose_slot(Slot::Center, w, cx);
                })
                .px_2()
                .text_color(rgb(pal.muted))
                .child(crate::tr("Сбросить вид")),
            )
            .child(div().flex_1())
            .child(
                control("style-cancel", pal, false)
                    .child(crate::tr("Отмена"))
                    .on_click(cx.listener(|v, _, w, cx| v.close_style(false, w, cx))),
            )
            .child(
                div()
                    .id("style-apply")
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(pal.text))
                    .text_color(rgb(pal.bg))
                    .hover(move |d| d.bg(rgb(pal.highlight)))
                    .px_4()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::tr("Готово"))
                    .on_click(cx.listener(|v, _, w, cx| v.close_style(true, w, cx))),
            );
        let body = div()
            .id("style-options")
            .flex()
            .flex_col()
            .gap_2()
            .min_h_0()
            .overflow_y_scroll()
            .child(preview)
            .child(shapes)
            .child(slider(d, radius, pal, cx))
            .child(colors(d, node.inherited_tint.unwrap_or(0xb3b3b3), pal, cx))
            .child(badge_row)
            .child(div().h(px(1.)).bg(rgb(pal.line)).my(px(3.)).flex_shrink_0())
            .child(slots)
            .child(packs)
            .child(icon_grid(d, width - 36., grid_h, pal, cx));
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(width))
            .max_h(px((height - 18.).max(230.)))
            .p(px(17.))
            .border_1()
            .border_color(rgb(pal.line))
            .rounded_xl()
            .bg(rgb(pal.panel))
            .text_color(rgb(pal.text))
            .text_size(px(13.))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(body)
            .child(footer);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(if pal.bg == LIGHT.bg {
                0x0c172d1a
            } else {
                0x00000033
            }))
            .flex()
            .items_center()
            .pl(px(left))
            // The modal occludes the root's mouse-move handler. Keep
            // sampling even if the pointer leaves the track while held.
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _, cx| {
                if let Some(dialog) = &mut v.note_style {
                    dialog.pointer(
                        pos(e.position),
                        e.pressed_button == Some(MouseButton::Left),
                        cx,
                    );
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.close_style(false, w, cx)),
            )
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(panel)
            .into_any_element()
    }
}
