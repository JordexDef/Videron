//! Project and clip segments before GPUI builds path tiles. Coalesce only
//! touching intervals on the very same axis, never bridge an empty cell.
use crate::draw::{Phase, measure_end, measure_start, pos};
use gpui::{Bounds, ContentMask, PathBuilder, Pixels, Window, fill, point, px, rgb, size};
use videron_map::{Camera, Pos, p};

// Two base layers and two optional focus layers (tag, manual). A change in
// focus should never invalidate the more expensive base raster.
pub(super) type Layers = std::rc::Rc<std::cell::RefCell<[Option<Layer>; 4]>>;
// Keep the spare in the same window and session as the active raster. Resetting
// Layers drops both images. There is no process-wide cache of map geometry.
pub(super) struct Layer {
    current: Raster,
    spare: Option<Raster>,
    preview: bool,
}

#[derive(Clone, Copy)]
struct Overview {
    camera: Camera,
    bounds: Bounds<Pixels>,
}

struct Raster {
    image: std::sync::Arc<gpui::RenderImage>,
    rect: Bounds<gpui::Pixels>,
    scale: f32,
    color: u32,
    segments: Vec<(Pos, Pos)>,
    overview: Option<Overview>,
}
// Check every endpoint. Any change in position relative to the rest of the
// scene (including clipping) invalidates this layer. Tolerate only f32 noise.
fn translation(old: &[(Pos, Pos)], now: &[(Pos, Pos)]) -> Option<Pos> {
    if old.len() != now.len() || old.is_empty() {
        return None;
    }
    let delta = now[0].0 - old[0].0;
    let same = |a: Pos, b: Pos| (b - a - delta).norm2() < 0.001 * 0.001;
    old.iter()
        .zip(now)
        .all(|(&(a, b), &(c, d))| same(a, c) && same(b, d))
        .then_some(delta)
}
#[derive(Default)]
pub(super) struct Lines {
    horizontal: Vec<Span>,
    vertical: Vec<Span>,
    other: Vec<(Pos, Pos)>,
    overview: Option<Overview>,
    zooming: bool,
}
struct Span {
    axis: f32,
    start: f32,
    end: f32,
}
impl Span {
    fn new(axis: f32, a: f32, b: f32) -> Self {
        Self {
            axis,
            start: a.min(b),
            end: a.max(b),
        }
    }
}
fn merged(spans: &mut [Span], mut emit: impl FnMut(f32, f32, f32)) {
    spans.sort_unstable_by(|a, b| {
        a.axis
            .total_cmp(&b.axis)
            .then_with(|| a.start.total_cmp(&b.start))
    });
    let Some((first, rest)) = spans.split_first() else {
        return;
    };
    let (mut axis, mut from, mut to) = (first.axis, first.start, first.end);
    for s in rest {
        if axis == s.axis && s.start <= to {
            to = to.max(s.end);
            continue;
        }
        emit(axis, from, to);
        axis = s.axis;
        from = s.start;
        to = s.end;
    }
    emit(axis, from, to);
}

// Slab clipping handles diagonals whose endpoints are both outside the
// viewport, bounding the tiler's work even when notes are far apart.
fn clip(a: Pos, b: Pos, min: Pos, max: Pos) -> Option<(Pos, Pos)> {
    let d = b - a;
    let (mut enter, mut exit) = (0f32, 1f32);
    for (x, dx, lo, hi) in [(a.x, d.x, min.x, max.x), (a.y, d.y, min.y, max.y)] {
        if dx == 0. {
            if x < lo || x > hi {
                return None;
            }
        } else {
            let l = (lo - x) / dx;
            let r = (hi - x) / dx;
            enter = enter.max(l.min(r));
            exit = exit.min(l.max(r));
            if enter >= exit {
                return None;
            }
        }
    }
    Some((a + d * enter, a + d * exit))
}
// The sampling axis follows the longer dimension, so |slope| <= 1.
// Pad for the widest projected stroke plus rounding at fractional DPI.
// Keep the original bounds for 1x and 2x, including the 2048px texture cap.
fn raster_padding(scale: f32) -> f32 {
    (scale * std::f32::consts::FRAC_1_SQRT_2 + 0.25)
        .ceil()
        .max(2.)
}

// Sample a thin segment along its dominant axis. Blend the projected
// width over adjacent pixels, preserving the strongest coverage at joins.
// The dense layer reserves raster_padding(scale) on all four edges.
fn raster_line(pixels: &mut [u8], width: usize, a: Pos, b: Pos, scale: f32, color: u32) {
    let delta = b - a;
    let steep = delta.y.abs() > delta.x.abs();
    let proj = |v: Pos| if steep { p(v.y, v.x) } else { v };
    let (a, b) = (proj(a), proj(b));
    let (a, b) = if a.x > b.x { (b, a) } else { (a, b) };
    let dx = b.x - a.x;
    if dx <= f32::EPSILON {
        return;
    }
    let slope = (b.y - a.y) / dx;
    let half = 0.5 * scale * (1. + slope * slope).sqrt();
    let [blue, green, red, _] = color.to_le_bytes();
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    let (along, across) = if steep { (width, 1) } else { (1, width) };
    // Both dimensions are padded and at most 2048. Pixel offsets fit in
    // i32, so use signed conversions in the hot loop and widen once per column.
    debug_assert!(width <= 2048 && pixels.len() <= 2048 * 2048);
    for x in a.x as i32..b.x.ceil() as i32 {
        let left = (x as f32).max(a.x);
        let right = (x as f32 + 1.).min(b.x);
        let y = a.y + ((left + right) * 0.5 - a.x) * slope;
        let lo = y - half;
        let hi = y + half;
        let first = lo as i32;
        let mut i = (x * along as i32 + first * across as i32) as usize;
        let mut end = first as f32 + 1.;
        let mut cover = |i: usize, height: f32| {
            let area = height * (right - left);
            let alpha = (area * 255. + 0.5) as u8;
            let pixel = &mut pixels[i];
            *pixel = [blue, green, red, pixel[3].max(alpha)];
        };
        // Only the two boundary pixels can be partially covered. Keep the
        // original order of floating-point operations for identical opacity.
        if hi <= end {
            cover(i, hi - lo);
        } else {
            cover(i, end - lo);
            while hi > end + 1. {
                i += across;
                cover(i, 1.);
                end += 1.;
            }
            cover(i + across, hi - end);
        }
    }
}

impl Raster {
    // Scale only the dense link mask, never labels, nodes or pointer targets.
    // Require a true crop and check *all* projected endpoints. A newly clipped
    // line, a camera pan or a geometry change immediately needs an exact mask.
    fn preview_rect(&self, view: Overview, segments: &[(Pos, Pos)]) -> Option<Bounds<Pixels>> {
        let base = self.overview?;
        let ratio = view.camera.zoom / base.camera.zoom;
        if ratio <= 1.
            || ratio > 1.30
            || view.bounds != base.bounds
            || self.segments.len() != segments.len()
        {
            return None;
        }
        let mid = pos(view.bounds.center());
        let offset = view.camera.screen(base.camera.center);
        let margin = (mid - pos(view.bounds.origin)) * (ratio - 1.);
        if offset.x.abs() > margin.x + 0.0001 || offset.y.abs() > margin.y + 0.0001 {
            return None;
        }
        let project = |at: Pos| mid + offset + (at - mid) * ratio;
        let same = |a: Pos, b: Pos| (project(a) - b).norm2() < 0.001 * 0.001;
        if !self
            .segments
            .iter()
            .zip(segments)
            .all(|(&(a, b), &(c, d))| same(a, c) && same(b, d))
        {
            return None;
        }
        let at = project(pos(self.rect.origin));
        Some(Bounds::new(
            point(px(at.x), px(at.y)),
            size(self.rect.size.width * ratio, self.rect.size.height * ratio),
        ))
    }

    fn fits_spare(&self) -> bool {
        // Count allocated segment capacity, not just the visible line count.
        const LIMIT: usize = 4 << 20;
        let points = self
            .segments
            .capacity()
            .saturating_mul(size_of::<(Pos, Pos)>());
        self.image
            .as_bytes(0)
            .is_some_and(|pixels| pixels.len().saturating_add(points) <= LIMIT)
    }
}
impl Layer {
    pub fn image_id(&self) -> gpui::ImageId {
        self.current.image.id
    }

    pub fn previewing(&self) -> bool {
        self.preview
    }

    fn new(current: Raster, old: Option<Self>) -> Self {
        // Repeated visits to fitted search results and the original camera
        // alternate between two scales. Bound both so they can be swapped.
        let spare = old.map(|old| old.current).filter(|r| {
            r.color == current.color
                && r.scale == current.scale
                && r.fits_spare()
                && current.fits_spare()
        });
        Self {
            current,
            spare,
            preview: false,
        }
    }

    fn select(&mut self, segments: &[(Pos, Pos)], scale: f32, color: u32) -> Option<Pos> {
        if self.current.scale != scale || self.current.color != color {
            return None;
        }
        if let Some(delta) = translation(&self.current.segments, segments) {
            return Some(delta);
        }
        let spare = self.spare.as_mut()?;
        let delta = translation(&spare.segments, segments)?;
        std::mem::swap(&mut self.current, spare);
        Some(delta)
    }
}
impl Lines {
    pub fn overview(&mut self, camera: Camera, bounds: Bounds<Pixels>, zooming: bool) {
        self.overview = Some(Overview { camera, bounds });
        self.zooming = zooming;
    }

    pub fn push(&mut self, a: Pos, b: Pos, min: Pos, max: Pos, axis: bool) {
        if a == b
            || a.x.max(b.x) < min.x
            || a.y.max(b.y) < min.y
            || a.x.min(b.x) > max.x
            || a.y.min(b.y) > max.y
        {
            return;
        }
        if axis && a.x == b.x {
            self.vertical.push(Span::new(
                a.x,
                a.y.clamp(min.y, max.y),
                b.y.clamp(min.y, max.y),
            ));
        } else if axis && a.y == b.y {
            self.horizontal.push(Span::new(
                a.y,
                a.x.clamp(min.x, max.x),
                b.x.clamp(min.x, max.x),
            ));
        } else if let Some(line) = clip(a, b, min, max) {
            self.other.push(line);
        }
    }
    // For thousands of short diagonals, sorting the stroke contours into
    // GPU path tiles costs more than drawing them. Rasterize one bounded
    // alpha mask per dense layer instead. GPUI owns the texture lifetime.
    fn paint_dense(&mut self, window: &mut Window, color: u32, slot: &mut Option<Layer>) -> bool {
        if let Some(layer) = slot {
            layer.preview = false;
        }
        if self.other.len() < 2048 {
            return false;
        }
        let scale = window.scale_factor();
        if self.zooming
            && let Some(view) = self.overview
            && let Some(layer) = slot.as_mut()
            && layer.current.color == color
            && layer.current.scale == scale
            && let Some(rect) = layer.current.preview_rect(view, &self.other)
        {
            layer.preview = window.with_content_mask(
                Some(ContentMask {
                    bounds: view.bounds,
                }),
                |w| {
                    w.paint_image(
                        rect,
                        rect,
                        Default::default(),
                        layer.current.image.clone(),
                        0,
                        false,
                    )
                    .is_ok()
                },
            );
            if layer.preview {
                return true;
            }
        }
        if let Some(layer) = slot.as_mut()
            && let Some(delta) = layer.select(&self.other, scale, color)
        {
            let mut rect = layer.current.rect;
            rect.origin = rect.origin + point(px(delta.x), px(delta.y));
            return window
                .paint_image(
                    rect,
                    rect,
                    Default::default(),
                    layer.current.image.clone(),
                    0,
                    false,
                )
                .is_ok();
        }
        let raster = measure_start();
        let mut min = p(f32::MAX, f32::MAX);
        let mut max = p(f32::MIN, f32::MIN);
        for &(a, b) in &self.other {
            min.x = min.x.min(a.x).min(b.x);
            min.y = min.y.min(a.y).min(b.y);
            max.x = max.x.max(a.x).max(b.x);
            max.y = max.y.max(a.y).max(b.y);
        }
        let pad = raster_padding(scale);
        let at = p((min.x * scale).floor(), (min.y * scale).floor()) - p(pad, pad);
        let width = (max.x * scale - at.x).ceil() + pad;
        let height = (max.y * scale - at.y).ceil() + pad;
        if !(1.0..=2048.).contains(&width) || !(1.0..=2048.).contains(&height) {
            return false;
        }
        let (width, height) = (width as u32, height as u32);
        let mut data = vec![0u8; width as usize * height as usize * 4];
        for &(a, b) in &self.other {
            raster_line(
                &mut data,
                width as usize,
                a * scale - at,
                b * scale - at,
                scale,
                color,
            );
        }
        let Some(buf) = image::RgbaImage::from_raw(width, height, data) else {
            return false;
        };
        let img = gpui::RenderImage::new([image::Frame::new(buf)]);
        let rect = Bounds::new(
            point(px(at.x / scale), px(at.y / scale)),
            size(px(width as f32 / scale), px(height as f32 / scale)),
        );
        let image = std::sync::Arc::new(img);
        measure_end(Phase::RasterLinks, raster);
        // Includes GPUI atlas allocation and submission of the new pixels.
        // This is wall time in paint_image, not a GPU completion fence.
        let submit = measure_start();
        let painted = window
            .paint_image(rect, rect, Default::default(), image.clone(), 0, false)
            .is_ok();
        measure_end(Phase::SubmitLinks, submit);
        if !painted {
            return false;
        }
        *slot = Some(Layer::new(
            Raster {
                image,
                rect,
                scale,
                color,
                segments: std::mem::take(&mut self.other),
                overview: self.overview,
            },
            slot.take(),
        ));
        true
    }
    pub fn paint(mut self, window: &mut Window, color: u32, width: f32, slot: &mut Option<Layer>) {
        let half = width * 0.5;
        merged(&mut self.horizontal, |y, x1, x2| {
            window.paint_quad(fill(
                Bounds::new(point(px(x1), px(y - half)), size(px(x2 - x1), px(width))),
                rgb(color),
            ))
        });
        merged(&mut self.vertical, |x, y1, y2| {
            window.paint_quad(fill(
                Bounds::new(point(px(x - half), px(y1)), size(px(width), px(y2 - y1))),
                rgb(color),
            ))
        });
        if self.paint_dense(window, color, slot) {
            return;
        }
        for chunk in self.other.chunks(512) {
            // Closed, consistently wound strips are equivalent to butt-capped
            // strokes. Avoid the general stroke outliner for straight edges.
            let mut path = PathBuilder::fill();
            let pt = |q: Pos| point(px(q.x), px(q.y));
            for &(a, b) in chunk {
                let d = b - a;
                let len = d.norm2().sqrt();
                if len <= f32::EPSILON {
                    continue;
                }
                let normal = p(-d.y, d.x) * (half / len);
                path.move_to(pt(a + normal));
                path.line_to(pt(a - normal));
                path.line_to(pt(b - normal));
                path.line_to(pt(b + normal));
                path.close();
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(color))
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn raster(x: f32) -> Raster {
        Raster {
            image: std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(
                image::RgbaImage::new(8, 8),
            )])),
            rect: Bounds::default(),
            scale: 1.,
            color: 17,
            segments: vec![(p(0., 0.), p(x, 2.)); 2048],
            overview: None,
        }
    }

    #[test]
    fn zoom_preview_requires_an_unchanged_crop_and_identical_projected_geometry() {
        let camera = Camera {
            center: p(30., 10.),
            zoom: 0.1,
        };
        let bounds = Bounds::new(point(px(10.), px(20.)), size(px(800.), px(600.)));
        let mut raster = raster(3.);
        raster.overview = Some(Overview { camera, bounds });
        raster.rect = bounds;
        let mut now = camera;
        now.zoom_at(p(100., -50.), 1.2);
        let mut view = Overview {
            camera: now,
            bounds,
        };
        let project = |to: Camera, at: Pos| {
            let mid = pos(bounds.center());
            mid + to.screen(camera.world(at - mid))
        };
        let projected_segments = |to: Camera| {
            raster
                .segments
                .iter()
                .map(|&(a, b)| (project(to, a), project(to, b)))
                .collect::<Vec<_>>()
        };
        let mut projected = projected_segments(now);
        let rect = raster.preview_rect(view, &projected).unwrap();
        let corner = project(now, pos(bounds.bottom_right()));
        assert!((pos(rect.origin) - project(now, pos(bounds.origin))).norm2() < 0.001);
        assert!((pos(rect.bottom_right()) - corner).norm2() < 0.001);
        projected[1024].1.x += 0.01;
        assert!(raster.preview_rect(view, &projected).is_none());
        projected[1024] = projected[0];
        view.bounds.size.width += px(1.);
        assert!(raster.preview_rect(view, &projected).is_none());
        view.bounds = bounds;
        view.camera = camera;
        view.camera.center.x += 30.;
        assert!(raster.preview_rect(view, &raster.segments).is_none());
        // Keep endpoints valid so only the crop or scale limit rejects the view.
        view.camera = now;
        view.camera.center.x += 4000.;
        let projected = projected_segments(view.camera);
        assert!(raster.preview_rect(view, &projected).is_none());
        view.camera = now;
        view.camera.zoom = camera.zoom * 1.31;
        let projected = projected_segments(view.camera);
        assert!(raster.preview_rect(view, &projected).is_none());
    }

    #[test]
    fn raster_and_segments_share_a_single_spare_budget() {
        let mut layer = raster(2.);
        layer.image = std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(
            image::RgbaImage::new(1024, 1024),
        )]));
        assert!(!layer.fits_spare());
        let weak = std::sync::Arc::downgrade(&layer.image);
        let old = Layer::new(layer, None);
        let current = Layer::new(raster(3.), Some(old));
        assert!(current.spare.is_none() && weak.upgrade().is_none());
    }

    #[test]
    fn search_camera_round_trip_reuses_images_and_drops_both_on_reset() {
        let first = raster(3.);
        let second = raster(6.);
        let a = std::sync::Arc::downgrade(&first.image);
        let b = std::sync::Arc::downgrade(&second.image);
        let first_id = first.image.id;
        let second_id = second.image.id;
        let layers = Layers::default();
        layers.borrow_mut()[0] = Some(Layer::new(second, Some(Layer::new(first, None))));
        {
            let mut slots = layers.borrow_mut();
            let cache = slots[0].as_mut().unwrap();
            let mut visits = 0;
            for x in [3., 6.].into_iter().cycle().take(120) {
                let segments = vec![(p(1., 1.), p(x + 1., 3.)); 2048];
                if cache.select(&segments, 1., 17) == Some(p(1., 1.)) {
                    visits += 1;
                }
                assert_eq!(cache.image_id(), if x == 3. { first_id } else { second_id });
            }
            assert_eq!(visits, 120);
            let mut old = raster(3.).segments;
            assert_eq!(cache.select(&old, 1., 18), None);
            assert_eq!(cache.select(&old, 2., 17), None);
            old[2047].0.x += 1.;
            assert_eq!(cache.select(&old, 1., 17), None);
            assert_eq!(cache.image_id(), second_id);
        }
        drop(layers);
        assert!(a.upgrade().is_none() && b.upgrade().is_none());
    }

    #[test]
    fn dense_spare_is_bounded_and_evicted_on_third_view_or_theme_change() {
        let a = Layer::new(raster(1.), None);
        let b = Layer::new(raster(2.), Some(a));
        let mut c = Layer::new(raster(3.), Some(b));
        assert_eq!(c.select(&raster(1.).segments, 1., 17), None);
        let mut other = raster(1.);
        other.color = 18;
        assert!(Layer::new(other, Some(c)).spare.is_none());
        let mut big = raster(1.);
        big.segments.reserve(1 << 18);
        let large = Layer::new(big, Some(Layer::new(raster(2.), None)));
        assert!(large.spare.is_none());
        assert!(Layer::new(raster(2.), Some(large)).spare.is_none());
    }

    #[test]
    fn only_a_shared_camera_shift_can_reuse_a_dense_layer() {
        let line = [(p(1., 2.), p(3., 4.)), (p(5., 6.), p(7., 8.))];
        let shift = p(-20.2, 0.5);
        let mut moved = line.map(|(a, b)| (a + shift, b + shift));
        assert_eq!(translation(&line, &moved), Some(shift));
        assert_eq!(translation(&line, &moved[1..]), None);
        moved[1].1.y += 0.1;
        assert_eq!(translation(&line, &moved), None);
        assert_eq!(
            translation(&line, &line.map(|(a, b)| (a * 2., b * 2.))),
            None
        );
    }
    // Independent interval intersection, as used before the dense fast path.
    fn raster_reference(pixels: &mut [u8], width: usize, a: Pos, b: Pos, scale: f32, color: u32) {
        let delta = b - a;
        let steep = delta.y.abs() > delta.x.abs();
        let proj = |v: Pos| if steep { p(v.y, v.x) } else { v };
        let (a, b) = (proj(a), proj(b));
        let (a, b) = if a.x > b.x { (b, a) } else { (a, b) };
        let dx = b.x - a.x;
        if dx <= f32::EPSILON {
            return;
        }
        let slope = (b.y - a.y) / dx;
        let half = 0.5 * scale * (1. + slope * slope).sqrt();
        let bgra = color.to_le_bytes();
        for x in a.x.floor() as usize..b.x.ceil() as usize {
            let left = (x as f32).max(a.x);
            let right = (x as f32 + 1.).min(b.x);
            let y = a.y + ((left + right) * 0.5 - a.x) * slope;
            let lo = y - half;
            let hi = y + half;
            for row in lo.floor() as usize..hi.ceil() as usize {
                let area = ((row as f32 + 1.).min(hi) - (row as f32).max(lo)) * (right - left);
                let idx = if steep {
                    x * width + row
                } else {
                    row * width + x
                };
                let pixel = &mut pixels[idx * 4..idx * 4 + 4];
                pixel[..3].copy_from_slice(&bgra[..3]);
                pixel[3] = pixel[3].max((area * 255. + 0.5) as u8);
            }
        }
    }

    #[test]
    fn dense_coverage_matches_interval_intersection_byte_for_byte() {
        // Use a non-square layer to catch swapped strides. Check a single
        // segment each time as well as overdraw with the reversed diagonal.
        const WIDTH: usize = 47;
        let mut actual = [0u8; WIDTH * 31 * 4];
        let mut expected = actual;
        for scale in [0.75, 1., 1.25, 1.5, 1.75, 2.] {
            for i in 0..=512 {
                let a = p(
                    2. + (i * 19 % 320) as f32 / 8.,
                    2. + (i * 37 % 200) as f32 / 8.,
                );
                let b = p(
                    2. + (i * 11 % 512) as f32 / 12.,
                    2. + (i * 53 % 378) as f32 / 14.,
                );
                actual.fill(0);
                expected.fill(0);
                for (start, end) in [(a, b), (b, a), (p(a.x, b.y), p(b.x, a.y))] {
                    raster_line(&mut actual, WIDTH, start, end, scale, 0x535e6e);
                    raster_reference(&mut expected, WIDTH, start, end, scale, 0x535e6e);
                    assert!(actual == expected, "{scale}x {start:?} → {end:?}");
                }
            }
        }
    }
    #[test]
    fn high_dpi_diagonals_match_reference_even_at_the_edges() {
        const WIDTH: usize = 53;
        const HEIGHT: usize = 37;
        for scale in [2., 2.2, 2.4, 2.5, 2.75, 3., 3.75, 4., 4.5, 6.] {
            let pad = raster_padding(scale);
            assert!(pad > scale * std::f32::consts::FRAC_1_SQRT_2);
            let x = WIDTH as f32 - pad;
            let y = HEIGHT as f32 - pad;
            for (a, b) in [
                (p(pad, pad), p(x, y)),
                (p(x, pad), p(pad, y)),
                (p(x, y), p(x - 0.25, y - 0.25)),
                (p(pad, y), p(pad + 0.125, y - 0.25)),
                (p(x, pad), p(x - 0.25, pad + 0.375)),
                (p(pad, pad), p(pad + 0.25, pad + 0.25)),
            ] {
                let mut actual = [0; WIDTH * HEIGHT * 4];
                let mut expected = actual;
                raster_line(&mut actual, WIDTH, a, b, scale, 0x535e6e);
                raster_reference(&mut expected, WIDTH, a, b, scale, 0x535e6e);
                assert!(actual == expected, "{scale}x {a:?} → {b:?}");
            }
        }
    }

    #[test]
    fn dense_offsets_match_reference_at_the_padded_limit() {
        for (width, height) in [(2048usize, 57usize), (57, 2048), (2048, 2048)] {
            let mut actual = vec![0; width * height * 4];
            let mut expected = actual.clone();
            let (x, y) = (width as f32 - 2., height as f32 - 2.);
            for a in [p(2., 2.), p(2., y), p(x, 2.), p(x - 0.125, y - 0.5)] {
                let b = p(x, y);
                raster_line(&mut actual, width, a, b, 2., 0x535e6e);
                raster_reference(&mut expected, width, a, b, 2., 0x535e6e);
            }
            assert!(actual == expected, "{width} × {height}");
        }
    }

    #[test]
    fn raster_lines_have_no_gaps_or_direction_bias() {
        for end in [p(9., 7.5), p(7., 9.), p(9., 2.), p(2., 9.)] {
            let start = p(2., 2.);
            let mut a = [0u8; 11 * 11 * 4];
            let mut b = a;
            raster_line(&mut a, 11, start, end, 1., 0x112233);
            raster_line(&mut b, 11, end, start, 1., 0x112233);
            assert_eq!(a, b);
            for x in 2..9 {
                let found = (0..11).any(|y| {
                    let i = if end.x > end.y {
                        y * 11 + x
                    } else {
                        x * 11 + y
                    };
                    a[i * 4 + 3] > 0 && a[i * 4..i * 4 + 3] == [0x33, 0x22, 0x11]
                });
                assert!(found);
            }
        }
    }
    #[test]
    fn only_touching_collinear_segments_form_a_line() {
        let mut spans = [
            Span::new(0., 2., 4.),
            Span::new(0., 2., 1.),
            Span::new(0., 3., 1.),
            Span::new(0., 5., 8.),
            Span::new(1., 1., 2.),
        ];
        let mut out = vec![];
        merged(&mut spans, |a, x, y| out.push((a, x, y)));
        assert_eq!(out, [(0., 1., 4.), (0., 5., 8.), (1., 1., 2.)])
    }
    #[test]
    fn clipping_preserves_crossings_and_skips_empty_space() {
        let (lo, hi) = (p(0., 0.), p(100., 100.));
        assert_eq!(clip(p(-100., -100.), p(300., 300.), lo, hi), Some((lo, hi)));
        assert_eq!(clip(p(-100., 50.), p(50., -100.), lo, hi), None);
        assert_eq!(clip(p(50., 120.), p(50., 100.), lo, hi), None);
    }
}
