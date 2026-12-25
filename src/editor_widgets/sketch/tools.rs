use super::*;
use crate::library_tools::{Hint, Icon, icon};

fn labeled(
    button: crate::session_panel::Control,
    label: &'static str,
    p: Palette,
) -> crate::session_panel::Control {
    button
        .role(accesskit::Role::Button)
        .aria_label(crate::tr(label))
        .tooltip(move |_, cx| cx.new(|_| Hint(label, p)).into())
}

fn target(
    button: crate::session_panel::Control,
    id: &'static str,
    row: usize,
) -> crate::session_panel::Control {
    #[cfg(feature = "screenshots")]
    return crate::library_checks::watch_filter(button, format!("{id}-{row}"));
    #[cfg(not(feature = "screenshots"))]
    {
        let _ = (id, row);
        button
    }
}

impl Editor {
    pub(super) fn sketch_tools(
        &self,
        row: usize,
        pal: Palette,
        width: f32,
        enabled: bool,
        swatches: [u32; 5],
        cx: &mut Context<Self>,
    ) -> Div {
        let mut bar = div()
            .flex()
            .h(px(frame::CHROME - 2.))
            .items_center()
            .p(px(3.))
            .gap_1()
            .text_size(px(12.))
            .bg(rgb(pal.panel))
            .text_color(rgb(pal.muted));
        let pen = &self.widgets.pen;
        let active = pen.active == Some(row);
        let full = width >= 800.;
        if enabled {
            for (i, (tool, label, glyph)) in [
                (Tool::Select, "Выделить", ""),
                (Tool::Pen, "Перо", ""),
                (Tool::Rect, "Прямоугольник", "□"),
                (Tool::Ellipse, "Овал", "○"),
                (Tool::Arrow, "Стрелка", "↗"),
                (Tool::Erase, "Ластик", "◇"),
            ]
            .into_iter()
            .enumerate()
            {
                if width < 270. && i >= 2 || width < 165. && i > 0 {
                    continue;
                }
                let on = active && pen.tool == tool && !pen.grip;
                let color = if on { pal.highlight } else { pal.muted };
                let button = labeled(
                    control(("editor-draw-tool", row * 6 + i), pal, on).h(px(26.)),
                    label,
                    pal,
                )
                .when(full, |d| d.child(crate::tr(label)))
                .when(!full, |d| {
                    let d = d.w(px(25.)).px_0();
                    match tool {
                        Tool::Select => d.child(icon(Icon::Select, color)),
                        Tool::Pen => d.child(icon(Icon::Pen, color)),
                        _ => d.text_size(px(16.)).child(glyph),
                    }
                })
                .on_click(cx.listener(move |v, _, w, cx| v.activate_sketch(row, tool, w, cx)));
                bar = bar.child(button);
            }
            if width >= 415. {
                for (i, color) in swatches.into_iter().enumerate() {
                    bar = bar.child(
                        control(
                            ("editor-draw-color", row * 5 + i),
                            pal,
                            active && pen.swatch == i,
                        )
                        .w(px(23.))
                        .h(px(23.))
                        .px_0()
                        .child(div().size(px(13.)).rounded_full().bg(rgb(color)))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            let tool = match v.widgets.pen.tool {
                                Tool::Select | Tool::Erase => Tool::Pen,
                                other => other,
                            };
                            v.activate_sketch(row, tool, w, cx);
                            v.widgets.pen.swatch = i;
                        })),
                    );
                }
            }
        }
        let expand = labeled(
            control(("editor-draw-expand", row), pal, false)
                .h(px(26.))
                .gap_1()
                .text_color(rgb(pal.text))
                .child(icon(Icon::Fit, pal.muted))
                .when(width >= 540., |d| d.child(crate::tr("Развернуть")))
                .when(width < 540., |d| d.w(px(25.)).px_0())
                .on_click(cx.listener(move |v, _, w, cx| {
                    cx.stop_propagation();
                    v.widgets.pen.leave();
                    v.expand_drawing(row, w, cx);
                })),
            "Развернуть",
            pal,
        );
        #[cfg(feature = "screenshots")]
        let expand = {
            let hits = self.widgets.pen.expand.clone();
            expand.relative().child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, _, _| {
                        hits.borrow_mut().insert(row, bounds.center());
                    },
                )
                .absolute()
                .inset_0(),
            )
        };
        let remove = labeled(
            control(("editor-draw-remove", row), pal, false)
                .relative()
                .size(px(26.))
                .px_0()
                .child(icon(Icon::Trash, pal.muted))
                .on_click(cx.listener(move |v, _, w, cx| v.remove_sketch(row, w, cx))),
            "Убрать рисунок из заметки",
            pal,
        );
        bar.child(div().flex_1())
            .when(
                pen.lens.is_some_and(|lens| lens.row == row) && width >= 165.,
                |bar| {
                    bar.child(labeled(
                        control(("editor-draw-fit", row), pal, false)
                            .size(px(26.))
                            .px_0()
                            .child("↺")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.widgets.pen.lens = None;
                                cx.notify();
                            })),
                        "Вписать рисунок в область",
                        pal,
                    ))
                },
            )
            .child(expand)
            .child(target(remove, "sketch-remove", row))
    }

    pub(super) fn sketch_grip(
        &self,
        row: usize,
        pal: Palette,
        size: Pos,
        cx: &mut Context<Self>,
    ) -> crate::session_panel::Control {
        let focused = self.widgets.pen.active == Some(row) && self.widgets.pen.grip;
        let handle = control(("editor-draw-size", row), pal, focused)
            .absolute()
            .bottom_0()
            .right_0()
            .size(px(23.))
            .px_0()
            .rounded_sm()
            .bg(rgb(if focused { pal.active } else { pal.panel }))
            .cursor(CursorStyle::ResizeUpLeftDownRight)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let mut lines = PathBuilder::stroke(px(1.45));
                        for len in [6., 11.] {
                            let p = bounds.bottom_right() - point(px(5.), px(5.));
                            lines.move_to(p - point(px(len), px(0.)));
                            lines.line_to(p - point(px(0.), px(len)));
                        }
                        if let Ok(path) = lines.build() {
                            w.paint_path(
                                path,
                                rgb(if focused { pal.highlight } else { pal.muted }),
                            );
                        }
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, event: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    v.activate_sketch(row, Tool::Select, w, cx);
                    v.widgets.pen.grip = true;
                    v.widgets.pen.resize = Some(frame::Resize {
                        start: event.position,
                        initial: size,
                        current: size,
                    });
                }),
            );
        target(
            labeled(
                handle,
                "Перетащите угол или используйте стрелки. Shift увеличивает шаг",
                pal,
            ),
            "sketch-handle",
            row,
        )
    }
}
