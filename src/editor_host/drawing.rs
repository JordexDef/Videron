//! Open old Obsidian scenes in the ordinary inline canvas. The text note owns
//! the drawing and its history. Lossy imports remain read-only previews.
use super::*;
use crate::tile_preview::Cover;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

pub(super) enum Load {
    Existing(usize),
    New(Value),
    Preview(Value),
}

pub(super) enum View {
    Opening {
        revision: u64,
        epoch: u64,
        ready: Rc<Cell<Option<Load>>>,
    },
    Canvas,
    Source,
    Preview(Preview),
}

impl View {
    pub(super) fn overlay(&self) -> bool {
        matches!(self, Self::Opening { .. } | Self::Preview(_))
    }
}

pub(super) struct Preview {
    picture: Entity<Option<Cover>>,
    busy: Rc<Cell<bool>>,
    revision: u64,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    zoom: f32,
    pan: Pos,
    drag: Option<Pos>,
}

impl Preview {
    fn new(record: serde_json::Value, ed: &Entity<Editor>, cx: &mut Context<MapView>) -> Self {
        let busy = Rc::new(Cell::new(false));
        Self {
            picture: tile_preview::load_large(record, &busy, cx),
            busy,
            revision: ed.read(cx).doc.revision(),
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
    pub(crate) fn toggle_drawing_source(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editors.current.clone() else {
            return;
        };
        if matches!(self.editors.drawing, Some(View::Source)) {
            self.begin_drawing(cx);
            if self.editors.drawing.is_some() {
                self.focus.focus(w, cx);
            }
        } else {
            // Complete the current editing session before exposing its parent.
            // Reopening will use the saved board, never the older code block.
            ed.update(cx, |e, cx| e.back_to_note(w, cx));
            self.editors.drawing = Some(View::Source);
        }
        cx.notify();
    }

    fn drawing_note(&self, editor: &Editor) -> Option<&Value> {
        if editor.private {
            self.io
                .private
                .as_ref()
                .filter(|n| n.id() == editor.id)
                .and_then(|n| n.editor_note())
        } else {
            self.io
                .store
                .as_ref()
                .and_then(|s| s.editor_note(&editor.id))
        }
    }

    // A rejected gesture was never added to the Store. Restore just that
    // drawing from the last accepted version before the user can navigate,
    // preserving the source blocks and any earlier successful edits.
    pub(super) fn reject_drawing(&mut self, ed: &Entity<Editor>, cx: &mut Context<Self>) {
        if self.editors.current.as_ref() != Some(ed)
            || !matches!(self.editors.drawing, Some(View::Canvas))
            || self.preview_id() != Some(ed.read(cx).id.as_str())
            || self.shielded()
        {
            return;
        }
        let Some(saved) = self
            .drawing_note(ed.read(cx))
            .and_then(|n| n["body"].as_array())
        else {
            return;
        };
        ed.update(cx, |e, cx| e.restore_inline(saved, cx));
        self.begin_drawing(cx);
    }

    pub(super) fn begin_drawing(&mut self, cx: &mut Context<Self>) {
        self.editors.drawing = None;
        let Some(ed) = self.editors.current.as_ref() else {
            return;
        };
        let editor = ed.read(cx);
        if !editor.supports_drawings() || editor.is_quick() || editor.data.is_some() {
            return;
        }
        let note = self.drawing_note(editor);
        let Some(note) = note else { return };
        let revision = editor.doc.revision();
        let ready = Rc::new(Cell::new(None));
        if let Some(row) = tile_preview::saved_scene(note) {
            ready.set(Some(Load::Existing(row)));
        } else if let Some(record) = tile_preview::legacy_scene(note) {
            let weak = Rc::downgrade(&ready);
            let work = cx.background_spawn(async move {
                match tile_preview::editable_scene(&record) {
                    Some(board) => Load::New(board),
                    None => Load::Preview(record),
                }
            });
            cx.spawn(async move |owner, cx| {
                let result = work.await;
                if let Some(target) = weak.upgrade() {
                    target.set(Some(result));
                    let _ = owner.update(cx, |_, cx| cx.notify());
                }
            })
            .detach();
        } else {
            return;
        }
        self.editors.drawing = Some(View::Opening {
            revision,
            epoch: session::epoch(cx),
            ready,
        });
    }

    // Consume a decode exactly once and only while the same editor is live.
    // Leaving the note drops its weak completion even if the tab is cached.
    pub(super) fn sync_drawing(&mut self, blocked: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editors.current.clone() else {
            return;
        };
        match &self.editors.drawing {
            Some(View::Opening {
                revision,
                epoch,
                ready,
            }) => {
                if !session::valid(*epoch, cx)
                    || ed.read(cx).doc.revision() != *revision
                    || self.preview_id() != Some(ed.read(cx).id.as_str())
                    || self.shielded()
                    || ed.read(cx).expanded_board().is_some()
                {
                    self.editors.drawing = None;
                    return;
                }
                if blocked || session::pending(cx) {
                    return;
                }
                let Some(result) = ready.take() else { return };
                // Background decoding can finish while the title has focus.
                let title = ed.read(cx).title.read(cx).focus_handle(cx);
                let editing_title = title.is_focused(w);
                match result {
                    Load::New(board) => ed.update(cx, |e, cx| e.open_imported_scene(board, w, cx)),
                    Load::Existing(row) => ed.update(cx, |e, cx| e.expand_drawing(row, w, cx)),
                    Load::Preview(record) => {
                        self.editors.drawing = Some(View::Preview(Preview::new(record, &ed, cx)));
                        return;
                    }
                }
                if editing_title {
                    title.focus(w, cx);
                }
                self.editors.drawing = ed.read(cx).expanded_board().map(|_| View::Canvas);
            }
            Some(View::Preview(preview)) if !preview.current(&ed, cx) => {
                self.editors.drawing = None
            }
            Some(View::Canvas) if ed.read(cx).expanded_board().is_none() => {
                self.editors.drawing = Some(View::Source)
            }
            _ => {}
        }
    }

    pub(super) fn drawing_key(&mut self, key: &str, cmd: bool, cx: &mut Context<Self>) -> bool {
        let Some(View::Preview(view)) = &mut self.editors.drawing else {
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
        let content = match self.editors.drawing.as_ref()? {
            View::Opening { .. } => None,
            View::Preview(view) => view
                .picture
                .read(cx)
                .as_ref()
                .map(|picture| (view, picture)),
            _ => return None,
        };
        let Some((view, picture)) = content else {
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
                    if let Some(View::Preview(view)) = &mut v.editors.drawing {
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
                if let Some(View::Preview(view)) = &mut v.editors.drawing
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
                if let Some(View::Preview(view)) = &mut v.editors.drawing {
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
                if let Some(View::Preview(view)) = &mut v.editors.drawing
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
        if let Some(View::Preview(view)) = &mut self.editors.drawing
            && view.drag.take().is_some()
        {
            cx.notify();
        }
    }
}
