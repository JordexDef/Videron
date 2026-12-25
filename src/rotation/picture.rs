//! GPUI's image primitive is axis-aligned. Rotate display pixels only, without
//! touching the source attachment or adding anything to the undo history.
use gpui::{App, Bounds, Global, Pixels, RenderImage, Window, px, size};
use image::{Frame, ImageBuffer, Rgba, RgbaImage, imageops};
use std::collections::VecDeque;
use std::sync::{Arc, Weak};

const SIDE: u32 = 2048;
const PIXELS: f32 = 1_500_000.;
const PREVIEW_PIXELS: f32 = 240_000.;
const CACHE_BYTES: usize = 32 * 1024 * 1024;
// No raster, even an exact quarter turn at source resolution, may evict itself.
const _: () = assert!(SIDE as usize * SIDE as usize * 4 <= CACHE_BYTES);

#[derive(Clone, Copy, PartialEq)]
enum Rotation {
    Quarter(u8),
    // Width, height and corner radius before rotation, in texture pixels.
    Free {
        width: f32,
        height: f32,
        radius: f32,
        sin: f32,
        cos: f32,
    },
}

struct Entry {
    source: Weak<RenderImage>,
    rotation: Rotation,
    preview: bool,
    rotated: Arc<RenderImage>,
}
#[derive(Default)]
struct Cache(VecDeque<Entry>);
impl Global for Cache {}

/// Called by each owner before releasing the original page image. Weak keys
/// let the page drop at any time, including on a failed open.
pub(crate) fn release(image: &Arc<RenderImage>, cx: &mut App) {
    if !cx.has_global::<Cache>() {
        return;
    }
    let source = Arc::downgrade(image);
    let mut drop = vec![];
    cx.global_mut::<Cache>().0.retain(|entry| {
        if entry.source.ptr_eq(&source) || entry.source.strong_count() == 0 {
            drop.push(entry.rotated.clone());
            false
        } else {
            true
        }
    });
    for image in drop {
        cx.drop_image(image, None);
    }
}

fn lookup(
    image: &Arc<RenderImage>,
    rotation: Rotation,
    preview: bool,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    let source = Arc::downgrade(image);
    if let Some(entry) = cx.try_global::<Cache>().and_then(|cache| {
        cache
            .0
            .iter()
            .find(|e| e.source.ptr_eq(&source) && e.rotation == rotation)
    }) {
        return Some(entry.rotated.clone());
    }
    let rotated = Arc::new(RenderImage::new([Frame::new(rotation.render(image)?)]));
    let cache = &mut cx.default_global::<Cache>().0;
    // During a gesture keep only the latest preview for this attachment,
    // instead of pushing the other images on the canvas out of the cache.
    let mut drop = vec![];
    cache.retain(|entry| {
        if entry.source.strong_count() == 0 || (entry.preview && entry.source.ptr_eq(&source)) {
            drop.push(entry.rotated.clone());
            false
        } else {
            true
        }
    });
    cache.push_back(Entry {
        source,
        rotation,
        preview,
        rotated: rotated.clone(),
    });
    let bytes = |e: &Entry| e.rotated.as_bytes(0).map_or(0, <[u8]>::len);
    let mut used = cache.iter().map(bytes).sum::<usize>();
    while used > CACHE_BYTES || cache.len() > 32 {
        let old = cache.pop_front()?;
        used -= bytes(&old);
        drop.push(old.rotated);
    }
    for old in drop {
        cx.drop_image(old, None);
    }
    Some(rotated)
}

struct Projection {
    rotation: Rotation,
    width: f32,
    height: f32,
    corner: f32,
}

fn project(
    width: f32,
    height: f32,
    angle: f32,
    radius: f32,
    scale: f32,
    preview: bool,
) -> Option<Projection> {
    if !angle.is_finite()
        || width <= 0.
        || height <= 0.
        || !width.is_finite()
        || !height.is_finite()
    {
        return None;
    }
    let angle = angle.rem_euclid(360.);
    if angle == 0. || (!preview && angle % 90. == 0.) {
        let turns = (angle / 90.) as u8 % 4;
        let (width, height) = if turns % 2 == 1 {
            (height, width)
        } else {
            (width, height)
        };
        return Some(Projection {
            rotation: Rotation::Quarter(turns),
            width,
            height,
            corner: radius,
        });
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    let span_x = cos.abs() * width + sin.abs() * height;
    let span_y = cos.abs() * height + sin.abs() * width;
    // The full-resolution render on release gets a separate cache key.
    // Reserve a transparent texel outside each edge for antialiasing.
    let pixels = if preview { PREVIEW_PIXELS } else { PIXELS };
    let density = scale
        .min((SIDE as f32 - 2.) / span_x.max(span_y))
        .min((pixels / (span_x * span_y)).sqrt());
    if !density.is_finite() || density <= 0. {
        return None;
    }
    let width = width * density;
    let height = height * density;
    let rotation = Rotation::Free {
        width,
        height,
        radius: radius * density,
        sin,
        cos,
    };
    let (dw, dh) = raster_size(width, height, sin, cos);
    Some(Projection {
        rotation,
        width: dw as f32 / density,
        height: dh as f32 / density,
        corner: 0.,
    })
}

pub(crate) fn paint_image(
    image: &Arc<RenderImage>,
    b: Bounds<Pixels>,
    angle: f32,
    radius: f32,
    preview: bool,
    w: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(Projection {
        rotation,
        width: dx,
        height: dy,
        corner,
    }) = project(
        b.size.width.into(),
        b.size.height.into(),
        angle,
        radius,
        w.scale_factor(),
        preview,
    )
    else {
        return false;
    };
    let bounds = Bounds::centered_at(b.center(), size(px(dx), px(dy)));
    let clipped = w.content_mask().bounds.intersect(&bounds);
    if clipped.size.width <= px(0.) || clipped.size.height <= px(0.) {
        return true;
    }
    let raster = if rotation == Rotation::Quarter(0) {
        image.clone()
    } else {
        let Some(raster) = lookup(image, rotation, preview, cx) else {
            return false;
        };
        raster
    };
    w.paint_image(bounds, bounds, px(corner).into(), raster, 0, false)
        .is_ok()
}

fn raster_size(width: f32, height: f32, sin: f32, cos: f32) -> (u32, u32) {
    let edge = |a: f32, b: f32| (cos.abs() * a + sin.abs() * b + 2.).ceil().min(SIDE as f32) as u32;
    (edge(width, height), edge(height, width))
}

impl Rotation {
    fn render(self, image: &RenderImage) -> Option<RgbaImage> {
        let bytes = image.as_bytes(0)?;
        let dim = image.size(0);
        let (sw, sh) = (
            u32::try_from(dim.width.0).ok()?,
            u32::try_from(dim.height.0).ok()?,
        );
        // Same ceiling as document_view::decode. ImageBuffer's RGBA label is
        // immaterial here: all four BGRA channels stay in the original order.
        if sw == 0 || sh == 0 || sw > SIDE || sh > SIDE {
            return None;
        }
        let source = ImageBuffer::<Rgba<u8>, _>::from_raw(sw, sh, bytes)?;
        let (width, height, radius, sin, cos) = match self {
            Self::Quarter(1) => return Some(imageops::rotate90(&source)),
            Self::Quarter(2) => return Some(imageops::rotate180(&source)),
            Self::Quarter(3) => return Some(imageops::rotate270(&source)),
            Self::Quarter(_) => return None,
            Self::Free {
                width,
                height,
                radius,
                sin,
                cos,
            } => (width, height, radius, sin, cos),
        };
        let (dw, dh) = raster_size(width, height, sin, cos);
        let mut result = RgbaImage::new(dw, dh);
        let (hx, hy) = (width * 0.5, height * 0.5);
        let radius = radius.max(0.).min(hx).min(hy);
        let (kx, ky) = (sw as f32 / width, sh as f32 / height);
        // Inverse mapping samples every destination pixel. A forward splat
        // would leave transparent holes when the image is enlarged.
        for (row, line) in result.rows_mut().enumerate() {
            let y = row as f32 + 0.5 - dh as f32 * 0.5;
            for (col, pixel) in line.enumerate() {
                let x = col as f32 + 0.5 - dw as f32 * 0.5;
                let u = cos * x + sin * y;
                let v = cos * y - sin * x;
                let a = hx - u.abs();
                let b = hy - v.abs();
                if a.min(b) <= -0.5 {
                    continue;
                }
                let edge = if a < radius && b < radius {
                    radius - ((radius - a).powi(2) + (radius - b).powi(2)).sqrt()
                } else {
                    a.min(b)
                };
                if edge <= -0.5 {
                    continue;
                }
                pixel.0 = sample(
                    bytes,
                    sw,
                    sh,
                    (u + hx) * kx - 0.5,
                    (v + hy) * ky - 0.5,
                    (edge + 0.5).min(1.),
                );
            }
        }
        Some(result)
    }
}

// Premultiply during interpolation to avoid dark or coloured fringes where
// an opaque texel borders a transparent texel. GPUI stores straight BGRA.
fn sample(bytes: &[u8], w: u32, h: u32, x: f32, y: f32, coverage: f32) -> [u8; 4] {
    let x = x.clamp(0., (w - 1) as f32);
    let y = y.clamp(0., (h - 1) as f32);
    let (i, j) = (x as u32, y as u32);
    let right = (i + 1).min(w - 1);
    let bottom = (j + 1).min(h - 1);
    let (tx, ty) = (x - i as f32, y - j as f32);
    let mut sum = [0.; 4];
    for (col, row, factor) in [
        (i, j, (1. - tx) * (1. - ty)),
        (right, j, tx * (1. - ty)),
        (i, bottom, (1. - tx) * ty),
        (right, bottom, tx * ty),
    ] {
        let pos = ((row * w + col) * 4) as usize;
        let color = &bytes[pos..pos + 4];
        let alpha = color[3] as f32 * factor;
        for c in 0..3 {
            sum[c] += color[c] as f32 * alpha;
        }
        sum[3] += alpha;
    }
    if sum[3] <= 0. {
        return [0; 4];
    }
    let inv = 1. / sum[3];
    [
        (sum[0] * inv + 0.5) as u8,
        (sum[1] * inv + 0.5) as u8,
        (sum[2] * inv + 0.5) as u8,
        (sum[3] * coverage + 0.5) as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_permute_bgra_without_touching_original() {
        let pixels = RgbaImage::from_fn(2, 3, |x, y| Rgba([(1 + x + y * 2) as u8, 17, 93, 255]));
        let original = pixels.clone();
        let image = RenderImage::new([Frame::new(pixels)]);
        for (turns, dims, order) in [
            (1, (3, 2), [5, 3, 1, 6, 4, 2]),
            (2, (2, 3), [6, 5, 4, 3, 2, 1]),
            (3, (3, 2), [2, 4, 6, 1, 3, 5]),
        ] {
            let raster = Rotation::Quarter(turns).render(&image).unwrap();
            assert_eq!(raster.dimensions(), dims);
            for (p, n) in raster.pixels().zip(order) {
                assert_eq!(p.0, [n, 17, 93, 255]);
            }
        }
        assert_eq!(image.as_bytes(0).unwrap(), original.as_raw().as_slice());
    }

    #[test]
    fn large_gesture_previews_recover_full_resolution_on_release() {
        let size_for = |preview| {
            let p = project(3000., 2000., 33., 8., 1., preview).unwrap();
            let Rotation::Free {
                width,
                height,
                sin,
                cos,
                ..
            } = p.rotation
            else {
                panic!()
            };
            let (w, h) = raster_size(width, height, sin, cos);
            assert!(w <= SIDE && h <= SIDE);
            w * h
        };
        let preview = size_for(true);
        assert!(preview < 250_000);
        assert!(size_for(false) > preview * 5);
        let turn = project(4000., 3000., -90., 8., 1., false).unwrap();
        assert_eq!((turn.width, turn.height), (3000., 4000.));
        assert!(turn.rotation == Rotation::Quarter(3));
        let oversized = RenderImage::new([Frame::new(RgbaImage::new(SIDE + 1, 1))]);
        assert!(turn.rotation.render(&oversized).is_none());
    }

    #[test]
    fn bilinear_filter_does_not_bleed_transparent_pixels() {
        let pixels = [0, 0, 255, 255, 255, 0, 0, 0];
        assert_eq!(sample(&pixels, 2, 1, 0.5, 0., 1.), [0, 0, 255, 128]);
        assert_eq!(sample(&pixels, 2, 1, 1., 0., 1.), [0; 4]);
        assert_eq!(sample(&pixels, 2, 1, -1., 1., 0.25), [0, 0, 255, 64]);
    }

    #[test]
    fn free_rotation_centers_content_and_smooths_rounded_edges() {
        let pixels = RgbaImage::from_pixel(40, 20, Rgba([80, 90, 100, 255]));
        let image = RenderImage::new([Frame::new(pixels)]);
        let (sin, cos) = 45_f32.to_radians().sin_cos();
        let render = |radius| {
            Rotation::Free {
                width: 40.,
                height: 20.,
                radius,
                sin,
                cos,
            }
            .render(&image)
            .unwrap()
        };
        let square = render(0.);
        let rounded = render(8.);
        let (w, h) = rounded.dimensions();
        assert_eq!((w, h), (45, 45));
        assert_eq!(rounded.get_pixel(w / 2, h / 2).0, [80, 90, 100, 255]);
        assert_eq!(rounded.get_pixel(0, 0).0, [0; 4]);
        assert!(rounded.pixels().any(|p| p[3] > 0 && p[3] < 255));
        let area = |pic: &RgbaImage| pic.pixels().map(|p| p[3] as f32).sum::<f32>() / 255.;
        assert!((area(&square) - 800.).abs() < 8.);
        assert!(area(&rounded) < area(&square) - 40.);
    }
}
