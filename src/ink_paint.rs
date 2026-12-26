//! Map drawings use the same camera as notes. Stroke geometry scales with
//! the map, while selection outlines and resize grips stay in logical pixels.
use crate::draw::{Palette, pos};
use gpui::*;
use std::collections::HashSet;
use videron_map::{
    Camera, Pos,
    ink::{Ink, InkColor, InkShape},
    p,
};

impl Palette {
    pub fn ink(self, color: InkColor) -> u32 {
        match color {
            InkColor::Theme(i @ 1..=4) => self.outline[i - 1],
            InkColor::Theme(_) => self.text,
            InkColor::Rgb(rgb) => rgb,
        }
    }
}

fn pt(v: Pos) -> Point<Pixels> {
    point(px(v.x), px(v.y))
}

pub fn paint(
    ink: &[Ink],
    selected: &HashSet<u64>,
    handles: Option<u64>,
    camera: Camera,
    bounds: Bounds<Pixels>,
    pal: Palette,
    window: &mut Window,
    cx: &mut App,
) {
    let mid = pos(bounds.center());
    let screen = |v| mid + camera.screen(v);
    let min = pos(bounds.origin);
    let max = pos(bounds.bottom_right());
    let zoom = camera.zoom;
    let mut outlines = Vec::new();
    for item in ink {
        let (lo, hi) = item.bounds();
        let (a, b) = (screen(lo), screen(hi));
        let pad = 22.
            + match &item.shape {
                InkShape::Pen(points) => points.profile().max_radius(item.style.width) * zoom,
                _ => item.style.width * zoom * 0.5,
            };
        if b.x < min.x - pad || a.x > max.x + pad || b.y < min.y - pad || a.y > max.y + pad {
            continue;
        }
        let color = pal.ink(item.style.color);
        if let InkShape::Text { text, size } = &item.shape {
            let em = size * zoom;
            let height = em * 1.3;
            for (row, line) in text.split('\n').enumerate() {
                let origin = a + p(0., row as f32 * height);
                if origin.y > max.y + pad {
                    break;
                }
                if !line.is_empty() && origin.y + height >= min.y - pad {
                    caption(line, origin, em, color, item.style.glow, window, cx);
                }
            }
        } else {
            let origin = screen(item.origin);
            // Include the widest halo and rounded corners in the clip.
            let extra = p(pad, pad);
            let clip = (
                (min - origin - extra) * (1. / zoom),
                (max - origin + extra) * (1. / zoom),
            );
            stroke(item, origin, zoom, color, clip, window);
        }
        if selected.contains(&item.id) || handles == Some(item.id) {
            outlines.push((item, a, b));
        }
    }

    // Keep grips above other drawings, even when the edited item is behind them.
    for (item, a, b) in outlines {
        selection_outline(a, b, pal, window);
        if handles == Some(item.id) {
            for (_, grip) in item.visible_handles(zoom) {
                window.paint_quad(quad(
                    Bounds::new(pt(screen(grip) - p(3.5, 3.5)), size(px(7.), px(7.))),
                    px(2.),
                    rgb(pal.panel),
                    px(1.25),
                    rgb(pal.highlight),
                    BorderStyle::Solid,
                ));
            }
        }
    }
}

pub(super) fn selection_outline(a: Pos, b: Pos, pal: Palette, window: &mut Window) {
    let extent = b - a + p(8., 8.);
    window.paint_quad(quad(
        Bounds::new(pt(a - p(4., 4.)), size(px(extent.x), px(extent.y))),
        px(2.),
        rgba(0),
        px(1.),
        rgb(pal.highlight),
        BorderStyle::Dashed,
    ));
}

fn caption(
    text: &str,
    at: Pos,
    em: f32,
    color: u32,
    glow: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let shape = |alpha: u32| {
        let run = TextRun {
            len: text.len(),
            font: font(super::FONT),
            color: rgba((color << 8) | alpha).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text.to_owned().into(), px(em), &[run], None)
    };
    let line = shape(255);
    let height = px(em * 1.3);
    if glow {
        let halo = shape(9);
        let radius = (em * 0.09).clamp(1., 4.);
        for i in 0..8 {
            let (y, x) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let origin = pt(at + p(x, y) * radius);
            let _ = halo.paint(origin, height, TextAlign::Left, None, window, cx);
        }
    }
    let _ = line.paint(pt(at), height, TextAlign::Left, None, window, cx);
}

// Composite from the faint outer edge inwards. Space the layers closer to
// the stroke where the falloff is steepest. Pressure paths can contain many
// thousands of samples, so keep their original four-pass budget.
const PEN_HALO: [(f32, u32); 4] = [(1., 3), (0.62, 8), (0.34, 13), (0.15, 17)];
const SHAPE_HALO: [(f32, u32); 6] = [
    (1., 2),
    (0.77, 4),
    (0.57, 7),
    (0.40, 9),
    (0.25, 11),
    (0.12, 12),
];

fn stroke(item: &Ink, origin: Pos, zoom: f32, color: u32, clip: (Pos, Pos), window: &mut Window) {
    let radius = (7. * zoom.sqrt()).clamp(4., 18.);
    if let InkShape::Pen(points) = &item.shape {
        for trace in points.traces(clip.0, clip.1, item.style.width, zoom) {
            if item.style.glow {
                for (factor, alpha) in PEN_HALO {
                    if let Some(path) = trace.path(origin, zoom, radius * factor) {
                        window.paint_path(path, rgba((color << 8) | alpha));
                    }
                }
            }
            if let Some(path) = trace.path(origin, zoom, 0.) {
                window.paint_path(path, rgb(color));
            }
        }
        return;
    }
    let width = (item.style.width * zoom).max(0.65);
    let mut layer = |weight: f32, alpha: u32, bend: f32| {
        let tint = rgba((color << 8) | alpha);
        let mut path =
            PathBuilder::stroke(px(weight)).with_style(PathStyle::Stroke(StrokeOptions {
                line_width: weight,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            }));
        match &item.shape {
            InkShape::Rect(s) => rectangle(&mut path, origin, *s * zoom, zoom, bend),
            InkShape::Ellipse(s) => ellipse(&mut path, origin, *s * zoom, bend),
            InkShape::Pen(_) | InkShape::Text { .. } => return,
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, tint);
        }
    };

    // Translucent outlines approximate a soft halo without blurring the whole map.
    if item.style.glow {
        for (factor, alpha) in SHAPE_HALO {
            layer(width + 2. * radius * factor, alpha, zoom);
        }
    }
    if let InkShape::Rect(s) | InkShape::Ellipse(s) = &item.shape
        && s.x.min(s.y) * zoom > 16.
        && zoom > 0.55
    {
        layer(width * 0.65, 135, -1.65 * zoom);
    }
    layer(width, 255, zoom);
}

// Offsets depend on dimensions, never position or time. The two traces stay
// aligned while panning and never jitter as the object is dragged.
fn rectangle(path: &mut PathBuilder, a: Pos, span: Pos, zoom: f32, bend: f32) {
    let b = a + span;
    let m = (a + b) * 0.5;
    let r = (span.x.min(span.y) * 0.15).min(10. * zoom);
    let dx = bend * (span.y / (100. * zoom)).min(1.);
    let dy = bend * (span.x / (100. * zoom)).min(1.);
    path.move_to(pt(p(a.x + r, a.y)));
    path.curve_to(pt(p(b.x - r, a.y)), pt(p(m.x, a.y - dy)));
    path.curve_to(pt(p(b.x, a.y + r)), pt(p(b.x, a.y)));
    path.curve_to(pt(p(b.x, b.y - r)), pt(p(b.x + 0.7 * dx, m.y)));
    path.curve_to(pt(p(b.x - r, b.y)), pt(b));
    path.curve_to(pt(p(a.x + r, b.y)), pt(p(m.x, b.y - 1.2 * dy)));
    path.curve_to(pt(p(a.x, b.y - r)), pt(p(a.x, b.y)));
    path.curve_to(pt(p(a.x, a.y + r)), pt(p(a.x - dx, m.y)));
    path.curve_to(pt(p(a.x + r, a.y)), pt(a));
    path.close();
}

fn ellipse(path: &mut PathBuilder, a: Pos, span: Pos, bend: f32) {
    let r = span * 0.5;
    let center = a + r;
    let x = p(r.x, 0.);
    let y = p(0., r.y);
    // Quarter-ellipse cubic controls, with a small variation along each tangent.
    let d = bend.signum() * bend.abs().min(r.x.min(r.y) * 0.07);
    let u = x * 0.5522848;
    let v = y * 0.5522848;
    path.move_to(pt(center - x));
    for (from, to, previous, next) in [
        (x * -1., y * -1., v * -1., u + p(d, 0.)),
        (y * -1., x, u - p(d, 0.), v + p(0., d)),
        (x, y, v - p(0., d), u * -1.),
        (y, x * -1., u * -1. + p(d, 0.), v * -1.),
    ] {
        path.cubic_bezier_to(
            pt(center + to),
            pt(center + from + previous),
            pt(center + to - next),
        );
    }
    path.close();
}

#[cfg(test)]
mod tests {
    use super::{PEN_HALO, SHAPE_HALO};

    #[test]
    fn glow_fades_to_a_soft_edge_without_a_bright_band() {
        for layers in [&PEN_HALO[..], &SHAPE_HALO[..]] {
            let mut opacity = 0.;
            let mut previous_radius = f32::INFINITY;
            for &(radius, alpha) in layers {
                assert!(radius > 0. && radius <= 1. && radius < previous_radius);
                let step = (1. - opacity) * alpha as f32 / 255.;
                assert!(step > 0. && step < 0.065);
                opacity += step;
                previous_radius = radius;
            }
            assert!(layers[0].1 <= 3);
            assert!((0.14..0.18).contains(&opacity));
        }
    }
}
