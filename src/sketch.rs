//! Pointer and text sessions for the ink layer. Nothing reaches the board
//! journal until a stroke, resize, style pick or caption is committed.
use super::*;
use crate::ink_text::CaptionInput;
use std::{collections::HashSet, sync::Arc};
use videron_map::{
    Camera,
    board::Command,
    ink::{Ink, InkColor, InkShape, InkStyle},
    stroke::Pressures,
};

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Tool {
    #[default]
    Select,
    Pen,
    Rect,
    Ellipse,
    Text,
    Erase,
}
#[derive(Clone, Copy)]
pub(super) enum InkAction {
    Open,
    Done,
    Tool(Tool),
    Color(InkColor),
    Palette,
    Weight(f32),
    Glow,
    Delete,
    Caption(bool),
}
struct Caption {
    editor: Entity<CaptionInput>,
    item: Ink,
}
enum Gesture {
    Draw {
        start: Pos,
        points: videron_map::ink::PenStroke,
        pressures: Pressures,
        end: Pos,
    },
    Resize {
        original: Ink,
        item: Ink,
        grip: usize,
        anchor: Pos,
    },
    Erase(u64),
}
#[derive(Default)]
pub(super) struct Drawing {
    pub open: bool,
    tool: Tool,
    style: InkStyle,
    gesture: Option<Gesture>,
    contact: bool,
    caption: Option<Caption>,
    swatch: Option<InkColor>,
    box_base: Option<(HashSet<u64>, bool)>,
    pub box_targets: Option<workspace::BoxTargets>,
}
pub(super) struct InkLayer {
    group: Option<(Pos, Pos)>,
    objects: Vec<Ink>,
    selected: HashSet<u64>,
    handles: Option<u64>,
    camera: Camera,
}
impl InkLayer {
    pub fn paint(&self, bounds: Bounds<Pixels>, pal: Palette, w: &mut Window, cx: &mut App) {
        if !self.objects.is_empty() {
            crate::ink_paint::paint(
                &self.objects,
                &self.selected,
                self.handles,
                self.camera,
                bounds,
                pal,
                w,
                cx,
            );
            if let Some((lo, hi)) = self.group {
                let mid = pos(bounds.center());
                crate::ink_paint::selection_outline(
                    mid + self.camera.screen(lo),
                    mid + self.camera.screen(hi),
                    pal,
                    w,
                );
            }
        }
    }
}
pub(super) fn hit_ink(map: &FolderMap, at: Pos) -> Option<&Ink> {
    let cam = map.scene.camera;
    map.ink
        .iter()
        .rev()
        .find(|i| i.hit(cam.world(at), cam.zoom))
}
impl Drawing {
    pub(super) fn choosing(&self) -> bool {
        self.tool == Tool::Select
    }
    pub(super) fn cursor(&self) -> CursorStyle {
        match self.tool {
            Tool::Select => CursorStyle::Arrow,
            Tool::Text => CursorStyle::IBeam,
            _ => CursorStyle::Crosshair,
        }
    }
    pub fn active(&self) -> bool {
        self.gesture.is_some()
    }
    pub(super) fn matches_contact(&self) -> bool {
        self.contact == crate::pen_input::contact()
    }
    pub fn editing(&self) -> bool {
        self.caption.is_some()
    }
    pub fn close(&mut self) {
        self.tool = Tool::Select;
        self.swatch = None;
        self.open = false;
        self.gesture = None;
        self.box_base = None;
        self.box_targets = None;
    }
    #[cfg(debug_assertions)]
    fn check(&self) {
        debug_assert!(self.open || self.tool == Tool::Select);
    }
    fn pending(&self) -> Option<Ink> {
        match self.gesture.as_ref()? {
            Gesture::Draw {
                start,
                end,
                points,
                pressures,
            } => {
                let mut origin = start.min(*end);
                let size = *end - *start;
                let size = p(size.x.abs().max(0.01), size.y.abs().max(0.01));
                let shape = match self.tool {
                    Tool::Pen => {
                        origin = *start;
                        InkShape::Pen(points.clone().with_profile(pressures.profile()))
                    }
                    Tool::Rect => InkShape::Rect(size),
                    Tool::Ellipse => InkShape::Ellipse(size),
                    _ => return None,
                };
                Some(Ink {
                    id: 0,
                    origin,
                    shape,
                    style: self.style,
                })
            }
            Gesture::Resize { item, .. } => Some(item.clone()),
            Gesture::Erase(_) => None,
        }
    }
    fn motion(&mut self, world: Pos, shift: bool, zoom: f32, pressure: Option<f32>) {
        match &mut self.gesture {
            Some(Gesture::Draw {
                start,
                end,
                points,
                pressures,
            }) => {
                let d = world - *start;
                if self.tool == Tool::Pen {
                    if points
                        .last()
                        .is_none_or(|&q| (d - q).norm2() * zoom * zoom >= 0.9 * 0.9)
                    {
                        points.push(d);
                        pressures.push(pressure);
                    }
                    *end = world;
                } else if shift {
                    let n = d.x.abs().max(d.y.abs());
                    *end = *start + p(n.copysign(d.x), n.copysign(d.y));
                } else {
                    *end = world;
                }
            }
            Some(Gesture::Resize {
                original,
                grip,
                item,
                anchor,
            }) => {
                let delta = world - *anchor;
                if delta.norm2() * zoom * zoom < 4. {
                    *item = original.clone();
                } else {
                    *item = original.resized(*grip, original.handles()[*grip] + delta, shift);
                }
            }
            _ => {}
        }
    }
}
impl MapView {
    fn single_ink(&self) -> Option<&Ink> {
        let m = &self.maps[self.idx];
        if m.selected_ink.len() != 1 || m.scene.count() > 0 {
            return None;
        }
        m.ink.iter().find(|o| m.selected_ink.contains(&o.id))
    }
    pub(super) fn selection_style(&self) -> InkStyle {
        let map = &self.maps[self.idx];
        if self.drawing.tool == Tool::Select {
            if let Some(obj) = map.ink.iter().find(|i| map.selected_ink.contains(&i.id)) {
                return obj.style;
            }
        }
        self.drawing.style
    }
    pub(super) fn ink_layer(&self, idx: usize) -> InkLayer {
        let map = &self.maps[idx];
        if idx != self.idx {
            return InkLayer {
                camera: map.scene.camera,
                objects: map.ink.clone(),
                selected: HashSet::new(),
                handles: None,
                group: None,
            };
        }
        let mut objects = map.ink.clone();
        let mut selected = map.selected_ink.clone();
        let d = &self.drawing;
        if let Some(obj) = d.pending() {
            if obj.id == 0 {
                objects.push(obj);
            } else if let Some(old) = objects.iter_mut().find(|old| old.id == obj.id) {
                *old = obj;
            }
        }
        let preview = match &self.color_edit {
            Some(edit) => edit.preview(self),
            None => d.swatch,
        };
        if let Some(color) = preview.filter(|_| d.tool == Tool::Select) {
            for o in &mut objects {
                if selected.contains(&o.id) {
                    o.style.color = color;
                }
            }
        }
        let handles = if d.tool == Tool::Select && !d.editing() {
            self.single_ink().map(|o| o.id)
        } else {
            None
        };
        if let Some(Gesture::Erase(id)) = d.gesture {
            selected = HashSet::from([id]);
        }
        // One outline for an entire group, rather than a separate box around every stroke.
        let mut group = None;
        if !selected.is_empty() && d.tool == Tool::Select && handles.is_none() {
            if let Some(frame) = map.frames.iter().find(|f| {
                f.ink.len() == selected.len()
                    && f.ink.iter().all(|id| selected.contains(id))
                    && f.members.len() == map.scene.count()
            }) {
                let mut lo = p(f32::INFINITY, f32::INFINITY);
                let mut hi = lo * (-1.);
                for o in objects.iter().filter(|o| selected.contains(&o.id)) {
                    let (a, b) = o.bounds();
                    lo = lo.min(a);
                    hi = hi.max(b);
                }
                if !frame.members.is_empty() {
                    for n in map.scene.nodes.iter().filter(|n| n.selected) {
                        let pad = p(n.r, n.r);
                        lo = lo.min(n.pos - pad);
                        hi = hi.max(n.pos + pad);
                    }
                }
                if lo.x.is_finite() {
                    group = Some((lo, hi));
                    selected.clear();
                }
            }
        }
        InkLayer {
            group,
            objects,
            selected,
            handles,
            camera: map.scene.camera,
        }
    }
    pub(crate) fn map_multitouch(
        &mut self,
        from: Point<Pixels>,
        to: Point<Pixels>,
        factor: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.explorer.reading.reset();
        // Drop any preview from the first finger before it can commit.
        // Keep the already visible camera if a single finger was panning.
        let camera = self.scene().camera;
        self.cancel_drag();
        self.clear_hover(cx);
        self.explorer.hover = None;
        let old = self.relative(from, w);
        let new = self.relative(to, w);
        let scene = self.scene_mut();
        scene.camera = camera;
        scene.camera.pinch(old, new, factor, 0.04..=5.);
        self.record_zoom(camera, from == to);
        cx.notify();
    }
    pub(super) fn cancel_drawing(&mut self) {
        self.drawing.gesture = None;
        self.drawing.swatch = None;
        self.drawing.box_targets = None;
        if let Some((old, _)) = self.drawing.box_base.take() {
            self.maps[self.idx].selected_ink = old;
        }
    }
    pub(super) fn begin_ink_box(&mut self, extend: bool) {
        let map = &mut self.maps[self.idx];
        self.drawing.box_base = Some((map.selected_ink.clone(), extend));
        if !extend {
            map.selected_ink.clear();
        }
    }
    pub(super) fn update_ink_box(&mut self) {
        if let Some((base, extend)) = &self.drawing.box_base {
            let m = &mut self.maps[self.idx];
            if let Some((lo, hi)) = m.scene.marquee() {
                let mut targets = workspace::BoxTargets::new(m, lo, hi, *extend);
                if *extend && self.explorer.selection.from_map {
                    targets.folders.extend(&self.explorer.selection.folders);
                }
                let containers = targets.count > 0;
                self.drawing.box_targets = Some(targets);
                if containers {
                    m.scene.select_all(false);
                    m.selected_ink.clear();
                    return;
                }
                let cam = m.scene.camera;
                let (a, b) = (cam.world(lo), cam.world(hi));
                m.selected_ink = m
                    .ink
                    .iter()
                    .filter(|o| (*extend && base.contains(&o.id)) || o.enclosed(a, b))
                    .map(|o| o.id)
                    .collect();
                board::expand_selection(m);
            } else if self.drawing.box_targets.take().is_some() {
                m.selected_ink.clear();
                if *extend {
                    m.selected_ink.clone_from(base);
                }
            }
        }
    }
    pub(super) fn stop_ink_box(&mut self) -> Option<workspace::BoxTargets> {
        self.drawing.box_base = None;
        self.drawing.box_targets.take()
    }
    fn clear_choice(&mut self) {
        self.scene_mut().select_all(false);
        self.selected_grid = None;
        self.maps[self.idx].selected_ink.clear();
        self.preview = None;
    }
    pub(super) fn handle_ink_action(
        &mut self,
        a: InkAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.idx < FOLDERS {
            return;
        }
        self.finish_board();
        let src = self.idx - FOLDERS;
        match a {
            InkAction::Open => {
                self.hand = false;
                self.preview = None;
                self.selected_grid = None;
                self.drawing.open = true;
                self.drawing.tool = Tool::Select;
                self.drawing.style = self.selection_style();
                if self.maps[self.idx].selected_ink.is_empty() {
                    self.drawing.tool = Tool::Pen;
                }
            }
            InkAction::Done => self.drawing.close(),
            InkAction::Tool(tool) => {
                self.drawing.open = true;
                self.drawing.tool = tool;
                self.hand = false;
                self.preview = None;
                if tool != Tool::Select {
                    self.clear_choice();
                }
            }
            InkAction::Palette => self.open_color(w, cx),
            InkAction::Color(_) | InkAction::Weight(_) | InkAction::Glow => {
                let old = self.selection_style();
                let change = |style: &mut InkStyle| match a {
                    InkAction::Color(i) => style.color = i,
                    InkAction::Weight(delta) => style.width = (old.width + delta).clamp(1., 8.),
                    InkAction::Glow => style.glow = !old.glow,
                    _ => {}
                };
                let mut next = old;
                change(&mut next);
                self.drawing.style = next;
                if self.drawing.tool == Tool::Select && !self.maps[self.idx].selected_ink.is_empty()
                {
                    let m = &self.maps[self.idx];
                    let items = m
                        .ink
                        .iter()
                        .filter(|i| m.selected_ink.contains(&i.id))
                        .cloned()
                        .map(|mut i| {
                            change(&mut i.style);
                            i
                        })
                        .collect();
                    self.execute(src, Command::ReplaceInk(items), w);
                }
            }
            InkAction::Delete => {
                if !self.maps[self.idx].selected_ink.is_empty() {
                    self.execute(src, Command::DeleteInk, w);
                }
            }
            InkAction::Caption(ok) => self.end_caption(ok, w, cx),
        }
    }
    fn start_caption(&mut self, item: Ink, w: &mut Window, cx: &mut Context<Self>) {
        let InkShape::Text { text, .. } = &item.shape else {
            return;
        };
        let dark = self.dark(w);
        let editor = cx.new(|cx| {
            let mut field = CaptionInput::new(text.to_string(), cx);
            field.dark = dark;
            field
        });
        // A click would otherwise return focus to the parent map on bubbling.
        w.prevent_default();
        editor.read(cx).focus_handle(cx).focus(w, cx);
        self.drawing.caption = Some(Caption { editor, item });
        self.drawing.tool = Tool::Select;
        self.space = false;
        self.preview = None;
    }
    pub(super) fn end_caption(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Caption { editor, mut item }) = self.drawing.caption.take() else {
            return;
        };
        self.focus.focus(w, cx);
        if save {
            let value = editor.read(cx).value();
            let src = self.idx - FOLDERS;
            if item.id != 0 && !self.maps[self.idx].ink.contains(&item) {
                self.notice = Some("Подпись изменилась. Откройте её снова");
            } else if value.trim().is_empty() {
                if item.id != 0 {
                    self.maps[self.idx].selected_ink = HashSet::from([item.id]);
                    self.execute(src, Command::DeleteInk, w);
                }
            } else if let InkShape::Text { text, .. } = &mut item.shape {
                if text.as_ref() != value {
                    *text = value.into();
                    self.execute(
                        src,
                        if item.id == 0 {
                            Command::Draw(item)
                        } else {
                            Command::ReplaceInk(vec![item])
                        },
                        w,
                    );
                }
            }
        }
        cx.notify();
    }
    pub(super) fn ink_down(
        &mut self,
        at: Pos,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.finish_board();
        let camera = self.scene().camera;
        let world = camera.world(at);
        self.drawing.contact = crate::pen_input::contact();
        let d = &self.drawing;
        #[cfg(debug_assertions)]
        d.check();
        match d.tool {
            Tool::Select => {
                if e.modifiers.shift || e.modifiers.control || e.modifiers.platform {
                    return false;
                }
                if e.click_count == 2 && self.scene().hit(at).is_none() {
                    if let Some(o) = hit_ink(&self.maps[self.idx], at)
                        .filter(|o| matches!(o.shape, InkShape::Text { .. }))
                    {
                        self.start_caption(o.clone(), w, cx);
                        return true;
                    }
                }
                if let Some(item) = self.single_ink() {
                    if let Some(grip) = item.grip(world, camera.zoom) {
                        self.drawing.gesture = Some(Gesture::Resize {
                            original: item.clone(),
                            item: item.clone(),
                            grip,
                            anchor: world,
                        });
                        return true;
                    }
                }
                return false;
            }
            Tool::Text => {
                let item = hit_ink(&self.maps[self.idx], at)
                    .filter(|o| matches!(o.shape, InkShape::Text { .. }))
                    .cloned()
                    .unwrap_or_else(|| Ink {
                        id: 0,
                        origin: world,
                        style: d.style,
                        shape: InkShape::Text {
                            text: Arc::from(""),
                            size: 22.,
                        },
                    });
                self.start_caption(item, w, cx);
            }
            Tool::Erase => {
                if let Some(i) = hit_ink(&self.maps[self.idx], at) {
                    self.drawing.gesture = Some(Gesture::Erase(i.id));
                }
            }
            Tool::Pen | Tool::Ellipse | Tool::Rect => {
                self.clear_choice();
                self.drawing.gesture = Some(Gesture::Draw {
                    start: world,
                    end: world,
                    points: [Pos::default()].into(),
                    pressures: if self.drawing.tool == Tool::Pen {
                        Pressures::start(crate::pen_input::pressure())
                    } else {
                        Pressures::default()
                    },
                });
            }
        }
        true
    }
    pub(super) fn ink_motion(&mut self, at: Pos, shift: bool) {
        let cam = self.scene().camera;
        self.drawing
            .motion(cam.world(at), shift, cam.zoom, crate::pen_input::pressure());
    }
    pub(super) fn ink_up(&mut self, at: Pos, shift: bool, w: &Window) {
        // Pointer-up typically reports zero because the pen left the
        // digitizer. Its final vertex keeps the last measured pressure.
        let cam = self.scene().camera;
        self.drawing.motion(cam.world(at), shift, cam.zoom, None);
        let src = self.idx - FOLDERS;
        let preview = self.drawing.pending();
        match self.drawing.gesture.take() {
            Some(Gesture::Draw { .. }) => {
                if let Some(item) = preview {
                    if let InkShape::Rect(s) | InkShape::Ellipse(s) = item.shape {
                        if s.x.min(s.y) * self.scene().camera.zoom < 3. {
                            return;
                        }
                        self.drawing.tool = Tool::Select;
                    }
                    self.execute(src, Command::Draw(item), w);
                }
            }
            Some(Gesture::Resize { original, item, .. }) => {
                if original != item && self.maps[self.idx].ink.contains(&original) {
                    self.execute(src, Command::ReplaceInk(vec![item]), w);
                }
            }
            Some(Gesture::Erase(id)) => {
                if hit_ink(&self.maps[self.idx], at).is_some_and(|o| o.id == id) {
                    self.maps[self.idx].selected_ink = HashSet::from([id]);
                    self.execute(src, Command::DeleteInk, w);
                }
            }
            _ => {}
        }
    }
}
impl Drawing {
    pub(super) fn editor(&self) -> Entity<CaptionInput> {
        self.caption.as_ref().unwrap().editor.clone()
    }
}
impl MapView {
    pub(super) fn ink_key(
        &mut self,
        k: &Keystroke,
        cmd: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = crate::shortcuts::physical(k);
        if self.drawing.editing() {
            match (key, cmd) {
                ("escape", _) => self.end_caption(false, w, cx),
                ("enter" | "s", true) => self.end_caption(true, w, cx),
                _ => {}
            }
            return true;
        }
        let idle = !self.scene().active() && self.draft.is_none();
        let chosen = !self.maps[self.idx].selected_ink.is_empty();
        let action = match (key, cmd) {
            ("escape", _) if self.drawing.active() => {
                self.cancel_drag();
                cx.notify();
                return true;
            }
            ("z", true) if self.drawing.active() || !idle => {
                self.cancel_drag();
                cx.notify();
                return true;
            }
            ("escape", _) if idle && self.drawing.open => InkAction::Done,
            ("escape", _) if idle && chosen => {
                self.clear_choice();
                cx.notify();
                return true;
            }
            ("delete", false) if chosen && self.scene().count() > 0 && self.io.store.is_some() => {
                self.notice = Some("Выделите отдельно заметки или рисунки");
                cx.notify();
                return true;
            }
            ("delete", false) if chosen => InkAction::Delete,
            ("enter", false) if idle => {
                if let Some(item) = self
                    .single_ink()
                    .filter(|o| matches!(o.shape, InkShape::Text { .. }))
                {
                    self.start_caption(item.clone(), w, cx);
                    cx.notify();
                    return true;
                }
                return false;
            }
            ("a", true) if self.drawing.open => {
                self.drawing.tool = Tool::Select;
                return false;
            }
            ("v", false) if self.drawing.open => InkAction::Tool(Tool::Select),
            ("p", false) if self.drawing.open && self.scene().count() == 0 => InkAction::Done,
            ("p", false) if self.scene().count() == 0 => InkAction::Open,
            ("b", false) => InkAction::Tool(Tool::Pen),
            ("r", false) => InkAction::Tool(Tool::Rect),
            ("o", false) => InkAction::Tool(Tool::Ellipse),
            ("t", false) => InkAction::Tool(Tool::Text),
            ("e", false) => InkAction::Tool(Tool::Erase),
            _ => return false,
        };
        self.act(Action::Ink(action), w, cx);
        true
    }
    pub(super) fn drawing_bar(
        &self,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d = &self.drawing;
        let style = self.selection_style();
        let tool_button = |id, label, action, active: bool, cx: &mut Context<Self>| {
            let button = button_frame(id, label, Action::Ink(action), false, pal, cx)
                .aria_toggled(active.into());
            library_tools::tool_feedback(button, active, pal)
        };
        let compact = width < 880.;
        let panel = div()
            .max_w_full()
            .when(compact, |d| d.flex_col())
            .justify_center()
            .flex()
            .items_center()
            .p_1()
            .gap(px(2.))
            .rounded_lg()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .shadow_md()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let line = || div().flex().gap(px(2.)).items_center();
        let mut tools = line();
        for (id, label, tool) in [
            ("select-ink", "Выбор", Tool::Select),
            ("pen", "Перо", Tool::Pen),
            ("rect", "Рамка", Tool::Rect),
            ("ellipse", "Эллипс", Tool::Ellipse),
            ("caption", "Текст", Tool::Text),
            ("eraser", "Ластик", Tool::Erase),
        ] {
            tools = tools.child(tool_button(
                id,
                label,
                InkAction::Tool(tool),
                d.tool == tool,
                cx,
            ));
        }
        let mut row = line();
        for (i, color) in std::iter::once(pal.text).chain(pal.outline).enumerate() {
            row = row.child(
                div()
                    .id(("ink-color", i))
                    .size(px(23.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if InkColor::Theme(i) == style.color {
                        color
                    } else {
                        pal.panel
                    }))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(pal.hover())))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_hover(cx.listener(move |v, over: &bool, _, cx| {
                        if *over {
                            v.drawing.swatch = Some(InkColor::Theme(i));
                        } else if v.drawing.swatch == Some(InkColor::Theme(i)) {
                            v.drawing.swatch = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.act(Action::Ink(InkAction::Color(InkColor::Theme(i))), w, cx)
                    }))
                    .child(div().size(px(15.)).rounded_full().bg(rgb(color))),
            );
        }
        row = row
            .child(
                div()
                    .id("color-editor")
                    .flex()
                    .gap_1()
                    .items_center()
                    .h(px(28.))
                    .px_1()
                    .cursor_pointer()
                    .rounded_md()
                    .map(|b| {
                        let custom =
                            matches!(style.color, InkColor::Rgb(_)) || self.color_edit.is_some();
                        library_tools::tool_feedback(b, custom, pal)
                    })
                    .child(
                        div()
                            .size(px(14.))
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(pal.muted))
                            .bg(rgb(pal.ink(
                                self.color_edit
                                    .as_ref()
                                    .and_then(|e| e.preview(self))
                                    .unwrap_or(style.color),
                            ))),
                    )
                    .child("HEX")
                    .on_click(
                        cx.listener(|v, _, w, cx| v.act(Action::Ink(InkAction::Palette), w, cx)),
                    ),
            )
            .child(split(pal))
            .child(button(
                "thinner",
                "−",
                Action::Ink(InkAction::Weight(-0.5)),
                false,
                pal,
                cx,
            ))
            .child(
                div()
                    .w(px(23.))
                    .h(px(style.width))
                    .rounded_full()
                    .bg(rgb(pal.text)),
            )
            .child(button(
                "thicker",
                "+",
                Action::Ink(InkAction::Weight(0.5)),
                false,
                pal,
                cx,
            ))
            .child(tool_button(
                "glow",
                "Свечение",
                InkAction::Glow,
                style.glow,
                cx,
            ))
            .child(split(pal))
            .child(button(
                "done",
                "Готово",
                Action::Ink(InkAction::Done),
                true,
                pal,
                cx,
            ));
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(14.))
            .flex()
            .justify_center()
            .child(
                panel
                    .child(tools)
                    .when(!compact, |d| d.child(split(pal)))
                    .child(row),
            )
            .into_any_element()
    }
    pub(super) fn caption_panel(
        &self,
        view: Pos,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = self.drawing.caption.as_ref().unwrap();
        let at = view * 0.5 + self.scene().camera.screen(c.item.origin);
        div()
            .absolute()
            .left(px((at.x - 10.).clamp(6., (view.x - 328.).max(6.))))
            .top(px((at.y - 10.).clamp(6., (view.y - 200.).max(6.))))
            .flex()
            .flex_col()
            .p(px(9.))
            .gap_1()
            .bg(rgb(pal.panel))
            .rounded_lg()
            .border_1()
            .border_color(rgb(pal.highlight))
            .shadow_md()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.drawing.editor())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_1()
                    .child(button(
                        "cancel-text",
                        "Отмена",
                        Action::Ink(InkAction::Caption(false)),
                        false,
                        pal,
                        cx,
                    ))
                    .child(button(
                        "save-text",
                        if cfg!(target_os = "macos") {
                            "Готово   ⌘↵"
                        } else {
                            "Готово   Ctrl+Enter"
                        },
                        Action::Ink(InkAction::Caption(true)),
                        true,
                        pal,
                        cx,
                    )),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Drawing, Gesture, InkShape, Pressures, Tool, p};
    use videron_map::stroke::Profile;

    #[test]
    fn map_keeps_one_pressure_per_accepted_vertex_at_any_zoom() {
        for zoom in [0.2, 1., 4.] {
            let start = p(60., -42.);
            let mut draw = Drawing {
                tool: Tool::Pen,
                gesture: Some(Gesture::Draw {
                    start,
                    points: [p(0., 0.)].into(),
                    pressures: Pressures::start(Some(0.125)),
                    end: start,
                }),
                ..Drawing::default()
            };
            for (x, pressure) in [
                (0.8, Some(0.75)),
                (1.0, Some(0.25)),
                (1.4, Some(1.)),
                (3.0, Some(0.625)),
                (4.0, None),
            ] {
                draw.motion(start + p(x / zoom, 0.), false, zoom, pressure);
            }
            let InkShape::Pen(points) = draw.pending().unwrap().shape else {
                panic!("missing pen")
            };
            assert_eq!(points.len(), 4);
            assert_eq!(
                points.profile(),
                &Profile::Recorded([0.125, 0.25, 0.625, 0.625].into())
            );
            draw.close();
            assert!(draw.pending().is_none());
        }
    }
}
