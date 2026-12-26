//! Native editing surface for bodyVersion 1. The map is a projection, never the
//! source for editable rich text. Only committed changes reach the file writer.
use crate::{
    FONT,
    draw::Palette,
    editor_doc::{Doc, Pos},
    editor_widgets::Widgets,
    ink_text::CaptionInput,
};
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::{collections::BTreeMap, ops::Range};

#[path = "editor_bar.rs"]
mod bar;
#[path = "editor_blocks.rs"]
mod blocks;
#[path = "canvas_editor.rs"]
mod board;
#[path = "editor_drag.rs"]
mod edge_drag;
#[path = "editor_feedback.rs"]
mod feedback;
#[path = "editor_find.rs"]
mod find;
#[path = "editor_find/bench.rs"]
mod find_bench;
#[path = "editor_folder.rs"]
mod folder;
pub(crate) use board::read_scene;
#[path = "editor_inline.rs"]
mod inline;
#[path = "editor_input.rs"]
mod input;
pub(crate) use input::write_selection;
#[path = "editor_navigation.rs"]
mod navigation;
#[path = "editor_paint.rs"]
mod paint;
#[path = "editor_quick.rs"]
mod quick;
#[path = "editor_reading.rs"]
mod reading;
pub(crate) use reading::ReadingPosition;
#[path = "editor_search.rs"]
mod search;
#[path = "editor_tags.rs"]
pub(crate) mod tags;
#[path = "editor_transfer.rs"]
mod transfer;
pub(crate) use transfer::PairUndo;
#[path = "editor_window.rs"]
mod window;
use bar::Menu;
use paint::Layout;
pub(crate) use tags::OpenTag;

enum Content {
    Body(Vec<Value>),
    Quick(Vec<Value>),
    Board(Value),
}

struct Preedit {
    bytes: Range<usize>,
    row: usize,
    revision: u64,
    owns_step: bool,
}

pub(crate) struct Editor {
    pub(crate) doc: Doc,
    pub(crate) chrome: crate::focus_mode::Chrome,
    task_counts: std::cell::Cell<Option<(u64, [usize; 3])>>,
    pub(crate) data: Option<Entity<crate::data_editor::Pane>>,
    board: Option<Box<board::Canvas>>,
    embedded: bool,
    workbook: bool,
    quick: bool,
    quick_handle: Option<usize>,
    grip: blocks::Grip,
    feedback: feedback::Feedback,
    landing_timeout: Option<Task<()>>,
    quick_scope: Option<usize>,
    quick_status: Option<quick::Status>,
    pub(super) quick_draft: bool,
    inline: Option<inline::Expanded>,
    drawing_profile: Option<videron_map::profile::Profile>,
    pub(crate) widgets: Widgets,
    pub(crate) focus: FocusHandle,
    pub(crate) private: bool,
    pub(crate) width: f32,
    pub(super) id: String,
    pub(super) title: Entity<CaptionInput>,
    pub(super) name: String,
    pub(super) pal: Palette,
    revision: u64,
    pub(crate) scroll: ScrollHandle,
    windowed: window::RowWindow,
    restore_scroll: Option<reading::ScrollAnchor>,
    // Layouts include the overdraw margin, positions only painted items.
    rows: BTreeMap<usize, Layout>,
    positions: BTreeMap<usize, Bounds<Pixels>>,
    viewport: Bounds<Pixels>,
    marked: Option<Preedit>,
    reveal: bool,
    destination: Option<tags::Destination>,
    drag: Option<Drag>,
    edge_pan: Option<edge_drag::Pan>,
    toolbar_focus: FocusHandle,
    toolbar_cursor: usize,
    body_tab: Option<navigation::BodyTab>,
    keyboard_menu: bool,
    // Read-only, virtual selection across widgets, cleared on focus loss.
    whole_copy: Option<Subscription>,
    copy_to: Option<Pos>,
    block_to: Option<(Point<Pixels>, usize)>,
    pub(crate) code_menu: Option<usize>,
    pub(crate) code_feedback: Option<crate::editor_code::Feedback>,
    pub(crate) words: std::cell::Cell<Option<(u64, usize)>>,
    menu: Option<Menu>,
    link_invalid: bool,
    choice: usize,
    menu_scroll: Option<ScrollHandle>,
    query: Option<Entity<CaptionInput>>,
    replace: Option<Entity<CaptionInput>>,
    finder: find::Finder,
    folder_task: Option<Task<()>>,
    message: Option<&'static str>,
}

#[derive(Clone, Copy)]
enum Drag {
    Select(Option<Point<Pixels>>),
    Text(Pos, Option<Pos>),
    Block(usize, usize),
}
pub(super) struct DrawingMode;
impl EventEmitter<DrawingMode> for Editor {}
pub(super) struct ProtectCredentials;
impl EventEmitter<ProtectCredentials> for Editor {}
pub(super) struct StartEntry;
impl EventEmitter<StartEntry> for Editor {}
pub(super) struct Changed;
impl EventEmitter<Changed> for Editor {}
pub(super) struct LinkEdit(pub String, pub bool);
impl EventEmitter<LinkEdit> for Editor {}

pub(super) fn editable(block: &Value) -> bool {
    matches!(
        block["type"].as_str(),
        Some("paragraph" | "heading" | "subheading" | "quote" | "code")
    )
}

impl Editor {
    pub(crate) fn ordinary_body(note: &Value) -> Vec<Value> {
        let mut body = note["body"].as_array().cloned().unwrap_or_default();
        // Very early text notes only had a plain field.
        if body.is_empty()
            && let Some(s) = note["plain"].as_str().filter(|s| !s.is_empty())
        {
            body = s
                .split('\n')
                .map(|line| json!({"type":"paragraph","runs":[{"text":line}]}))
                .collect();
        }
        body
    }

    pub(super) fn new(
        id: String,
        note: &Value,
        private: bool,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = note["title"].as_str().unwrap_or_default().to_owned();
        if note["type"] == "data" {
            let mut view =
                Self::from_content(id, name, Content::Body(Vec::new()), private, width, pal, cx);
            let data = cx
                .new(|cx| crate::data_editor::Pane::new(note, view.focus.clone(), pal, width, cx));
            cx.subscribe(&data, |_, pane, _: &crate::data_editor::Edited, cx| {
                // A navigation or lock may already have committed this edit.
                if pane.read(cx).has_pending() {
                    cx.emit(Changed)
                }
            })
            .detach();
            cx.subscribe(&data, |_, _, event: &crate::editor_location::Replay, cx| {
                cx.emit(*event)
            })
            .detach();
            view.data = Some(data);
            return view;
        }
        let content = if note["type"] == "canvas" {
            Content::Board(note["board"].clone())
        } else if note["type"] == "quick" {
            Content::Quick(videron_map::storage::quick_editor_body(note))
        } else {
            Content::Body(Self::ordinary_body(note))
        };
        Self::from_content(id, name, content, private, width, pal, cx)
    }

    fn from_content(
        id: String,
        name: String,
        content: Content,
        private: bool,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| {
            CaptionInput::single_line(name.clone(), cx)
                .placeholder("Без названия")
                .note_title()
                .limit(500)
        });
        cx.observe(&title, |v, input, cx| {
            let next = input.read(cx).value();
            if v.name != next {
                v.name = next;
                cx.emit(Changed);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&title, |_, _, event: &OpenTag, cx| cx.emit(event.clone()))
            .detach();
        let quick = matches!(content, Content::Quick(_));
        let (body, board) = match content {
            Content::Quick(body) | Content::Body(body) => (body, None),
            Content::Board(scene) => {
                let mut block = json!({"type":"drawing","presentation":"drawing"});
                block["board"] = scene;
                (vec![block], Some(Box::new(board::Canvas::default())))
            }
        };
        let doc = if quick {
            Doc::quick(body)
        } else {
            Doc::new(body)
        };
        let revision = doc.revision();
        Self {
            id,
            title,
            name,
            doc,
            board,
            data: None,
            chrome: Default::default(),
            task_counts: Default::default(),
            embedded: false,
            workbook: false,
            quick,
            quick_handle: None,
            grip: Default::default(),
            feedback: Default::default(),
            landing_timeout: None,
            quick_scope: None,
            quick_status: None,
            quick_draft: false,
            inline: None,
            drawing_profile: None,
            private,
            width,
            pal,
            revision,
            widgets: Default::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            windowed: Default::default(),
            restore_scroll: None,
            rows: BTreeMap::new(),
            positions: BTreeMap::new(),
            viewport: Default::default(),
            marked: None,
            reveal: false,
            destination: None,
            drag: None,
            edge_pan: None,
            toolbar_focus: cx.focus_handle(),
            toolbar_cursor: 0,
            body_tab: None,
            keyboard_menu: false,
            whole_copy: None,
            copy_to: None,
            block_to: None,
            code_menu: None,
            code_feedback: None,
            words: Default::default(),
            menu: None,
            link_invalid: false,
            choice: 0,
            menu_scroll: None,
            query: None,
            replace: None,
            finder: Default::default(),
            folder_task: None,
            message: None,
        }
    }
    // Header hover, caret motion and selection do not change task counts.
    // Count each row once and invalidate on edits, undo and redo.
    pub(crate) fn task_counts(&self) -> [usize; 3] {
        let version = self.doc.revision();
        if let Some((revision, counts)) = self.task_counts.get()
            && revision == version
        {
            return counts;
        }
        let mut counts = [0; 3];
        let [total, done, cancelled] = &mut counts;
        for row in &self.doc.body {
            if matches!(row["listStyle"].as_str(), Some("task" | "task-choice")) {
                if row["taskState"] == "cancelled" {
                    *cancelled += 1;
                } else {
                    *total += 1;
                    *done += usize::from(row["taskState"] == "done");
                }
            }
        }
        self.task_counts.set(Some((version, counts)));
        counts
    }
    // A popover must stay attached to the same point while the pointer
    // travels down from its button, even past the toolbar's hide timeout.
    pub(crate) fn pinned_tools(&self, cx: &App) -> Option<bool> {
        if let Some(child) = self.expanded_board() {
            return child.read(cx).pinned_tools(cx);
        }
        if self.board.as_ref().is_some_and(|b| b.find.is_some()) {
            return Some(false);
        }
        if let Some(data) = &self.data {
            return data.read(cx).pinned_tools();
        }
        self.menu.map(|_| self.chrome.top() > 0.)
    }
    pub(crate) fn composing_text(&self, cx: &App) -> bool {
        self.marked.is_some()
            || self.title.read(cx).composing()
            || self
                .data
                .as_ref()
                .is_some_and(|p| p.read(cx).composing_text())
    }
    pub(crate) fn local_escape(&self, cx: &App) -> bool {
        self.composing_text(cx)
            || self.whole_copy.is_some()
            || self.drag.is_some()
            || self.menu.is_some()
            || self.code_menu.is_some()
            || self.quick_handle.is_some()
            || self.grip.focused.is_some()
            || self.sketch_active()
            || self.widgets.editing_field()
            || self.board.as_ref().is_some_and(|b| b.local_escape())
            || self
                .data
                .as_ref()
                .is_some_and(|d| d.read(cx).local_escape())
    }
    pub(crate) fn delay_sync(&self, cx: &App) -> bool {
        self.sketch_pending()
            || self.marked.is_some()
            || self.title.read(cx).composing()
            || self.drag.is_some()
            || self.menu.is_some()
            || self
                .data
                .as_ref()
                .is_some_and(|data| data.read(cx).delay_sync())
            || self.widgets.editing_field()
            || self.inline.is_some()
            || self.board.as_ref().is_some_and(|board| board.delay_sync())
    }
    pub(crate) fn is_workbook(&self) -> bool {
        self.workbook
    }
    pub(crate) fn is_canvas(&self) -> bool {
        self.board.is_some()
    }
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        self.edit_tab_target();
        self.whole_copy = None;
        self.clear_destination(cx);
        if self.doc.revision() != self.revision {
            self.clear_landing();
            self.grip = Default::default();
            self.code_feedback = None;
            if matches!(self.menu, Some(Menu::Block(_) | Menu::Image(_))) {
                self.close_menu();
            }
            if self.workbook {
                inline::arrange_sheets(&mut self.doc.body[0]["board"]);
            }
            if let Some(board) = &mut self.board {
                board.find = None;
            }
            self.revision = self.doc.revision();
            if let Some((id, add)) = self.doc.take_link() {
                cx.emit(LinkEdit(id, add));
            } else {
                self.refresh_matches(cx);
                cx.emit(Changed);
            }
        }
        self.reveal = true;
        cx.notify();
    }
    pub(super) fn resume(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.body_tab = None;
        self.close_menu();
        self.stop_prose_drag();
        if let Some(view) = self.expanded_board() {
            view.read(cx).focus.clone().focus(w, cx);
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify();
    }
    fn target(&self, row: usize, end: bool) -> Pos {
        Pos {
            row,
            byte: if end { self.doc.text(row).len() } else { 0 },
        }
    }
    fn select_to(&mut self, pos: Pos, extend: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.edit_tab_target();
        self.whole_copy = None;
        self.clear_destination(cx);
        self.marked = None;
        self.doc
            .select(if extend { self.doc.anchor } else { pos }, pos);
        self.reveal = true;
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    pub(super) fn dragging_text(&self) -> bool {
        matches!(self.drag, Some(Drag::Text(..)))
    }
    pub(super) fn finish_tab_drag(&mut self, cx: &mut Context<Self>) {
        self.stop_prose_drag();
        self.copy_to = None;
        self.block_to = None;
        cx.notify();
    }
    pub(super) fn copy_target(&self, point: Point<Pixels>) -> Option<Pos> {
        if self.private || self.quick || self.inline.is_some() || !self.viewport.contains(&point) {
            return None;
        }
        let (row, line) = self.rows.iter().find_map(|(&i, l)| {
            (self.positions.get(&i)?.contains(&point) && self.doc.body.get(i)?["type"] != "code")
                .then_some((i, l))
        })?;
        Some(Pos {
            row,
            byte: line.hit(point),
        })
    }
    pub(super) fn mark_copy_target(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        let next = self.copy_target(point);
        if next != self.copy_to {
            self.copy_to = next;
            cx.notify();
        }
    }
    pub(super) fn accept_copy(
        &mut self,
        point: Point<Pixels>,
        fragment: crate::editor_doc::Fragment,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.finish_tab_drag(cx);
        let Some(to) = self.copy_target(point) else {
            return false;
        };
        self.select_to(to, false, w, cx);
        if !self.doc.paste_fragment(fragment) {
            return false;
        }
        self.changed(cx);
        true
    }
    #[cfg(feature = "screenshots")]
    pub(super) fn prose_point(&self, row: usize, byte: usize) -> Point<Pixels> {
        let line = &self.rows[&row];
        line.at(byte) + point(px(1.), line.height * 0.5)
    }
    pub(crate) fn content_width(&self) -> f32 {
        (self.width - 96.).clamp(120., if self.quick { 860. } else { 1124. })
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = self.pal;
        if let Some(data) = &self.data {
            data.update(cx, |v, cx| {
                if v.chrome != self.chrome {
                    v.chrome = self.chrome;
                    cx.notify();
                }
                v.resize(pal, self.width, cx)
            });
            return data.clone().into_any_element();
        }
        if let Some(view) = self.expanded_board() {
            let child = view.read(cx);
            if child.width != self.width || child.pal.bg != pal.bg || child.chrome != self.chrome {
                view.update(cx, |child, cx| {
                    child.chrome = self.chrome;
                    child.width = self.width;
                    child.pal = pal;
                    cx.notify();
                });
            }
            return view.into_any_element();
        }
        if !self.quick {
            self.prepare_widgets(pal, w, cx);
        }
        if self.is_canvas() {
            return self.canvas_ui(w, cx);
        }
        if self.body_tab.is_some() && (!self.focus.is_focused(w) || self.chrome.active()) {
            self.body_tab = None;
        }
        let chrome = self.chrome;
        // Anchor popovers in the last painted frame. content() clears
        // positions before GPUI measures the rows for the next frame.
        self.feedback.frame(w, cx);
        let menu = self.menu_ui(w, cx);
        let content = if self.doc.quick_empty() {
            self.quick_empty_view(cx).into_any_element()
        } else {
            self.content(w, cx)
        };
        let alert = self
            .code_alert()
            .or_else(|| self.message.or(self.widgets.notice).map(crate::tr));
        div()
            .id("ordinary-editor")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(pal.bg))
            .text_color(rgb(pal.text))
            .track_focus(&self.focus)
            .when(
                self.marked.is_none()
                    && self.menu.is_none()
                    && self.focus.is_focused(w)
                    && self.doc.body.get(self.doc.caret.row).is_some_and(editable),
                |d| d.key_context(crate::ink_text::WORD_NAVIGATION),
            )
            .when(self.marked.is_some() && self.focus.is_focused(w), |d| {
                d.key_context(crate::shortcuts::PREEDIT)
            })
            .on_key_down(cx.listener(Self::key))
            .when(self.whole_copy.is_some() || self.body_tab.is_some(), |d| {
                d.capture_any_mouse_down(cx.listener(|v, _, _, cx| {
                    v.whole_copy = None;
                    v.body_tab = None;
                    cx.notify();
                }))
            })
            .on_drop(cx.listener(|v, paths: &ExternalPaths, w, cx| {
                cx.stop_propagation();
                if v.embedded || v.quick {
                    return;
                }
                let pt = w.mouse_position();
                if !v.viewport.contains(&pt) || !crate::session::user_activity(cx) {
                    return;
                }
                let at = v
                    .positions
                    .iter()
                    .find_map(|(&i, b)| (pt.y < b.center().y).then_some(i))
                    .or_else(|| v.positions.last_key_value().map(|(i, _)| i + 1))
                    .unwrap_or(v.doc.body.len());
                v.focus.focus(w, cx);
                v.import_paths(paths.paths(), at, cx);
            }))
            .on_mouse_move(cx.listener(Self::drag_motion))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::end_drag))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, event: &MouseUpEvent, _, cx| {
                    if v.sketch_pending() {
                        v.finish_sketch(Some(event.position), cx);
                        cx.stop_propagation();
                        return;
                    }
                    v.cancel_login_drag(cx);
                    if v.drag.is_some() {
                        v.stop_prose_drag();
                        cx.notify();
                    }
                }),
            )
            .when(!chrome.active(), |d| d.child(self.toolbar(w, cx)))
            .when_some(alert, |d, msg| {
                d.child(
                    div()
                        .id("editor-alert")
                        .w_full()
                        .py_2()
                        .text_center()
                        .text_color(rgb(pal.outline[3]))
                        .bg(rgb(pal.panel))
                        .cursor_pointer()
                        .on_click(cx.listener(|v, _, _, cx| {
                            if v.code_alert().is_some() {
                                v.code_feedback = None;
                                cx.notify();
                                return;
                            }
                            v.folder_task = None;
                            v.message = None;
                            v.widgets.notice = None;
                            cx.notify()
                        }))
                        .child(msg),
                )
            })
            .child(content)
            .children(chrome.overlay(|| self.toolbar(w, cx).into_any_element()))
            .children(self.grip_status(w, cx))
            .children(menu)
            .into_any_element()
    }
}
#[cfg(feature = "screenshots")]
impl Editor {
    pub(crate) fn check_text_bounds(&self) -> Bounds<Pixels> {
        self.viewport
    }

    pub(crate) fn check_drop_marker(&self) -> bool {
        self.copy_to.is_some() || self.block_to.is_some()
    }

    pub(crate) fn check_drag_position(&self) -> (bool, bool, f32, Option<Pos>) {
        let offset = self.windowed.list.as_ref().map_or_else(
            || -f32::from(self.scroll.offset().y),
            |list| {
                let top = list.logical_scroll_top();
                36.5 * top.item_ix as f32 + f32::from(top.offset_in_item)
            },
        );
        let at = match self.drag {
            Some(Drag::Text(_, to)) => to,
            _ => None,
        };
        (self.drag.is_some(), self.edge_pan.is_some(), offset, at)
    }

    pub(crate) fn check_link_open(&self) -> bool {
        self.menu == Some(Menu::Link)
    }
    pub(crate) fn check_find_results(&self) -> (usize, bool) {
        (self.finder.hits.len(), self.finder.error.is_some())
    }
    pub(crate) fn check_find(&self) -> [Entity<CaptionInput>; 2] {
        [self.query.clone().unwrap(), self.replace.clone().unwrap()]
    }
}
