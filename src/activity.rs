//! Progress for a visible operation. Let GPUI own both the
//! initial delay and the frame cap. Dropping the element cancels its wakeup.
//! Measurable transfers keep their real byte/item counters in the parent.
use super::*;
use std::time::Duration;

// Only the phase changes the announcement. File counters and animation frames
// can update frequently and must not keep interrupting a screen reader.
pub(crate) fn status(phase: &'static str) -> impl IntoElement {
    let text = crate::tr(phase);
    div()
        .id("operation-status")
        .accessibility_id("operation-status")
        .role(accesskit::Role::Status)
        .aria_label(text.clone())
        .a11y_synthetic_children(|node| node.parent_node().set_live(accesskit::Live::Polite))
        .min_w_0()
        .child(text)
}

// Transfers count files on the server and copy/verification steps when moving
// a local folder. Keep the unit next to the counter at every window width.
pub(crate) fn transfer_progress(
    pal: Palette,
    color: u32,
    done: usize,
    total: usize,
    unit: &'static str,
    detail: &'static str,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .text_size(px(12.))
        .text_color(rgb(pal.muted))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(crate::tr(unit))
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .child(format!("{done} / {total}")),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(rgb(pal.line))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(rgb(color))
                        .w(relative((done as f32 / total as f32).min(1.))),
                ),
        )
        .child(crate::tr(detail))
}

#[derive(IntoElement)]
pub(crate) struct Orbit {
    key: ElementId,
    side: f32,
    color: u32,
    delay: u64,
}

pub(crate) fn inline(key: impl Into<ElementId>, pal: Palette) -> Orbit {
    Orbit {
        key: key.into(),
        side: 16.,
        color: pal.outline[1],
        delay: 0,
    }
}

pub(crate) fn opening(key: &'static str, pal: Palette) -> Orbit {
    Orbit {
        side: 24.,
        ..inline(key, pal)
    }
}

impl Orbit {
    pub(crate) fn after(mut self, ms: u64) -> Self {
        self.delay = ms;
        self
    }
}

// One small satellite on a quiet circular track. There is no percentage
// to interpret when the total cost of opening an encrypted file is unknown.
fn offset(phase: f32, radius: f32) -> Point<Pixels> {
    let (sin, cos) = (std::f32::consts::TAU * phase).sin_cos();
    point(px(sin * radius), px(-cos * radius))
}

fn paint(base: Div, side: f32, color: u32, phase: f32) -> Div {
    base.child(
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let r = side * 0.365;
                let center = bounds.center();
                let ring = Bounds::new(center - point(px(r), px(r)), size(px(2. * r), px(2. * r)));
                w.paint_quad(quad(
                    ring,
                    px(r),
                    rgba(0),
                    px((side * 0.073).max(1.)),
                    rgba((color << 8) | 95),
                    BorderStyle::Solid,
                ));
                let dot = |at: Point<Pixels>, radius: f32| {
                    let b = Bounds::new(
                        at - point(px(radius), px(radius)),
                        size(px(2. * radius), px(2. * radius)),
                    );
                    fill(b, rgb(color)).corner_radii(px(radius))
                };
                if side >= 20. {
                    w.paint_quad(dot(center, side * 0.10));
                }
                w.paint_quad(dot(center + offset(phase, r - side * 0.035), side * 0.13));
            },
        )
        .size_full(),
    )
}

impl RenderOnce for Orbit {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            key,
            side,
            color,
            delay,
        } = self;
        let base = div().size(px(side)).flex_shrink_0();
        if !w.is_visible() || crate::display::reduced_motion(cx) {
            return paint(base, side, color, 0.13).into_any_element();
        }
        let period = if side >= 20. { 1000 } else { 900 };
        let turn = Animation::new(Duration::from_millis(period))
            .repeat()
            .with_max_fps(24.);
        if delay == 0 {
            return base
                .with_animation(key, turn, move |d, t| paint(d, side, color, t))
                .into_any_element();
        }
        // Exactly one scheduled wake before the first turn. A fast task
        // removes the element before any animation gets rendered.
        let hold = Animation::new(Duration::from_millis(delay)).with_steps(1);
        base.with_animations(key, vec![hold, turn], move |d, i, t| {
            if i == 0 { d } else { paint(d, side, color, t) }
        })
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::offset;

    #[test]
    fn orbit_tracks_are_continuous_across_frame_wrap_and_fit_both_sizes() {
        for side in [16_f32, 24.] {
            let r = side * 0.33;
            for step in 0..=96 {
                let p = offset(step as f32 / 96., r);
                let x = f32::from(p.x);
                let y = f32::from(p.y);
                assert!((x.hypot(y) - r).abs() < 0.0001);
                assert!(x.abs().max(y.abs()) + 0.13 * side <= side * 0.5);
            }
            assert!(f32::from(offset(0., r).x - offset(1., r).x).abs() < 0.0001);
        }
    }
}
