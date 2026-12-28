//! Read-only view for legacy Obsidian imports. Project only the drawing,
//! leaving the original editor, history, and stored Markdown blocks untouched.
use super::*;
use crate::tile_preview::Cover;
use std::cell::Cell;
use std::rc::Rc;

pub(super) struct View {
    picture: Entity<Option<Cover>>,
    busy: Rc<Cell<bool>>,
    revision: u64,
    pub(super) source: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    zoom: f32,
    pan: Pos,
    drag: Option<Pos>,
}

impl View {
    pub(super) fn new(
        record: serde_json::Value,
        ed: &Entity<Editor>,
        cx: &mut Context<MapView>,
    ) -> Self {
        let busy = Rc::new(Cell::new(false));
        Self {
            picture: tile_preview::load_large(record, &busy, cx),
            busy,
            revision: ed.read(cx).doc.revision(),
            source: false,
            bounds: Default::default(),
            zoom: 1.,
            pan: Pos::default(),
            drag: None,
        }
    }

    pub(super) fn current(&self, ed: &Entity<Editor>, cx: &App) -> bool {
        ed.read(cx).doc.revision() == self.revision
            && (self.busy.get() || matches!(self.picture.read(cx), Some(Cover::Scene(..))))
    }

    fn move_by(&mut self, change: Pos) {
        let size = self.bounds.get().size;
        let range = p(f32::from(size.width), f32::from(size.height)) * ((self.zoom - 1.) / 2.);
        let at = self.pan + change;
        self.pan = p(at.x.clamp(-range.x, range.x), at.y.clamp(-range.y, range.y));
    }

    fn scale(&mut self, by: f32, anchor: Pos) {
        let next = (self.zoom * by).clamp(1., 32.);
        let ratio = next / self.zoom;
        self.zoom = next;
        self.move_by((self.pan - anchor) * (ratio - 1.));
    }
}

impl MapView {
    #[cfg(feature = "screenshots")]
    pub(crate) fn legacy_drawing_visible(&self, cx: &App) -> bool {
        self.editors.drawing.as_ref().is_some_and(|view| {
            let size = view.bounds.get().size;
            !view.source
                && size.width > px(0.)
                && size.height > px(0.)
                && matches!(view.picture.read(cx), Some(Cover::Scene(..)))
        })
    }

    pub(crate) fn toggle_drawing_source(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), Some(ed)) = (&mut self.editors.drawing, &self.editors.current) else {
            return;
        };
        view.source = !view.source;
        view.drag = None;
        if view.source {
            ed.update(cx, |editor, cx| editor.resume(w, cx));
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn drawing_key(&mut self, key: &str, cmd: bool, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.editors.drawing.as_mut().filter(|v| !v.source) else {
            return false;
        };
        match key {
            "+" | "=" => view.scale(1.25, Pos::default()),
            "-" => view.scale(0.8, Pos::default()),
            "0" => view.scale(0., Pos::default()),
            "left" if !cmd => view.move_by(p(48., 0.)),
            "right" if !cmd => view.move_by(p(-48., 0.)),
            "up" if !cmd => view.move_by(p(0., 48.)),
            "down" if !cmd => view.move_by(p(0., -48.)),
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(crate) fn drawing_surface(
        &self,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = self.editors.drawing.as_ref().filter(|v| !v.source)?;
        let Some(picture) = view.picture.read(cx) else {
            return Some(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(pal.muted))
                    .child(crate::tr("Загрузка…"))
                    .into_any_element(),
            );
        };
        let bounds = view.bounds.clone();
        let zoom = view.zoom;
        let scene = picture.render_at(pal, zoom, view.pan);
        let button = |action: &'static str, label: &'static str, text: SharedString| {
            crate::session_panel::control(action, pal, false)
                .role(accesskit::Role::Button)
                .aria_label(crate::tr(label))
                .child(text)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.drawing_key(action, false, cx);
                }))
        };
        let tools = div()
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .py_2()
            .child(button("-", "Уменьшить", "−".into()))
            .child(button(
                "0",
                "Вписать рисунок в область",
                format!("{:.0}%", zoom * 100.).into(),
            ))
            .child(button("+", "Увеличить", "+".into()));
        let body = div()
            .id("legacy-scene")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .cursor(if view.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| ())
                    .absolute()
                    .size_full(),
            )
            .child(scene)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, e: &MouseDownEvent, w, cx| {
                    if let Some(view) = &mut v.editors.drawing {
                        v.focus.focus(w, cx);
                        if e.click_count == 2 {
                            view.scale(
                                if view.zoom > 1. { 0. } else { 2. },
                                pos(e.position - view.bounds.get().center()),
                            );
                        } else {
                            view.drag = Some(pos(e.position));
                        }
                        cx.notify();
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _, cx| {
                if let Some(view) = &mut v.editors.drawing
                    && let Some(start) = view.drag
                {
                    if e.pressed_button == Some(MouseButton::Left) {
                        let at = pos(e.position);
                        view.move_by(at - start);
                        view.drag = Some(at);
                    } else {
                        view.drag = None;
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| v.end_drawing_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| v.end_drawing_drag(cx)),
            )
            .on_scroll(cx.listener(|v, e: &ScrollEvent, _, cx| {
                if let Some(view) = &mut v.editors.drawing {
                    let delta = pos(e.delta.pixel_delta(px(24.)));
                    if e.delta.precise() && !e.modifiers.control && !e.modifiers.platform {
                        view.move_by(delta);
                    } else {
                        view.scale(
                            (delta.y.clamp(-480., 480.) * 0.00165).exp(),
                            pos(e.position - view.bounds.get().center()),
                        );
                    }
                    cx.notify();
                }
                cx.stop_propagation();
            }))
            .on_pinch(cx.listener(|v, e: &PinchEvent, _, cx| {
                if let Some(view) = &mut v.editors.drawing
                    && let Some(scale) = crate::pen_input::pinch_scale(e)
                {
                    view.scale(scale, pos(e.position - view.bounds.get().center()));
                    cx.notify();
                }
                cx.stop_propagation();
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .bg(rgb(pal.bg))
                .child(body)
                .child(tools)
                .into_any_element(),
        )
    }

    fn end_drawing_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.editors.drawing
            && view.drag.take().is_some()
        {
            cx.notify();
        }
    }
}
