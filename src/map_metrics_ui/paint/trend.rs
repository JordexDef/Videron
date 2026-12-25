//! One renderer for the table picker, reading card, map and list.
//! Render only contiguous samples. Never infer a slope across a missing value.
use super::*;
use videron_map::legacy_table::number_text;

// Keep the column or row index on the horizontal axis, including gaps. Use
// the original range for close numbers, and halve only when max-min overflows.
fn plot(values: &[Option<f64>]) -> Vec<Option<Pos>> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &v in values.iter().flatten().filter(|v| v.is_finite()) {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if lo > hi {
        return vec![];
    }
    let scale = if (hi - lo).is_finite() { 1. } else { 0.5 };
    let span = hi * scale - lo * scale;
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let value = v.filter(|v| v.is_finite())?;
            let x = if values.len() == 1 {
                0.5
            } else {
                i as f32 / (values.len() - 1) as f32
            };
            let y = if span == 0. {
                0.5
            } else {
                (hi * scale - value * scale) / span
            };
            Some(p(x, y as f32))
        })
        .collect()
}

/// A change is meaningful only between adjacent observations.
pub(crate) fn latest(values: &[Option<f64>]) -> Option<(f64, Option<f64>)> {
    let mut samples = values.iter().rev();
    let last = samples.find_map(|v| v.filter(|v| v.is_finite()))?;
    let change = samples
        .next()
        .copied()
        .flatten()
        .map(|v| last - v)
        .filter(|v| v.is_finite());
    Some((last, change))
}

pub(crate) fn list_trend(values: &[Option<f64>], pal: Palette) -> Option<Div> {
    let (last, _) = latest(values)?;
    Some(
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .child(sparkline(values, 78., 24., pal))
            .child(
                div()
                    .max_w(px(76.))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(13.))
                    .text_color(rgb(pal.accent()))
                    .child(number_text(last)),
            ),
    )
}

fn dot(w: &mut Window, at: Point<Pixels>, radius: f32, color: Rgba) {
    let r = px(radius);
    w.paint_quad(quad(
        Bounds::new(at - point(r, r), size(r + r, r + r)),
        r,
        color,
        px(0.),
        color,
        BorderStyle::Solid,
    ));
}

pub(crate) fn sparkline(
    values: &[Option<f64>],
    width: f32,
    height: f32,
    pal: Palette,
) -> AnyElement {
    let points = plot(values);
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let width = (f32::from(bounds.size.width) - 8.).max(0.);
            let height = (f32::from(bounds.size.height) - 8.).max(0.);
            let screen =
                |v: Pos| bounds.origin + point(px(4. + width * v.x), px(4. + height * v.y));
            let base = |at: Point<Pixels>| point(at.x, bounds.bottom() - px(1.));
            let tint = pal.accent();
            let mut line = PathBuilder::stroke(px(1.65));
            let mut fill = PathBuilder::fill();
            let mut connected = false;
            let mut end = None;
            for run in points.split(Option::is_none).filter(|r| !r.is_empty()) {
                let mut samples = run.iter().flatten().copied().map(screen);
                let Some(start) = samples.next() else {
                    continue;
                };
                end = Some(start);
                if run.len() == 1 {
                    dot(w, start, 1.7, rgb(tint));
                    continue;
                }
                connected = true;
                line.move_to(start);
                fill.move_to(base(start));
                fill.line_to(start);
                let mut last = start;
                for at in samples {
                    line.line_to(at);
                    fill.line_to(at);
                    last = at;
                }
                fill.line_to(base(last));
                fill.close();
                end = Some(last);
            }
            if connected {
                if let Ok(path) = fill.build() {
                    w.paint_path(
                        path,
                        linear_gradient(
                            180.,
                            linear_color_stop(rgba((tint << 8) | 62), 0.),
                            linear_color_stop(rgba((tint << 8) | 4), 1.),
                        ),
                    );
                }
                if let Ok(path) = line.build() {
                    w.paint_path(path, rgb(tint));
                }
            }
            if let Some(at) = end {
                dot(w, at, 4., rgba((tint << 8) | 50));
                dot(w, at, 2.2, rgb(tint));
            }
        },
    )
    .w(px(width))
    .h(px(height))
    .flex_shrink_0()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{latest, p, plot};

    #[test]
    fn change_ignores_trailing_blanks_but_never_bridges_a_gap() {
        assert_eq!(latest(&[Some(-2.), Some(0.), None]), Some((0., Some(2.))));
        assert_eq!(latest(&[Some(4.), None, Some(1.)]), Some((1., None)));
        assert_eq!(
            latest(&[Some(f64::MAX), Some(-f64::MAX)]),
            Some((-f64::MAX, None))
        );
        assert_eq!(latest(&[None, Some(f64::NAN)]), None);
    }
    #[test]
    fn holes_leave_space_and_zero_is_a_measurement() {
        assert_eq!(
            plot(&[None, Some(0.), None, Some(f64::NAN), Some(4.)]),
            vec![None, Some(p(0.25, 1.)), None, None, Some(p(1., 0.))]
        );
        assert_eq!(plot(&[Some(0.)]), vec![Some(p(0.5, 0.5))]);
        assert!(plot(&[None, Some(f64::INFINITY)]).is_empty());
    }

    #[test]
    fn extreme_values_and_equal_samples_stay_in_view() {
        assert_eq!(
            plot(&[Some(f64::MAX), Some(0.), Some(-f64::MAX)]),
            vec![Some(p(0., 0.)), Some(p(0.5, 0.5)), Some(p(1., 1.))]
        );
        assert_eq!(
            plot(&[Some(7.), Some(7.)]),
            vec![Some(p(0., 0.5)), Some(p(1., 0.5))]
        );
    }
}
