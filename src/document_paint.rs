//! Inline drawings and tables share one projection: note-local coordinates,
//! never the outer map camera. A single clipped surface per drawing keeps a
//! long spreadsheet from allocating a GPUI element for every empty cell.
use super::*;
use crate::rotation::Turn;
use std::f32::consts::TAU;
use std::sync::Arc;
use videron_map::{
    legacy_content::{Drawing, Item, Kind},
    legacy_table::{Table, column},
};

type Images = Arc<Vec<Option<Arc<RenderImage>>>>;

pub(crate) mod chart;
#[path = "document_ink.rs"]
mod ink;

fn pt(a: Pos) -> Point<Pixels> {
    point(px(a.x), px(a.y))
}
fn rect(a: Pos, s: Pos) -> Bounds<Pixels> {
    Bounds::new(pt(a), size(px(s.x), px(s.y)))
}

/// Line coordinates refer to the exact text produced by legacy_note::block_text.
/// If the renderer had to drop any oversized elements, don't mark a different one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TaskLine {
    pub label: SharedString,
    pub frame: usize,
    pub block: usize,
    pub count: usize,
    pub first: usize,
    pub lines: usize,
}

impl TaskLine {
    // The full-map renderer deliberately clips long frames and caps lines.
    // If the destination is outside that preview, show its source text as
    // a small overlay on its own frame without expanding the render budget.
    fn bounds(&self, drawing: &Drawing, base: Pos, z: f32) -> Option<(Bounds<Pixels>, bool)> {
        let item = drawing.items.get(self.frame)?;
        if drawing.items.len() != self.count || !matches!(item.kind, Kind::Text) {
            return None;
        }
        let count = item.label.lines().take(256).count();
        let frame = rect(base + item.position * z, item.size * z);
        let height = px((item.font * z).min(180.) * 1.25);
        let fallback = || {
            let width = frame.size.width.max(px(184.)).min(px(440.));
            // The preview text is vertically centered. Cover whole lines on
            // both sides so the caption doesn't leave two half-rows visible.
            let line = height.max(px(1.));
            let mut rows = (28. / f32::from(line)).ceil().max(1.) as usize;
            if rows % 2 != count % 2 {
                rows += 1;
            }
            let size = size(width, line * rows as f32);
            (
                Bounds::new(
                    point(
                        frame.center().x - size.width * 0.5,
                        frame.center().y - size.height * 0.5,
                    ),
                    size,
                ),
                true,
            )
        };
        if self.first >= count || item.label.lines().nth(self.first) != self.label.lines().next() {
            return Some(fallback());
        }
        let y = frame.center().y + height * (self.first as f32 - count as f32 * 0.5);
        let row = Bounds::new(
            point(frame.left(), y),
            size(
                frame.size.width,
                height * self.lines.min(count - self.first) as f32,
            ),
        );
        let visible = row.intersect(&frame);
        Some(if visible.size.height < height * 0.85 {
            fallback()
        } else {
            (visible, false)
        })
    }

    pub(crate) fn paint(
        &self,
        drawing: &Drawing,
        base: Pos,
        z: f32,
        pal: Palette,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let (row, caption) = self.bounds(drawing, base, z)?;
        let frame = drawing.items.get(self.frame)?;
        let turn = Turn::new(base + (frame.position + frame.size * 0.5) * z, frame.angle);
        let accent = pal.outline[0];
        if caption {
            turn.fill(row, rgb(pal.panel), w);
            let label = self
                .label
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or_default();
            let inset = Bounds::new(
                point(row.left() + px(8.), row.top()),
                size(row.size.width - px(12.), row.size.height),
            );
            text_at(
                turn,
                label,
                inset,
                16.,
                pal.text,
                false,
                TextAlign::Left,
                w,
                cx,
            );
        }
        turn.fill(row, rgba((accent << 8) | 48), w);
        let bar = Bounds::new(row.origin, size(px(2.), row.size.height.max(px(4.))));
        turn.fill(bar, rgb(accent), w);
        Some(turn.bounds(row))
    }
}

pub(super) fn drawing(
    d: Arc<Drawing>,
    images: Images,
    i: usize,
    width: f32,
    actual: bool,
    task: Option<TaskLine>,
    pal: Palette,
) -> Div {
    let fit = (width - 4.) / d.size.x;
    let direct = d.items.len() == 1 && matches!(d.items[0].kind, Kind::Table(_));
    let scale = if actual {
        1.
    } else if direct {
        fit.clamp(0.82, 1.)
    } else {
        fit.min(1.2).min(640. / d.size.y)
    };
    let scale = scale.min(65536. / d.size.x.max(d.size.y));
    let mut origin = d.origin;
    let mut span = d.size * scale;
    let mut scale = scale;
    // Keep an oversized canvas legible at the selected task. The full view
    // remains one click away, with no change to document or map coordinates.
    if !actual
        && let Some(task) = &task
        && let Some((row, _)) = task.bounds(&d, Pos::default(), 1.)
    {
        let width = (width - 4.).max(1.);
        scale = (16. / d.items[task.frame].font).clamp(0.1, 1.5);
        let extent = p(width, 280.) * (1. / scale);
        let mut center = pos(row.center());
        if f32::from(row.size.width) > extent.x {
            center.x = f32::from(row.left()) + extent.x * 0.45;
        }
        let frame = &d.items[task.frame];
        let turn = Turn::new(frame.position + frame.size * 0.5, frame.angle);
        origin = turn.map(center) - extent * 0.5;
        span = extent * scale;
    }
    let paper = d.paper.unwrap_or(pal.bg);
    let area = canvas(
        |_, _, _| (),
        move |bounds, _, w, cx| {
            w.with_content_mask(Some(ContentMask { bounds }), |w| {
                let base = pos(bounds.origin) - origin * scale;
                for item in &d.items {
                    draw_item(item, base, scale, &images, pal, w, cx)
                }
                if let Some(task) = &task {
                    task.paint(&d, base, scale, pal, w, cx);
                }
            });
        },
    )
    .w(px(span.x))
    .h(px(span.y))
    .flex_shrink_0();
    div()
        .bg(rgb(paper))
        .rounded_md()
        .border_1()
        .border_color(rgb(pal.line))
        .when(direct, |d| {
            d.w(px((span.x + 2.).min(width))).overflow_hidden()
        })
        .child(
            div()
                .id(("drawing", i))
                .w_full()
                .h(px(span.y.max(1.)))
                .overflow_x_scroll()
                .flex()
                .when(span.x < width - 3., |d| d.justify_center())
                .child(area),
        )
}

fn visible(w: &Window, b: Bounds<Pixels>) -> bool {
    let c = w.content_mask().bounds.intersect(&b);
    c.size.width > px(0.) && c.size.height > px(0.)
}
pub(crate) fn draw_item(
    item: &Item,
    base: Pos,
    z: f32,
    images: &Images,
    pal: Palette,
    w: &mut Window,
    cx: &mut App,
) {
    draw_item_at(item, None, base, z, images, pal, w, cx);
}

// Live transforms reuse the loaded page and its cells, fonts and attachments.
pub(crate) fn draw_item_at(
    item: &Item,
    pose: Option<(Pos, Pos, f32)>,
    base: Pos,
    z: f32,
    images: &Images,
    pal: Palette,
    w: &mut Window,
    cx: &mut App,
) {
    let (position, extent, angle) = pose.unwrap_or((item.position, item.size, item.angle));
    let a = base + position * z;
    let s = extent * z;
    let turn = Turn::new(a + s * 0.5, angle);
    let b = rect(a, s);
    let stroke = item.stroke.unwrap_or(if pal.bg == DARK.bg {
        0xd4d4d4
    } else {
        0x232323
    });
    let project = |uv| base + item.at(uv) * z;
    match &item.kind {
        Kind::Chart(data) => {
            if visible(w, turn.bounds(b)) {
                chart::paint(data, a, s, turn, z, pal, w, cx);
            }
            return;
        }
        Kind::Table(t) => {
            table(t, a, extent, turn, z, pal, w, cx);
            return;
        }
        Kind::Image(index) => {
            if !visible(w, turn.bounds(b)) {
                return;
            }
            if let Some(Some(img)) = images.get(*index)
                && crate::rotation::paint_image(
                    img,
                    b,
                    angle,
                    (6. * z).min(8.),
                    pose.is_some(),
                    w,
                    cx,
                )
            {
                return;
            }
            text_at(
                turn,
                &crate::tr("Изображение недоступно"),
                b,
                13.,
                pal.muted,
                false,
                TextAlign::Center,
                w,
                cx,
            );
            return;
        }
        Kind::Unsupported => {
            text(
                &crate::tr("Элемент недоступен"),
                b,
                13.,
                pal.muted,
                false,
                TextAlign::Center,
                w,
                cx,
            );
            return;
        }
        Kind::Text => {
            if let Some(fill) = item.fill {
                turn.fill(b, rgb(fill), w);
            }
        }
        Kind::Path {
            points,
            arrow,
            pen,
            profile,
            smooth,
        } => {
            if *pen {
                // A rotated pen fits in the circle through the four corners.
                // Some legacy files extend past their unit box. Don't cull
                // those based on the frame alone.
                let radius =
                    s.norm2().sqrt() * 0.5 + profile.max_radius(item.width) * z * 1.25 + 1.;
                let pad = p(radius, radius);
                if !visible(w, rect(a + s * 0.5 - pad, pad * 2.))
                    && points
                        .iter()
                        .all(|q| (0.0..=1.0).contains(&q.x) && (0.0..=1.0).contains(&q.y))
                {
                    return;
                }
            }
            if *pen && !matches!(profile, videron_map::stroke::Profile::Uniform) {
                let pts = item.path_points(points);
                if let Some(path) =
                    videron_map::stroke::brush_path(&pts, profile, item.width, base, z)
                {
                    w.paint_path(path, rgb(stroke));
                }
                return;
            }
            let pts: Vec<_> = points.iter().copied().map(project).collect();
            ink::line(item, pts, smooth, *pen, *arrow, z, stroke, w);
            return;
        }
        _ => {
            let mut outline = Vec::new();
            match item.kind {
                Kind::Ellipse => {
                    for n in 0..80 {
                        let (y, x) = (TAU * n as f32 / 80.).sin_cos();
                        outline.push(project(p(0.5 + x * 0.5, 0.5 + y * 0.5)));
                    }
                }
                Kind::Diamond(rounded) | Kind::Rect(rounded) => {
                    let corners = match item.kind {
                        Kind::Diamond(_) => [p(0.5, 0.), p(1., 0.5), p(0.5, 1.), p(0., 0.5)],
                        _ => [p(0., 0.), p(1., 0.), p(1., 1.), p(0., 1.)],
                    }
                    .map(project);
                    if rounded {
                        outline = videron_map::canvas_model::rounded_outline(corners, z);
                    } else {
                        outline.extend(corners);
                    }
                }
                _ => unreachable!(),
            }
            ink::shape(item, outline, z, stroke, w);
        }
    }
    let align = match item.align.as_str() {
        "left" if matches!(item.kind, Kind::Text) => TextAlign::Left,
        "right" if matches!(item.kind, Kind::Text) => TextAlign::Right,
        _ => TextAlign::Center,
    };
    styled_text(
        turn,
        &item.label,
        b,
        item.font * z,
        item.label_color.unwrap_or(stroke),
        false,
        item.font_family,
        align,
        w,
        cx,
    );
}
pub(crate) fn text(
    label: &str,
    b: Bounds<Pixels>,
    font_size: f32,
    color: u32,
    bold: bool,
    align: TextAlign,
    w: &mut Window,
    cx: &mut App,
) {
    text_at(
        Turn::new(Pos::default(), 0.),
        label,
        b,
        font_size,
        color,
        bold,
        align,
        w,
        cx,
    )
}
fn text_at(
    turn: Turn,
    label: &str,
    b: Bounds<Pixels>,
    font_size: f32,
    color: u32,
    bold: bool,
    align: TextAlign,
    w: &mut Window,
    cx: &mut App,
) {
    styled_text(turn, label, b, font_size, color, bold, 2, align, w, cx)
}

pub(crate) fn canvas_font(family: u64) -> &'static str {
    match family {
        1 | 5 => "Excalifont",
        3 | 8 if cfg!(windows) => "Consolas",
        3 | 8 => "monospace",
        _ => FONT,
    }
}

fn styled_text(
    turn: Turn,
    label: &str,
    b: Bounds<Pixels>,
    font_size: f32,
    color: u32,
    bold: bool,
    family: u64,
    align: TextAlign,
    w: &mut Window,
    cx: &mut App,
) {
    if label.is_empty() || font_size < 2. || !visible(w, turn.bounds(b)) {
        return;
    }
    let em = font_size.min(180.);
    let height = px(em * 1.25);
    let lines = label.lines().take(256).count();
    let mut y = b.center().y - height * (lines as f32 * 0.5);
    w.with_content_mask(
        Some(ContentMask {
            bounds: turn.bounds(b),
        }),
        |w| {
            for s in label.lines().take(256) {
                let line = &s[..s.floor_char_boundary(s.len().min(4096))];
                if !line.is_empty() && y + height >= b.origin.y && y <= b.bottom() {
                    let mut font = font(canvas_font(family));
                    if bold {
                        font.weight = FontWeight::SEMIBOLD
                    }
                    let run = TextRun {
                        len: line.len(),
                        font,
                        color: rgb(color).into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let shaped = w.text_system().shape_line(
                        line.to_owned().into(),
                        px(em),
                        std::slice::from_ref(&run),
                        None,
                    );
                    let x = match align {
                        TextAlign::Right => b.right() - shaped.width,
                        TextAlign::Center => b.center().x - shaped.width * 0.5,
                        _ => b.origin.x,
                    }
                    .max(b.origin.x);
                    if turn.active() {
                        turn.line(
                            &shaped,
                            &[],
                            &[run],
                            0,
                            pos(point(x, y)),
                            height.into(),
                            b,
                            w,
                            cx,
                        );
                    } else {
                        let _ = shaped.paint(point(x, y), height, TextAlign::Left, None, w, cx);
                    }
                }
                y += height;
            }
        },
    );
}

fn table(
    t: &Table,
    a: Pos,
    extent: Pos,
    turn: Turn,
    z: f32,
    pal: Palette,
    w: &mut Window,
    cx: &mut App,
) {
    let title = if t.show_name { 33. } else { 0. };
    let letters = if t.show_column_letters { 24. } else { 0. };
    let numbers = if t.show_row_numbers { 30. } else { 0. };
    let dx = ((extent.x - numbers) / t.cols as f32).max(72.);
    let dy = ((extent.y - title - letters) / t.rows as f32).max(26.);
    let width = dx * t.cols as f32 + numbers;
    let height = dy * t.rows as f32 + title + letters;
    let b = rect(a, p(width, height) * z);
    if !visible(w, turn.bounds(b)) {
        return;
    }
    let clip = turn.inverse().bounds(w.content_mask().bounds);
    let col = |x: Pixels| ((f32::from(x) - a.x) / z - numbers) / dx;
    let start_col = col(clip.left()).floor().max(0.) as usize;
    let end_col = (col(clip.right()).ceil().max(0.) as usize).min(t.cols);
    let first = (((f32::from(clip.top()) - a.y) / z - title - letters) / dy)
        .floor()
        .max(0.) as usize;
    let last = (((f32::from(clip.bottom()) - a.y) / z - title - letters) / dy)
        .ceil()
        .max(0.) as usize;
    turn.fill(b, rgb(pal.line), w);
    let mut cell = |x: f32,
                    y: f32,
                    width: f32,
                    height: f32,
                    label: &str,
                    shade: u32,
                    ink: u32,
                    bold: bool,
                    align: TextAlign,
                    em: f32| {
        let start = a + p(x, y) * z;
        let size = p(width, height) * z;
        let box_ = rect(start, size);
        if !visible(w, turn.bounds(box_)) {
            return;
        }
        if size.x > 1. && size.y > 1. {
            turn.fill(rect(start + p(0.5, 0.5), size - p(1., 1.)), rgb(shade), w);
        }
        let pad = p((8. * z).min(size.x * 0.18), 0.);
        text_at(
            turn,
            label,
            rect(start + pad, size - pad * 2.),
            em * z,
            ink,
            bold,
            align,
            w,
            cx,
        );
    };
    if t.show_name {
        cell(
            0.,
            0.,
            width,
            title,
            &t.name,
            pal.panel,
            pal.text,
            true,
            TextAlign::Left,
            14.,
        )
    }
    if t.show_column_letters {
        if numbers > 0. {
            cell(
                0.,
                title,
                numbers,
                letters,
                "",
                pal.panel,
                pal.muted,
                false,
                TextAlign::Left,
                11.,
            )
        }
        for c in start_col..end_col {
            cell(
                numbers + c as f32 * dx,
                title,
                dx,
                letters,
                &column(c),
                pal.panel,
                pal.muted,
                false,
                TextAlign::Center,
                11.,
            );
        }
    }
    for r in first..last.min(t.rows) {
        let y = title + letters + r as f32 * dy;
        if t.show_row_numbers {
            cell(
                0.,
                y,
                numbers,
                dy,
                &(r + 1).to_string(),
                pal.panel,
                pal.muted,
                false,
                TextAlign::Center,
                11.,
            )
        }
        for c in start_col..end_col {
            let data = t.cell(r, c);
            cell(
                numbers + c as f32 * dx,
                y,
                dx,
                dy,
                &data.text,
                if data.header {
                    if pal.bg == DARK.bg {
                        0x2a2a2a
                    } else {
                        0xe9eaee
                    }
                } else {
                    pal.bg
                },
                if data.error {
                    if pal.bg == DARK.bg {
                        0xff9595
                    } else {
                        0x9d302e
                    }
                } else {
                    pal.text
                },
                data.header,
                if data.right {
                    TextAlign::Right
                } else {
                    TextAlign::Left
                },
                14.,
            );
        }
    }
}
