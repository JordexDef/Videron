use super::*;
const CELL: f32 = 7.7;
const TRACK: f32 = 12.;
pub(super) const FACE: &str = if cfg!(windows) {
    "Consolas"
} else if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "monospace"
};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(px(x), px(y)),
        size(px(width.max(0.)), px(height.max(0.))),
    )
}
fn shape(text: String, color: u32, runs: Vec<TextRun>, w: &Window) -> ShapedLine {
    let mono = TextRun {
        len: text.len(),
        font: font(FACE),
        color: rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = if runs.is_empty() { vec![mono] } else { runs };
    w.text_system()
        .shape_line(text.into(), px(FONT_SIZE), &runs, None)
}
// Runs are byte-indexed. Only rows with tabs need a translation.
pub(super) struct Row {
    index: usize,
    base: usize,
    end: usize,
    origin: Point<Pixels>,
    line: ShapedLine,
    tabs: Vec<usize>,
}
impl Row {
    fn x(&self, index: usize) -> f32 {
        let i = index.clamp(self.base, self.end) - self.base;
        f32::from(
            self.origin.x
                + self
                    .line
                    .x_for_index(i + 3 * self.tabs.partition_point(|&t| t < i)),
        )
    }
    fn hit(&self, x: Pixels) -> usize {
        let mut i = self.line.closest_index_for_x(x - self.origin.x);
        for &tab in &self.tabs {
            if i <= tab {
                break;
            }
            if i < tab + 4 {
                i = tab + usize::from(i - tab >= 2);
                break;
            }
            i -= 3;
        }
        (self.base + i).min(self.end)
    }
}
#[derive(Clone, Copy)]
pub(super) enum Drag {
    Text,
    Vertical(f32),
    Horizontal(f32),
}
fn tint(color: u32, alpha: u32) -> Rgba {
    rgba((color << 8) | alpha)
}

impl Pane {
    fn gutter(&self) -> f32 {
        (self.buffer.line_count().ilog10() + 1).max(3) as f32 * 8. + 24.
    }
    fn y_max(&self) -> f64 {
        (self.buffer.line_count() as f64 * ROW as f64 - f32::from(self.bounds.size.height) as f64
            + TRACK as f64)
            .max(0.)
    }
    fn x_max(&self) -> f32 {
        (self.longest + self.gutter() + TRACK + PAD * 2. - f32::from(self.bounds.size.width))
            .max(0.)
    }
    pub(super) fn page_size(&self) -> usize {
        (f32::from(self.bounds.size.height) / ROW).floor().max(2.) as usize - 1
    }
    fn thumbs(&self) -> (Bounds<Pixels>, Bounds<Pixels>) {
        let b = self.bounds;
        let h = (f32::from(b.size.height) - TRACK).max(1.);
        let width = (f32::from(b.size.width) - TRACK - self.gutter()).max(1.);
        let y_len = (h * h / (h + self.y_max() as f32)).clamp(24f32.min(h), h);
        let x_len = (width * width / (width + self.x_max())).clamp(24f32.min(width), width);
        let y = f32::from(b.top()) + (self.scroll.0 / self.y_max().max(1.)) as f32 * (h - y_len);
        let x = f32::from(b.left())
            + self.gutter()
            + self.scroll.1 / self.x_max().max(1.) * (width - x_len);
        (
            rect(f32::from(b.right()) - TRACK, y, TRACK, y_len),
            rect(x, f32::from(b.bottom()) - TRACK, x_len, TRACK),
        )
    }
    fn layout(&mut self, b: Bounds<Pixels>, w: &Window) {
        self.bounds = b;
        self.rows.clear();
        let top = f32::from(b.top());
        let h = f32::from(b.size.height) - TRACK;
        let width = (f32::from(b.size.width) - self.gutter() - PAD - TRACK).max(24.);
        let caret = self.buffer.line_of(self.selection.head);
        let col = self.buffer.display_column(self.selection.head);
        if self.reveal {
            let target = caret as f64 * ROW as f64;
            self.scroll.0 = self
                .scroll
                .0
                .min(target)
                .max(target + ROW as f64 - h as f64);
            let x = col as f32 * CELL;
            self.scroll.1 = self.scroll.1.min(x).max(x + PAD - width).max(0.);
        }
        self.scroll.0 = self.scroll.0.clamp(0., self.y_max());
        let start = (self.scroll.0 / ROW as f64) as usize;
        let stop = (start + self.page_size() + 3).min(self.buffer.line_count());
        let lang = match self.language.as_str() {
            "jsonl" => "json",
            "text" => "plain",
            s => s,
        };
        for index in start..stop {
            let whole = self.buffer.line_range(index);
            let mut range = whole.clone();
            let mut offset = 0.;
            // A single minified JSON line must not turn a frame into an O(file) layout.
            if range.len() > 4096 {
                let first = (self.scroll.1 / CELL) as usize;
                let first = first.saturating_sub(96);
                range.start = self.buffer.display_offset(index, first);
                range.end = self
                    .buffer
                    .display_offset(index, first + (width / CELL) as usize + 224);
                offset = self.buffer.display_column(range.start) as f32 * CELL;
                self.longest = self
                    .longest
                    .max(self.buffer.display_column(whole.end) as f32 * CELL);
            }
            let raw = self.buffer.slice(range.clone());
            let tabs: Vec<_> = memchr::memchr_iter(b'\t', raw.as_bytes()).collect();
            let visible = if tabs.is_empty() {
                raw.into_owned()
            } else {
                raw.replace('\t', "    ")
            };
            let runs = crate::editor_code::syntax_runs(lang, &visible, self.palette);
            let line = shape(visible, self.palette.text, runs, w);
            self.longest = self.longest.max(offset + f32::from(line.width()));
            let y = top + (index as f64 * ROW as f64 - self.scroll.0) as f32;
            self.rows.push(Row {
                index,
                base: range.start,
                end: range.end,
                origin: point(px(offset), px(y)),
                line,
                tabs,
            });
        }
        if self.reveal
            && let Some(row) = self.rows.iter().find(|r| r.index == caret)
        {
            let x = row.x(self.selection.head);
            self.scroll.1 = self.scroll.1.min(x).max(x + PAD - width);
        }
        self.scroll.1 = self.scroll.1.clamp(0., self.x_max());
        let x = b.left() + px(self.gutter() + PAD - self.scroll.1);
        for row in &mut self.rows {
            row.origin.x += x;
        }
        self.reveal = false;
    }
    fn paint(&self, w: &mut Window, cx: &mut Context<Self>) {
        let b = self.bounds;
        let pal = self.palette;
        let left = f32::from(b.left());
        let gutter = self.gutter();
        let active = self.buffer.line_of(self.selection.head);
        let ink = self.focus.is_focused(w);
        let selection = self.selection.range();
        let brackets = self.brackets();
        w.paint_quad(fill(
            rect(left, f32::from(b.top()), gutter, f32::from(b.size.height)),
            rgb(pal.panel),
        ));
        for row in &self.rows {
            let y = f32::from(row.origin.y);
            let current = active == row.index;
            if current {
                w.paint_quad(fill(
                    rect(left, y, f32::from(b.size.width), ROW),
                    tint(pal.muted, 20),
                ));
            }
            let n = shape(
                (row.index + 1).to_string(),
                if current { pal.text } else { pal.muted },
                vec![],
                w,
            );
            let _ = n.paint(
                point(px(left + gutter - 10.) - n.width(), px(y)),
                px(ROW),
                TextAlign::Left,
                None,
                w,
                cx,
            );
        }
        let mask = rect(
            left + gutter,
            f32::from(b.top()),
            f32::from(b.size.width) - gutter - TRACK,
            f32::from(b.size.height),
        );
        w.with_content_mask(Some(ContentMask { bounds: mask }), |w| {
            for row in &self.rows {
                let y = f32::from(row.origin.y);
                let highlight = |r: Range<usize>, color: Rgba, w: &mut Window| {
                    if r.start <= row.end && r.end > row.base && !r.is_empty() {
                        let x = row.x(r.start);
                        let right = row.x(r.end) + if r.end > row.end { CELL } else { 0. };
                        w.paint_quad(fill(rect(x, y, (right - x).max(1.), ROW), color));
                    }
                };
                for i in brackets.iter().flatten() {
                    highlight(*i..*i + 1, tint(pal.outline[0], 92), w);
                }
                let matches = &self.search.hits;
                let at = matches.partition_point(|r| r.end <= row.base);
                for r in matches[at..].iter().take_while(|r| r.start <= row.end) {
                    highlight(r.clone(), tint(0xe4ae42, 80), w);
                }
                highlight(
                    selection.clone(),
                    tint(
                        if pal.bg == DARK.bg {
                            0x75afff
                        } else {
                            0x448cea
                        },
                        86,
                    ),
                    w,
                );
                let _ = row
                    .line
                    .paint(row.origin, px(ROW), TextAlign::Left, None, w, cx);
                if ink && active == row.index {
                    w.paint_quad(fill(
                        rect(row.x(self.selection.head), y + 2., 1.5, ROW - 4.),
                        rgb(pal.text),
                    ));
                }
            }
            if self.buffer.is_empty() {
                let line = shape(
                    crate::tr_owned("Введите текст или перетащите файл"),
                    pal.muted,
                    vec![],
                    w,
                );
                let _ = line.paint(
                    mask.origin + point(px(PAD + 3.), px(0.)),
                    px(ROW),
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                );
            }
        });
        let (vert, hor) = self.thumbs();
        if self.y_max() > 0. {
            w.paint_quad(fill(vert.inset(px(2.)), tint(pal.muted, 116)));
        }
        if self.x_max() > 0. {
            w.paint_quad(fill(hor.inset(px(2.)), tint(pal.muted, 116)));
        }
    }
    pub(super) fn hit(&self, point: Point<Pixels>) -> Option<usize> {
        let row = self
            .rows
            .iter()
            .find(|r| point.y < r.origin.y + px(ROW))
            .or_else(|| self.rows.last())?;
        Some(row.hit(point.x))
    }
    pub(super) fn caret_bounds(&self, byte: usize) -> Option<Bounds<Pixels>> {
        let row = self.rows.iter().find(|r| r.base <= byte && byte <= r.end)?;
        Some(rect(row.x(byte), f32::from(row.origin.y), 1., ROW))
    }
    fn pressed(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.last_typed = None;
        self.focus.focus(w, cx);
        self.menu = None;
        let p = e.position;
        let (vert, hor) = self.thumbs();
        self.drag = if self.y_max() > 0. && p.x >= vert.left() {
            Some(Drag::Vertical(if vert.contains(&p) {
                f32::from(p.y - vert.top())
            } else {
                f32::from(vert.size.height) * 0.5
            }))
        } else if self.x_max() > 0. && p.y >= hor.top() {
            Some(Drag::Horizontal(if hor.contains(&p) {
                f32::from(p.x - hor.left())
            } else {
                f32::from(hor.size.width) * 0.5
            }))
        } else {
            if let Some(i) = self.hit(p) {
                let row = self.buffer.line_of(i);
                if p.x < self.bounds.left() + px(self.gutter()) || e.click_count >= 3 {
                    self.selection = Selection {
                        anchor: self.buffer.line_start(row),
                        head: if row + 1 >= self.buffer.line_count() {
                            self.buffer.len()
                        } else {
                            self.buffer.line_start(row + 1)
                        },
                    };
                } else if e.click_count == 2 {
                    self.selection = self.word_at(i);
                } else {
                    self.selection.head = i;
                    if !e.modifiers.shift {
                        self.selection.anchor = i;
                    }
                }
                self.column = None;
                self.marked = None;
                w.notify_text_selection_changed(&self.focus);
            }
            Some(Drag::Text)
        };
        if !matches!(self.drag, Some(Drag::Text)) {
            self.drag_at(p, w, cx);
        }
        cx.stop_propagation();
        cx.notify();
    }
    fn drag_at(&mut self, pt: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let (vert, hor) = self.thumbs();
        match self.drag {
            Some(Drag::Vertical(d)) => {
                let f = (f32::from(pt.y - self.bounds.top()) - d)
                    / (f32::from(self.bounds.size.height - vert.size.height) - TRACK).max(1.);
                self.scroll.0 = f.clamp(0., 1.) as f64 * self.y_max();
            }
            Some(Drag::Horizontal(d)) => {
                let f = (f32::from(pt.x - self.bounds.left()) - d - self.gutter())
                    / (f32::from(self.bounds.size.width - hor.size.width) - self.gutter() - TRACK)
                        .max(1.);
                self.scroll.1 = f.clamp(0., 1.) * self.x_max();
            }
            Some(Drag::Text) => {
                if let Some(i) = self.hit(pt) {
                    self.selection.head = i;
                    self.reveal = true;
                    w.notify_text_selection_changed(&self.focus);
                }
            }
            None => return,
        }
        cx.notify();
    }
    pub(super) fn surface(&self, cx: &mut Context<Self>) -> AnyElement {
        let measure = cx.entity();
        let paint = measure.clone();
        div()
            .id("data-surface")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, w, cx| {
                if v.drag.is_some() && e.pressed_button == Some(MouseButton::Left) {
                    v.drag_at(e.position, w, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, _| v.drag = None))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _, _, _| v.drag = None))
            .on_scroll(cx.listener(|v, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(ROW));
                if e.modifiers.shift && d.x == px(0.) {
                    v.scroll.1 -= f32::from(d.y);
                } else {
                    v.scroll.0 -= f32::from(d.y) as f64;
                    v.scroll.1 -= f32::from(d.x);
                }
                v.reveal = false;
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                canvas(
                    move |b, w, cx| measure.update(cx, |v, _| v.layout(b, w)),
                    move |b, _, w, cx| {
                        let focus = paint.read(cx).focus.clone();
                        w.handle_input(&focus, ElementInputHandler::new(b, paint.clone()), cx);
                        paint.update(cx, |v, cx| v.paint(w, cx));
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}
