use super::*;
use crate::editor_doc::Pos as Caret;
use crate::rotation::Turn;
use std::borrow::Cow;
use videron_map::canvas_find::{Field, Hit};

fn body(item: &Value) -> Cow<'_, [Value]> {
    if let Some(raw) = item["folderPath"].as_str() {
        // Keep the link label bound to its destination, even for imported
        // text with an unrelated body. Never draw the full local path.
        return Cow::Owned(vec![json!({"type":"paragraph","runs":[
            {"text":files::folder_label(raw),"folderPath":""}
        ]})]);
    }
    if let Some(b) = item["body"].as_array()
        && !b.is_empty()
    {
        return Cow::Borrowed(b);
    }
    item["text"]
        .as_str()
        .unwrap_or("")
        .split('\n')
        .map(|s| json!({"type":"paragraph","runs":[{"text":s}]}))
        .collect::<Vec<_>>()
        .into()
}
fn update_text(item: &mut Value, body: &[Value]) {
    item["text"] = body
        .iter()
        .map(block_text)
        .collect::<Vec<_>>()
        .join("\n")
        .into();
    item["body"] = Value::Array(body.to_vec());
}
struct Row {
    bytes: usize,
    y: f32,
    height: f32,
    step: f32,
    left: f32,
    lead: f32,
    align: TextAlign,
    marker: String,
    runs: Vec<TextRun>,
    lines: Vec<WrappedLine>,
}
impl Row {
    /// Match GPUI's per-wrap offsets when searching, hit-testing or rotating.
    fn shift(&self, line: &WrappedLine, wrap: usize) -> f32 {
        if self.align == TextAlign::Left {
            return 0.;
        }
        let data = &line.unwrapped_layout;
        let edge = |n| {
            line.wrap_boundaries
                .get(n)
                .map_or(data.width, |b: &WrapBoundary| {
                    data.runs[b.run_ix].glyphs[b.glyph_ix].position.x
                })
        };
        let start = if wrap == 0 { px(0.) } else { edge(wrap - 1) };
        let free = f32::from(line.wrap_width.unwrap_or(data.width) - (edge(wrap) - start));
        if self.align == TextAlign::Center {
            free * 0.5
        } else {
            free
        }
    }
}

pub(super) fn fit_text(el: &mut Value, pal: Palette, w: &mut Window) -> bool {
    let (_, height) = rows(el, &body(el), pal, 1., w);
    if height <= wh(el).y {
        return false;
    }
    let size = p(cm::object_size(el).x, height.ceil());
    cm::resize_from_origin(el, size);
    true
}

// Measure each changed frame just once, even when replacing many occurrences
// across multiple paragraphs. Preserve the upper left corner after rotation.
pub(super) fn fit_replacements(
    board: &mut Value,
    before: &Value,
    targets: &[Hit],
    pal: Palette,
    w: &mut Window,
) {
    let mut grew = false;
    for group in targets.chunk_by(|a, b| a.index == b.index) {
        let hit = &group[0];
        if !matches!(hit.field, Field::Body(_) | Field::Text) {
            continue;
        }
        let el = &mut board["elements"][hit.index];
        if *el != before["elements"][hit.index] {
            grew |= fit_text(el, pal, w);
        }
    }
    if grew {
        cm::refresh_bindings(board)
    }
}

fn rows(el: &Value, b: &[Value], pal: Palette, z: f32, w: &mut Window) -> (Vec<Row>, f32) {
    let width = cm::object_size(el).x;
    let base = if el["fontSize"].is_number() {
        num(&el["fontSize"]).clamp(8., 128.)
    } else {
        16.
    };
    let plain =
        el["frameBackground"] == "none" && el["frameBorder"] == "none" && el["body"].is_null();
    let inset = if plain { 0. } else { 10. };
    let spacing = if plain {
        el["lineHeight"].as_f64().unwrap_or(1.25).clamp(0.9, 3.) as f32
    } else {
        1.42
    };
    let align = match el["textAlign"].as_str() {
        Some("center") => TextAlign::Center,
        Some("right") => TextAlign::Right,
        _ => TextAlign::Left,
    };
    let family = crate::document_paint::canvas_font(el["fontFamily"].as_u64().unwrap_or(2));
    let mut y = inset;
    let mut number = 0;
    let mut rows = vec![];
    for block in b {
        let kind = block["type"].as_str().unwrap_or("paragraph");
        let done = matches!(block["taskState"].as_str(), Some("done" | "cancelled"));
        let size = base
            * match kind {
                "heading" => 1.65,
                "subheading" => 1.3,
                _ => 1.,
            };
        let step = size * spacing;
        let left = inset + block["indent"].as_f64().unwrap_or(0.).clamp(0., 8.) as f32 * 20.;
        let style = block["listStyle"].as_str().unwrap_or_default();
        if matches!(style, "decimal" | "parenthesis") {
            number += 1
        } else {
            number = 0
        }
        let (lead, marker) = match style {
            "task" => (23., String::new()),
            "task-choice" => (45., String::new()),
            "bullet" => (18., "•".into()),
            "decimal" => (28., format!("{number}.")),
            "parenthesis" => (28., format!("{number})")),
            _ => (0., String::new()),
        };
        let text = block_text(block);
        let bytes = text.len();
        let mut runs = block["runs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|run| {
                let len = run["text"].as_str()?.len();
                (len > 0).then(|| rich_run(run, len, kind, done, pal))
            })
            .collect::<Vec<_>>();
        if runs.iter().map(|r| r.len).sum::<usize>() != text.len() {
            runs = vec![rich_run(&Value::Null, text.len(), kind, done, pal)];
        }
        if kind != "code" {
            for run in &mut runs {
                run.font.family = family.into();
            }
        }
        let lines = w
            .text_system()
            .shape_text(
                text.into(),
                px((size * z).max(0.5)),
                &runs,
                Some(px(((width - inset - left - lead) * z).max(4.))),
                None,
            )
            .unwrap_or_default();
        let height = if kind == "image" {
            // Reserve a deterministic slot before the background decoder returns.
            let width = (width - inset - left).max(1.);
            let width = Editor::picture_width(block).map_or(width, |n| width.min(n as f32));
            (width * 0.6).clamp(48., 360.)
        } else {
            lines
                .iter()
                .map(|line| f32::from(line.size(px(step * z)).height) / z)
                .sum::<f32>()
                .max(step)
        };
        // A system font can have a taller ascent than the one Excalidraw
        // used to size the object. Reserve room below its baseline for the
        // descenders, without changing line spacing or the stored bounds.
        let lift = if plain && let Some(line) = lines.first() {
            let metrics = &line.unwrapped_layout;
            let half_leading = (step - f32::from(metrics.ascent + metrics.descent) / z) * 0.5;
            (size * 0.06 - half_leading).clamp(0., size * 0.125)
        } else {
            0.
        };
        rows.push(Row {
            bytes,
            y: y - lift,
            height,
            step,
            left,
            lead,
            align,
            marker,
            runs,
            lines: lines.into_vec(),
        });
        y += height
            + if plain {
                0.
            } else if style.is_empty() {
                6.
            } else {
                2.
            };
    }
    (rows, y + inset)
}

// Positions in the search model are UTF-8 bytes. WrappedLine uses a separate
// coordinate system for each hard line and one shared layout for soft wraps.
fn frame_match(layout: &[Row], hit: &Hit, extent: Pos, z: f32) -> (f32, Vec<Bounds<Pixels>>) {
    let mut marks = vec![];
    // A regex anchor has no width. Give it a caret at either edge of a line.
    let empty = hit.range.is_empty();
    let past = |at| at > hit.range.end || (!empty && at == hit.range.end);
    let mut start = 0;
    for (row, line) in layout.iter().enumerate() {
        if let Field::Body(target) = hit.field {
            if row != target {
                continue;
            }
        } else if start + line.bytes < hit.range.start
            || (!empty && start + line.bytes == hit.range.start)
        {
            start += line.bytes + 1;
            continue;
        }
        if past(start) {
            break;
        }
        let left = (line.left + line.lead) * z;
        let mut y = line.y * z;
        let step = line.step * z;
        for hard in &line.lines {
            if past(start) {
                break;
            }
            let data = &hard.unwrapped_layout;
            let from = hit.range.start.saturating_sub(start);
            let to = hit.range.end.saturating_sub(start).min(hard.len());
            if from < to || (empty && from <= hard.len()) {
                let wrap = |b: &WrapBoundary| &data.runs[b.run_ix].glyphs[b.glyph_ix];
                let boundaries = &hard.wrap_boundaries;
                let first = boundaries.partition_point(|b| wrap(b).index <= from);
                let mut anchor = if first == 0 {
                    px(0.)
                } else {
                    wrap(&boundaries[first - 1]).position.x
                };
                let mut x = data.x_for_index(from);
                let end_x = data.x_for_index(to);
                for n in first..=boundaries.len() {
                    let edge = boundaries.get(n).map(wrap);
                    let last = edge.is_none_or(|g| g.index >= to);
                    let end = if last {
                        end_x
                    } else {
                        edge.unwrap().position.x
                    };
                    let mark = rect(
                        p(
                            left + line.shift(hard, n) + f32::from(x - anchor),
                            y + step * n as f32,
                        ),
                        p(f32::from(end - x).max(1.), step),
                    );
                    marks.push(mark);
                    if last {
                        break;
                    }
                    anchor = end;
                    x = end;
                }
            }
            start += hard.text.len() + 1;
            y += f32::from(hard.size(px(step)).height);
        }
        if matches!(hit.field, Field::Body(_)) {
            break;
        }
    }
    // Reveal a result below a fixed-height frame without changing the note.
    // The caret hit test uses exactly this temporary scroll offset as well.
    let scroll = match (marks.first(), marks.last()) {
        (Some(first), Some(last)) if f32::from(last.bottom()) > extent.y => {
            let top = f32::from(first.top());
            let bottom = f32::from(last.bottom());
            if bottom - top <= extent.y {
                (top + bottom - extent.y) * 0.5
            } else {
                (f32::from(first.center().y) - extent.y * 0.5).max(0.)
            }
        }
        _ => 0.,
    };
    let clip = rect(Pos::default(), extent);
    marks.retain_mut(|m| {
        m.origin.y -= px(scroll);
        *m = m.intersect(&clip);
        m.size.width > px(0.) && m.size.height > px(0.)
    });
    (scroll / z, marks)
}

pub(super) fn find_frame_bounds(
    el: &Value,
    hit: &Hit,
    pal: Palette,
    w: &mut Window,
) -> Option<Bounds<Pixels>> {
    let (layout, _) = rows(el, &body(el), pal, 1., w);
    let (_, marks) = frame_match(&layout, hit, cm::object_size(el), 1.);
    marks.into_iter().reduce(|a, b| a.union(&b))
}

fn task_box(turn: Turn, r: Bounds<Pixels>, on: bool, cancel: bool, pal: Palette, w: &mut Window) {
    let color = if on {
        if cancel { pal.outline[3] } else { 0x4ea97d }
    } else {
        pal.muted
    };
    turn.quad(
        r,
        3.,
        if on {
            rgba((color << 8) | 255)
        } else {
            rgba(0)
        },
        1.,
        rgb(color),
        w,
    );
    if on {
        let at = |x, y| turn.point(r.origin + point(r.size.width * x, r.size.height * y));
        let mut path = PathBuilder::stroke(px(1.6));
        if cancel {
            path.move_to(at(0.28, 0.28));
            path.line_to(at(0.72, 0.72));
            path.move_to(at(0.72, 0.28));
            path.line_to(at(0.28, 0.72));
        } else {
            path.move_to(at(0.2, 0.52));
            path.line_to(at(0.43, 0.75));
            path.line_to(at(0.81, 0.26));
        }
        if let Ok(path) = path.build() {
            w.paint_path(path, rgb(0xffffff))
        }
    }
}
impl Editor {
    pub(super) fn frame_caret_at(&self, i: usize, world: Pos, w: &mut Window) -> Option<Caret> {
        let el = self.object(i);
        let local = cm::local_point(el, world);
        if local.x < 8. || local.x > cm::object_size(el).x - 8. {
            return None;
        }
        let z = self.state().camera.zoom;
        let (lines, _) = rows(el, &body(el), self.pal, z, w);
        let y = local.y + self.frame_reveal(i, &lines, cm::object_size(el), z).0;
        let (row, line) = lines
            .iter()
            .enumerate()
            .find(|(_, line)| y >= line.y && y < line.y + line.height)?;
        // Hit-test the original shaped line. The floating editor has a different
        // width and can wrap the same paragraph at different characters.
        let mut at = pt(p(local.x - line.left - line.lead, y - line.y) * z);
        let step = px(line.step * z);
        let mut byte = 0;
        for l in &line.lines {
            let height = l.size(step).height;
            if at.y < height {
                let wrap = (f32::from(at.y) / f32::from(step)) as usize;
                at.x -= px(line.shift(l, wrap));
                byte += l.closest_index_for_position(at, step).unwrap_or_else(|i| i);
                break;
            }
            byte += l.text.len() + 1;
            at.y -= height;
        }
        Some(Caret { row, byte })
    }
    fn frame_reveal(
        &self,
        i: usize,
        layout: &[Row],
        extent: Pos,
        z: f32,
    ) -> (f32, Vec<Bounds<Pixels>>) {
        if let Some(hit) = self.active_match(i) {
            return frame_match(layout, hit, extent * z, z);
        }
        let scroll = self
            .state()
            .task
            .filter(|(k, _)| *k == i)
            .and_then(|(_, k)| layout.get(k))
            .map_or(0., |row| (row.y + row.step - extent.y * 0.52).max(0.));
        (scroll, Vec::new())
    }
    pub(super) fn paint_frame(
        &mut self,
        i: usize,
        preview: Option<&Value>,
        base: Pos,
        z: f32,
        slots: &[(usize, usize)],
        images: &[Option<std::sync::Arc<RenderImage>>],
        w: &mut Window,
        cx: &mut App,
    ) {
        let el = self.object(i);
        let pose = preview.unwrap_or(el);
        let at = base + xy(pose) * z;
        let size = cm::object_size(pose) * z;
        let r = rect(at, size);
        let turn = Turn::new(at + size * 0.5, num(&pose["angle"]));
        let mask = turn.bounds(r);
        if !mask.intersects(&w.content_mask().bounds) {
            return;
        }
        let transparent = el["frameBackground"] == "none";
        let color = if transparent {
            rgb_code(&self.scene()["background"])
        } else {
            rgb_code(&el["frameBackground"])
        }
        .unwrap_or(self.pal.bg);
        let luma = (color >> 16) * 299 + ((color >> 8) & 255) * 587 + (color & 255) * 114;
        let mut pal = if luma < 128000 {
            DARK
        } else {
            crate::draw::LIGHT
        };
        let bg = if transparent {
            rgba(0)
        } else {
            rgb(color).into()
        };
        if let Some(c) = rgb_code(&el["stroke"])
            && (c != 0xd4d4d4 || el["fixedStroke"] == true)
        {
            pal.text = c;
        }
        let border = if el["frameBorder"] == "none" { 0. } else { 1. };
        turn.quad(
            r,
            6.,
            bg,
            border,
            rgb(rgb_code(&el["frameBorder"]).unwrap_or(pal.line)),
            w,
        );
        if z < 0.12 {
            return;
        }
        let b = body(el);
        let (layout, _) = rows(pose, &b, pal, z, w);
        let target = self.state().task.filter(|(k, _)| *k == i).map(|(_, r)| r);
        let (offset, matches) = self.frame_reveal(i, &layout, cm::object_size(pose), z);
        let mut hits = vec![];
        w.with_content_mask(Some(ContentMask { bounds: mask }), |w| {
            for mut mark in matches {
                mark.origin += pt(at);
                super::find_paint::highlight_text(turn, mark, pal, self.match_opacity(), w);
            }
            for (row, line) in layout.iter().enumerate() {
                let top = at.y + (line.y - offset) * z;
                if top + line.height * z < at.y || top > at.y + size.y {
                    continue;
                }
                let x = at.x + line.left * z;
                let block = &b[row];
                if block["type"] == "image" {
                    let available = (size.x - (line.left + 10.) * z).max(1.);
                    let height = line.height * z;
                    let image = slots
                        .binary_search_by_key(&row, |&(n, _)| n)
                        .ok()
                        .and_then(|n| images.get(slots[n].1))
                        .and_then(Option::as_ref);
                    if let Some(img) = image {
                        let native = img.size(0);
                        let native = p(native.width.0 as f32, native.height.0 as f32);
                        let desired = Editor::picture_width(block).map_or(native.x, |n| n as f32);
                        let fit = ((desired * z).min(available) / native.x).min(height / native.y);
                        let span = native * fit;
                        let center = turn.map(p(x + available * 0.5, top + height * 0.5));
                        let bounds = rect(center - span * 0.5, span);
                        if crate::rotation::paint_image(
                            img,
                            bounds,
                            num(&pose["angle"]),
                            (6. * z).min(8.),
                            preview.is_some(),
                            w,
                            cx,
                        ) {
                            continue;
                        }
                    }
                    turn.fill(rect(p(x, top), p(available, height)), rgb(pal.line), w);
                    continue;
                }
                if Some(row) == target {
                    let bar = rect(
                        p(at.x + 3., top - 1.),
                        p((size.x - 6.).max(1.), line.height * z + 2.),
                    );
                    turn.fill(bar.intersect(&r), rgba((pal.outline[0] << 8) | 53), w);
                }
                let task = block["listStyle"] == "task" || block["listStyle"] == "task-choice";
                if task {
                    for cancel in [false, true] {
                        if cancel && block["listStyle"] != "task-choice" {
                            continue;
                        }
                        let x = x + if cancel { 22. * z } else { 0. };
                        let top = top + (line.step - 15.) * z * 0.5;
                        let on = block["taskState"] == if cancel { "cancelled" } else { "done" };
                        let box_ = rect(p(x, top), p(15., 15.) * z);
                        if !r.contains(&box_.center()) {
                            continue;
                        }
                        task_box(turn, box_, on, cancel, pal, w);
                        hits.push((
                            rect(p(x, top) - p(3., 3.) * z, p(21., 21.) * z).intersect(&r),
                            i,
                            row,
                            cancel,
                        ));
                    }
                } else if !line.marker.is_empty() {
                    let run = rich_run(&Value::Null, line.marker.len(), "paragraph", false, pal);
                    let shaped = w.text_system().shape_line(
                        line.marker.clone().into(),
                        px(15. * z),
                        std::slice::from_ref(&run),
                        None,
                    );
                    if turn.active() {
                        turn.line(&shaped, &[], &[run], 0, p(x, top), line.step * z, r, w, cx);
                    } else {
                        let _ = shaped.paint(
                            pt(p(x, top)),
                            px(line.step * z),
                            TextAlign::Left,
                            None,
                            w,
                            cx,
                        );
                    }
                }
                let mut y = top;
                let mut start = 0;
                for l in &line.lines {
                    let step = px(line.step * z);
                    if turn.active() {
                        turn.aligned_line(
                            &l.unwrapped_layout,
                            &l.wrap_boundaries,
                            &line.runs,
                            start,
                            p(x + line.lead * z, y),
                            line.step * z,
                            r,
                            |n| line.shift(l, n),
                            w,
                            cx,
                        );
                        start += l.text.len() + 1;
                    } else {
                        let _ = l.paint(pt(p(x + line.lead * z, y)), step, line.align, None, w, cx);
                    }
                    y += f32::from(l.size(step).height);
                }
            }
        });
        self.state_mut().checks.extend(hits);
    }
    pub(super) fn toggle_board_task(
        &mut self,
        i: usize,
        row: usize,
        cancel: bool,
        cx: &mut Context<Self>,
    ) {
        let mut d = Doc::new(body(self.object(i)).into_owned());
        d.task(row, cancel);
        let mut b = self.scene().clone();
        update_text(&mut b["elements"][i], &d.body);
        self.commit_board(b, vec![i], None, cx);
    }
    pub(super) fn start_task(&mut self, at: Pos, w: &mut Window, cx: &mut Context<Self>) {
        let mut el = self.styled("text", &[at]);
        el["h"] = 72.into();
        el["body"] = json!([{"type":"paragraph","listStyle":"task","runs":[]}]);
        if let Some(i) = self.append_object(el, cx) {
            self.edit_object(i, w, cx);
        }
    }
    pub(crate) fn focus_board_task(
        &mut self,
        task: crate::document_paint::TaskLine,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_canvas() || self.object(task.frame)["type"] != "text" {
            return;
        }
        self.finish_edit(w, cx);
        let el = self.object(task.frame);
        let cam = Camera {
            center: xy(el) + wh(el) * 0.5,
            zoom: 1.,
        };
        let s = self.state_mut();
        s.ready = true;
        s.camera = cam;
        s.task = Some((task.frame, task.block));
        s.selection.clear();
        s.tool = Tool::Select;
        cx.notify();
    }
    pub(super) fn edit_object(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.object(i)["locked"] == true {
            return;
        }
        if self.object(i)["type"] == "text"
            && let Some(target) = crate::editor::folder::target(self.object(i))
        {
            self.open_folder(target, cx);
            return;
        }
        let key = self.state().ticket.wrapping_add(1) | (1u64 << 63);
        self.state_mut().ticket = key;
        let kind = self.object(i)["type"].as_str().unwrap_or_default();
        let pal = self.pal;
        let width = (self.width - 32.).clamp(240., 560.);
        let child = match kind {
            "text" if !self.state().inline || self.object(i)["body"].is_array() => {
                let note = json!({"body":body(self.object(i))});
                let child = cx.new(|cx| {
                    let mut e = Editor::new(String::new(), &note, self.private, width, pal, cx);
                    e.embedded = true;
                    let row = e.doc.body.len() - 1;
                    let pos = Caret {
                        row,
                        byte: e.doc.text(row).len(),
                    };
                    e.doc.select(pos, pos);
                    e.focus.focus(w, cx);
                    e.reveal = true;
                    e
                });
                cx.subscribe_in(&child, w, move |v, sender, _: &Changed, w, cx| {
                    if !matches!(&v.state().editing,Some(TextEdit::Body(j,e)) if *j==i&&e==sender) {
                        return;
                    }
                    let mut b = v.scene().clone();
                    let el = &mut b["elements"][i];
                    let content = &sender.read(cx).doc.body;
                    update_text(el, content);
                    if fit_text(el, v.pal, w) {
                        cm::refresh_bindings(&mut b);
                    }
                    v.commit_board(b, vec![i], Some(key), cx);
                })
                .detach();
                cx.subscribe(&child, |_, _, event: &super::super::OpenTag, cx| {
                    cx.emit(event.clone())
                })
                .detach();
                TextEdit::Body(i, child)
            }
            "rect" | "ellipse" | "diamond" | "text" => {
                let field = if kind == "text" { "text" } else { "label" };
                let text = self.object(i)[field].as_str().unwrap_or("").to_string();
                let input = cx.new(|cx| {
                    let mut f = if field == "text" {
                        CaptionInput::new(text, cx).placeholder("Текст")
                    } else {
                        CaptionInput::single_line(text, cx)
                            .placeholder("Подпись фигуры")
                            .limit(2048)
                    };
                    f.resize(252., pal.bg == DARK.bg, cx);
                    f.focus_handle(cx).focus(w, cx);
                    f
                });
                cx.observe_in(&input, w, move |v, sender, w, cx| {
                    if !matches!(&v.state().editing, Some(TextEdit::Caption(j, e)) if *j == i && *e == sender) {
                        return;
                    }
                    let label = sender.read(cx).value();
                    if v.object(i)[field].as_str().unwrap_or("") == label {
                        return;
                    }
                    let mut b = v.scene().clone();
                    b["elements"][i][field] = label.into();
                    if field == "text" && fit_text(&mut b["elements"][i], v.pal, w) {
                        cm::refresh_bindings(&mut b);
                    }
                    v.commit_board(b, vec![i], Some(key), cx);
                }).detach();
                TextEdit::Caption(i, input)
            }
            "table" => {
                self.edit_canvas_cell(i, p(48., 71.), w, cx);
                return;
            }
            _ => return,
        };
        self.state_mut().opening_click = false;
        self.state_mut().editing = Some(child);
        cx.notify();
    }
    pub(super) fn frame_ui(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let edit = self.state().editing.as_ref()?;
        let pal = self.pal;
        let h = f32::from(self.viewport.size.height).max(200.);
        let w = f32::from(self.viewport.size.width).max(260.);
        let (i, width, height, child) = match edit {
            TextEdit::Caption(i, c) => (*i, 304., 44., c.clone().into_any_element()),
            TextEdit::Body(i, ed) => {
                let width = (w - 32.).clamp(240., 560.);
                ed.update(cx, |v, cx| {
                    if v.pal.bg != pal.bg || v.width != width {
                        v.pal = pal;
                        v.width = width;
                        cx.notify()
                    }
                });
                (
                    *i,
                    width,
                    (wh(self.object(*i)).y + 96.).clamp(296., (h * 0.85).max(296.)),
                    ed.clone().into_any_element(),
                )
            }
        };
        let e = self.object(i);
        let corner = cm::bounds(self.scene(), &[i]).map_or(xy(e), |(lo, _)| lo);
        let anchor = self.screen(corner) - pos(self.viewport.origin);
        let height = height.min(h - 12.);
        let x = anchor.x.clamp(6., (w - width - 6.).max(6.));
        let y = (anchor.y - 46.).clamp(6., (h - height - 6.).max(6.));
        Some(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                .h(px(height))
                .occlude()
                .flex()
                .items_center()
                .p_1()
                .rounded_lg()
                .shadow_md()
                .bg(rgb(pal.bg))
                .border_1()
                .border_color(rgb(pal.outline[0]))
                .capture_any_mouse_down(cx.listener(|v, e: &MouseDownEvent, _, cx| {
                    // The click that opened the editor was on the canvas. Its
                    // second half must not select an unrelated word here.
                    if e.button == MouseButton::Left
                        && std::mem::take(&mut v.state_mut().opening_click)
                        && e.click_count > 1
                    {
                        cx.stop_propagation();
                    }
                }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(child)
                .child(
                    control("end-frame", pal, false)
                        .absolute()
                        .right_1()
                        .bottom_1()
                        .bg(rgb(pal.panel))
                        .child(icon(Icon::Check, pal.text))
                        .tooltip(move |_, cx| cx.new(|_| Hint("Готово   Esc", pal)).into())
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.finish_edit(w, cx);
                            cx.notify()
                        })),
                )
                .into_any_element(),
        )
    }
}
