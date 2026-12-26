//! Explicit password preview for access prompts. IME, clipboard and undo
//! continue to see the masked draft, even while the preview is visible.
use super::*;

pub(crate) fn eye(color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let p = |x, y| bounds.origin + point(px(x), px(y));
            let mut line = PathBuilder::stroke(px(1.2));
            line.move_to(p(1., 8.));
            line.curve_to(p(15., 8.), p(8., -2.));
            line.curve_to(p(1., 8.), p(8., 18.));
            line.close();
            if let Ok(path) = line.build() {
                w.paint_path(path, rgb(color));
            }
            w.paint_quad(quad(
                Bounds::new(p(6., 6.), size(px(4.), px(4.))),
                px(2.),
                rgb(color),
                px(0.),
                rgba(0),
                BorderStyle::Solid,
            ));
        },
    )
    .size(px(16.))
}

impl CaptionInput {
    pub(super) fn dismiss_peek(&mut self, cx: &mut Context<Self>) {
        if self.peek.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn toggle_peek(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.peek.is_some() {
            self.dismiss_peek(cx);
            return;
        }
        if !self.allow_peek
            || self.draft.text.is_empty()
            || self.marked.is_some()
            || !Self::peek_allowed(w, cx)
        {
            return;
        }
        self.focus.focus(w, cx);
        self.selecting = false;
        let blur = cx.on_blur(&self.focus, w, |f, _, cx| f.dismiss_peek(cx));
        let active = cx.observe_window_activation(w, |f, w, cx| {
            if !w.is_window_active() {
                f.dismiss_peek(cx);
            }
        });
        self.peek = Some((blur, active));
        cx.notify();
    }

    pub(super) fn peek_allowed(w: &Window, cx: &App) -> bool {
        (w.is_window_active() || crate::session::smoke(cx)) && !crate::session::pending(cx)
    }

    pub(super) fn peek_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = self.peek.is_some();
        let p = if self.dark { DARK } else { LIGHT };
        let label = if visible {
            "Скрыть пароль"
        } else {
            "Показать пароль"
        };
        div()
            .id(("password-peek", cx.entity_id()))
            .absolute()
            .right_0()
            .top_0()
            .size(px(27.))
            .rounded_md()
            .role(accesskit::Role::Button)
            .aria_label(crate::tr(label))
            .aria_toggled(visible.into())
            .flex()
            .justify_center()
            .items_center()
            .cursor_pointer()
            .when(visible, |d| d.bg(rgb(p.active)))
            .hover(move |d| d.bg(rgb(p.hover())))
            .child(eye(if visible { p.highlight } else { p.muted }))
            .when(visible, |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, _| {
                            let mut b = PathBuilder::stroke(px(1.3));
                            b.move_to(bounds.origin + point(px(1.), px(1.)));
                            b.line_to(bounds.origin + point(px(15.), px(15.)));
                            if let Ok(path) = b.build() {
                                w.paint_path(path, rgb(p.highlight));
                            }
                        },
                    )
                    .absolute()
                    .size(px(16.)),
                )
            })
            .on_mouse_down(MouseButton::Left, |_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|f, _, w, cx| {
                cx.stop_propagation();
                f.toggle_peek(w, cx);
            }))
    }

    pub(super) fn paint_peek(
        &self,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.peek.is_none() || !self.focus.is_focused(w) || !Self::peek_allowed(w, cx) {
            return false;
        }
        let Some(value) = self.secret() else {
            return false;
        };
        let pal = if self.dark { DARK } else { LIGHT };
        let caret = self.draft.head / "•".len();
        let start = caret.saturating_sub(128);
        let mut width = px(0.);
        let mut head = px(0.);
        let glyphs: Vec<_> = value
            .graphemes(true)
            .skip(start)
            .take(256)
            .enumerate()
            .map(|(i, g)| {
                let run = TextRun {
                    len: g.len(),
                    font: font(crate::FONT),
                    color: rgb(pal.text).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = w
                    .text_system()
                    .shape_line(g.to_owned().into(), px(15.), &[run], None);
                let x = width;
                width += line.width();
                if i + start < caret {
                    head = width;
                }
                (x, line)
            })
            .collect();
        let offset = (head - bounds.size.width + px(3.)).max(px(0.));
        w.with_content_mask(Some(ContentMask { bounds }), |w| {
            for (x, line) in glyphs {
                let _ = line.paint(
                    bounds.origin + point(x - offset, px(0.)),
                    px(LINE),
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                );
            }
        });
        true
    }

    pub(crate) fn peeking(&self) -> bool {
        self.peek.is_some()
    }
}
