//! Text is shaped once per layout. Selection, IME and hit testing use exactly
//! the same wrapped lines and byte boundaries as the paint pass.
use super::*;

#[path = "editor_paint/quick.rs"]
mod feed;

const PROSE_HEIGHT: f32 = 27.5;
pub(super) const QUICK_ROW_HEIGHT: f32 = feed::CHROME + PROSE_HEIGHT;

pub(super) struct Layout {
    pub bounds: Bounds<Pixels>,
    pub height: Pixels,
    lines: Vec<(usize, Pixels, WrappedLine)>,
    tags: Vec<tags::Tag>,
}
impl Layout {
    pub(super) fn click_tag(&self, down: Point<Pixels>, up: Point<Pixels>) -> Option<OpenTag> {
        if !self.bounds.contains(&up) {
            return None;
        }
        let byte = self.hit(up);
        self.tags.iter().find_map(|(range, value)| {
            if byte < range.start || byte > range.end {
                return None;
            }
            self.tag_rects(range)
                .into_iter()
                .find(|rect| rect.contains(&down) && rect.contains(&up))
                .map(|rect| OpenTag(value.clone(), rect))
        })
    }

    // A soft wrap belongs to the end of one visual row AND the start of
    // another. Never extend a tag's clickable area into blank space there.
    fn tag_rects(&self, span: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let index = self
            .lines
            .partition_point(|(start, _, _)| *start <= span.start);
        let Some((start, y, line)) = self.lines.get(index.saturating_sub(1)) else {
            return Vec::new();
        };
        let layout = &line.unwrapped_layout;
        let tag = span.start - start..span.end - start;
        let boundary = |wrap: &WrapBoundary| layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix].index;
        let first = line
            .wrap_boundaries
            .partition_point(|wrap| boundary(wrap) <= tag.start);
        let mut row_start = if first == 0 {
            0
        } else {
            boundary(&line.wrap_boundaries[first - 1])
        };
        let mut result = Vec::new();
        let ends = line.wrap_boundaries[first..]
            .iter()
            .map(boundary)
            .chain([line.len()]);
        for (i, end) in ends.enumerate() {
            let from = tag.start.max(row_start);
            let to = tag.end.min(end);
            if from < to {
                let left = layout.x_for_index(from);
                let right = layout.x_for_index(to);
                let offset = point(
                    left - layout.x_for_index(row_start),
                    *y + (i + first) as f32 * self.height,
                );
                result.push(Bounds::new(
                    self.bounds.origin + offset,
                    size((right - left).max(px(1.)), self.height),
                ));
            }
            if end >= tag.end {
                break;
            }
            row_start = end;
        }
        result
    }

    /// Links target the glyph under the pointer. The nearest caret may be
    /// inside a neighbouring run, or far from a click on a short wrapped row.
    pub(super) fn glyph(&self, pt: Point<Pixels>) -> Option<usize> {
        if !self.bounds.contains(&pt) {
            return None;
        }
        let at = pt - self.bounds.origin;
        let row = self.lines.partition_point(|(_, y, _)| *y <= at.y);
        let (start, y, line) = self.lines.get(row.checked_sub(1)?)?;
        let pos = point(at.x, at.y - *y);
        line.index_for_position(pos, self.height)
            .ok()
            .map(|idx| *start + idx)
    }

    pub fn hit(&self, point: Point<Pixels>) -> usize {
        let at = point - self.bounds.origin;
        let first = self.lines.partition_point(|(_, y, _)| *y <= at.y);
        let Some((start, y, line)) = self.lines.get(first.saturating_sub(1)) else {
            return 0;
        };
        let pos = gpui::point(
            at.x,
            (at.y - *y)
                .max(px(0.))
                .min(line.size(self.height).height - px(0.1)),
        );
        start
            + line
                .closest_index_for_position(pos, self.height)
                .unwrap_or_else(|i| i)
    }
    pub fn at(&self, index: usize) -> Point<Pixels> {
        let first = self.lines.partition_point(|(i, _, _)| *i <= index);
        let Some((start, y, line)) = self.lines.get(first.saturating_sub(1)) else {
            return self.bounds.origin;
        };
        let delta = line
            .position_for_index((index - start).min(line.len()), self.height)
            .unwrap_or_default();
        self.bounds.origin + point(delta.x, delta.y + *y)
    }
    pub fn rects(&self, r: Range<usize>) -> Vec<Bounds<Pixels>> {
        let (a, b) = (self.at(r.start), self.at(r.end));
        let mut y = a.y;
        let mut rects = vec![];
        while y <= b.y {
            let left = if y == a.y { a.x } else { self.bounds.origin.x };
            let right = if y == b.y { b.x } else { self.bounds.right() };
            rects.push(Bounds::new(
                point(left, y + px(2.)),
                size((right - left).max(px(1.5)), self.height - px(4.)),
            ));
            y += self.height;
        }
        rects
    }
}

pub(super) fn rich_run(run: &Value, len: usize, kind: &str, done: bool, p: Palette) -> TextRun {
    let mut face = font(if kind == "code" {
        if cfg!(windows) {
            "Consolas"
        } else {
            "monospace"
        }
    } else {
        FONT
    });
    if matches!(kind, "heading" | "subheading") {
        face.weight = FontWeight::SEMIBOLD
    }
    if run["bold"] == true {
        face = face.bold()
    }
    if run["italic"] == true {
        face = face.italic()
    }
    let link = run["href"].is_string() || run["folderPath"].is_string();
    let swatch = run["color"]
        .as_str()
        .filter(|hex| hex.len() == 7 && hex.starts_with('#'))
        .and_then(|hex| videron_map::ink_color::parse_hex(bar::display_color(hex, p)));
    let color = if done {
        p.muted
    } else {
        swatch.unwrap_or(if link {
            p.outline[1]
        } else if kind == "quote" {
            p.muted
        } else {
            p.text
        })
    };
    TextRun {
        len,
        font: face,
        color: rgb(color).into(),
        background_color: None,
        underline: (link || run["underline"] == true).then(|| UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        strikethrough: done.then(|| StrikethroughStyle {
            thickness: px(1.),
            ..Default::default()
        }),
    }
}

impl Editor {
    pub(super) fn hit_text(&self, pt: Point<Pixels>) -> Option<Pos> {
        let (row, line) = self
            .rows
            .iter()
            .filter_map(|(&i, l)| self.positions.contains_key(&i).then_some((i, l)))
            .min_by_key(|(_, l)| {
                (l.bounds.origin.y - pt.y)
                    .max(pt.y - l.bounds.bottom())
                    .max(px(0.))
            })?;
        Some(Pos {
            row,
            byte: line.hit(pt),
        })
    }
    fn paint_row(
        &mut self,
        row: usize,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let quick = self.is_quick();
        let handle = (quick && self.quick_handle == Some(row))
            || self.grip.focused == Some(row)
            || self.body_focus(w) == Some(row);
        let Some(l) = self.rows.get_mut(&row) else {
            return;
        };
        l.bounds = bounds;
        let p = self.pal;
        let a = self.doc.caret.min(self.doc.anchor);
        let b = self.doc.caret.max(self.doc.anchor);
        let focus = self.doc.caret;
        if focus.row == row && self.reveal {
            self.reveal = false;
            let rect = if self.windowed.list.is_some() {
                self.viewport
            } else {
                self.scroll.bounds()
            };
            let y = l.at(focus.byte).y;
            let search = self
                .destination
                .as_ref()
                .is_some_and(|target| target.search.is_some());
            let context = (rect.size.height * 0.28).min(px(86.));
            let shift = if search && (y < rect.top() + context || y + l.height > rect.bottom()) {
                rect.top() + context - y
            } else if quick
                && (handle || y == bounds.top())
                && bounds.top() - px(feed::LEAD) < rect.top()
            {
                rect.top() + px(feed::LEAD) - bounds.top()
            } else if y < rect.origin.y {
                rect.origin.y - y + px(16.)
            } else if y + l.height > rect.bottom() {
                rect.bottom() - y - l.height - px(16.)
            } else {
                px(0.)
            };
            if shift != px(0.) && rect.size.height > px(0.) {
                self.windowed.scroll(&self.scroll, shift);
                w.request_animation_frame();
            }
        }
        if bounds.bottom() < px(0.) || bounds.origin.y > w.viewport_size().height {
            return;
        }
        if let Some(target) = &self.destination
            && let Some(start) = target.row
            && (start..=target.end.map_or(start, |end| end.row)).contains(&row)
        {
            let rects = match &target.span {
                None => vec![bounds],
                Some(span) => {
                    if let Some(end) = target.end {
                        let from = if row == start { span.start } else { 0 };
                        let to = if row == end.row { end.byte } else { usize::MAX };
                        l.rects(from..to)
                    } else {
                        l.tag_rects(span)
                    }
                }
            };
            for rect in rects {
                w.paint_quad(fill(
                    rect,
                    rgba((p.outline[0] << 8) | (54. * target.opacity).round() as u32),
                ));
                #[cfg(feature = "screenshots")]
                if let Some(location) = &target.search {
                    crate::library_checks::painted_search_match(
                        location,
                        rect,
                        w.content_mask().bounds,
                        target.opacity,
                    );
                }
            }
        }
        if self.whole_copy.is_some() {
            // Paint only visible lines. Expanding one rectangle per wrapped
            // line of a very large code block would stall the UI on Ctrl+A.
            let clip = w.content_mask().bounds;
            let from = l.hit(point(bounds.left(), clip.top() - l.height));
            let to = l.hit(point(bounds.right(), clip.bottom() + l.height));
            for r in l.rects(from..to) {
                w.paint_quad(fill(r, rgba((p.outline[1] << 8) | 86)));
            }
        } else if a != b && (a.row..=b.row).contains(&row) {
            let from = if row == a.row { a.byte } else { 0 };
            let to = if row == b.row { b.byte } else { usize::MAX };
            for r in l.rects(from..to) {
                w.paint_quad(fill(r, rgba((p.outline[1] << 8) | 86)));
            }
        }
        let clip = w.content_mask().bounds;
        let hits = &self.finder.hits;
        if !hits.is_empty() {
            // A single code block can contain thousands of hits. Bisect by the
            // end, so a match starting above the viewport is still highlighted.
            let (mut from, mut to) = (0, usize::MAX);
            if hits.len() > 128 && bounds.size.height > clip.size.height {
                from = l.hit(point(bounds.left(), clip.top() - l.height));
                to = l.hit(point(bounds.right(), clip.bottom() + l.height));
            }
            let first = hits.partition_point(|(_, end)| *end < Pos { row, byte: from });
            for (start, end) in hits[first..]
                .iter()
                .take_while(|(s, _)| s.row == row && s.byte <= to)
            {
                for r in l.rects(start.byte.max(from)..end.byte.min(to)) {
                    w.paint_quad(fill(r, rgba((p.outline[3] << 8) | 80)));
                }
            }
        }
        // Wrapped hard lines have increasing y offsets. Keep one extra
        // line on either edge for glyphs that extend past their line box.
        let first = l
            .lines
            .partition_point(|(_, y, _)| bounds.top() + *y < clip.top())
            .saturating_sub(1);
        for (_, y, line) in &l.lines[first..] {
            if bounds.top() + *y > clip.bottom() + l.height {
                break;
            }
            let _ = line.paint(
                bounds.origin + point(px(0.), *y),
                l.height,
                TextAlign::Left,
                None,
                w,
                cx,
            );
        }
        if focus.row == row {
            if let Some(mark) = &self.marked
                && mark.row == row
                && mark.revision == self.doc.revision()
            {
                for mut rect in l.rects(mark.bytes.clone()) {
                    rect.origin.y = rect.bottom();
                    rect.size.height = px(1.);
                    w.paint_quad(fill(rect, rgb(p.highlight)));
                }
            }
            if !handle
                && a == b
                && self.focus.is_focused(w)
                && self.copy_to.is_none()
                && self.whole_copy.is_none()
            {
                let caret = l.rects(a.byte..a.byte)[0];
                w.paint_quad(fill(caret, rgb(p.highlight)));
            }
        }
        if let Some(to) = self.copy_to.or(match self.drag {
            Some(Drag::Text(_, to)) => to,
            _ => None,
        }) && to.row == row
        {
            let mut r = l.rects(to.byte..to.byte)[0];
            r.size.width = px(2.5);
            w.paint_quad(fill(r, rgb(p.outline[1])));
        }
    }

    fn task_button(&self, row: usize, cancel: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.pal;
        let state = self.doc.body[row]["taskState"].as_str();
        let checked = state == Some(if cancel { "cancelled" } else { "done" });
        let color = if cancel { p.outline[3] } else { p.outline[2] };
        let action = if cancel {
            "cancel-task"
        } else {
            "complete-task"
        };
        let button = div()
            .id((action, row))
            .flex()
            .justify_center()
            .items_center()
            .size(px(16.))
            .mt(px(6.))
            .mr(px(6.))
            .cursor_pointer()
            .border_1()
            .rounded(px(4.))
            .border_color(rgb(if checked { color } else { p.muted }))
            .when(checked, |d| d.bg(rgb(color)))
            .text_color(rgb(if checked { p.bg } else { p.muted }))
            .text_size(px(13.))
            .hover(move |d| d.border_color(rgb(color)))
            .child(if cancel {
                "×"
            } else if checked {
                "✓"
            } else {
                ""
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _, w, cx| {
                    cx.stop_propagation();
                    v.focus.focus(w, cx);
                    v.doc.task(row, cancel);
                    v.changed(cx);
                }),
            );
        #[cfg(feature = "screenshots")]
        let button =
            crate::library_checks::watch_filter(button.relative(), format!("{action}-{row}"));
        button
    }
    pub(super) fn prose(
        &mut self,
        row: usize,
        marker: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.pal;
        let quick = self.is_quick();
        let block = &self.doc.body[row];
        let kind = block["type"].as_str().unwrap_or_default();
        let (fontsize, lh) = match kind {
            "heading" => (28., 37.),
            "subheading" => (21., 30.),
            "code" => (15., 23.),
            _ => (16., PROSE_HEIGHT),
        };
        let text = self.doc.text(row);
        let done = !quick && matches!(block["taskState"].as_str(), Some("done" | "cancelled"));
        let mut runs = if kind == "code" {
            crate::editor_code::code_runs(block, p)
        } else {
            Vec::new()
        };
        if kind != "code" {
            for run in block["runs"].as_array().into_iter().flatten() {
                let len = run["text"].as_str().map_or(0, str::len);
                if len > 0 {
                    runs.push(rich_run(run, len, kind, done, p))
                }
            }
        }
        if runs.iter().map(|r| r.len).sum::<usize>() != text.len() {
            runs = vec![rich_run(&Value::Null, text.len(), kind, done, p)];
        }
        let tags = if kind != "code" && text.contains('#') {
            videron_map::note_tags::block_tag_ranges(block, &text)
        } else {
            Vec::new()
        };
        let runs = tags::decorate(runs, &tags, p);
        let indent = if quick {
            0.
        } else {
            block["indent"].as_u64().unwrap_or(0).min(8) as f32 * 22.
        };
        let style = block["listStyle"].as_str().unwrap_or_default();
        let task = !quick && matches!(style, "task" | "task-choice");
        let lead = if task {
            if style == "task" { 22. } else { 44. }
        } else if marker.is_empty() {
            0.
        } else {
            (marker.len() as f32 * 9. + 6.).max(24.)
        };
        let inset = match kind {
            "quote" => 16.,
            "code" => 26.,
            _ => 0.,
        };
        let width = (self.content_width() - indent - lead - inset).max(64.);
        let placeholder = text.is_empty() && (quick || self.doc.body.len() == 1 || kind == "code");
        let lines = w
            .text_system()
            .shape_text(text.into(), px(fontsize), &runs, Some(px(width)), None)
            .unwrap_or_default();
        let mut start = 0;
        let mut height = px(0.);
        let mut layout = Layout {
            bounds: Default::default(),
            height: px(lh),
            lines: vec![],
            tags,
        };
        for line in lines {
            let offset = start;
            start += line.text.len() + 1;
            let top = height;
            height += line.size(px(lh)).height;
            layout.lines.push((offset, top, line));
        }
        let has_tags = !layout.tags.is_empty();
        // Vertical caret movement may need a neighbouring line before it
        // has been painted. Its exact height and local x are already known.
        let left = self.viewport.center().x - px(self.content_width() * 0.5);
        let start = if kind == "code" {
            inset * 0.5
        } else {
            indent + inset
        };
        layout.bounds = Bounds::new(
            point(left + px(start + lead), px(0.)),
            size(px(width), height.max(px(lh))),
        );
        self.rows.insert(row, layout);
        let owner = cx.entity();
        let measure = owner.clone();
        let field = div()
            .id(("paragraph", row))
            .relative()
            .w(px(width))
            .h(height.max(px(lh)))
            .cursor(CursorStyle::IBeam)
            .when(placeholder, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .line_height(px(lh))
                        .text_size(px(fontsize))
                        .text_color(rgb(p.muted))
                        .child(crate::tr(if quick {
                            "Текст записи"
                        } else if kind == "code" {
                            "Код"
                        } else {
                            "Начните писать…"
                        })),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &MouseDownEvent, w, cx| v.press_text(row, e, w, cx)),
            )
            .child(
                canvas(
                    move |bounds, w, cx| {
                        if !has_tags || !bounds.intersects(&w.content_mask().bounds) {
                            return Vec::new();
                        }
                        measure.update(cx, |v, _| {
                            let mut hits = Vec::new();
                            if let Some(line) = v.rows.get_mut(&row) {
                                line.bounds = bounds;
                                for (span, _) in &line.tags {
                                    for rect in line.tag_rects(span) {
                                        hits.push(w.insert_hitbox(rect, HitboxBehavior::Normal));
                                    }
                                }
                            }
                            hits
                        })
                    },
                    move |bounds, hits, w, cx| {
                        for hit in hits {
                            w.set_cursor_style(CursorStyle::PointingHand, &hit);
                        }
                        owner.update(cx, |v, cx| v.paint_row(row, bounds, w, cx))
                    },
                )
                .absolute()
                .inset_0(),
            );
        div()
            .flex()
            .flex_col()
            .w_full()
            .pl(px(indent))
            .when(kind == "quote", |d| {
                d.border_l_2()
                    .pl(px(indent + 14.))
                    .border_color(rgb(p.muted))
            })
            .when(kind == "code", |d| {
                d.rounded_md()
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.panel))
                    .px_3()
                    .py_2()
                    .child(self.code_header(row, cx))
            })
            .child(
                div()
                    .flex()
                    .items_start()
                    .when(task, |d| {
                        d.child(self.task_button(row, false, cx))
                            .when(style == "task-choice", |d| {
                                d.child(self.task_button(row, true, cx))
                            })
                    })
                    .when(!task && !marker.is_empty(), |d| {
                        d.child(
                            div()
                                .w(px(lead))
                                .text_size(px(16.))
                                .text_color(rgb(p.muted))
                                .line_height(px(lh))
                                .child(marker),
                        )
                    })
                    .child(field),
            )
            .into_any_element()
    }
}
impl Editor {
    pub(super) fn block(
        &mut self,
        row: usize,
        marker: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.pal;
        let text = editable(&self.doc.body[row]);
        let compact = !marker.is_empty();
        let kind = self.doc.body[row]["type"].as_str().unwrap_or_default();
        let heading = matches!(kind, "heading" | "subheading");
        let body = if text {
            self.prose(row, marker, w, cx)
        } else {
            self.widget(row, p, w, cx)
        };
        let owner = cx.entity();
        let button = |key: &'static str, label: &'static str| {
            div()
                .id((key, row))
                .size(px(19.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .cursor_pointer()
                .text_color(rgb(p.muted))
                .hover(move |d| d.bg(rgb(p.active)).text_color(rgb(p.text)))
                .child(label)
        };
        let drag = match self.drag {
            Some(Drag::Block(a, b)) if a != b && b == row => Some(b > a),
            _ if self.block_to.is_some_and(|(_, at)| at == row) => Some(false),
            _ if self.block_to.is_some_and(|(_, at)| at == row + 1)
                && row + 1 == self.doc.body.len() =>
            {
                Some(true)
            }
            _ => None,
        };
        let outer = div()
            .relative()
            .flex_shrink_0()
            .group("edit-row")
            .when(
                !text
                    && self
                        .destination
                        .as_ref()
                        .is_some_and(|t| t.row == Some(row)),
                |d| {
                    d.rounded_md().bg(rgba(
                        (p.outline[0] << 8)
                            | (42. * self.destination.as_ref().map_or(1., |v| v.opacity)).round()
                                as u32,
                    ))
                },
            )
            .flex()
            .items_start()
            .child(
                canvas(
                    |_, _, _| (),
                    move |rect, _, w, cx| {
                        owner.update(cx, |v, _| {
                            v.positions.insert(row, rect);
                            v.reveal_tab_row(row, rect, w);
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        // The extra padding belongs to the target row, including its hit
        // area. A stationary pointer in the gap must not pick another row.
        let top = if !self.is_quick() && heading && row > 0 {
            12.
        } else {
            0.
        };
        let bottom = if self.is_quick() {
            0.
        } else if compact {
            2.
        } else {
            9.
        };
        let outer = outer
            .pt(px(top
                + if drag == Some(false) {
                    feedback::GAP
                } else {
                    0.
                }))
            .pb(px(bottom
                + if drag == Some(true) {
                    feedback::GAP
                } else {
                    0.
                }));
        let landed = self
            .feedback
            .highlight
            .filter(|(target, _)| *target == row && drag.is_none() && self.drag.is_none());
        let outer = outer.when_some(landed, |d, (_, opacity)| {
            d.child(
                div()
                    .absolute()
                    .left(px(41.))
                    .right(px(41.))
                    .top_0()
                    .bottom_0()
                    .rounded_md()
                    .bg(rgba((p.outline[1] << 8) | 24))
                    .opacity(opacity)
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .max_h(px(32.))
                            .w(px(2.))
                            .rounded_sm()
                            .bg(rgb(p.outline[1])),
                    ),
            )
        });
        let insertion = |d: Div, below: bool| {
            let inset = px((feedback::GAP - feedback::LINE) * 0.5);
            let line = div()
                .absolute()
                .left(px(44.))
                .right(px(44.))
                .h(px(feedback::LINE))
                .when(below, |d| d.bottom(inset))
                .when(!below, |d| d.top(inset))
                .rounded_sm()
                .bg(rgb(p.outline[1]));
            #[cfg(feature = "screenshots")]
            let line = crate::library_checks::watch_filter(line, "editor-drop-line");
            d.child(line)
        };
        if self.is_quick() {
            return outer
                .justify_center()
                .child(self.quick_entry(row, body, cx))
                .when_some(drag, insertion);
        }
        let focused = self.grip.focused == Some(row);
        let active =
            focused || matches!(self.menu, Some(Menu::Block(i) | Menu::Image(i)) if i == row);
        outer
            .child(
                div()
                    .when(!active, |d| {
                        d.invisible().group_hover("edit-row", |d| d.visible())
                    })
                    .flex()
                    .mt_1()
                    .w(px(46.))
                    .flex_shrink_0()
                    .child(button("before", "＋").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            cx.stop_propagation();
                            v.focus.focus(w, cx);
                            v.doc.insert_paragraph(row);
                            v.changed(cx);
                        }),
                    ))
                    .child(
                        button("grip", "⠿")
                            .role(accesskit::Role::Button)
                            .aria_label(crate::tr("Переместить блок"))
                            .cursor(CursorStyle::OpenHand)
                            .tooltip(move |_, cx| {
                                cx.new(|_| {
                                    crate::library_tools::Hint(
                                        "Перетащите блок или откройте меню   Shift+F10",
                                        p,
                                    )
                                })
                                .into()
                            })
                            .when(active, |d| {
                                d.bg(rgb(p.active)).text_color(rgb(p.outline[1]))
                            })
                            .when(focused, |d| {
                                d.on_mouse_down_out(cx.listener(|v, _, _, cx| {
                                    v.grip.focused = None;
                                    cx.notify();
                                }))
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                                    v.resume(w, cx);
                                    v.grip.click = Some(e.position);
                                    v.drag = Some(Drag::Block(row, row));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(self.content_width()))
                    .min_w_0()
                    .child(body)
                    .when(self.body_focus(w) == Some(row), |d| {
                        // Overlay the ring so a change of focus never reflows text.
                        d.relative().child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(px(-3.))
                                .right(px(-3.))
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(p.accent())),
                        )
                    }),
            )
            .child(
                div()
                    .invisible()
                    .group_hover("edit-row", |d| d.visible())
                    .pl_2()
                    .mt_1()
                    .w(px(46.))
                    .flex_shrink_0()
                    .child(button("remove", "×").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            v.focus.focus(w, cx);
                            v.doc.remove(row);
                            v.changed(cx);
                            cx.stop_propagation();
                        }),
                    )),
            )
            .when_some(drag, insertion)
    }
}
