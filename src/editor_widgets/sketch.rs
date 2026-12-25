//! Inline drawing in the Go board format. Pointer samples stay local until
//! release, so a stroke or a shape is one ordinary note undo operation.
use super::*;
use crate::{document_paint::draw_item, draw::pos};
use std::cell::Cell;
use videron_map::canvas_model as cm;
mod frame;
mod interaction;
mod tools;
use videron_map::{
    Pos,
    legacy_content::{Block, Drawing, Item, Kind},
};

const MAX_SAMPLES: usize = 16_384;
const MAX_ELEMENTS: usize = 4095;

#[derive(Clone, Copy, Default, PartialEq)]
enum Tool {
    #[default]
    Select,
    Pen,
    Rect,
    Ellipse,
    Arrow,
    Erase,
}
#[derive(Default)]
pub(super) struct Pen {
    tool: Tool,
    swatch: usize,
    stroke: Option<Stroke>,
    active: Option<usize>,
    selected: Vec<usize>,
    grip: bool,
    revision: u64,
    resize: Option<frame::Resize>,
    movement: Option<frame::Move>,
    lens: Option<frame::Lens>,
    #[cfg(feature = "screenshots")]
    pub(super) bounds: Rc<Cell<Bounds<Pixels>>>,
    #[cfg(feature = "screenshots")]
    expand: Rc<std::cell::RefCell<std::collections::BTreeMap<usize, Point<Pixels>>>>,
}
impl Pen {
    pub(super) fn cancel(&mut self) {
        self.stroke = None;
        self.resize = None;
        self.movement = None;
    }
    pub(super) fn leave(&mut self) {
        self.cancel();
        self.active = None;
        self.grip = false;
        self.selected.clear();
        self.tool = Tool::Select;
    }
    pub(super) fn sync(&mut self, rev: u64, caret: usize) {
        if self.revision != rev {
            self.leave();
            self.revision = rev;
            self.lens = None;
        } else if self.active.is_some_and(|r| r != caret) {
            self.leave();
        }
    }
}

#[derive(Clone, Copy)]
struct Viewport {
    origin: Pos,
    scale: f32,
    extent: Pos,
}

impl Viewport {
    fn fit(d: Option<&Drawing>, width: f32) -> Self {
        // A stable empty sheet keeps the first stroke under the pointer. Go
        // drawings with negative coordinates are fitted to their own bounds.
        let mut origin = p(0., 0.);
        let mut extent = p(960., 360.);
        if let Some(d) = d {
            let end = d.origin + d.size;
            if d.origin.x < -14. || d.origin.y < -14. || end.x > 974. || end.y > 374. {
                extent = d.size.max(p(720., 320.));
                origin = d.origin - (extent - d.size) * 0.5;
            }
        }
        let scale = (width / extent.x).min(580. / extent.y);
        extent.x = width / scale;
        Self {
            origin,
            scale,
            extent,
        }
    }
    fn world(self, at: Point<Pixels>, base: Point<Pixels>) -> Pos {
        self.origin
            + (pos(at - base) * (1. / self.scale))
                .min(self.extent)
                .max(p(0., 0.))
    }
}
struct Stroke {
    row: usize,
    tool: Tool,
    color: Option<u32>,
    points: Vec<Pos>,
    frame: Viewport,
    base: Point<Pixels>,
}

impl Stroke {
    fn push(&mut self, point: Point<Pixels>) {
        let at = self.frame.world(point, self.base);
        if self.tool != Tool::Pen && self.points.len() > 1 {
            self.points[1] = at;
        } else if self.points.len() < MAX_SAMPLES
            && videron_map::stroke::accept(&self.points, at, self.frame.scale)
        {
            self.points.push(at);
        }
    }

    fn item(&self) -> Item {
        let (lo, hi) = self
            .points
            .iter()
            .fold((self.points[0], self.points[0]), |(lo, hi), &pt| {
                (lo.min(pt), hi.max(pt))
            });
        let size = (hi - lo).max(p(1., 1.));
        let kind = match self.tool {
            Tool::Rect => Kind::Rect(true),
            Tool::Ellipse => Kind::Ellipse,
            _ => Kind::Path {
                points: self
                    .points
                    .iter()
                    .map(|pt| p((pt.x - lo.x) / size.x, (pt.y - lo.y) / size.y))
                    .collect(),
                arrow: self.tool == Tool::Arrow,
                pen: self.tool == Tool::Pen,
                profile: videron_map::stroke::Profile::Freehand,
                smooth: vec![],
            },
        };
        Item {
            position: lo,
            size,
            angle: 0.,
            width: 2.5,
            stroke: self.color,
            fill: None,
            style: String::new(),
            fill_style: String::new(),
            seed: 1,
            roughness: 0.,
            label: String::new(),
            label_color: None,
            font: 14.,
            font_family: 2,
            text_images: Vec::new(),
            align: String::new(),
            kind,
        }
    }
    fn encode(&self) -> Option<Value> {
        if self.tool != Tool::Pen && self.points.len() < 2 {
            return None;
        }
        let item = self.item();
        let kind = match self.tool {
            Tool::Rect => "rect",
            Tool::Ellipse => "ellipse",
            Tool::Pen => "pen",
            Tool::Arrow => "arrow",
            Tool::Select | Tool::Erase => return None,
        };
        let mut value = json!({
            "type":kind,"x":item.position.x,"y":item.position.y,"w":item.size.x,"h":item.size.y,
            "lineWidth":item.width,"stroke":format!("#{:06x}",item.stroke.unwrap_or(0xd4d4d4)),
            "fill":"none","rounded":self.tool==Tool::Rect
        });
        let mut id = [0; 16];
        if getrandom::fill(&mut id).is_ok() {
            value["id"] = format!("{:032x}", u128::from_le_bytes(id)).into();
        }
        if self.tool == Tool::Pen {
            value["strokeProfile"] = "freehand".into();
        }
        if let Kind::Path { points, .. } = item.kind {
            value["points"] = Value::Array(points.into_iter().map(|v| json!([v.x, v.y])).collect());
        }
        Some(value)
    }
}

fn hit(item: &Item, at: Pos, scale: f32) -> bool {
    let tol = 7. / scale + item.width * 0.5;
    match &item.kind {
        Kind::Path {
            points,
            pen: true,
            profile,
            ..
        } => {
            let pts = item.path_points(points);
            videron_map::stroke::Trace::new(&pts, profile, 0, item.width, scale).hit(at, 7. / scale)
        }
        Kind::Path { points, .. } => {
            if points.len() == 1 {
                return (item.at(points[0]) - at).norm2() < tol * tol;
            }
            points.windows(2).any(|s| {
                let a = item.at(s[0]);
                let d = item.at(s[1]) - a;
                let rel = at - a;
                let delta = rel - d * (rel.dot(d) / d.norm2().max(f32::EPSILON)).clamp(0., 1.);
                delta.norm2() < tol * tol
            })
        }
        Kind::Ellipse | Kind::Rect(_) | Kind::Diamond(_) => {
            let rel = at - item.position - item.size * 0.5;
            let (s, c) = item.angle.to_radians().sin_cos();
            let x = (rel.x * c + rel.y * s).abs() * 2. / item.size.x;
            let y = (rel.y * c - rel.x * s).abs() * 2. / item.size.y;
            let edge = match item.kind {
                Kind::Ellipse => x.hypot(y),
                Kind::Diamond(_) => x + y,
                _ => x.max(y),
            };
            (edge - 1.).abs() * item.size.x.min(item.size.y) < 2. * tol
        }
        _ => false,
    }
}

impl Editor {
    fn erase_item(&mut self, row: usize, at: Pos, scale: f32, cx: &mut Context<Self>) {
        let Some(page) = self.widgets.media.page(row) else {
            return;
        };
        let Some(Block::Drawing(d)) = page.document.blocks.first() else {
            return;
        };
        let Some(raw) = self.doc.body[row]["board"]["elements"].as_array() else {
            return;
        };
        if raw.len() != d.items.len() {
            return;
        }
        let Some(index) =
            d.items.iter().enumerate().rev().find_map(|(i, item)| {
                (raw[i]["locked"] != true && hit(item, at, scale)).then_some(i)
            })
        else {
            return;
        };
        let mut b = self.doc.body[row].clone();
        cm::command(&mut b["board"], &[index], cm::Command::Delete);
        self.commit_sketch(row, b, cx);
    }

    fn complete_stroke(&mut self, stroke: Stroke, cx: &mut Context<Self>) {
        let row = stroke.row;
        if let Some(item) = stroke.encode() {
            let mut b = self.doc.body[row].clone();
            let Some(elements) = b["board"]["elements"].as_array_mut() else {
                return;
            };
            let points = elements
                .iter()
                .filter_map(|e| e["points"].as_array().map(Vec::len))
                .sum::<usize>();
            if elements.len() >= MAX_ELEMENTS || points + stroke.points.len() > 200_000 {
                self.widgets.notice = Some("Добавьте новый блок рисунка");
                cx.notify();
                return;
            }
            elements.push(item);
            self.commit_sketch(row, b, cx);
        }
        cx.notify();
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_sketch(&self) -> (Bounds<Pixels>, bool, usize, bool, bool) {
        let pen = &self.widgets.pen;
        (
            pen.bounds.get(),
            pen.tool == Tool::Pen,
            pen.selected.len(),
            pen.grip,
            pen.lens.is_some(),
        )
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn expand_point(&self, row: usize) -> Option<Point<Pixels>> {
        self.widgets.pen.expand.borrow().get(&row).copied()
    }

    pub(super) fn sketch_view(
        &self,
        row: usize,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.widgets.media.page(row);
        let drawing = page.and_then(|page| match page.document.blocks.first() {
            Some(Block::Drawing(d)) => Some(d.clone()),
            _ => None,
        });
        let images = page.map(|page| page.images.clone()).unwrap_or_default();
        let elements = self.doc.body[row]["board"]["elements"].as_array();
        let empty = elements.is_some_and(Vec::is_empty);
        if !empty && drawing.is_none() {
            return div()
                .py_2()
                .text_color(rgb(pal.muted))
                .child(crate::tr(if page.is_some() {
                    "Не удалось показать рисунок"
                } else {
                    "Открываю рисунок…"
                }))
                .into_any_element();
        }
        let block = &self.doc.body[row];
        let expandable = self.supports_drawings()
            && page.is_none_or(|p| !p.document.clipped)
            && block["locked"] != true
            && block["board"]["locked"] != true
            && cm::can_edit_inline(block);
        let enabled = expandable
            && elements
                .is_some_and(|items| items.len() == drawing.as_ref().map_or(0, |d| d.items.len()));
        let pen = &self.widgets.pen;
        let active = pen.active == Some(row);
        let area = frame::measure(
            block,
            drawing.as_deref(),
            self.content_width(),
            pen.resize.filter(|_| active).map(|resize| resize.current),
        );
        let viewport = Viewport::window(
            drawing.as_deref(),
            area,
            pen.lens.filter(|lens| lens.row == row),
        );
        let selected = if active {
            pen.selected.clone()
        } else {
            Vec::new()
        };
        let movement = pen
            .movement
            .filter(|_| active)
            .map_or(Pos::default(), |drag| drag.shift);
        let outline = cm::bounds(&block["board"], &selected);
        let target_zoom = Rc::new(Cell::new(Point::<Pixels>::default()));
        let origin = target_zoom.clone();
        let target = origin.clone();
        let draft = self
            .widgets
            .pen
            .stroke
            .as_ref()
            .filter(|s| s.row == row)
            .map(Stroke::item);
        let show_hint = empty && draft.is_none();
        let paper = drawing.as_ref().and_then(|d| d.paper).unwrap_or(pal.bg);
        #[cfg(feature = "screenshots")]
        let check_bounds = self.widgets.pen.bounds.clone();
        let target_task = self.canvas_task(row).map(|task| (task, cx.entity()));
        let surface = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                #[cfg(feature = "screenshots")]
                check_bounds.set(bounds);
                origin.set(bounds.origin);
                let scale = viewport.scale;
                let base = pos(bounds.origin) - viewport.origin * scale;
                w.with_content_mask(Some(ContentMask { bounds }), |w| {
                    if let Some(d) = &drawing {
                        for (i, item) in d.items.iter().enumerate() {
                            let at = if movement != Pos::default()
                                && selected.binary_search(&i).is_ok()
                            {
                                base + movement * scale
                            } else {
                                base
                            };
                            draw_item(item, at, scale, &images, pal, w, cx);
                        }
                        if let Some((lo, hi)) = outline {
                            let start = base + (lo + movement) * scale - p(4., 4.);
                            let extent = (hi - lo) * scale + p(8., 8.);
                            let rect = Bounds::new(
                                point(px(start.x), px(start.y)),
                                size(px(extent.x), px(extent.y)),
                            );
                            w.paint_quad(quad(
                                rect,
                                px(2.),
                                rgba(0),
                                px(1.5),
                                rgb(pal.outline[0]),
                                BorderStyle::Solid,
                            ));
                        }
                        if let Some((task, editor)) = &target_task {
                            let region = task.paint(d, base, scale, pal, w, cx).unwrap_or(bounds);
                            editor.update(cx, |ed, _| ed.reveal_canvas_task(row, region, w));
                        }
                    }
                    if let Some(item) = &draft {
                        draw_item(item, base, scale, &images, pal, w, cx);
                    }
                });
            },
        )
        .size_full();
        let swatches = [pal.text, 0x9480df, 0x5589ce, 0x419d87, 0xcf755b];
        let stage = div()
            .id(("editor-sketch", row))
            .relative()
            .w_full()
            .h(px(area.y - frame::CHROME))
            .bg(rgb(paper))
            .on_scroll(cx.listener(move |v, e: &ScrollEvent, _, cx| {
                if !e.modifiers.control && !e.modifiers.platform {
                    return;
                }
                cx.stop_propagation();
                if v.sketch_pending() {
                    return;
                }
                let delta = pos(e.delta.pixel_delta(px(24.))).y;
                if !delta.is_finite() || delta == 0. {
                    return;
                }
                v.widgets.pen.lens =
                    Some(viewport.wheel(row, pos(e.position - target_zoom.get()), delta));
                cx.notify();
            }))
            .when(enabled, |d| {
                d.cursor(if active && pen.tool != Tool::Select {
                    CursorStyle::Crosshair
                } else {
                    CursorStyle::Arrow
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                        v.sketch_down(row, viewport, target.get(), swatches, e, w, cx);
                    }),
                )
            })
            .when(expandable && !enabled, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |v, _, w, cx| v.expand_drawing(row, w, cx)))
            })
            .when(show_hint, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(pal.muted))
                        .text_size(px(13.))
                        .child(crate::tr("Нарисуйте здесь")),
                )
            })
            .child(surface);
        let frame = div()
            .id(("sketch-frame", row))
            .relative()
            .w(px(area.x))
            .rounded_md()
            .border_1()
            .border_color(rgb(if active {
                pal.outline[0]
            } else if self.doc.caret.row == row {
                pal.muted
            } else {
                pal.line
            }))
            .overflow_hidden()
            .when(active, |d| {
                d.on_mouse_down_out(cx.listener(move |v, _, _, cx| {
                    if v.widgets.pen.active == Some(row) {
                        v.widgets.pen.leave();
                        cx.notify();
                    }
                }))
            })
            .when(expandable, |d| {
                d.child(self.sketch_tools(row, pal, area.x, enabled, swatches, cx))
            })
            .child(stage)
            .when(expandable, |d| {
                d.child(self.sketch_grip(row, pal, area, cx))
            });
        crate::session_panel::motion::Button::frame(frame, pal).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn inline_pen_can_close_a_loop_and_erase_the_new_curve_after_reopen() {
        use super::{Stroke, Tool, Viewport, hit};
        use gpui::{point, px};
        use videron_map::{
            legacy_content::{Block, Source},
            p,
        };
        let mut stroke = Stroke {
            tool: Tool::Pen,
            row: 0,
            color: None,
            base: Default::default(),
            frame: Viewport::fit(None, 960.),
            points: vec![p(0., 0.), p(100., 0.), p(100., 100.)],
        };
        stroke.push(point(px(0.), px(0.)));
        assert_eq!(stroke.points.first(), stroke.points.last());
        let item = stroke.item();
        let raw = stroke.encode().unwrap();
        assert_eq!(raw["strokeProfile"], "freehand");
        let source = Source::from_note(
            serde_json::json!({"body":[{"type":"drawing","board":{"elements":[raw]}}]}),
        )
        .unwrap();
        let doc = source.open();
        let Block::Drawing(d) = &doc.blocks[0] else {
            panic!("missing drawing");
        };
        for el in [&item, &d.items[0]] {
            assert!(hit(el, p(97., 3.), 5.));
            assert!(!hit(el, p(100., 0.), 5.));
        }
    }

    #[test]
    fn drawing_round_trip_includes_reversed_axes_and_respects_shape_hit() {
        use super::{Stroke, Tool, Viewport, hit};
        use videron_map::{
            legacy_content::{Block, Source},
            p,
        };
        let mut stroke = Stroke {
            tool: Tool::Pen,
            row: 0,
            color: Some(0xff3366),
            base: Default::default(),
            frame: Viewport::fit(None, 960.),
            points: vec![p(132., 72.), p(100., 92.), p(60., 80.)],
        };
        for tool in [Tool::Pen, Tool::Ellipse, Tool::Rect, Tool::Arrow] {
            stroke.tool = tool;
            let raw = stroke.encode().unwrap();
            let source=Source::from_note(serde_json::json!({"body":[{"type":"drawing","board":{"version":2,"elements":[raw]}}]})).unwrap();
            let doc = source.open();
            let Block::Drawing(d) = &doc.blocks[0] else {
                panic!("drawing not readable")
            };
            let item = &d.items[0];
            assert_eq!(item.stroke, Some(0xff3366));
            assert_eq!(item.position, p(60., 72.));
            if tool == Tool::Pen {
                assert!(hit(item, p(100., 92.), 3.));
            }
            assert!(!hit(item, p(700., 120.), 3.));
        }
    }
}
