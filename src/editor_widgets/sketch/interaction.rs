//! Drafts belong to the pointer gesture. There is only one document write on
//! release. Mouse-up may be over another row or outside the editor viewport.
use super::*;

impl Editor {
    pub(super) fn activate_sketch(
        &mut self,
        row: usize,
        tool: Tool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(w, cx);
        let at = crate::editor_doc::Pos { row, byte: 0 };
        self.doc.select(at, at);
        let pen = &mut self.widgets.pen;
        pen.leave();
        pen.revision = self.doc.revision();
        pen.tool = tool;
        pen.active = Some(row);
        cx.notify();
    }
    pub(in crate::editor_widgets) fn begin_sketch(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.activate_sketch(row, Tool::Pen, w, cx);
    }

    pub(crate) fn sketch_active(&self) -> bool {
        self.widgets.pen.active.is_some()
    }

    pub(crate) fn sketch_pending(&self) -> bool {
        let pen = &self.widgets.pen;
        pen.stroke.is_some() || pen.movement.is_some() || pen.resize.is_some()
    }

    pub(super) fn sketch_down(
        &mut self,
        row: usize,
        viewport: Viewport,
        base: Point<Pixels>,
        swatches: [u32; 5],
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if !session::user_activity(cx) {
            return;
        }
        let tool = if self.widgets.pen.active == Some(row) {
            self.widgets.pen.tool
        } else {
            Tool::Select
        };
        self.activate_sketch(row, tool, w, cx);
        let at = viewport.world(event.position, base);
        let pen = &mut self.widgets.pen;
        match tool {
            Tool::Erase => self.erase_item(row, at, viewport.scale, cx),
            Tool::Select => {
                let board = &self.doc.body[row]["board"];
                if let Some(i) = cm::hit_at_zoom(board, at, 5. / viewport.scale, viewport.scale) {
                    pen.selected = if event.modifiers.control || event.modifiers.platform {
                        vec![i]
                    } else {
                        cm::group_members(board, i)
                    };
                    if !cm::locked(board, &pen.selected) {
                        pen.movement = Some(frame::Move {
                            start: event.position,
                            scale: viewport.scale,
                            shift: Pos::default(),
                        });
                    }
                }
            }
            _ => {
                pen.stroke = Some(Stroke {
                    row,
                    tool,
                    color: (pen.swatch != 0).then_some(swatches[pen.swatch]),
                    points: vec![at],
                    frame: viewport,
                    base,
                })
            }
        }
    }

    pub(crate) fn sketch_motion(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        if !self.sketch_pending() {
            return false;
        }
        if !e.dragging() {
            self.widgets.pen.cancel();
        } else {
            self.sample_sketch(e.position);
        }
        cx.stop_propagation();
        cx.notify();
        true
    }

    fn sample_sketch(&mut self, to: Point<Pixels>) {
        let limit = self.content_width();
        let pen = &mut self.widgets.pen;
        if let Some(resize) = &mut pen.resize {
            resize.update(to, limit);
        }
        if let Some(moving) = &mut pen.movement {
            moving.update(to);
        }
        if let Some(stroke) = &mut pen.stroke {
            stroke.push(to);
        }
    }

    pub(super) fn commit_sketch(&mut self, row: usize, next: Value, cx: &mut Context<Self>) {
        if self.doc.body[row] == next {
            return;
        }
        self.widgets.sketch_unwritten.set(true);
        self.doc.update(row, next);
        self.widgets.pen.revision = self.doc.revision();
        self.changed(cx);
    }

    fn move_sketch_selection(&mut self, row: usize, delta: Pos, cx: &mut Context<Self>) {
        if delta == Pos::default() {
            return;
        }
        let mut b = self.doc.body[row].clone();
        if cm::translate(&mut b["board"], &self.widgets.pen.selected, delta) {
            self.commit_sketch(row, b, cx);
        }
    }

    pub(crate) fn finish_sketch(
        &mut self,
        point: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.sketch_pending() {
            return false;
        }
        if let Some(at) = point {
            self.sample_sketch(at);
        }
        self.widgets
            .pen
            .sync(self.doc.revision(), self.doc.caret.row);
        let Some(row) = self.widgets.pen.active else {
            return false;
        };
        let revision = self.doc.revision();
        let pen = &mut self.widgets.pen;
        if let Some(drag) = pen.resize.take() {
            if let Some(next) = frame::resized(&self.doc.body[row], drag.initial, drag.current) {
                self.commit_sketch(row, next, cx);
            }
        } else if let Some(drag) = pen.movement.take() {
            self.move_sketch_selection(row, drag.shift, cx);
        } else if let Some(stroke) = pen.stroke.take() {
            self.complete_stroke(stroke, cx);
        }
        cx.notify();
        self.doc.revision() != revision
    }

    pub(super) fn remove_sketch(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.widgets.pen.leave();
        self.focus.focus(w, cx);
        self.widgets.sketch_unwritten.set(true);
        self.doc.remove(row);
        self.changed(cx);
    }

    fn exit_sketch(&mut self, row: usize, cx: &mut Context<Self>) {
        self.widgets.pen.leave();
        let text = |i: &usize| {
            matches!(
                self.doc.body[*i]["type"].as_str(),
                Some("paragraph" | "heading" | "subheading" | "quote" | "code")
            )
        };
        if let Some(i) = (row + 1..self.doc.body.len())
            .find(text)
            .or_else(|| (0..row).rev().find(text))
        {
            let at = crate::editor_doc::Pos { row: i, byte: 0 };
            self.doc.select(at, at);
            self.changed(cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn sketch_key(
        &mut self,
        key: &str,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = event.keystroke.modifiers;
        if m.control
            || m.platform
            || m.alt
            || self.doc.anchor != self.doc.caret
            || self.widgets.editing_field()
            || !self.supports_drawings()
        {
            return false;
        }
        let row = self.doc.caret.row;
        let block = &self.doc.body[row];
        if block["type"] != "drawing"
            || !cm::can_edit_inline(block)
            || block["locked"] == true
            || block["board"]["locked"] == true
            || self
                .widgets
                .media
                .page(row)
                .is_some_and(|p| p.document.clipped)
        {
            return false;
        }
        let active = self.widgets.pen.active == Some(row);
        match key {
            "space" | "enter" if !m.shift => {
                if !event.is_held {
                    if active && !self.widgets.pen.grip || !block["board"]["elements"].is_array() {
                        self.widgets.pen.leave();
                        self.expand_drawing(row, w, cx);
                    } else {
                        self.activate_sketch(row, Tool::Select, w, cx);
                    }
                }
            }
            "tab" if active => {
                self.widgets.pen.grip = !self.widgets.pen.grip;
                self.widgets.pen.selected.clear();
                cx.notify();
            }
            "escape" if active => {
                if self.sketch_pending() {
                    self.widgets.pen.cancel();
                } else if !self.widgets.pen.selected.is_empty() {
                    self.widgets.pen.selected.clear();
                } else {
                    self.exit_sketch(row, cx);
                }
                cx.notify();
            }
            "delete" | "backspace" if !m.shift => {
                if !event.is_held {
                    if self.widgets.pen.selected.is_empty() {
                        self.remove_sketch(row, w, cx);
                    } else {
                        let mut b = block.clone();
                        self.widgets.pen.selected = cm::command(
                            &mut b["board"],
                            &self.widgets.pen.selected,
                            cm::Command::Delete,
                        );
                        self.commit_sketch(row, b, cx);
                    }
                }
            }
            "up" | "down" | "left" | "right"
                if active && (self.widgets.pen.grip || !self.widgets.pen.selected.is_empty()) =>
            {
                let direction = match key {
                    "up" => p(0., -1.),
                    "down" => p(0., 1.),
                    "left" => p(-1., 0.),
                    _ => p(1., 0.),
                };
                if self.widgets.pen.grip {
                    let drawing = self.widgets.media.page(row).and_then(|page| {
                        match page.document.blocks.first() {
                            Some(Block::Drawing(d)) => Some(d.as_ref()),
                            _ => None,
                        }
                    });
                    let limit = self.content_width();
                    let previous = frame::measure(block, drawing, limit, None);
                    let size = frame::constrained(
                        previous + direction * if m.shift { 40. } else { 8. },
                        limit,
                    );
                    if let Some(next) = frame::resized(block, previous, size) {
                        self.commit_sketch(row, next, cx);
                    }
                } else {
                    self.move_sketch_selection(row, direction * if m.shift { 10. } else { 1. }, cx);
                }
            }
            _ => return false,
        }
        true
    }
}
