use super::*;
use crate::{
    legacy_content::Chart,
    legacy_table::{Table, column},
};

#[derive(Clone, Copy)]
struct Palette {
    paper: u32,
    panel: u32,
    text: u32,
    muted: u32,
    grid: u32,
    header: u32,
    error: u32,
}

impl Canvas<'_> {
    fn palette(&self) -> Palette {
        if self.dark {
            Palette {
                paper: 0x171717,
                panel: 0x222222,
                text: 0xededed,
                muted: 0xa6a6a6,
                grid: 0x353535,
                header: 0x2a2a2a,
                error: 0xff9595,
            }
        } else {
            Palette {
                paper: 0xfafafa,
                panel: 0xffffff,
                text: 0x252629,
                muted: 0x60636b,
                grid: 0xd6d7db,
                header: 0xe9eaee,
                error: 0x9d302e,
            }
        }
    }

    pub(super) fn table(&mut self, table: &Table, size: Pos) {
        let pal = self.palette();
        let z = self.zoom;
        let title = if table.show_name { 33. * z } else { 0. };
        let letters = if table.show_column_letters {
            24. * z
        } else {
            0.
        };
        let numbers = if table.show_row_numbers { 30. * z } else { 0. };
        let dx = (size.x - numbers) / table.cols as f32;
        let dy = (size.y - title - letters) / table.rows as f32;
        self.rect(Pos::default(), size, pal.grid);
        let mut cell = |at: Pos, size: Pos, label: &str, bg: u32, fg: u32, align: &str, em: f32| {
            if size.x < 1. || size.y < 1. {
                return;
            }
            self.rect(at + p(0.5, 0.5), size - p(1., 1.), bg);
            let inset = p((8. * z).min(size.x * 0.18), 0.);
            self.text(
                label,
                at + inset,
                size - inset * 2.,
                em * z,
                fg,
                align,
                false,
            );
        };
        if table.show_name {
            cell(
                Pos::default(),
                p(size.x, title),
                &table.name,
                pal.panel,
                pal.text,
                "left",
                14.,
            );
        }
        let x = |c: usize| numbers + c as f32 * dx;
        if table.show_column_letters {
            cell(
                p(0., title),
                p(numbers, letters),
                "",
                pal.panel,
                pal.muted,
                "center",
                11.,
            );
            for c in 0..table.cols {
                cell(
                    p(x(c), title),
                    p(dx, letters),
                    &column(c),
                    pal.panel,
                    pal.muted,
                    "center",
                    11.,
                );
            }
        }
        if dy < 1. {
            return;
        }
        for r in 0..table.rows {
            let y = title + letters + r as f32 * dy;
            if table.show_row_numbers {
                cell(
                    p(0., y),
                    p(numbers, dy),
                    &(r + 1).to_string(),
                    pal.panel,
                    pal.muted,
                    "center",
                    11.,
                );
            }
            for c in 0..table.cols {
                let v = table.cell(r, c);
                cell(
                    p(x(c), y),
                    p(dx, dy),
                    &v.text,
                    if v.header { pal.header } else { pal.paper },
                    if v.error { pal.error } else { pal.text },
                    if v.right { "right" } else { "left" },
                    14.,
                );
            }
        }
    }

    pub(super) fn chart(&mut self, chart: &Chart, size: Pos) {
        let pal = self.palette();
        let z = self.zoom;
        let colors = if self.dark {
            [0xc3c9db, 0xb59c84, 0xa899b9, 0x92b7ac, 0xe5c58b, 0xcb9b9e]
        } else {
            [0x4b5877, 0x826849, 0x786789, 0x47736d, 0x736c58, 0x82666a]
        };
        self.rect(Pos::default(), size, pal.grid);
        self.rect(p(1., 1.), size - p(2., 2.), pal.panel);
        self.text(
            &chart.title,
            p(14., 8.) * z,
            p(size.x - 28. * z, 22. * z),
            14. * z,
            pal.text,
            "left",
            false,
        );
        if let Some(message) = chart.message {
            self.text(
                message,
                Pos::default(),
                size,
                12. * z,
                pal.muted,
                "center",
                false,
            );
            return;
        }
        let (left, right, bottom) = (55. * z, size.x - 17. * z, size.y - 28. * z);
        let mut top = 41. * z;
        if chart.series.len() > 1 && size.y > 165. * z {
            let mut x = 14. * z;
            for (i, (name, _)) in chart.series.iter().enumerate() {
                if x > size.x - 68. * z {
                    break;
                }
                let space = (name.chars().count() as f32 * 7. + 8.).clamp(25., 102.) * z;
                self.rect(p(x, 36. * z), p(7., 7.) * z, colors[i % colors.len()]);
                let at = p(x + 11. * z, 31. * z);
                self.text(
                    name,
                    at,
                    p(space.min(size.x - at.x), 16. * z),
                    10. * z,
                    pal.muted,
                    "left",
                    false,
                );
                x += space + 21. * z;
            }
            top += 17. * z;
        }
        if right - left < 1.
            || bottom - top < 1.
            || chart.labels.is_empty()
            || chart.series.is_empty()
        {
            return;
        }
        let (mut lo, mut hi) = if chart.bars {
            (0_f64, 0_f64)
        } else {
            (f64::INFINITY, f64::NEG_INFINITY)
        };
        for &v in chart
            .series
            .iter()
            .flat_map(|(_, values)| values.iter().flatten())
        {
            lo = lo.min(v);
            hi = hi.max(v);
        }
        if !lo.is_finite() || !hi.is_finite() {
            return;
        }
        let scale = lo.abs().max(hi.abs()).max(f64::MIN_POSITIVE);
        lo /= scale;
        hi /= scale;
        if lo == hi {
            lo -= 0.2;
            hi += 0.2
        }
        let y =
            |v: f64| bottom - ((v / scale - lo) / (hi - lo)).clamp(0., 1.) as f32 * (bottom - top);
        for i in 0..=3 {
            let v = (lo + (hi - lo) * i as f64 / 3.) * scale;
            if !v.is_finite() {
                continue;
            }
            let tick = if v != 0. && !(0.001..1e6).contains(&v.abs()) {
                format!("{v:.1e}")
            } else {
                format!("{v:.3}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .into()
            };
            self.rect(p(left, y(v)), p(right - left, 1.), pal.grid);
            self.text(
                &tick,
                p(4. * z, y(v) - 8. * z),
                p(44., 16.) * z,
                10. * z,
                pal.muted,
                "right",
                false,
            );
        }
        let stride = (right - left) / chart.labels.len() as f32;
        let x = |i: usize| left + (i as f32 + 0.5) * stride;
        let every = (44. * z / stride).ceil().max(1.) as usize;
        for i in (0..chart.labels.len()).step_by(every) {
            let span = (stride * every as f32).min(100. * z);
            let at = p((x(i) - span * 0.5).max(0.), bottom + 5. * z);
            self.text(
                &chart.labels[i],
                at,
                p(span.min(size.x - at.x), 16. * z),
                10. * z,
                pal.muted,
                "center",
                false,
            );
        }
        for (j, (_, values)) in chart.series.iter().enumerate() {
            if (self.cancel)() {
                return;
            }
            let ink = colors[j % colors.len()];
            let mut line = PathBuilder::new();
            let mut markers = PathBuilder::new();
            let mut connected = false;
            for (i, value) in values.iter().enumerate() {
                let Some(v) = value else {
                    connected = false;
                    continue;
                };
                let (x, at) = (x(i), y(*v));
                if chart.bars {
                    let step = stride * 0.74 / chart.series.len() as f32;
                    let axis = y(0.);
                    self.rect(
                        p(x - stride * 0.37 + j as f32 * step, at.min(axis)),
                        p((step * 0.92).max(0.45), (at - axis).abs().max(0.5)),
                        ink,
                    );
                } else {
                    if connected {
                        line.line_to(x, at)
                    } else {
                        line.move_to(x, at)
                    }
                    if values.len() <= 32 || !connected {
                        markers.push_circle(x, at, (3. * z).max(1.))
                    }
                    connected = true;
                }
            }
            if let Some(line) = line.finish() {
                self.stroke(&line, 2. * z, ink, None)
            }
            if let Some(markers) = markers.finish() {
                self.fill(&markers, ink)
            }
        }
    }
}
