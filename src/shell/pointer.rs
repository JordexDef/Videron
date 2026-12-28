//! Pointer capture, map gestures and zoom. Keyboard dispatch lives in keyboard.rs.
use super::*;

enum MapMotion {
    Pan(Pos),
    Wheel(f32),
    Pinch(f32),
}

impl MapView {
    pub(crate) fn clear_hover(&mut self, cx: &mut Context<Self>) {
        self.explorer.tree_pointer = None;
        let paired = self.explorer.hover.take();
        if self.label_hits.borrow_mut().hover.take().is_some() || paired.is_some() {
            cx.notify()
        }
    }
    pub(crate) fn down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        pen_input::claim();
        self.pen.using_touch = pen_input::touch();
        // Take over the last displayed frame. A moving target must not
        // accidentally start a note drag or jump back to the route origin.
        let take_over = self.explorer.routes.flying();
        if take_over {
            self.explorer.routes = Default::default();
        } else if self.explorer.routes.playing() {
            return;
        }
        self.explorer.reading.reset();
        if self.tools.take().is_some() {
            cx.notify();
            return;
        }
        if self.drawing.editing() {
            self.end_caption(true, w, cx);
            return;
        }
        self.focus.focus(w, cx);
        let at = self.relative(e.position, w);
        let pan = take_over || self.space || self.hand || e.button == MouseButton::Middle;
        let extend = e.modifiers.shift || e.modifiers.control || e.modifiers.platform;
        if !pan && !(extend && self.explorer.selection.from_map) {
            self.clear_selection();
        }
        self.skipped = 0;
        self.notice = None;
        let label = self.label_hits.borrow().hit(pos(e.position));
        self.clear_hover(cx);
        if !pan && self.route_down(at, label, w, cx) {
            return;
        }
        if self.connect.is_some() && !pan {
            self.connect_at(label.or_else(|| self.scene().hit(at)), w, cx);
            return;
        }
        self.preview = None;
        if self.idx >= FOLDERS
            && !pan
            && ((!extend && self.stage_click(at, e, w, cx))
                || (!extend
                    && e.click_count == 2
                    && self.map_creation(at, pos(e.position), creation::Trigger::Direct, w, cx))
                || self.ink_down(at, e, w, cx)
                || self.board_down(at, extend, label, e.click_count == 2 && !extend))
        {
            if let Some(i) = self.preview {
                self.request_note_open(cx);
                self.start_map_visit(i);
            }
            cx.notify();
            return;
        }
        let folder_pan = !pan && !extend && self.free_folder_map();
        if folder_pan {
            self.scene_mut().select_all(false);
            self.maps[self.idx].selected_ink.clear();
        }
        let pan = pan
            || folder_pan
            || pen_input::touch() && !extend && label.is_none() && self.scene().hit(at).is_none();
        self.preview = if e.click_count == 2 && !pan && !extend {
            label.or_else(|| self.scene().hit(at))
        } else {
            None
        };
        if self.idx >= FOLDERS && !pan {
            self.begin_ink_box(extend);
        }
        self.scene_mut().press_on(at, pan, extend, label);
        cx.notify()
    }
    pub(crate) fn up(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.metrics.open() {
            self.metrics.stop_drag();
            return;
        }
        if self.drawing.active() && !self.drawing.matches_contact() {
            return;
        }
        if e.button == MouseButton::Left && self.drop_tab_copy(e.position, w, cx) {
            return;
        }
        if self.color_edit.is_some() {
            if e.button == MouseButton::Left {
                self.release_color(pos(e.position), w, cx);
            }
            return;
        }
        if let Some(dialog) = &mut self.note_style {
            dialog.pointer(pos(e.position), false, cx);
            return;
        }
        if self.grid_drag.is_some() {
            if e.button == MouseButton::Left {
                self.release_grid_drag(self.relative(e.position, w), w);
                cx.notify();
            }
            return;
        }
        if self.explorer.pane.drag.is_some() {
            if e.button == MouseButton::Left {
                self.release_pane(pos(e.position), w, cx);
            }
            return;
        }
        if self.explorer.press.is_some() {
            self.release_row(e, w, cx);
            return;
        }
        if self.explorer.resizing.take().is_some() {
            cx.notify();
            return;
        }
        let end = self.relative(e.position, w);
        if self.drawing.active() {
            self.ink_up(end, e.modifiers.shift, w);
            cx.notify();
        } else if self.draft.is_some() {
            self.board_up(end, w, cx);
            cx.notify();
        } else if self.scene().active() {
            let mut selection = None;
            if self.idx >= FOLDERS {
                self.scene_mut().drag(end);
                self.update_ink_box();
                selection = self.stop_ink_box();
            }
            self.scene_mut().release(end);
            if let Some(targets) = selection {
                self.finish_map_box(targets);
            } else if self.idx >= FOLDERS {
                board::expand_selection(&mut self.maps[self.idx]);
            }
            cx.notify()
        }
    }
    pub(crate) fn motion(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.pen.using_touch && !pen_input::touch() {
            self.pen.using_touch = false;
            cx.notify();
        }
        if self.quick.showing() || self.explorer.look.open() {
            return;
        }
        if self.metrics.open() {
            if e.pressed_button.is_none() {
                self.metrics.stop_drag();
            }
            return;
        }
        if self.drawing.active() && !self.drawing.matches_contact() {
            return;
        }
        if self.io.blocked()
            || self.archive.open
            || self.tasks.open
            || self.search.open
            || self.stage_popup.is_some()
            || self.assignment.is_some()
        {
            return;
        }
        if self.color_edit.is_some() {
            self.color_motion(e, w, cx);
            return;
        }
        if let Some(dialog) = &mut self.note_style {
            dialog.pointer(
                pos(e.position),
                e.pressed_button == Some(MouseButton::Left),
                cx,
            );
            return;
        }
        if let Some(d) = &mut self.explorer.pane.drag {
            if e.pressed_button == Some(MouseButton::Left) {
                d.update(pos(e.position));
            } else {
                self.cancel_drag();
            }
            cx.notify();
            return;
        }
        if self.explorer.picker.is_some() {
            return;
        }
        if self.explorer.press.is_some() {
            if e.pressed_button != Some(MouseButton::Left) {
                self.cancel_drag();
            } else {
                self.move_row(pos(e.position), w);
                self.follow_tree_drag(pos(e.position), w, cx);
            }
            cx.notify();
            return;
        }
        if self.resize_sidebar(e, w, cx) {
            return;
        }
        if self.editors.current.is_some() {
            self.tab_copy_motion(e, w, cx);
            return;
        }
        if self.explorer.naming.is_some() || self.listing() || self.show_tiles() {
            return;
        }
        let local = self.relative(e.position, w);
        if self.read_motion(e, w, cx) {
            return;
        }
        if self.idx >= FOLDERS && self.move_grid_pointer(local, e, w, cx) {
            return;
        }
        let graph = self.extent(w);
        let in_map = local.x.abs() < graph.x * 0.5 && local.y.abs() < graph.y * 0.5;
        let mut paired_note = None;
        if self.drawing.active() {
            if e.pressed_button.is_none() {
                self.cancel_drag();
            } else {
                self.ink_motion(local, e.modifiers.shift);
            }
            cx.notify();
        } else if self.draft.is_some() {
            if e.pressed_button.is_none() {
                self.cancel_drag();
            } else {
                self.board_drag(local, w);
                self.follow_tree_drag(pos(e.position), w, cx);
            }
            cx.notify();
        } else if self.scene().active() {
            if e.pressed_button.is_none() {
                self.cancel_drag()
            } else {
                self.scene_mut().drag(local);
                self.update_ink_box();
            }
            cx.notify()
        } else if self.drawing.choosing()
            && (self.labels
                || (self.idx >= FOLDERS && self.explorer.tree)
                || self.connect.is_some()
                || self.metrics.has_charts()
                || self.metrics.has_tasks()
                || self.quick.has_notes())
            && !self.hand
            && !self.space
            && !self.scene().settling()
        {
            let at = pos(e.position);
            let mut hits = self.label_hits.borrow_mut();
            let next = if in_map {
                hits.hit(at).or_else(|| self.scene().hit(local))
            } else {
                None
            };
            paired_note = next;
            if hits.hover != next && !self.quick_bridge(hits.hover, local, graph) {
                hits.hover = next;
                cx.notify();
            }
        }
        self.pair_motion(e, local, in_map, paired_note, w, cx);
    }
    pub(crate) fn scroll(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        let line = if self.free_folder_map() { 16. } else { 24. };
        let d = pos(e.delta.pixel_delta(px(line)));
        if e.touch_phase == TouchPhase::Cancelled || !d.x.is_finite() || !d.y.is_finite() {
            return;
        }
        // GPUI already applies the system scroll direction and UI scaling.
        // Momentum samples are part of the same two-axis pan.
        let motion = if e.modifiers.shift {
            MapMotion::Pan(p(if d.x != 0. { d.x } else { d.y }, 0.))
        } else if e.delta.precise() && !e.modifiers.control && !e.modifiers.platform {
            MapMotion::Pan(d)
        } else {
            MapMotion::Wheel(d.y)
        };
        self.move_map(self.relative(e.position, w), motion, cx);
    }

    pub(crate) fn map_pinch(&mut self, e: &PinchEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some(scale) = pen_input::pinch_scale(e)
            && scale != 1.
            && session::user_activity(cx)
        {
            self.move_map(self.relative(e.position, w), MapMotion::Pinch(scale), cx);
        }
    }

    fn move_map(&mut self, at: Pos, motion: MapMotion, cx: &mut Context<Self>) {
        if self.grid_drag.is_some()
            || self.explorer.pane.drag.is_some()
            || self.explorer.press.is_some()
            || self.explorer.resizing.is_some()
            || self.drawing.active()
            || self.drawing.editing()
            || self.explorer.routes.playing()
        {
            return;
        }
        let folder = self.free_folder_map();
        // Only the classic wheel path can maintain a grab point during a drag.
        // A trackpad gesture must never cancel a drag like a second screen touch.
        if self.draft.is_some()
            || self.scene().active() && (folder || !matches!(motion, MapMotion::Wheel(_)))
        {
            return;
        }
        let before = self.scene().camera;
        let hover = self.grid_hover;
        let range = if folder { 0.08..=4. } else { 0.04..=5. };
        match motion {
            MapMotion::Pan(d) => {
                if d == Pos::default() {
                    return;
                }
                self.scene_mut().camera.pinch(Pos::default(), d, 1., range);
            }
            MapMotion::Wheel(0.) => return,
            MapMotion::Wheel(dy) if folder => {
                let factor = (dy.clamp(-300., 300.) * 0.002).exp();
                self.scene_mut().camera.pinch(at, at, factor, range);
            }
            MapMotion::Wheel(dy) => self.scene_mut().wheel(at, p(0., -dy), false),
            MapMotion::Pinch(scale) => self.scene_mut().camera.pinch(at, at, scale, range),
        }
        self.transition.interrupt(cx);
        self.clear_hover(cx);
        self.grid_hover = self.grid_hit(at);
        if matches!(motion, MapMotion::Pan(_)) {
            self.explorer.reading.reset();
            cx.notify();
            return;
        }
        self.record_zoom(before, true);
        self.explorer.reading.zoom(Some(at));
        // A wheel event at the zoom limit may still move a drag or arm a card.
        if self.scene().camera != before
            || self.grid_hover != hover
            || self.scene().active()
            || self.read_on_zoom && before.zoom > 1.
        {
            cx.notify()
        }
    }
}
