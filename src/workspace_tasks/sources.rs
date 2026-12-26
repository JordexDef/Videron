//! One legend for filters, open-task proportions and virtual row icons.
//! Counts reflect sources in the entire snapshot, not completion percentages.
use super::*;

impl Filter {
    fn tint(self, pal: Palette) -> u32 {
        match self {
            Self::All => pal.text,
            Self::Notes => pal.note_color("text"),
            Self::Canvas => pal.note_color("canvas"),
            Self::Agent => pal.outline[2],
        }
    }

    // The badge sits on top of the control's changing hover/selection fill.
    // Keep the source hue but give the small numerals more contrast.
    fn count_colors(self, pal: Palette) -> (Rgba, Rgba) {
        let tint = rgb(self.tint(pal));
        (tint.blend(rgb(pal.text).alpha(0.35)), tint.alpha(0.10))
    }

    pub(super) fn badge(self, pal: Palette) -> Div {
        let color = self.tint(pal);
        let icon = match self {
            Self::Agent => tab_icon::icon("lucide/sparkles", color, 16.),
            Self::Canvas => tab_icon::sized_note("canvas", None, color, 16.),
            _ => tab_icon::sized_note("text", None, color, 16.),
        };
        div()
            .flex_shrink_0()
            .size(px(30.))
            .rounded_md()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(color).alpha(0.10))
            .child(icon)
    }
}

impl Tasks {
    fn distribution(&self, pal: Palette) -> Div {
        let mut track = div()
            .relative()
            .w_full()
            .h(px(4.))
            .rounded_full()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(rgb(pal.line));
        let total = self.rows.len();
        if total == 0 {
            return track;
        }
        let mut cursor = 0;
        for filter in Filter::CHOICES.into_iter().skip(1) {
            let count = self.counts[filter as usize];
            if count == 0 {
                continue;
            }
            // Use the same cumulative boundary on both sides of each join.
            let start = cursor as f32 / total as f32;
            cursor += count;
            let end = cursor as f32 / total as f32;
            let focused = self.filter == Filter::All || self.filter == filter;
            track = track.child(
                div()
                    .absolute()
                    .h_full()
                    .left(relative(start))
                    .right(relative(1. - end))
                    .bg(rgb(filter.tint(pal)).alpha(if focused { 0.92 } else { 0.26 })),
            );
        }
        track
    }
}

impl MapView {
    pub(super) fn task_filters(
        &self,
        width: f32,
        pal: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut bar = div()
            .h(px(30.))
            .flex()
            .gap_1()
            .text_size(px(13.))
            .text_color(rgb(pal.muted));
        for filter in Filter::CHOICES {
            if !self.tasks.available(filter) {
                continue;
            }
            let (id, label) = filter.button();
            let button = control(id, pal, self.tasks.filter == filter)
                .min_w_0()
                .gap(px(6.))
                .when(width < 360., |b| b.px_1())
                .child(div().truncate().child(crate::tr(label)))
                .when(width >= 480., |b| {
                    let (ink, background) = filter.count_colors(pal);
                    b.child(
                        div()
                            .rounded_sm()
                            .px_1()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(background)
                            .text_color(ink)
                            .child(self.tasks.counts[filter as usize].to_string()),
                    )
                })
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.tasks.apply_filter(filter);
                    cx.notify();
                }));
            #[cfg(feature = "screenshots")]
            let button = crate::library_checks::watch_filter(button.relative(), id);
            bar = bar.child(button);
        }
        let track = self.tasks.distribution(pal);
        let track = if w.is_visible() && !self.reduced_motion(cx) {
            track
                .with_animation(
                    ("task-sources", self.tasks.filter as usize),
                    Animation::new(std::time::Duration::from_millis(145)).with_max_fps(40.),
                    |d, t| d.opacity(0.62 + 0.38 * t),
                )
                .into_any_element()
        } else {
            track.into_any_element()
        };
        div()
            .h(px(42.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(5.))
            .px_1()
            .child(bar)
            .child(track)
    }
}

#[cfg(test)]
mod tests {
    use super::Filter;
    use crate::draw::{DARK, LIGHT, Palette};
    use gpui::rgb;

    #[test]
    fn task_counts_stay_readable_on_all_button_surfaces() {
        for p in [LIGHT, DARK] {
            for filter in Filter::CHOICES {
                let (ink, tint) = filter.count_colors(p);
                for surface in [p.bg, p.hover(), p.active, p.selection()] {
                    let background = u32::from(rgb(surface).blend(tint)) >> 8;
                    let contrast = Palette::contrast_ratio(u32::from(ink) >> 8, background);
                    assert!(contrast >= 4.5, "{filter:?} on #{surface:06x}: {contrast}");
                }
            }
        }
    }
}
