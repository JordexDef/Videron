use super::*;
pub(super) fn controls(board: &Value, sel: &[usize], z: f32) -> Option<([Pos; 4], Pos)> {
    let c = if let [i] = sel {
        cm::corners(board["elements"].get(*i)?)
    } else {
        let (a, b) = cm::bounds(board, sel)?;
        [a, p(b.x, a.y), b, p(a.x, b.y)]
    };
    let top = (c[0] + c[1]) * 0.5;
    let d = c[0] - c[3];
    let knob = top + d * (25. / z / d.norm2().sqrt().max(0.001));
    Some((c, knob))
}
fn union(mut a: Vec<usize>, b: Vec<usize>) -> Vec<usize> {
    a.extend(b);
    a.sort_unstable();
    a.dedup();
    a
}
// Only accepted points get pressure samples. Pointer-up contributes its
// final position but not the zero pressure reported when a pen lifts.
fn extend_pen(
    points: &mut Vec<Pos>,
    pressures: &mut Pressures,
    at: Pos,
    z: f32,
    pressure: Option<f32>,
) {
    if points.len() < 16384 && videron_map::stroke::accept(points, at, z) {
        points.push(at);
        pressures.push(pressure);
    }
}
fn store_pressure(el: &mut Value, pressures: &Pressures) {
    if el["type"] == "pen"
        && let Some(values) = pressures.values()
        && el["points"]
            .as_array()
            .is_some_and(|p| p.len() == values.len())
    {
        el["pressures"] = json!(values);
    }
}
impl Gesture {
    fn start(at: Pos, kind: Motion, original: Vec<usize>, mods: Modifiers) -> Self {
        Self {
            from: at,
            at,
            kind,
            contact: crate::pen_input::contact(),
            plain_press: !(mods.alt || mods.control || mods.platform || mods.shift),
            shifted: mods.shift,
            moved: false,
            original,
            duplicate: mods.alt,
            guides: [None; 2],
        }
    }

    pub(super) fn apply(&self, b: &mut Value, sel: &[usize]) {
        match self.kind {
            Motion::Move => {
                cm::translate(b, sel, self.at - self.from);
            }
            Motion::Resize(c) => {
                cm::resize(b, sel, c, self.at, self.shifted);
            }
            Motion::Rotate(center) => {
                let angle = |v: Pos| (v.y - center.y).atan2(v.x - center.x).to_degrees();
                let mut d = angle(self.at) - angle(self.from);
                if self.shifted {
                    let start = match sel {
                        [i] => num(&b["elements"][*i]["angle"]) % 360.,
                        _ => 0.,
                    };
                    d = ((start + d) / 15.).round() * 15. - start;
                }
                cm::rotate(b, sel, d);
            }
            Motion::Knot(index, k, ins) => {
                cm::move_point(b, index, k, self.at, ins);
            }
            _ => {}
        }
    }
}
impl Editor {
    fn table_growth_hit(&self, at: Pos) -> Option<(usize, crate::editor_widgets::SheetGrowth)> {
        let s = self.state();
        let [index] = s.selection.as_slice() else {
            return None;
        };
        if s.tool != Tool::Select || s.editing.is_some() || s.space || s.chain.is_some() {
            return None;
        }
        let el = items(self.scene()).get(*index)?;
        if el["type"] != "table" {
            return None;
        }
        self.growth_at(*index, cm::local_point(el, at), s.camera.zoom)
            .map(|h| (*index, h))
    }
    fn board_handle(&self, at: Pos) -> Option<Motion> {
        let s = self.state();
        let sel = &s.selection;
        if sel.is_empty() || cm::locked(self.scene(), sel) {
            return None;
        }
        let near = |p: Pos| (at - p).norm2() * s.camera.zoom.powi(2) <= 64.;
        let (corners, knob) = controls(self.scene(), sel, s.camera.zoom)?;
        if let [i] = sel.as_slice() {
            let e = self.object(*i);
            if matches!(e["type"].as_str(), Some("line" | "arrow")) {
                if let Some(k) = cm::points(e).into_iter().position(near) {
                    return Some(Motion::Knot(*i, k, false));
                }
                if let Some(k) = cm::midpoints(e).into_iter().position(near) {
                    return Some(Motion::Knot(*i, k + 1, true));
                }
                return None;
            }
        }
        if let Some(c) = corners.into_iter().position(near) {
            return Some(Motion::Resize(c));
        }
        if near(knob) && cm::can_rotate(self.scene(), sel) {
            return Some(Motion::Rotate((corners[0] + corners[2]) * 0.5));
        }
        None
    }
    // A second finger can turn any first touch into a camera gesture.
    // Wait for release before performing an otherwise immediate mutation.
    fn board_tap(&mut self, action: Tap, at: Pos, w: &mut Window, cx: &mut Context<Self>) {
        if crate::pen_input::contact() {
            let s = self.state_mut();
            s.drag = Some(Gesture::start(
                at,
                Motion::Tap(action),
                s.selection.clone(),
                Modifiers::default(),
            ));
        } else {
            self.commit_tap(action, at, w, cx);
        }
    }
    fn commit_tap(&mut self, action: Tap, at: Pos, w: &mut Window, cx: &mut Context<Self>) {
        match action {
            Tap::Task => self.start_task(at, w, cx),
            Tap::Toggle(i, row, cancel) => self.toggle_board_task(i, row, cancel, cx),
            Tap::Table => {
                let mut table = self.new_canvas_table();
                table["x"] = at.x.into();
                table["y"] = at.y.into();
                if let Some(i) = self.append_object(table, cx) {
                    self.edit_canvas_cell(i, p(48., 71.), w, cx);
                }
            }
            Tap::Text => {
                if let Some(i) = self.append_object(self.styled("text", &[at]), cx) {
                    self.edit_object(i, w, cx);
                }
            }
            Tap::RemoveKnot(i, k) => {
                let mut b = self.scene().clone();
                if cm::remove_point(&mut b, i, k) {
                    self.commit_board(b, self.state().selection.clone(), None, cx);
                }
            }
        }
    }
    pub(super) fn board_down(
        &mut self,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if !crate::session::user_activity(cx) {
            return;
        }
        self.state_mut().chart_hover = None;
        crate::pen_input::claim();
        self.close_canvas_find(false, w, cx);
        if e.button == MouseButton::Left
            && std::mem::take(&mut self.state_mut().opening_click)
            && e.click_count > 1
            && self.state().editing.is_some()
        {
            return;
        }
        let at = self.world(e.position);
        let s = self.state();
        let tool = if s.space || e.button == MouseButton::Middle {
            Tool::Hand
        } else {
            s.tool
        };
        if tool == Tool::Select
            && e.button == MouseButton::Left
            && let Some((index, handle)) = self.table_growth_hit(at)
        {
            let original = s.selection.clone();
            self.finish_edit(w, cx);
            let s = self.state_mut();
            s.files = false;
            s.styles = false;
            s.task = None;
            s.drag = Some(Gesture::start(
                at,
                Motion::Grow(index, handle),
                original,
                Modifiers::default(),
            ));
            cx.notify();
            return;
        }
        let modify = e.modifiers.shift || e.modifiers.control || e.modifiers.platform;
        let hit = cm::hit_at_zoom(self.scene(), at, 5. / s.camera.zoom, s.camera.zoom);
        let handle = if self.is_workbook() {
            None
        } else {
            self.board_handle(at)
        };
        let is_right = e.button == MouseButton::Right;
        // Checkboxes are laid out in the text frame before painting its rotation.
        // Test in that frame, limited to the topmost object under the cursor.
        let checkbox = hit.filter(|_| !s.checks.is_empty()).and_then(|i| {
            let el = self.object(i);
            let cursor = pt(self.screen(xy(el) + cm::local_point(el, at)));
            s.checks
                .iter()
                .rev()
                .find(|(bounds, index, _, _)| *index == i && bounds.contains(&cursor))
                .copied()
        });
        let selected = self.state().selection.clone();
        let original = selected.clone();
        let before = self.active_canvas_sheet();
        let individual = e.modifiers.control || e.modifiers.platform;
        let bind = s.chain.is_some()
            && !individual
            && !is_right
            && cm::can_bind(self.scene(), at, 10. / s.camera.zoom);
        if let Some((_, pts)) = &mut self.state_mut().chain {
            if is_right || e.click_count >= 2 {
                self.finish_chain(cx);
            } else if pts.len() < 4096 && pts.last().is_none_or(|last| (*last - at).norm2() > 1.) {
                pts.push(at);
                self.state_mut().free_end = individual;
                if bind {
                    self.finish_chain(cx);
                } else {
                    cx.notify();
                }
            }
            return;
        }
        if tool == Tool::Select
            && !modify
            && !self.is_workbook()
            && hit.is_none()
            && handle.is_none()
            && e.click_count >= 2
            && !is_right
        {
            self.finish_edit(w, cx);
            self.board_tap(Tap::Text, at, w, cx);
            return;
        }
        self.state_mut().styles = false;
        self.state_mut().files = false;
        self.state_mut().editing = None;
        self.state_mut().task = None;
        cx.notify();
        if is_right {
            if let Some(i) = hit {
                if !selected.contains(&i) {
                    self.state_mut().selection = cm::group_members(self.scene(), i);
                }
                if self.object(i)["type"] == "table" && self.object(i)["locked"] != true {
                    self.menu_canvas_cell(i, cm::local_point(self.object(i), at), w, cx);
                    return;
                }
            }
            self.finish_edit(w, cx);
            self.state_mut().styles = !self.is_workbook();
            return;
        }
        let mut motion = None;
        if tool == Tool::Select
            && !e.modifiers.alt
            && handle.is_none()
            && let Some(i) = hit
            && before.is_some()
            && self.begin_canvas_reference(i, cm::local_point(self.object(i), at), cx)
        {
            motion = Some(Motion::Cells(i));
        }
        if motion.is_none()
            && tool == Tool::Select
            && (!modify || before.is_some() && before == hit)
            && handle.is_none()
        {
            if let Some((_, i, row, cancel)) = checkbox
                && self.object(i)["locked"] != true
            {
                self.finish_edit(w, cx);
                self.board_tap(Tap::Toggle(i, row, cancel), at, w, cx);
                return;
            }
            if let Some(i) = hit
                && self.object(i)["locked"] != true
                && !e.modifiers.alt
                && (e.click_count >= 2
                    || selected.len() <= 1 && cm::group_members(self.scene(), i).len() <= 1)
            {
                let el = self.object(i);
                if el["type"] == "table" {
                    let local = cm::local_point(el, at);
                    let header = if el["showName"] == false { 4. } else { 33. };
                    if self.is_workbook() || e.click_count >= 2 || local.y > header {
                        self.state_mut().selection = vec![i];
                        if e.click_count >= 2
                            || before != Some(i)
                            || !self.begin_canvas_fill(i, local, self.state().camera.zoom)
                        {
                            self.edit_canvas_cell(i, local, w, cx);
                        }
                        motion = Some(Motion::Cells(i));
                    }
                } else if e.click_count >= 2 && el.get("folderPath").is_none() {
                    self.finish_edit(w, cx);
                    self.state_mut().selection = vec![i];
                    self.edit_object(i, w, cx);
                    return;
                }
            }
        }
        if motion.is_none() {
            self.finish_edit(w, cx);
        }
        let kind = if let Some(action) = motion {
            action
        } else if self.is_workbook() {
            Motion::Pan
        } else {
            match tool {
                Tool::Hand => Motion::Pan,
                Tool::Erase => Motion::Erase(
                    hit.into_iter()
                        .filter(|&i| self.object(i)["locked"] != true)
                        .collect(),
                ),
                Tool::Task => {
                    self.board_tap(Tap::Task, at, w, cx);
                    return;
                }
                Tool::Table => {
                    self.board_tap(Tap::Table, at, w, cx);
                    return;
                }
                Tool::Draw(k) => {
                    let pressures = if k == "pen" {
                        Pressures::start(crate::pen_input::pressure())
                    } else {
                        Pressures::default()
                    };
                    Motion::Draw(k, vec![at], pressures)
                }
                Tool::Select => {
                    if let Some(action) = handle {
                        if e.modifiers.alt
                            && let Motion::Knot(i, k, false) = action
                        {
                            self.board_tap(Tap::RemoveKnot(i, k), at, w, cx);
                            return;
                        }
                        action
                    } else if let Some(i) = hit {
                        let group = if individual {
                            vec![i]
                        } else {
                            cm::group_members(self.scene(), i)
                        };
                        let sel = if e.modifiers.shift && selected.contains(&i) {
                            selected
                                .into_iter()
                                .filter(|i| !group.contains(i))
                                .collect()
                        } else if e.modifiers.shift {
                            union(selected, group)
                        } else if !individual && selected.contains(&i) {
                            selected
                        } else {
                            group
                        };
                        let movable = sel.contains(&i) && !cm::locked(self.scene(), &sel);
                        self.state_mut().selection = sel;
                        if !movable {
                            return;
                        }
                        Motion::Move
                    } else {
                        let keep = if modify { selected } else { vec![] };
                        self.state_mut().selection = keep.clone();
                        Motion::Marquee(keep)
                    }
                }
            }
        };
        self.state_mut().drag = Some(Gesture::start(at, kind, original, e.modifiers));
    }
    pub(super) fn track_board(
        &mut self,
        cursor: Point<Pixels>,
        mods: Modifiers,
        pressure: Option<f32>,
        cx: &mut Context<Self>,
    ) {
        let shift = mods.shift;
        let mut at = self.world(cursor);
        let z = self.state().camera.zoom;
        let previous = self.state().cursor;
        self.state_mut().cursor = Some(at);
        let Some(mut g) = self.state_mut().drag.take() else {
            if self.inspect_chart(at, z)
                || self.state().chain.is_some()
                || self.table_growth_hit(at).is_some()
                || previous.is_some_and(|p| self.table_growth_hit(p).is_some())
            {
                cx.notify();
            }
            return;
        };
        let threshold = if matches!(g.kind, Motion::Draw("pen", ..)) {
            0.36
        } else {
            9.
        };
        if (at - g.from).norm2() * z * z >= threshold {
            g.moved = true;
        }
        if g.moved {
            match &mut g.kind {
                Motion::Pan => {
                    let old = self.state().camera.center;
                    self.state_mut().camera.center = old + g.from - at;
                }
                Motion::Marquee(keep) => {
                    self.state_mut().selection =
                        union(keep.clone(), cm::marquee(self.scene(), g.from, at))
                }
                Motion::Erase(indices) => {
                    if let Some(i) = cm::hit_at_zoom(self.scene(), at, 6. / z, z)
                        && !indices.contains(&i)
                        && self.object(i)["locked"] != true
                    {
                        indices.push(i);
                    }
                }
                Motion::Draw(kind, points, pressures) => {
                    let d = at - g.from;
                    if shift && matches!(*kind, "line" | "arrow") {
                        let a = (d.y.atan2(d.x) / std::f32::consts::FRAC_PI_4).round()
                            * std::f32::consts::FRAC_PI_4;
                        at = g.from + p(a.cos(), a.sin()) * d.norm2().sqrt();
                    } else if shift && *kind != "pen" {
                        at = g.from + p(d.x.signum(), d.y.signum()) * d.x.abs().max(d.y.abs());
                    }
                    if *kind == "pen" {
                        extend_pen(points, pressures, at, z, pressure);
                    } else {
                        points.truncate(1);
                        points.push(at);
                    }
                }
                Motion::Grow(i, h) => {
                    let el = self.object(*i);
                    h.track(cm::local_point(el, at) - cm::local_point(el, g.from));
                }
                Motion::Cells(i) => self.drag_canvas_cell(cm::local_point(self.object(*i), at), cx),
                Motion::Move => {
                    g.guides = [None; 2];
                    if shift {
                        let d = at - g.from;
                        if d.x.abs() > d.y.abs() {
                            at.y = g.from.y;
                        } else {
                            at.x = g.from.x;
                        }
                    } else if !mods.control && !mods.platform {
                        let (delta, guides) =
                            align(self.scene(), &self.state().selection, at - g.from, z);
                        at = g.from + delta;
                        g.guides = guides;
                    }
                }
                _ => {}
            }
            g.at = at;
            g.shifted = shift;
            cx.notify();
        }
        self.state_mut().drag = Some(g);
    }
    pub(super) fn board_move(
        &mut self,
        e: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(g) = self.state().drag.as_ref() {
            if g.contact != crate::pen_input::contact() {
                return;
            }
            cx.stop_propagation();
        }
        self.track_board(e.position, e.modifiers, crate::pen_input::pressure(), cx);
        if self.state().drag.is_some() {
            self.follow_sheet_pointer(w, cx);
        }
    }
    pub(super) fn board_up(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .state()
            .drag
            .as_ref()
            .is_none_or(|g| g.contact != crate::pen_input::contact())
        {
            return;
        }
        self.track_board(e.position, e.modifiers, None, cx);
        let Some(g) = self.state_mut().drag.take() else {
            return;
        };
        cx.stop_propagation();
        cx.notify();
        match g.kind {
            Motion::Grow(i, h) => self.commit_growth(i, h, w, cx),
            Motion::Cells(_) => self.end_canvas_cell(e.modifiers, w, cx),
            Motion::Pan | Motion::Marquee(_) => {}
            Motion::Tap(action) => self.commit_tap(action, g.from, w, cx),
            Motion::Draw(k, points, pressures) => {
                self.state_mut().free_end = e.modifiers.control || e.modifiers.platform;
                if !g.moved && matches!(k, "line" | "arrow") {
                    self.state_mut().chain = Some((k, points));
                    return;
                }
                let mut el = self.styled(k, &points);
                store_pressure(&mut el, &pressures);
                if let Some(i) = self.append_object(el, cx)
                    && k == "text"
                {
                    self.edit_object(i, w, cx);
                }
            }
            Motion::Erase(sel) => {
                if !sel.is_empty() {
                    self.state_mut().selection = sel;
                    self.board_action(Command::Delete, w, cx);
                }
            }
            _ if g.moved => {
                let mut b = self.scene().clone();
                let sel = self.state().selection.clone();
                if g.duplicate && matches!(g.kind, Motion::Move) {
                    let data = sel
                        .iter()
                        .map(|&i| self.object(i).clone())
                        .collect::<Vec<_>>();
                    let copies = cm::paste(&mut b, &data, g.at - g.from);
                    self.commit_board(b, copies, None, cx);
                    return;
                }
                g.apply(&mut b, &sel);
                if !e.modifiers.control
                    && !e.modifiers.platform
                    && let [i] = sel.as_slice()
                    && matches!(self.object(*i)["type"].as_str(), Some("line" | "arrow"))
                {
                    cm::snap_ends(&mut b, *i, 10. / self.state().camera.zoom);
                }
                self.commit_board(b, sel, None, cx);
            }
            Motion::Move
                if !e.modifiers.shift
                    && !e.modifiers.control
                    && !e.modifiers.platform
                    && !e.modifiers.alt =>
            {
                if let [i] = self.state().selection.as_slice()
                    && self.object(*i)["type"] == "text"
                {
                    let i = *i;
                    if let Some(target) = crate::editor::folder::target(self.object(i)) {
                        // Motion::Move with g.moved is already committed above.
                        // A modifier released before pointer-up is not a click.
                        if g.plain_press && e.button == MouseButton::Left {
                            self.open_folder(target, cx);
                        }
                        return;
                    }
                    if let Some(caret) = self.frame_caret_at(i, g.from, w) {
                        self.edit_object(i, w, cx);
                        self.state_mut().opening_click = true;
                        if let Some(TextEdit::Body(_, child)) = &self.state().editing {
                            child.update(cx, |v, cx| {
                                v.doc.select(caret, caret);
                                v.reveal = true;
                                cx.notify();
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    pub(crate) fn contact_bounds(&self) -> Option<Bounds<Pixels>> {
        (self.board.as_ref()?.ready
            && self.viewport.size.width > px(0.)
            && self.viewport.size.height > px(0.))
        .then_some(self.viewport)
    }
    fn cancel_board_gesture(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(g) = self.state_mut().drag.take() {
            self.state_mut().selection = g.original;
            if matches!(g.kind, Motion::Cells(_)) {
                self.cancel_canvas_cell_drag(w, cx);
            }
        }
        self.state_mut().cursor = None;
    }
    pub(crate) fn cancel_contact(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .board
            .as_ref()
            .and_then(|s| s.drag.as_ref())
            .is_some_and(|g| g.contact)
        {
            self.cancel_board_gesture(w, cx);
            cx.notify();
        }
    }
    pub(crate) fn canvas_multitouch(
        &mut self,
        from: Point<Pixels>,
        to: Point<Pixels>,
        factor: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_canvas() || !crate::session::user_activity(cx) {
            return;
        }
        self.cancel_board_gesture(w, cx);
        let center = self.viewport.center();
        let s = self.state_mut();
        s.chain = None;
        s.camera
            .pinch(pos(from - center), pos(to - center), factor, 0.05..=8.);
        cx.notify();
    }
    pub(super) fn board_pinch(&mut self, e: &PinchEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some(scale) = crate::pen_input::pinch_scale(e) {
            self.canvas_multitouch(e.position, e.position, scale, w, cx);
        }
    }
    pub(super) fn board_scroll(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.state().drag.is_some() || self.state().editing.is_some() {
            return;
        }
        self.state_mut().chart_hover = None;
        let d = pos(e.delta.pixel_delta(px(24.)));
        let at = pos(e.position - self.viewport.center());
        if e.modifiers.shift {
            let z = self.state().camera.zoom;
            self.state_mut().camera.center.x -= if d.x != 0. { d.x } else { d.y } / z;
        } else if e.delta.precise() && !e.modifiers.control && !e.modifiers.platform {
            let camera = &mut self.state_mut().camera;
            camera.center = camera.center - d * (1. / camera.zoom);
        } else {
            self.board_zoom(at, (d.y.clamp(-480., 480.) * 0.00165).exp());
        }
        cx.notify();
    }
}

// Compare left, centre and right (and their vertical equivalents) once per
// pointer event. Applying the offset in world space keeps the snap radius in px.
fn align(board: &Value, sel: &[usize], mut delta: Pos, z: f32) -> (Pos, [Option<f32>; 2]) {
    let mut guides = [None; 2];
    let Some((a, b)) = cm::bounds(board, sel) else {
        return (delta, guides);
    };
    let start = a + delta;
    let end = b + delta;
    let mut best = [4.5 / z; 2];
    let mut correction = [0.; 2];
    let moving = sel
        .iter()
        .copied()
        .collect::<std::collections::HashSet<_>>();
    for (i, e) in items(board).iter().enumerate() {
        if moving.contains(&i) || matches!(e["type"].as_str(), Some("pen" | "arrow" | "line")) {
            continue;
        }
        let Some((a, b)) = cm::bounds(board, &[i]) else {
            continue;
        };
        if a.x > end.x + 600. / z
            || b.x < start.x - 600. / z
            || a.y > end.y + 600. / z
            || b.y < start.y - 600. / z
        {
            continue;
        }
        for (axis, lo, hi, left, right) in
            [(0, a.x, b.x, start.x, end.x), (1, a.y, b.y, start.y, end.y)]
        {
            for target in [lo, (lo + hi) * 0.5, hi] {
                for source in [left, (left + right) * 0.5, right] {
                    let d = target - source;
                    if d.abs() < best[axis] {
                        best[axis] = d.abs();
                        correction[axis] = d;
                        guides[axis] = Some(target);
                    }
                }
            }
        }
    }
    delta = delta + p(correction[0], correction[1]);
    (delta, guides)
}

#[cfg(test)]
mod tests {
    use super::{Gesture, Motion, Pressures, cm, controls, extend_pen, json, p, store_pressure};
    use videron_map::{canvas_exchange, stroke::Profile};

    #[test]
    fn sampled_stylus_keeps_pressure_aligned_through_copy_and_exchange() {
        for zoom in [0.2, 1., 3.] {
            let mut points = vec![p(0., 0.)];
            let mut readings = Pressures::start(Some(0.125));
            for (x, pressure) in [(0.25, Some(1.)), (30., Some(0.75)), (45., None)] {
                extend_pen(&mut points, &mut readings, p(x / zoom, 0.), zoom, pressure);
            }
            assert_eq!(points.len(), 3);
            // The tiny movement was ignored. The last point came from
            // pointer-up and carries the last in-contact pressure.
            let expected = readings.profile();
            assert_eq!(readings.values().unwrap(), [0.125, 0.75, 0.75]);
            let mut e = cm::new_element("pen", &points);
            store_pressure(&mut e, &readings);
            assert_eq!(e["pressures"], json!([0.125, 0.75, 0.75]));
            assert_eq!(Profile::from_element(&e, 3), expected);
            let mut board = json!({"version":2,"elements":[e]});
            assert!(cm::rotate(&mut board, &[0], 23.));
            let copied = cm::copy(&board, &[0]).unwrap();
            let pasted = cm::paste_clipboard(&mut board, &copied, p(0., 0.), p(800., 640.), zoom);
            assert_eq!(pasted, [1]);
            let restored =
                canvas_exchange::import(&canvas_exchange::export(&board).unwrap()).unwrap();
            for index in 0..2 {
                let el = &restored["elements"][index];
                assert_eq!(Profile::from_element(el, cm::points(el).len()), expected);
            }
        }
    }

    #[test]
    fn plain_mouse_keeps_freehand_without_a_device_pressure_channel() {
        let mut points = vec![p(0., 0.)];
        let mut readings = Pressures::start(None);
        extend_pen(&mut points, &mut readings, p(45., 0.), 1., None);
        let mut e = cm::new_element("pen", &points);
        store_pressure(&mut e, &readings);
        assert!(e.get("pressures").is_none());
        assert_eq!(Profile::from_element(&e, 2), Profile::Freehand);
        assert_eq!(readings.profile(), Profile::Freehand);
    }

    #[test]
    fn rotated_controls_keep_their_screen_offset_and_shift_snaps_the_final_angle() {
        let b = json!({"elements":[{"type":"table","x":100,"y":50,"angle":17}]});
        for z in [0.2, 1., 3.] {
            let (c, knob) = controls(&b, &[0], z).unwrap();
            let local = cm::local_point(&b["elements"][0], knob);
            assert!((local.x - 225.).abs() < 0.001);
            assert!((local.y * z + 25.).abs() < 0.001);
            let center = (c[0] + c[2]) * 0.5;
            let drag = Gesture {
                from: knob,
                at: center + p(200., 5.),
                kind: Motion::Rotate(center),
                contact: false,
                plain_press: false,
                shifted: true,
                duplicate: false,
                original: vec![0],
                guides: [None; 2],
                moved: true,
            };
            let mut rotated = b.clone();
            drag.apply(&mut rotated, &[0]);
            assert_eq!(rotated["elements"][0]["angle"].as_f64(), Some(90.));
        }
    }
}
