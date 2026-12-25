//! Keep only chart identifiers and a local anchor in the hover state.
//! Labels and values are always read from the live workbook.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Hover {
    element: usize,
    series: usize,
    index: usize,
    anchor: Pos,
}

impl Editor {
    fn chart_data(&self, i: usize) -> Option<&videron_map::legacy_content::Chart> {
        let Block::Drawing(drawing) = self.canvas_page()?.document.blocks.first()? else {
            return None;
        };
        let Kind::Chart(data) = &drawing.items.get(i)?.kind else {
            return None;
        };
        Some(data)
    }

    fn chart_point_at(&self, at: Pos, z: f32) -> Option<Hover> {
        let s = self.state();
        if s.tool != Tool::Select || s.editing.is_some() || s.space || s.drag.is_some() {
            return None;
        }
        for &element in s.charts.iter().rev() {
            let item = self.object(element);
            let local = cm::local_point(item, at);
            let size = cm::object_size(item);
            if local.x < 0. || local.y < 0. || local.x > size.x || local.y > size.y {
                continue;
            }
            if cm::hit_at_zoom(self.scene(), at, 0., z) != Some(element) {
                return None;
            }
            let chart = self.chart_data(element)?;
            let (series, index, anchor) =
                crate::document_paint::chart::point_at(chart, size, local, z)?;
            return Some(Hover {
                element,
                index,
                series,
                anchor,
            });
        }
        None
    }

    pub(super) fn inspect_chart(&mut self, at: Pos, z: f32) -> bool {
        let hover = self.chart_point_at(at, z);
        if hover == self.state().chart_hover {
            return false;
        }
        self.state_mut().chart_hover = hover;
        true
    }

    pub(crate) fn chart_info(&self) -> Option<(Pos, String, String)> {
        let state = self.state();
        let hover = state.chart_hover?;
        if state.drag.is_some() || state.editing.is_some() || state.tool != Tool::Select {
            return None;
        }
        let chart = self.chart_data(hover.element)?;
        let label = chart.labels.get(hover.index)?;
        let (series, values) = chart.series.get(hover.series)?;
        let value = values.get(hover.index)?.as_ref()?;
        let anchor = cm::world_point(self.object(hover.element), hover.anchor);
        let point = self.screen(anchor) - pos(self.viewport.origin);
        let caption = if series == label || series.is_empty() {
            label.clone()
        } else {
            format!("{series} · {label}")
        };
        Some((point, caption, value.to_string()))
    }

    pub(super) fn chart_hint(&self) -> Option<AnyElement> {
        let (point, caption, value) = self.chart_info()?;
        let size = pos(self.viewport.bottom_right() - self.viewport.origin);
        if point.x < 0. || point.y < 0. || point.x > size.x || point.y > size.y {
            return None;
        }
        let pal = self.pal;
        let width = (caption.chars().count().max(value.chars().count()) as f32 * 8. + 22.)
            .clamp(94., 278.)
            .min((size.x - 12.).max(40.));
        let x = (point.x - width * 0.5).clamp(6., (size.x - width - 6.).max(6.));
        let y = if point.y < 80. {
            point.y + 12.
        } else {
            // The zoom and selection controls sit 12 px above the bottom.
            // Leave room for both the controls and the two-line hint.
            (point.y - 68.).min((size.y - 120.).max(6.))
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .absolute()
                        .left(px(point.x - 5.))
                        .top(px(point.y - 5.))
                        .size(px(10.))
                        .rounded_full()
                        .bg(rgb(pal.panel))
                        .border_2()
                        .border_color(rgb(pal.highlight)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(width))
                        .flex()
                        .flex_col()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(pal.line))
                        .shadow_md()
                        .bg(rgb(pal.panel))
                        .py_1()
                        .px_2()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(pal.muted))
                                .truncate()
                                .child(caption),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(value),
                        )
                        .map(|panel| {
                            #[cfg(feature = "screenshots")]
                            let panel = crate::library_checks::watch_filter(panel, "chart-hint");
                            panel
                        }),
                )
                .into_any_element(),
        )
    }
}
