//! Projected note art shared by the map and the appearance preview.
use super::{LabelLayout, Palette, Shape, pt, rect, symbol};
use crate::{
    map_metrics_ui::{Mark, Status},
    tab_icon,
};
use gpui::*;
use std::{f32::consts::FRAC_1_SQRT_2 as DIAGONAL, sync::OnceLock};
use videron_map::{Appearance, BadgeSize, Pos, p};

const LOCK: &str = "phosphor/lock-key";
const PIN: &str = "status/pin";
const DONE: &str = "status/task-done";
const CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 8l3.2 3.3L13 4.7" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
pub(super) struct Geometry {
    pub vertices: Vec<Pos>,
    pub apothem: f32,
    anchors: [Pos; 5],
    clearance: f32,
    icon_scale: f32,
}

/// Unit-radius geometry. The first four rays point at the two side badges,
/// lock and pin. The fifth reserves space for the original bottom task mark.
pub(super) fn geometry(shape: Shape) -> &'static Geometry {
    static CACHE: [OnceLock<Geometry>; 6] = [const { OnceLock::new() }; 6];
    CACHE[shape as usize].get_or_init(|| {
        let vertices: Vec<_> = shape.vertices().collect();
        let mut anchors = [
            p(-0.866_025_4, 0.5),
            p(0.866_025_4, 0.5),
            p(-DIAGONAL, -DIAGONAL),
            p(DIAGONAL, -DIAGONAL),
            p(0., 1.),
        ];
        let mut apothem = 1.;
        if !vertices.is_empty() {
            // Each edge midpoint m is also a normal. Its line is x·m = m·m.
            let midpoints = vertices
                .iter()
                .zip(vertices.iter().cycle().skip(1))
                .map(|(&a, &b)| (a + b) * 0.5);
            let squared = midpoints.clone().next().unwrap().norm2();
            apothem = squared.sqrt();
            for ray in &mut anchors {
                let projection = midpoints.clone().map(|m| m.dot(*ray)).fold(0., f32::max);
                *ray = *ray * (squared / projection);
            }
        }
        let mut clearance = 0.6_f32;
        for (i, &a) in anchors.iter().enumerate() {
            for &b in &anchors[..i] {
                clearance = clearance.min((a - b).norm2().sqrt() * 0.47);
            }
        }
        Geometry {
            vertices,
            apothem,
            anchors,
            clearance,
            icon_scale: (apothem * 1.68).min(1.05),
        }
    })
}

fn badge_radius(r: f32, style: Appearance) -> f32 {
    if r <= 12. {
        return 0.;
    }
    let scale = match style.badge_size {
        BadgeSize::Hidden => return 0.,
        BadgeSize::Small => 0.75,
        BadgeSize::Normal => 1.,
        BadgeSize::Large => 1.35,
    };
    let regular = (r * 0.2).clamp(8., 18.);
    if style.left_icon.is_some() || style.right_icon.is_some() {
        regular.min(r * geometry(style.shape).clearance / 1.35) * scale
    } else {
        (regular * scale).min(r * 0.6)
    }
}

pub(super) struct Marker {
    pub center: Pos,
    pub r: f32,
    shape: Shape,
    tint: Option<u32>,
    swatch: usize,
    icon: Option<&'static str>,
    icon_size: f32,
    badges: [Option<&'static str>; 4],
    badge: f32,
    task: Mark,
}

impl Marker {
    pub fn new(
        center: Pos,
        r: f32,
        style: Appearance,
        locked: bool,
        pinned: bool,
        swatch: usize,
    ) -> Self {
        let main = style.icon.or(locked.then_some(LOCK));
        let pin = pinned && r > 7.;
        let badges = [
            style.left_icon,
            style.right_icon,
            (locked && main != Some(LOCK)).then_some(LOCK),
            (pin && main.is_some()).then_some(PIN),
        ];
        let badge = if badges.iter().any(Option::is_some) {
            badge_radius(r, style)
        } else {
            0.
        };
        let (icon, icon_size) = match main {
            Some(id) => (Some(id), r * geometry(style.shape).icon_scale),
            None if pin => (Some(PIN), 12.8),
            None => (None, 0.),
        };
        Self {
            center,
            r: r.max(1.25),
            shape: style.shape,
            tint: style.color,
            swatch,
            icon: icon.filter(|_| icon_size >= 5.),
            icon_size,
            badges,
            badge,
            task: Mark::default(),
        }
    }

    pub fn with_task(mut self, mut task: Mark, style: Appearance) -> Self {
        if task.status == Some(Status::Done) {
            self.badge = badge_radius(self.r, style);
        }
        // Keep the overview legible with thousands of small dots.
        if self.r <= 7. {
            task.progress = None;
        }
        self.task = task;
        self
    }

    pub fn quad_only(&self) -> bool {
        self.shape == Shape::Circle
            && self.icon.is_none()
            && self.badge == 0.
            && self.task.progress.is_none()
    }

    // Only the plain, undecorated overview dots share a preconverted ink.
    pub fn plain_dot(&self) -> Option<usize> {
        (self.r < 3. && self.tint.is_none() && self.task.status.is_none() && self.quad_only())
            .then_some(self.swatch)
    }

    fn badge_positions(&self) -> impl Iterator<Item = (Pos, &'static str)> {
        let anchors = &geometry(self.shape).anchors;
        self.badges
            .iter()
            .zip(anchors)
            .filter_map(|(&id, &offset)| Some((self.center + offset * self.r, id?)))
            .chain((self.task.status == Some(Status::Done)).then(|| {
                let slot = if self.badges[0].is_some() { 4 } else { 0 };
                (self.center + anchors[slot] * self.r, DONE)
            }))
    }

    // Keep caption targets stable on hover and selection. LabelLayout adds
    // four pixels of clearance, so even the outermost ring fits here.
    pub fn label_radius(&self, matched: bool) -> f32 {
        let outward = if self.task.status == Some(Status::Done) && self.badges[0].is_some() {
            self.badge
        } else {
            0.
        };
        let progress = if self.task.progress.is_some() { 7. } else { 0. };
        self.r + outward.max(progress + if matched { 5. } else { 0. })
    }

    pub fn reserve(&self, layout: &mut LabelLayout<'_>, matched: bool) {
        layout.add_symbol(self.center, self.label_radius(matched));
        if self.badge > 0. {
            for (center, _) in self.badge_positions() {
                layout.add_symbol(center, self.badge);
            }
        }
    }

    fn ring_radius(&self, selected: bool, hovered: bool) -> f32 {
        self.r
            + if self.task.progress.is_some() { 7. } else { 0. }
            + if selected {
                8.
            } else if hovered {
                6.5
            } else {
                (2.5 + self.r * 0.22).min(6.)
            }
    }

    pub fn search_ring(&self, window: &mut Window, color: u32, selected: bool, hovered: bool) {
        let r = self.ring_radius(selected, hovered);
        // A transparent outline leaves adjacent notes and connections visible.
        // Circles stay in the existing batched quad layer at every zoom.
        if self.shape == Shape::Circle {
            window.paint_quad(quad(
                rect(self.center - p(r, r), 2. * r, 2. * r),
                px(r),
                rgba(0),
                px(2.),
                rgb(color),
                BorderStyle::Solid,
            ));
        } else {
            let mut path = PathBuilder::stroke(px(2.));
            super::trace_polygon(&mut path, self.center, r, self.shape);
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(color));
            }
        }
    }

    // Hover hints at the next target. Selection keeps the stronger ring,
    // even while the pointer is over the selected note.
    fn pointer_ring(pal: Palette, selected: bool, hovered: bool) -> Option<(u32, f32, f32)> {
        if selected {
            Some((pal.accent(), 3.5, 2.))
        } else if hovered {
            Some((pal.related(), 2., 1.35))
        } else {
            None
        }
    }

    pub fn paint(
        &self,
        window: &mut Window,
        cx: &App,
        pal: Palette,
        selected: bool,
        hovered: bool,
    ) {
        let c = self.center;
        let r = self.r;
        if let Some((ink, offset, width)) = Self::pointer_ring(pal, selected, hovered) {
            symbol(window, c, r + offset, self.shape, pal.bg, ink, width);
        }
        if let Some(ratio) = self.task.progress {
            progress(window, c, r + 6.5, ratio, pal);
        }
        let light = pal.bg == super::LIGHT.bg;
        let (body, ink) = match self.tint {
            Some(tint) => colors(tint, light, selected, hovered),
            None => (pal.body[self.swatch], pal.outline[self.swatch]),
        };
        let (body, ink, line) = match self.task.status {
            Some(Status::Done) => (pal.body[2], pal.outline[2], 1.7),
            Some(Status::Working) => (body, pal.outline[1], 1.7),
            Some(Status::Blocked) => (body, pal.search, 1.8),
            Some(Status::Cancelled) => (body, pal.muted, 1.35),
            _ => (body, ink, 1.15),
        };
        if self.shape == Shape::Circle
            && r > 6.
            && matches!(self.task.status, Some(Status::Blocked | Status::Cancelled))
        {
            window.paint_quad(quad(
                rect(c - p(r, r), 2. * r, 2. * r),
                px(r),
                rgb(body),
                px(line),
                rgb(ink),
                BorderStyle::Dashed,
            ));
        } else if !(r < 3.
            && self.shape != Shape::Circle
            && overview_polygon(window, cx, self.shape, c, r, ink))
        {
            symbol(
                window,
                c,
                r,
                self.shape,
                if r < 3. { ink } else { body },
                ink,
                if r < 3. { 0. } else { line },
            );
        }

        if self.icon.is_none() && self.badge == 0. {
            return;
        }
        let icon = if light {
            rgb(0x35383f)
        } else {
            rgba(0xf0f0f0eb)
        };
        let draw = |window: &mut Window, id, center, diameter| {
            let tint = match id {
                PIN => rgba((ink << 8) | 222),
                DONE => rgb(pal.outline[2]),
                _ => icon,
            };
            paint_svg(window, cx, id, center, diameter, tint.into());
        };
        if let Some(id) = self.icon {
            draw(window, id, c, self.icon_size);
        }
        if self.badge > 0. {
            let b = self.badge;
            for (at, id) in self.badge_positions() {
                window.paint_quad(quad(
                    rect(at - p(b, b), 2. * b, 2. * b),
                    px(b),
                    rgb(if light { 0xffffff } else { 0x252525 }),
                    px(1.),
                    rgba((ink << 8) | 128),
                    BorderStyle::Solid,
                ));
                draw(window, id, at, b * if id == PIN { 2. } else { 1.52 });
            }
        }
    }
}

// A track stays visible at zero. At 100% a quad avoids both the arc's
// coincident endpoints and unnecessary path tessellation.
fn progress(window: &mut Window, c: Pos, r: f32, ratio: f32, pal: Palette) {
    let tint = pal.outline[2];
    let track = if ratio >= 1. {
        rgb(tint)
    } else {
        rgba((tint << 8) | 60)
    };
    window.paint_quad(quad(
        rect(c - p(r, r), 2. * r, 2. * r),
        px(r),
        rgba(0),
        px(2.4),
        track,
        BorderStyle::Solid,
    ));
    if ratio <= 0. || ratio >= 1. {
        return;
    }
    let (sin, cos) = (ratio * std::f32::consts::TAU).sin_cos();
    let mut path = PathBuilder::stroke(px(2.4));
    path.move_to(pt(c - p(0., r)));
    path.arc_to(
        point(px(r), px(r)),
        px(0.),
        ratio > 0.5,
        true,
        pt(c + p(sin, -cos) * r),
    );
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(tint));
    }
}

// Keep the full sRGB tint in the fill. As in map-palette.js, cap the
// luminance of outlines on paper. Lift very dark outlines on charcoal too.
fn colors(rgb: u32, light: bool, selected: bool, hovered: bool) -> (u32, u32) {
    let channels = [
        (rgb >> 16) as f32,
        ((rgb >> 8) & 255) as f32,
        (rgb & 255) as f32,
    ];
    let [r, g, b] = channels;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let alpha = if selected {
        0.24
    } else if hovered {
        0.20
    } else {
        0.152
    };
    let (base, alpha) = if light {
        (251., alpha + 0.08)
    } else {
        (27., alpha)
    };
    let packed = |values: [f32; 3]| {
        values
            .into_iter()
            .fold(0, |acc, c| (acc << 8) | c.round() as u32)
    };
    let fill = packed(channels.map(|c| base + (c - base) * alpha));
    let edge = if light && luma > 88. {
        packed(channels.map(|c| c * (88. / luma)))
    } else if !light && luma < 110. {
        packed(channels.map(|c| c + (255. - c) * ((110. - luma) / (255. - luma))))
    } else {
        rgb
    };
    (fill, edge)
}

fn paint_svg(
    window: &mut Window,
    cx: &App,
    id: &'static str,
    center: Pos,
    diameter: f32,
    ink: Hsla,
) {
    if diameter < 5. {
        return;
    }
    let svg = match id {
        PIN => tab_icon::PIN_SVG,
        DONE => CHECK,
        _ => match tab_icon::sticker(id) {
            Some(svg) => svg,
            None => return,
        },
    };
    let _ = paint_mask(window, cx, id, svg, center, diameter, ink);
}

// At overview scale a polygon is a single solid mark. Share its alpha
// mask just like an icon. Only the five unit shapes are cached, never
// a user's colour, position, identifier or an entire obsolete frame.
fn overview_mask(shape: Shape) -> (&'static str, &'static str) {
    static MASKS: [OnceLock<String>; 6] = [const { OnceLock::new() }; 6];
    let key = match shape {
        Shape::Square => "overview/square",
        Shape::Diamond => "overview/diamond",
        Shape::Triangle => "overview/triangle",
        Shape::Pentagon => "overview/pentagon",
        Shape::Hexagon => "overview/hexagon",
        Shape::Circle => unreachable!(),
    };
    let svg = MASKS[shape as usize].get_or_init(|| {
        use std::fmt::Write;
        let mut svg = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><polygon points=""#,
        );
        for v in &geometry(shape).vertices {
            write!(&mut svg, "{},{} ", 32. + 32. * v.x, 32. + 32. * v.y).unwrap();
        }
        svg.push_str(r#""/></svg>"#);
        svg
    });
    (key, svg)
}

fn overview_polygon(
    window: &mut Window,
    cx: &App,
    shape: Shape,
    center: Pos,
    r: f32,
    ink: u32,
) -> bool {
    let (key, svg) = overview_mask(shape);
    let diameter = 2. * (r + 0.25 / geometry(shape).apothem);
    paint_mask(window, cx, key, svg, center, diameter, rgb(ink).into())
}

fn paint_mask(
    window: &mut Window,
    cx: &App,
    id: &'static str,
    svg: &str,
    center: Pos,
    diameter: f32,
    ink: Hsla,
) -> bool {
    // GPUI caches a double-resolution mask per (key, device size). Reuse
    // six sizes across all zoom levels and apply the exact scale on the GPU.
    let dpi = window.scale_factor();
    let pixels = diameter * dpi;
    let side = (pixels.ceil() as u32).clamp(8, 256).next_power_of_two() as f32;
    let snapped = p((center.x * dpi).round(), (center.y * dpi).round());
    let origin = (snapped - p(side, side) * 0.5) * (1. / dpi);
    let scale = pixels / side;
    let transform = TransformationMatrix::unit()
        .translate(pt(center).scale(dpi))
        .scale(size(scale, scale))
        .translate(pt(snapped).scale(-1.));
    window
        .paint_svg(
            rect(origin, side / dpi, side / dpi),
            SharedString::new_static(id),
            Some(svg.as_bytes()),
            transform,
            ink,
            cx,
        )
        .is_ok()
}

pub fn preview(
    window: &mut Window,
    cx: &App,
    center: Pos,
    r: f32,
    style: Appearance,
    locked: bool,
    pinned: bool,
    pal: Palette,
) {
    Marker::new(center, r, style, locked, pinned, 0).paint(window, cx, pal, false, false);
}

#[cfg(test)]
mod tests {
    use super::{
        Appearance, BadgeSize, LOCK, Marker, PIN, Shape, badge_radius, colors, geometry, p,
    };
    use gpui::{DevicePixels, SvgRenderer, SvgSize, size};

    #[test]
    fn polygon_outline_offsets_match_every_edge_and_keep_padded_tips_clickable() {
        let mut scene = videron_map::Scene::stress(1);
        scene.nodes[0].pos = p(0., 0.);
        scene.nodes[0].r = 34.;
        scene.camera.center = p(0., 0.);
        for shape in [
            Shape::Square,
            Shape::Diamond,
            Shape::Triangle,
            Shape::Pentagon,
            Shape::Hexagon,
        ] {
            scene.nodes[0].shape = shape;
            let (_, svg) = super::overview_mask(shape);
            let renderer = SvgRenderer::new(std::sync::Arc::new(()));
            let parsed = renderer.parse_svg(svg.as_bytes()).unwrap();
            let mask = renderer
                .render_parsed(
                    &parsed,
                    SvgSize::Size(size(DevicePixels(16), DevicePixels(16))),
                )
                .unwrap();
            assert!(
                mask.as_bytes(0)
                    .unwrap()
                    .chunks_exact(4)
                    .any(|pixel| pixel[3] > 128)
            );
            let g = geometry(shape);
            for (a, b) in g.vertices.iter().zip(g.vertices.iter().cycle().skip(1)) {
                let d = ((*a + *b) * 0.5).norm2().sqrt();
                for width in [0.5, 1.15, 1.6, 2.] {
                    assert!((d * width / g.apothem - width).abs() < 0.00001);
                }
                for zoom in [0.04, 0.4, 1., 5.] {
                    scene.camera.zoom = zoom;
                    let tip = 34. * zoom + 4. / g.apothem;
                    assert_eq!(scene.hit(*a * (tip - 0.01)), Some(0));
                    assert_eq!(scene.hit(*a * (tip + 0.01)), None);
                }
            }
        }
    }

    #[test]
    fn hover_is_visible_but_never_overrides_selection() {
        use crate::draw::{DARK, LIGHT, Palette};
        for pal in [DARK, LIGHT] {
            let ring = |selected, hovered| Marker::pointer_ring(pal, selected, hovered);
            assert!(ring(false, false).is_none());
            assert_eq!(ring(true, true), ring(true, false));
            let (hover, offset, width) = ring(false, true).unwrap();
            let (selected, gap, weight) = ring(true, false).unwrap();
            assert!(offset < gap && width < weight);
            let contrast = Palette::contrast_ratio(pal.bg, hover);
            assert!(contrast >= 3.);
            assert!(Palette::contrast_ratio(pal.bg, selected) > contrast * 1.5);
        }
    }

    #[test]
    fn search_rings_clear_the_selection_and_use_stable_label_space() {
        for r in [1., 4., 12., 24., 66., 300.] {
            let m = Marker::new(p(0., 0.), r, Appearance::default(), false, false, 0);
            assert_eq!(m.label_radius(false), m.r);
            assert!(m.ring_radius(false, false) > m.r + 2.);
            assert!(m.ring_radius(false, true) >= m.r + 2. + 4.);
            assert!(m.ring_radius(true, false) >= m.r + 3.5 + 4.);
            assert!(m.ring_radius(true, true) + 1. <= m.label_radius(true) + 4.);
            assert!(m.quad_only());
        }
    }

    #[test]
    fn badge_centers_follow_the_hit_shape_and_clear_each_other() {
        // badgeRadius(16, 'large', geometry, true) in icons/node-art.js.
        for (shape, expected) in [
            (Shape::Circle, 7.52),
            (Shape::Square, 5.772874),
            (Shape::Diamond, 6.589980),
            (Shape::Triangle, 5.505022),
            (Shape::Pentagon, 6.152892),
            (Shape::Hexagon, 6.512511),
        ] {
            let style = Appearance {
                shape,
                badge_size: BadgeSize::Large,
                left_icon: Some("lucide/flag"),
                ..Appearance::default()
            };
            assert!((badge_radius(16., style) - expected).abs() < 0.0001);
            let anchors = &geometry(shape).anchors;
            for (i, &a) in anchors.iter().enumerate() {
                assert!(shape.hit(a * 0.999, 1., 0.), "{shape:?}");
                assert!(!shape.hit(a * 1.001, 1., 0.), "{shape:?}");
                for &b in &anchors[..i] {
                    for r in [12.01, 16., 40., 78., 390.] {
                        assert!((a - b).norm2().sqrt() * r > 2. * badge_radius(r, style));
                    }
                }
            }
        }
        assert!((geometry(Shape::Triangle).icon_scale - 0.84).abs() < 0.001);
        assert_eq!(geometry(Shape::Circle).icon_scale, 1.05);
    }

    #[test]
    fn status_icons_yield_the_center_to_custom_art_without_duplicating_a_lock() {
        let marker = |r, style, locked| Marker::new(p(0., 0.), r, style, locked, true, 0);
        let mut style = Appearance::default();
        assert_eq!(marker(40., style, false).icon, Some(PIN));
        assert_eq!(marker(40., style, true).icon, Some(LOCK));
        style.icon = Some(LOCK);
        assert_eq!(
            marker(40., style, true).badges,
            [None, None, None, Some(PIN)]
        );
        style.icon = Some("lucide/flag");
        style.left_icon = Some("lucide/apple");
        style.right_icon = Some("phosphor/robot");
        let custom = marker(40., style, true);
        assert_eq!(custom.icon, style.icon);
        assert_eq!(
            custom.badges,
            [style.left_icon, style.right_icon, Some(LOCK), Some(PIN)]
        );
        assert_eq!(custom.badge, 8.);
        style.badge_size = BadgeSize::Small;
        assert_eq!(marker(40., style, true).badge, 6.);
        assert!(marker(4., style, true).quad_only());
        assert_eq!(marker(12., style, true).badge, 0.);
        style.badge_size = BadgeSize::Hidden;
        assert_eq!(marker(60., style, true).badge, 0.);
        assert_eq!(marker(60., style, true).icon, style.icon);
    }

    #[test]
    fn custom_tints_keep_rgb_channels_and_have_a_visible_rim_in_both_themes() {
        assert_eq!(colors(0x42c6a9, false, false, false), (0x213531, 0x42c6a9));
        assert_eq!(colors(0x42c6a9, true, false, false), (0xd0efe8, 0x236859));
        assert_eq!(colors(0xffffff, true, false, false).1, 0x585858);
        assert_eq!(colors(0x000000, false, false, false).1, 0x6e6e6e);
    }

    #[test]
    fn task_completion_keeps_central_and_both_side_icons_and_reserves_caption_space() {
        use super::{DONE, Mark, Status};
        let style = Appearance {
            shape: Shape::Square,
            icon: Some("lucide/apple"),
            left_icon: Some("lucide/flag"),
            right_icon: Some("phosphor/robot"),
            ..Default::default()
        };
        let mark = Mark {
            status: Some(Status::Done),
            progress: Some(0.5),
        };
        let m = Marker::new(p(0., 0.), 40., style, false, true, 0).with_task(mark, style);
        assert_eq!(m.icon, style.icon);
        let badges = m.badge_positions().collect::<Vec<_>>();
        assert_eq!(badges.len(), 4);
        let (at, id) = badges.last().unwrap();
        assert_eq!(*id, DONE);
        assert!(at.y > 0. && at.x.abs() < 0.01);
        assert!(m.label_radius(false) >= m.r + m.badge);
        assert!(m.ring_radius(false, false) > m.r + 7.);
        let small = Marker::new(p(0., 0.), 6., Appearance::default(), false, false, 0)
            .with_task(mark, Appearance::default());
        assert!(small.quad_only());
        assert!(small.task.progress.is_none());
    }

    #[test]
    fn pin_renders_at_center_size() {
        let renderer = SvgRenderer::new(std::sync::Arc::new(()));
        let tree = renderer
            .parse_svg(crate::tab_icon::PIN_SVG.as_bytes())
            .unwrap();
        let side = DevicePixels(13);
        let image = renderer
            .render_parsed(&tree, SvgSize::Size(size(side, side)))
            .unwrap();
        assert!(
            image
                .as_bytes(0)
                .unwrap()
                .chunks_exact(4)
                .any(|p| p[3] > 64)
        );
    }
}
