//! Tag decoration is derived at layout time. No synthetic marks get into
//! rich runs, clipboard data, or the document's undo history.
use super::*;
use videron_map::note_tags::block_tag_ranges;

#[derive(Clone)]
pub(crate) struct OpenTag(pub String, pub Bounds<Pixels>);
impl EventEmitter<OpenTag> for Editor {}
impl EventEmitter<OpenTag> for CaptionInput {}

pub(crate) type Tag = (Range<usize>, String);

/// Split paint runs only where tag boundaries cross them. Keep the original
/// font, weight, italic and task strikethrough even within a single tag.
pub(crate) fn decorate(runs: Vec<TextRun>, tags: &[Tag], pal: Palette) -> Vec<TextRun> {
    if tags.is_empty() {
        return runs;
    }
    let mut result = Vec::with_capacity(runs.len() + tags.len() * 2);
    let mut spans = tags.iter().map(|(range, _)| range).peekable();
    let mut pos = 0;
    for run in runs {
        let end = pos + run.len;
        while pos < end {
            while spans.peek().is_some_and(|span| span.end <= pos) {
                spans.next();
            }
            let mut part = run.clone();
            let stop = match spans.peek() {
                Some(span) if span.start > pos => end.min(span.start),
                Some(span) => {
                    part.color = rgb(pal.outline[0]).into();
                    part.underline = Some(UnderlineStyle {
                        color: Some(rgba((pal.outline[0] << 8) | 156).into()),
                        thickness: px(1.),
                        ..Default::default()
                    });
                    end.min(span.end)
                }
                None => end,
            };
            part.len = stop - pos;
            result.push(part);
            pos = stop;
        }
    }
    result
}

pub(crate) fn opens_tag(e: &KeyDownEvent) -> bool {
    let m = e.keystroke.modifiers;
    e.keystroke.key == "enter" && (m.control || m.platform) && !m.shift && !m.alt
}

pub(super) struct Destination {
    pub row: Option<usize>,
    pub end: Option<Pos>,
    pub search: Option<videron_map::full_text::Location>,
    pub hit: Option<videron_map::canvas_find::Hit>,
    pub span: Option<Range<usize>>,
    pub opacity: f32,
    canvas: Option<crate::document_paint::TaskLine>,
    // Dropping the task cancels a stale highlight when revisiting a note.
    _timer: Task<()>,
}

impl Editor {
    pub(super) fn reveal_destination(
        &mut self,
        row: usize,
        span: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_inline(cx);
        self.resume(w, cx);
        let byte = span.as_ref().map_or(0, |range| range.start);
        self.select_to(Pos { row, byte }, false, w, cx);
        self.mark_destination(Some(row), span, cx);
    }

    pub(super) fn clear_destination(&mut self, cx: &mut Context<Self>) {
        if self.destination.take().is_some_and(|target| {
            target
                .search
                .is_some_and(|s| s.field == videron_map::full_text::Target::Title)
        }) {
            self.title.update(cx, |field, cx| field.clear_search(cx));
        }
    }

    pub(super) fn mark_destination(
        &mut self,
        row: Option<usize>,
        span: Option<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        use std::time::{Duration, Instant};
        let reduced = crate::display::reduced_motion(cx);
        let start = Instant::now();
        let duration = crate::display::SEARCH_HOLD;
        let delay = cx.background_executor().timer(if reduced {
            duration
        } else {
            duration - crate::display::SEARCH_FADE
        });
        self.destination = Some(Destination {
            row,
            span,
            end: None,
            canvas: None,
            search: None,
            hit: None,
            opacity: 1.,
            _timer: cx.spawn(async move |view, cx| {
                delay.await;
                // Only wake during the last 240ms. Dropping this destination
                // cancels the task even if another result opens immediately.
                while !reduced && start.elapsed() < duration {
                    let elapsed = start.elapsed();
                    let left = duration.saturating_sub(elapsed);
                    let opacity = crate::display::search_opacity(elapsed, reduced);
                    if view
                        .update(cx, |v, cx| {
                            if let Some(target) = &mut v.destination {
                                target.opacity = opacity;
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        return;
                    }
                    cx.background_executor()
                        .timer(left.min(Duration::from_millis(40)))
                        .await;
                }
                let _ = view.update(cx, |v, cx| {
                    v.clear_destination(cx);
                    cx.notify();
                });
            }),
        });
    }

    pub(crate) fn mark_canvas_task(&mut self, row: usize, task: crate::document_paint::TaskLine) {
        if let Some(target) = self.destination.as_mut().filter(|t| t.row == Some(row)) {
            target.canvas = Some(task);
        }
    }

    pub(crate) fn canvas_task(&self, row: usize) -> Option<crate::document_paint::TaskLine> {
        self.destination
            .as_ref()
            .filter(|t| t.row == Some(row))?
            .canvas
            .clone()
    }

    pub(crate) fn reveal_canvas_task(
        &mut self,
        row: usize,
        bounds: Bounds<Pixels>,
        w: &mut Window,
    ) {
        if !self.reveal || self.canvas_task(row).is_none() {
            return;
        }
        let viewport = self.scroll.bounds();
        if viewport.size.height <= px(0.) {
            return;
        }
        self.reveal = false;
        if bounds.top() < viewport.top() || bounds.bottom() > viewport.bottom() {
            let y = self.scroll.offset().y + viewport.center().y - bounds.center().y;
            self.scroll.set_offset(point(px(0.), y.min(px(0.))));
            w.request_animation_frame();
        }
    }

    pub(crate) fn jump_to_block(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .doc
            .body
            .get(row)
            .is_some_and(|b| editable(b) || b["type"] == "drawing")
        {
            return false;
        }
        self.reveal_destination(row, None, w, cx);
        true
    }

    pub(crate) fn jump_to_tag(
        &mut self,
        tag: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let tag = tag.trim_start_matches('#').to_lowercase();
        for (row, block) in self.doc.body.iter().enumerate() {
            if !editable(block) || block["type"] == "code" {
                continue;
            }
            if let Some((span, _)) = block_tag_ranges(block, &self.doc.text(row))
                .into_iter()
                .find(|(_, value)| *value == tag)
            {
                self.reveal_destination(row, Some(span), w, cx);
                return true;
            }
        }
        self.title
            .update(cx, |title, cx| title.reveal_tag(&tag, w, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{block_tag_ranges, decorate};
    use crate::draw::{DARK, LIGHT};
    use gpui::{FontWeight, StrikethroughStyle, TextRun, rgb};
    use serde_json::json;

    #[test]
    fn tag_decoration_preserves_format_and_utf8_in_both_themes() {
        let first = "До #Пла";
        let second = "н/2";
        let third = " и #Go";
        let text = [first, second, third].concat();
        let block = json!({"type":"paragraph","runs":[{"text":first},
            {"text":second,"bold":true},{"text":third}]});
        let tags = block_tag_ranges(&block, &text);
        for p in [DARK, LIGHT] {
            let normal = TextRun {
                color: rgb(p.text).into(),
                strikethrough: Some(StrikethroughStyle::default()),
                ..Default::default()
            };
            let mut runs: Vec<_> = [first, second, third]
                .iter()
                .map(|s| TextRun {
                    len: s.len(),
                    ..normal.clone()
                })
                .collect();
            runs[1].font.weight = FontWeight::BOLD;
            let painted = decorate(runs, &tags, p);
            let mut offset = 0;
            let parts = painted
                .iter()
                .map(|run| {
                    let start = offset;
                    offset += run.len;
                    assert!(run.strikethrough.is_some());
                    (&text[start..offset], run.underline.is_some())
                })
                .collect::<Vec<_>>();
            assert_eq!(
                parts,
                [
                    ("До ", false),
                    ("#Пла", true),
                    ("н/2", true),
                    (" и ", false),
                    ("#Go", true)
                ]
            );
            assert_eq!(painted[2].font.weight, FontWeight::BOLD);
            assert_eq!(painted[0].color, normal.color);
            assert_ne!(painted[1].color, normal.color);
        }
    }
}
