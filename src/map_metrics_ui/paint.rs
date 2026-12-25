//! Passive map overlays. Their input is a resolved series, never a workbook.
use crate::{MapView, Palette, Pos, p};
use gpui::{prelude::*, *};

mod trend;
pub(crate) use trend::{latest, list_trend, sparkline};

pub(crate) fn percent(ratio: f64) -> u32 {
    if ratio >= 1. {
        100
    } else {
        (ratio * 100.).round().min(99.) as u32
    }
}

impl MapView {
    pub(crate) fn hover_metric(&self, view: Pos, pal: Palette) -> Option<AnyElement> {
        let scene = self.scene();
        let n = scene.nodes.get(self.label_hits.borrow().hover?)?;
        if n.locked
            || self.metrics.open()
            || self.explorer.reading.shows_metric(&n.id)
            || self.space
            || self.hand
            || scene.active()
            || self.grid_drag.is_some()
            || self.explorer.routes.playing()
            || !self.drawing.choosing()
        {
            return None;
        }
        let values = self.note_metric(&n.id);
        let progress = self.agent_task_ratio(&n.id);
        if values.is_none() && progress.is_none() {
            return None;
        }
        let width =
            if values.is_some() { 58. } else { 0. } + if progress.is_some() { 116. } else { 0. };
        let at = view * 0.5 + scene.camera.screen(n.pos);
        let r = scene.radius(n) * scene.camera.zoom;
        let top = if at.y - r >= 32. {
            at.y - r - 29.
        } else {
            at.y + r + 23.
        };
        Some(
            div()
                .absolute()
                .left(px((at.x - width * 0.5).clamp(0., (view.x - width).max(0.))))
                .top(px(top))
                .w(px(width))
                .h(px(23.))
                .rounded_md()
                .border_1()
                .border_color(rgb(pal.line))
                .bg(rgb(pal.panel))
                .flex()
                .justify_center()
                .items_center()
                .when_some(values, |row, values| {
                    row.child(sparkline(values, 50., 19., pal))
                })
                .when_some(progress, |row, ratio| {
                    let percent = percent(ratio);
                    row.gap_2()
                        .text_size(px(12.))
                        .child(crate::tr("Прогресс"))
                        .child(
                            div()
                                .text_color(rgb(pal.outline[2]))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{percent}%")),
                        )
                })
                .into_any_element(),
        )
    }
}

pub(crate) fn folder_bar(width: f32, ratio: f64, pal: Palette, hot: bool) -> AnyElement {
    div()
        .absolute()
        .left(px(7.))
        .bottom(px(4.))
        .w(px(width))
        .h(px(3.))
        .rounded_full()
        .bg(rgba(((if hot { pal.panel } else { pal.text }) << 8) | 56))
        .child(
            div()
                .h_full()
                .rounded_full()
                .w(px(width * ratio.clamp(0., 1.) as f32))
                .bg(rgb(if hot { pal.panel } else { pal.outline[2] })),
        )
        .into_any_element()
}

// Start at twelve o'clock and walk the actual perimeter rather than
// attributing the same weight to wide and narrow sides.
fn trace(lo: Pos, hi: Pos, ratio: f64) -> impl Iterator<Item = (Pos, Pos)> {
    let middle = (lo.x + hi.x) * 0.5;
    let mut a = p(middle, lo.y);
    let mut left = 2. * ((hi.x - lo.x) + (hi.y - lo.y)) * ratio.clamp(0., 1.) as f32;
    [p(hi.x, lo.y), hi, p(lo.x, hi.y), lo, a]
        .into_iter()
        .filter_map(move |b| {
            let d = b - a;
            let len = d.x.abs() + d.y.abs();
            let start = a;
            a = b;
            if left <= 0. || len == 0. {
                return None;
            }
            let end = start + d * (left / len).min(1.);
            left -= len;
            Some((start, end))
        })
}

pub(crate) fn grid_outline(lo: Pos, hi: Pos, ratio: f64, pal: Palette) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let point_at = |at: Pos| bounds.origin + point(px(at.x), px(at.y));
            // The unfilled track makes the end of partial progress legible
            // against a map with no background on an unselected grid.
            w.with_content_mask(Some(ContentMask { bounds }), |w| {
                w.paint_quad(quad(
                    Bounds::from_corners(point_at(lo), point_at(hi)),
                    px(0.),
                    rgba(0),
                    px(1.),
                    rgba((pal.text << 8) | 36),
                    BorderStyle::Solid,
                ));
            });
            let mut path = PathBuilder::stroke(px(2.25));
            let mut segments = trace(lo, hi, ratio);
            let Some((a, b)) = segments.next() else {
                return;
            };
            path.move_to(point_at(a));
            path.line_to(point_at(b));
            for (_, b) in segments {
                path.line_to(point_at(b));
            }
            if let Ok(path) = path.build() {
                w.with_content_mask(Some(ContentMask { bounds }), |w| {
                    w.paint_path(path, rgb(pal.outline[2]));
                });
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{p, trace};

    #[test]
    fn progress_traces_the_real_length_of_a_wide_grid() {
        let end = |r| trace(p(10., 10.), p(210., 60.), r).last().map(|(_, b)| b);
        assert_eq!(end(-1.), None);
        assert_eq!(end(0.25), Some(p(210., 35.)));
        assert_eq!(end(0.5), Some(p(110., 60.)));
        assert_eq!(end(2.), Some(p(110., 10.)));
    }
}
