//! Canvas notes use the same editor, undo timeline, private capability and
//! autosave event as prose. The transient gesture is never written to disk.
use super::{Changed, Editor, find::Toggle, paint::rich_run};
use crate::{
    document_paint::draw_item,
    draw::{DARK, Palette, pos},
    editor_doc::{Doc, block_text},
    ink_text::CaptionInput,
    library_tools::{Hint, Icon, icon},
    session_panel::control,
};
use cm::Command;
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use videron_map::{
    Camera, Pos, canvas_model as cm,
    legacy_content::{Block, Kind, Source},
    p,
    stroke::Pressures,
};
#[path = "canvas_chart.rs"]
mod chart;
#[path = "canvas_files.rs"]
mod files;
pub(crate) use files::read_scene;
#[path = "canvas_find_bar.rs"]
mod find_bar;
#[path = "canvas_find_paint.rs"]
mod find_paint;
#[path = "canvas_frames.rs"]
mod frames;
#[path = "canvas_keys.rs"]
mod keys;
#[path = "canvas_pointer.rs"]
mod pointer;
#[path = "canvas_position.rs"]
mod position;
#[path = "canvas_render.rs"]
mod render;
#[path = "canvas_search.rs"]
mod search;
#[path = "canvas_sheet_scroll.rs"]
mod sheet_scroll;
#[path = "canvas_ui.rs"]
mod ui;

#[derive(Default)]
pub(super) struct Canvas {
    camera: Camera,
    ready: bool,
    selection: Vec<usize>,
    sheet_cut: Option<cm::SheetCut>,
    #[cfg(feature = "screenshots")]
    test_clipboard: Option<std::rc::Rc<std::cell::RefCell<String>>>,
    tool: Tool,
    drag: Option<Gesture>,
    space: bool,
    hand_watch: Option<[Subscription; 2]>,
    pub(super) inline: bool,
    free_end: bool,
    sticky: bool,
    styles: bool,
    files: bool,
    image_issue: Option<(&'static str, String)>,
    style: Value,
    profile: Option<videron_map::profile::Profile>,
    frame_style: Value,
    chain: Option<(&'static str, Vec<Pos>)>,
    editing: Option<TextEdit>,
    opening_click: bool,
    ticket: u64,
    task: Option<(usize, usize)>,
    checks: Vec<(Bounds<Pixels>, usize, usize, bool)>,
    grid_off: bool,
    pub(super) find: Option<search::Find>,
    // Keep the point under the pointer fixed as the search strip collapses.
    preserve_center: bool,
    cursor: Option<Pos>,
    sheet_frame: bool,
    charts: Vec<usize>,
    chart_hover: Option<chart::Hover>,
}
impl Canvas {
    pub(super) fn local_escape(&self) -> bool {
        self.delay_sync() || self.files || self.styles
    }
    pub(super) fn delay_sync(&self) -> bool {
        self.drag.is_some() || self.editing.is_some() || self.chain.is_some() || self.find.is_some()
    }
}
enum TextEdit {
    Body(usize, Entity<Editor>),
    Caption(usize, Entity<CaptionInput>),
}
#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Tool {
    #[default]
    Select,
    Hand,
    Draw(&'static str),
    Table,
    Erase,
    Task,
}
struct Gesture {
    from: Pos,
    at: Pos,
    kind: Motion,
    contact: bool,
    plain_press: bool,
    shifted: bool,
    duplicate: bool,
    original: Vec<usize>,
    guides: [Option<f32>; 2],
    moved: bool,
}
enum Tap {
    Task,
    Table,
    Toggle(usize, usize, bool),
    Text,
    RemoveKnot(usize, usize),
}
enum Motion {
    Tap(Tap),
    Pan,
    Marquee(Vec<usize>),
    Move,
    Rotate(Pos),
    Resize(usize),
    Knot(usize, usize, bool),
    Erase(Vec<usize>),
    Draw(&'static str, Vec<Pos>, Pressures),
    Cells(usize),
    Grow(usize, crate::editor_widgets::SheetGrowth),
}
fn xy(v: &Value) -> Pos {
    p(num(&v["x"]), num(&v["y"]))
}
fn wh(v: &Value) -> Pos {
    p(num(&v["w"]), num(&v["h"]))
}
fn num(v: &Value) -> f32 {
    v.as_f64().filter(|v| v.abs() < 16_777_217.).unwrap_or(0.) as f32
}
fn pt(v: Pos) -> Point<Pixels> {
    point(px(v.x), px(v.y))
}
fn rect(a: Pos, b: Pos) -> Bounds<Pixels> {
    Bounds::new(pt(a), size(px(b.x), px(b.y)))
}
fn rgb_code(v: &Value) -> Option<u32> {
    v.as_str()?
        .strip_prefix('#')
        .filter(|s| s.len() == 6)
        .and_then(|s| u32::from_str_radix(s, 16).ok())
}
fn items(b: &Value) -> &[Value] {
    b["elements"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
impl Editor {
    pub(crate) fn board_profile(&mut self, profile: Option<videron_map::profile::Profile>) {
        let s = self.state_mut();
        s.frame_style = profile
            .as_ref()
            .map(|p| p.canvas_style())
            .unwrap_or_default();
        s.profile = profile;
        s.find = None;
        s.drag = None;
        s.chain = None;
        s.space = false;
        s.hand_watch = None;
        s.editing = None;
    }
    fn state(&self) -> &Canvas {
        self.board.as_deref().unwrap()
    }
    fn state_mut(&mut self) -> &mut Canvas {
        self.board.as_deref_mut().unwrap()
    }
    fn scene(&self) -> &Value {
        &self.doc.body[0]["board"]
    }
    fn object(&self, i: usize) -> &Value {
        &self.scene()["elements"][i]
    }
    fn world(&self, point: Point<Pixels>) -> Pos {
        self.state()
            .camera
            .world(pos(point - self.viewport.center()))
    }
    fn screen(&self, world: Pos) -> Pos {
        pos(self.viewport.center()) + self.state().camera.screen(world)
    }
    pub(super) fn focus_workbook_sheet(
        &mut self,
        index: usize,
        (row, col): (usize, usize),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_edit(w, cx);
        let all = items(self.scene());
        let target = &all[index];
        let size = cm::object_size(target);
        let cell = crate::editor_widgets::CanvasGrid::geometry(target)
            .and_then(|g| g.bounds(row, col))
            .map_or(size * 0.5, |(a, b)| (a + b) * 0.5);
        let width = (self.width - 80.).max(200.);
        let height = (f32::from(w.viewport_size().height) - 320.).max(160.);
        let mut start = xy(target);
        let mut end = start + size;
        // Keep the next table in sight for live references if both fit
        // without making the text too small.
        if all.len() > 1 {
            let neighbor = &all[if index + 1 < all.len() {
                index + 1
            } else {
                index - 1
            }];
            let a = xy(neighbor);
            let b = a + cm::object_size(neighbor);
            if (end.x.max(b.x) - start.x.min(a.x)) * 0.8 <= width {
                start.x = start.x.min(a.x);
                end.x = end.x.max(b.x);
            }
        }
        let zoom = (width / (end.x - start.x))
            .min(height / size.y)
            .clamp(0.8, 1.);
        let focus = xy(target) + cell;
        let center = |a: f32, b: f32, point: f32, span: f32| {
            let half = span / zoom * 0.5;
            if b - a <= 2. * half {
                (a + b) * 0.5
            } else {
                point.clamp(a + half, b - half)
            }
        };
        let camera = Camera {
            center: p(
                center(start.x, end.x, focus.x, width),
                center(start.y, end.y, focus.y, height),
            ),
            zoom,
        };
        let s = self.state_mut();
        s.selection = vec![index];
        s.camera = camera;
        s.ready = true;
        self.open_sheet_at(index, row, col, w, cx);
        cx.notify();
    }
    fn fit_board(&mut self) {
        let board = self.scene();
        let indices = (0..items(board).len()).collect::<Vec<_>>();
        let mut cam = Camera::default();
        if let Some((a, b)) = cm::bounds(board, &indices) {
            cam.center = (a + b) * 0.5;
            let size = b - a;
            cam.zoom = ((f32::from(self.viewport.size.width) - 120.) / size.x.max(1.))
                .min((f32::from(self.viewport.size.height) - 120.) / size.y.max(1.))
                .clamp(0.04, 1.);
        }
        let state = self.state_mut();
        state.ready = true;
        state.camera = cam;
        state.task = None;
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_workbook_cell(
        &self,
        index: usize,
        row: usize,
        col: usize,
    ) -> Point<Pixels> {
        let t = self.object(index);
        let (a, b) = crate::editor_widgets::CanvasGrid::geometry(t)
            .unwrap()
            .bounds(row, col)
            .unwrap();
        pt(self.screen(xy(t) + (a + b) * 0.5))
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_temporary_hand(&self) -> bool {
        self.state().space
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_caption(&self) -> Option<Entity<CaptionInput>> {
        match &self.state().editing {
            Some(TextEdit::Caption(_, input)) => Some(input.clone()),
            _ => None,
        }
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_rich(&self) -> Option<Entity<Editor>> {
        if let Some(TextEdit::Body(_, e)) = &self.state().editing {
            Some(e.clone())
        } else {
            None
        }
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_boxes(&self) -> Vec<Point<Pixels>> {
        self.state()
            .checks
            .iter()
            .map(|(r, i, ..)| {
                let el = self.object(*i);
                let local = self.world(r.center()) - xy(el);
                pt(self.screen(cm::world_point(el, local)))
            })
            .collect()
    }
    pub(crate) fn select_board_chart(&mut self, source: usize, i: usize) {
        self.state_mut().selection = vec![i];
        // Keep the source and its new chart together if the chart landed off screen.
        let Some((lo, hi)) = cm::bounds(self.scene(), &[i]) else {
            return;
        };
        let cam = &self.state().camera;
        let size = pos(self.viewport.bottom_right() - self.viewport.origin);
        let edge = size * 0.5 - p(26., 50.);
        let (a, b) = (cam.screen(lo), cam.screen(hi));
        if a.x >= -edge.x && a.y >= -edge.y && b.x <= edge.x && b.y <= edge.y {
            return;
        }
        let (mut start, mut end) = cm::bounds(self.scene(), &[source, i]).unwrap_or((lo, hi));
        let fit = |extent: Pos| {
            ((size.x - 64.) / extent.x.max(1.)).min((size.y - 104.) / extent.y.max(1.))
        };
        if fit(end - start) < cam.zoom.min(0.55) {
            (start, end) = (lo, hi);
        }
        let zoom = cam.zoom.min(fit(end - start)).max(0.05);
        self.state_mut().camera = Camera {
            center: (start + end) * 0.5,
            zoom,
        };
    }
    fn commit_board(
        &mut self,
        b: Value,
        selection: Vec<usize>,
        typing: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if self.scene() != &b {
            let block = json!({"type":"drawing","presentation":"drawing","board":null});
            let mut next = block;
            next["board"] = b;
            if let Some(key) = typing {
                self.doc.update_field(0, next, key)
            } else {
                self.doc.update(0, next)
            }
            self.changed(cx);
        }
        let s = self.state_mut();
        s.selection = selection;
        s.task = None;
        cx.notify();
    }
    fn append_object(&mut self, item: Value, cx: &mut Context<Self>) -> Option<usize> {
        let mut b = self.scene().clone();
        let Some(i) = cm::append(&mut b, item) else {
            self.widgets.notice = Some("Не удалось добавить объект на холст");
            cx.notify();
            return None;
        };
        if matches!(b["elements"][i]["type"].as_str(), Some("line" | "arrow"))
            && !self.state().free_end
        {
            cm::snap_ends(&mut b, i, 10. / self.state().camera.zoom);
        }
        self.commit_board(b, vec![i], None, cx);
        if !self.state().sticky {
            self.state_mut().tool = Tool::Select;
        }
        Some(i)
    }
    fn finish_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.state_mut().find = None;
        self.state_mut().editing = None;
        self.close_canvas_sheet(w, cx);
        self.focus.focus(w, cx);
    }
    fn board_zoom(&mut self, at: Pos, factor: f32) {
        self.state_mut().camera.pinch(at, at, factor, 0.05..=8.);
    }
    fn finish_chain(&mut self, cx: &mut Context<Self>) {
        if let Some((kind, points)) = self.state_mut().chain.take()
            && points.len() >= 2
        {
            self.append_object(self.styled(kind, &points), cx);
        }
        cx.notify();
    }
    fn board_undo(&mut self, redo: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.finish_edit(w, cx);
        let s = self.state_mut();
        s.drag = None;
        s.task = None;
        s.selection.clear();
        s.styles = false;
        s.files = false;
        self.doc.undo(redo);
        self.changed(cx);
    }
    fn choose(&mut self, t: Tool, w: &mut Window, cx: &mut Context<Self>) {
        self.finish_edit(w, cx);
        let s = self.state_mut();
        s.drag = None;
        s.styles = false;
        s.files = false;
        s.chain = None;
        s.tool = t;
        if t != Tool::Select {
            s.selection.clear();
        }
        cx.notify();
    }
    fn board_action(&mut self, action: Command, w: &mut Window, cx: &mut Context<Self>) {
        self.finish_edit(w, cx);
        let mut board = self.scene().clone();
        let sel = cm::command(&mut board, &self.state().selection, action);
        self.commit_board(board, sel, None, cx);
    }
    pub(crate) fn add_canvas_images(&mut self, files: Vec<Value>, cx: &mut Context<Self>) {
        if !self.is_canvas() || self.is_workbook() || files.is_empty() {
            return;
        }
        let mut board = self.scene().clone();
        let mut sel = Vec::with_capacity(files.len());
        let camera = self.state().camera;
        for mut image in files {
            if image["type"] != "image" {
                self.widgets.notice = Some("На холст можно добавить файлы изображений");
                continue;
            }
            files::place_image(&mut image, camera, sel.len());
            let Some(i) = cm::append(&mut board, image) else {
                self.widgets.notice = Some("Не удалось добавить объект на холст");
                cx.notify();
                return;
            };
            sel.push(i);
        }
        if !sel.is_empty() {
            self.state_mut().tool = Tool::Select;
            self.commit_board(board, sel, None, cx);
        }
    }
    fn set_style(&mut self, key: &'static str, value: Value, cx: &mut Context<Self>) {
        let s = self.state();
        if s.selection.is_empty() {
            self.state_mut().style[key] = value;
            cx.notify();
            return;
        }
        let mut b = self.scene().clone();
        for &i in &s.selection {
            let e = &mut b["elements"][i];
            if e["locked"] == true || !e.is_object() {
                continue;
            }
            if key == "rounded" {
                cm::set_corner_style(e, value == true);
                continue;
            }
            if key == "textAlign" && e["type"] != "text"
                || key == "fontFamily" && e["type"] != "text" && !e["label"].is_string()
            {
                continue;
            }
            if value.is_null() {
                e.as_object_mut().unwrap().remove(key);
            } else {
                e[key] = value.clone();
            }
            if key == "stroke" {
                e["fixedStroke"] = (!value.is_null()).into();
            }
        }
        if key == "rounded" {
            cm::refresh_bindings(&mut b);
        }
        self.commit_board(b, s.selection.clone(), None, cx);
    }
    fn styled(&self, kind: &str, points: &[Pos]) -> Value {
        let mut e = cm::new_element(kind, points);
        if kind == "text"
            && let Some(styles) = self.state().frame_style.as_object()
        {
            for (k, v) in styles {
                e[k] = v.clone();
            }
        }
        if let Some(styles) = self.state().style.as_object() {
            for (k, v) in styles {
                if v.is_null()
                    || matches!(
                        k.as_str(),
                        "frameBorder" | "frameBackground" | "fontSize" | "fontFamily" | "textAlign"
                    ) && kind != "text"
                    || k == "rounded" && !matches!(kind, "rect" | "diamond")
                {
                    continue;
                }
                e[k] = v.clone();
            }
        }
        if kind == "text" && self.state().inline && e.is_object() {
            e.as_object_mut().unwrap().remove("body");
            e["frameBackground"] = "none".into();
            e["frameBorder"] = "none".into();
            if points.len() <= 1 {
                e["w"] = 240.into();
                e["h"] = 48.into();
            }
        }
        e
    }
}
