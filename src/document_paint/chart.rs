//! Table-linked chart in the board's own coordinate system. The same renderer
//! is used in saved history, ordinary drawing blocks and the live canvas.
use super::*;
use videron_map::legacy_content::Chart;

fn tick(x: f64) -> String {
    if x == 0. {
        "0".into()
    } else if !(0.001..1e6).contains(&x.abs()) {
        format!("{x:.1e}")
    } else {
        format!("{x:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    }
}

// The same axes, spacing and baseline drive drawing and hit-testing.
// All geometry here is in unrotated chart coordinates.
struct Plot {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    low: f64,
    high: f64,
    scale: f64,
    stride: f32,
}

impl Plot {
    fn new(chart: &Chart, size: Pos) -> Option<Self> {
        let (left, right, bottom) = (55., size.x - 17., size.y - 28.);
        let top = if chart.series.len() > 1 && size.y > 165. {
            58.
        } else {
            41.
        };
        if left + 1. >= right
            || top + 1. >= bottom
            || chart.labels.is_empty()
            || chart.message.is_some()
        {
            return None;
        }
        let mut low = if chart.bars { 0. } else { f64::INFINITY };
        let mut high = if chart.bars { 0. } else { f64::NEG_INFINITY };
        for n in chart
            .series
            .iter()
            .flat_map(|(_, values)| values.iter().flatten())
        {
            low = low.min(*n);
            high = high.max(*n);
        }
        if !low.is_finite() || !high.is_finite() {
            return None;
        }
        let amplitude = low.abs().max(high.abs());
        let scale = if amplitude == 0. { 1. } else { amplitude };
        low /= scale;
        high /= scale;
        if low == high {
            low -= 0.2;
            high += 0.2;
        }
        Some(Self {
            left,
            right,
            top,
            bottom,
            low,
            high,
            scale,
            stride: (right - left) / chart.labels.len() as f32,
        })
    }
    fn x(&self, i: usize) -> f32 {
        self.left + (i as f32 + 0.5) * self.stride
    }
    fn y(&self, n: f64) -> f32 {
        self.bottom
            - (((n / self.scale - self.low) / (self.high - self.low)).clamp(0., 1.) as f32)
                * (self.bottom - self.top)
    }
    fn bar(&self, x: f32, j: usize, count: usize) -> (f32, f32) {
        let step = self.stride * 0.74 / count as f32;
        (x - self.stride * 0.37 + j as f32 * step, step * 0.92)
    }
}

pub(crate) fn point_at(chart: &Chart, size: Pos, at: Pos, z: f32) -> Option<(usize, usize, Pos)> {
    let plot = Plot::new(chart, size)?;
    let tolerance = (8. / z).max(3.);
    let base = plot.y(0.);
    let mut best = None;
    let mut distance = tolerance * tolerance;
    // Search only the labels covered by the cursor, even for dense charts.
    let reach = if chart.bars { 0. } else { tolerance };
    let index = |x: f32| ((x - plot.left) / plot.stride).floor() as usize;
    let first = index(at.x - reach);
    let last = index(at.x + reach).min(chart.labels.len() - 1);
    for (j, (_, values)) in chart.series.iter().enumerate() {
        for i in first..=last {
            let Some(Some(value)) = values.get(i) else {
                continue;
            };
            let x = plot.x(i);
            let y = plot.y(*value);
            if chart.bars {
                let (a, width) = plot.bar(x, j, chart.series.len());
                if (a..=a + width.max(0.45 / z)).contains(&at.x)
                    && (base.min(y) - 1. / z..=base.max(y) + 1. / z).contains(&at.y)
                {
                    return Some((j, i, p(a + width * 0.5, y)));
                }
            } else {
                let d = (at - p(x, y)).norm2();
                if d <= distance {
                    distance = d;
                    best = Some((j, i, p(x, y)));
                }
            }
        }
    }
    best
}

pub(super) fn paint(
    chart: &Chart,
    origin: Pos,
    extent: Pos,
    turn: Turn,
    z: f32,
    pal: Palette,
    w: &mut Window,
    cx: &mut App,
) {
    if extent.x < 2. || extent.y < 2. || z <= 0. {
        return;
    }
    let frame = rect(origin, extent);
    let colors = if pal.bg == DARK.bg {
        [0xc3c9db, 0xb59c84, 0xa899b9, 0x92b7ac, 0xe5c58b, 0xcb9b9e]
    } else {
        [0x4b5877, 0x826849, 0x786789, 0x47736d, 0x736c58, 0x82666a]
    };
    let color = |index: usize| colors[index % colors.len()];
    let (width, height) = (extent.x / z, extent.y / z);
    turn.quad(frame, 6. * z, rgb(pal.panel), 1., rgb(pal.line), w);
    w.with_content_mask(
        Some(ContentMask {
            bounds: turn.bounds(frame),
        }),
        |w| {
            let at = |x, y| origin + p(x, y) * z;
            let label = |s: &str,
                         x: f32,
                         y: f32,
                         space: f32,
                         em: f32,
                         c,
                         align,
                         w: &mut Window,
                         cx: &mut App| {
                // The screen-space clip is the bounding box of the rotated chart.
                // Keep legends and end ticks inside its original local rectangle.
                let space = space.min(width - x);
                if space > 0. && y >= 0. && y + em * 1.6 <= height {
                    text_at(
                        turn,
                        s,
                        rect(at(x, y), p(space, em * 1.6) * z),
                        em * z,
                        c,
                        em > 12.,
                        align,
                        w,
                        cx,
                    );
                }
            };
            label(
                &chart.title,
                14.,
                8.,
                width - 28.,
                14.,
                pal.text,
                TextAlign::Left,
                w,
                cx,
            );
            if let Some(message) = chart.message {
                label(
                    message,
                    8.,
                    height * 0.5 - 9.,
                    width - 16.,
                    12.,
                    pal.muted,
                    TextAlign::Center,
                    w,
                    cx,
                );
                return;
            }
            if chart.series.len() > 1 && height > 165. {
                let mut x = 14.;
                for (i, (name, _)) in chart.series.iter().enumerate() {
                    if x > width - 68. {
                        label(
                            &format!("+{}", chart.series.len() - i),
                            x,
                            31.,
                            width - x - 6.,
                            10.,
                            pal.muted,
                            TextAlign::Left,
                            w,
                            cx,
                        );
                        break;
                    }
                    let space = (name.chars().count() as f32 * 7. + 8.).clamp(25., 102.);
                    turn.fill(rect(at(x, 36.), p(7., 7.) * z), rgb(color(i)), w);
                    label(
                        name,
                        x + 11.,
                        31.,
                        space,
                        10.,
                        pal.muted,
                        TextAlign::Left,
                        w,
                        cx,
                    );
                    x += space + 21.;
                }
            }
            let Some(plot) = Plot::new(chart, p(width, height)) else {
                return;
            };
            let Plot {
                left,
                right,
                low,
                high,
                scale,
                stride,
                bottom,
                ..
            } = plot;
            let y = |n: f64| plot.y(n);
            for i in 0..=3 {
                let value = (low + (high - low) * i as f64 / 3.) * scale;
                if !value.is_finite() {
                    continue;
                }
                turn.fill(
                    rect(at(left, y(value)), p((right - left) * z, 1.)),
                    rgb(pal.line),
                    w,
                );
                label(
                    &tick(value),
                    4.,
                    y(value) - 8.,
                    left - 11.,
                    10.,
                    pal.muted,
                    TextAlign::Right,
                    w,
                    cx,
                );
            }
            let count = chart.labels.len();
            let x = |i: usize| plot.x(i);
            let every = (44. / stride).ceil() as usize;
            for i in (0..count).step_by(every.max(1)) {
                let space = (stride * every as f32).min(100.);
                label(
                    &chart.labels[i],
                    (x(i) - space * 0.5).max(0.),
                    bottom + 5.,
                    space,
                    10.,
                    pal.muted,
                    TextAlign::Center,
                    w,
                    cx,
                );
            }
            let axis = y(0.);
            if chart.bars {
                turn.fill(
                    rect(at(left, axis), p((right - left) * z, 1.)),
                    rgb(pal.muted),
                    w,
                );
            }
            for (j, (_, values)) in chart.series.iter().enumerate() {
                let col = color(j);
                let mut path = PathBuilder::stroke(px((z * 2.).max(0.7)));
                let mut connected = false;
                let mut lines = false;
                for (i, value) in values.iter().enumerate() {
                    let Some(value) = value else {
                        connected = false;
                        continue;
                    };
                    let (x, y) = (x(i), y(*value));
                    if chart.bars {
                        let (start, width) = plot.bar(x, j, chart.series.len());
                        let a = at(start, y.min(axis));
                        turn.fill(
                            rect(a, p((width * z).max(0.45), ((y - axis).abs() * z).max(0.5))),
                            rgb(col),
                            w,
                        );
                    } else {
                        // A circular marker only needs its center transformed.
                        let point = turn.map(at(x, y));
                        if connected {
                            path.line_to(pt(point));
                            lines = true
                        } else {
                            path.move_to(pt(point))
                        }
                        if count <= 32 || !connected {
                            let r = (z * 3.).max(1.);
                            w.paint_quad(quad(
                                rect(point - p(r, r), p(2. * r, 2. * r)),
                                px(r),
                                rgb(col),
                                px(0.),
                                rgb(col),
                                BorderStyle::Solid,
                            ));
                        }
                        connected = true;
                    }
                }
                if lines && let Ok(path) = path.build() {
                    w.paint_path(path, rgb(col))
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::{Chart, p, point_at};
    #[test]
    fn chart_inspection_distinguishes_negative_bars_and_skips_empty_points() {
        let mut c = Chart {
            series: vec![("A".into(), vec![Some(-2.), None, Some(2.)])],
            labels: vec!["a".into(), "b".into(), "c".into()],
            ..Default::default()
        };
        let size = p(372., 269.);
        assert_eq!(
            point_at(&c, size, p(106., 238.), 1.),
            Some((0, 0, p(105., 241.)))
        );
        assert_eq!(point_at(&c, size, p(205., 141.), 1.), None);
        assert_eq!(point_at(&c, size, p(310., 41.), 2.), None);
        c.bars = true;
        assert_eq!(
            point_at(&c, size, p(106., 167.), 1.),
            Some((0, 0, p(102.04, 241.)))
        );
        assert_eq!(point_at(&c, size, p(305., 156.), 1.), None);
        assert_eq!(
            point_at(&c, size, p(305., 86.), 1.),
            Some((0, 2, p(302.04, 41.)))
        );
        c.message = Some("missing");
        assert_eq!(point_at(&c, size, p(305., 86.), 1.), None);
    }
}
