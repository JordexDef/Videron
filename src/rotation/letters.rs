//! GPUI's public glyph paint call has no rotation argument. Keep the platform
//! shaper (including fallback fonts, ligatures and wrapping) and rotate only
//! the individual font masks. Cache entries never contain strings or notes.
use super::*;
use std::{cell::RefCell, collections::HashMap, sync::Arc};

#[derive(Clone)]
struct Tile {
    center: Pos,
    span: Pos,
    image: Arc<RenderImage>,
}

#[derive(Default)]
struct Cache {
    tiles: HashMap<(RenderGlyphParams, u32, u32, u32), Option<Tile>>,
    bytes: usize,
}

struct Letters {
    fonts: Arc<dyn PlatformTextSystem>,
    cache: RefCell<Cache>,
}
impl Global for Letters {}

pub(crate) fn install(fonts: Arc<dyn PlatformTextSystem>, cx: &mut App) {
    cx.set_global(Letters {
        fonts,
        cache: RefCell::default(),
    });
}

impl Letters {
    fn glyph(&self, turn: Turn, params: RenderGlyphParams, color: Hsla) -> Option<Tile> {
        let color = u32::from(Rgba::from(color));
        let key = (params, color, turn.sin.to_bits(), turn.cos.to_bits());
        let mut cache = self.cache.borrow_mut();
        if let Some(tile) = cache.tiles.get(&key) {
            return tile.clone();
        }
        let tile = self.render(turn, &key.0, color);
        let bytes = tile
            .as_ref()
            .map_or(0, |t| t.image.as_bytes(0).map_or(0, |data| data.len()));
        const BUDGET: usize = 8 * 1024 * 1024;
        if bytes <= BUDGET {
            if cache.bytes + bytes > BUDGET || cache.tiles.len() >= 2048 {
                cache.tiles.clear();
                cache.bytes = 0;
            }
            cache.bytes += bytes;
            cache.tiles.insert(key, tile.clone());
        }
        tile
    }

    fn render(&self, turn: Turn, params: &RenderGlyphParams, color: u32) -> Option<Tile> {
        let b = self.fonts.glyph_raster_bounds(params).ok()?;
        if !(1..=2048).contains(&b.size.width.0) || !(1..=2048).contains(&b.size.height.0) {
            return None;
        }
        let (size, data) = self.fonts.rasterize_glyph(params, b).ok()?;
        let (sx, sy) = (size.width.0, size.height.0);
        let stride = if params.is_emoji { 4 } else { 1 };
        if size != b.size || data.len() != (sx * sy) as usize * stride {
            return None;
        }
        let scale = params.scale_factor;
        let s = p(sx as f32, sy as f32);
        let span = turn.span(s);
        let width = span.x.ceil() as u32 + 2;
        let height = span.y.ceil() as u32 + 2;
        let span = p(width as f32, height as f32);
        let inv = turn.inverse();
        let [red, green, blue, alpha] = color.to_be_bytes();
        let bitmap = image::RgbaImage::from_fn(width, height, |x, y| {
            let from =
                inv.vector(p(x as f32 + 0.5, y as f32 + 0.5) - span * 0.5) + s * 0.5 - p(0.5, 0.5);
            let (ix, iy) = (from.x.floor() as i32, from.y.floor() as i32);
            let (dx, dy) = (from.x - ix as f32, from.y - iy as f32);
            let mut coverage = 0.;
            let mut bgra = [0.; 3];
            for (y, wy) in [(iy, 1. - dy), (iy + 1, dy)] {
                for (x, wx) in [(ix, 1. - dx), (ix + 1, dx)] {
                    if x < 0 || y < 0 || x >= sx || y >= sy {
                        continue;
                    }
                    let offset = (y * sx + x) as usize * stride;
                    let a = data[offset + stride - 1] as f32 * wx * wy;
                    coverage += a;
                    if params.is_emoji {
                        for i in 0..3 {
                            bgra[i] += data[offset + i] as f32 * a;
                        }
                    }
                }
            }
            let [b, g, r] = if params.is_emoji && coverage > 0. {
                bgra.map(|c| (c / coverage).round() as u8)
            } else {
                [blue, green, red]
            };
            image::Rgba([b, g, r, (coverage * alpha as f32 / 255.).round() as u8])
        });
        let center = p(b.origin.x.0 as f32, b.origin.y.0 as f32) + s * 0.5;
        Some(Tile {
            center: center * (1. / scale),
            span: span * (1. / scale),
            image: Arc::new(RenderImage::new([image::Frame::new(bitmap)])),
        })
    }
}

impl Turn {
    pub fn line(
        self,
        layout: &LineLayout,
        wraps: &[WrapBoundary],
        runs: &[TextRun],
        start: usize,
        origin: Pos,
        height: f32,
        clip: Bounds<Pixels>,
        w: &mut Window,
        cx: &App,
    ) {
        self.aligned_line(
            layout,
            wraps,
            runs,
            start,
            origin,
            height,
            clip,
            |_| 0.,
            w,
            cx,
        );
    }

    pub fn aligned_line(
        self,
        layout: &LineLayout,
        wraps: &[WrapBoundary],
        runs: &[TextRun],
        start: usize,
        origin: Pos,
        height: f32,
        clip: Bounds<Pixels>,
        alignment: impl Fn(usize) -> f32,
        w: &mut Window,
        cx: &App,
    ) {
        let letters = cx.global::<Letters>();
        let text_top = origin.y + (height - f32::from(layout.ascent + layout.descent)) * 0.5;
        let mut baseline = text_top + f32::from(layout.ascent);
        let mut next = wraps.iter().peekable();
        let mut line = 0;
        let mut offset = -px(alignment(line));
        let mut style = 0;
        let mut end = runs.first().map_or(0, |r| r.len);
        let scale = w.scale_factor();
        let em = f32::from(layout.font_size);
        let view = self
            .inverse()
            .bounds(w.content_mask().bounds)
            .intersect(&clip);
        let (left, right) = (f32::from(view.left()), f32::from(view.right()));
        let (top, bottom) = (f32::from(view.top()), f32::from(view.bottom()));
        for (run_ix, run) in layout.runs.iter().enumerate() {
            for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
                if next.peek() == Some(&&WrapBoundary { run_ix, glyph_ix }) {
                    next.next();
                    line += 1;
                    offset = glyph.position.x - px(alignment(line));
                    baseline += height;
                }
                if baseline - em > bottom {
                    return;
                }
                let x = origin.x + f32::from(glyph.position.x - offset);
                if x > right || x + em * 2. < left || baseline + em < top {
                    continue;
                }
                while start + glyph.index >= end && style + 1 < runs.len() {
                    style += 1;
                    end += runs[style].len;
                }
                let Some(style) = runs.get(style) else {
                    continue;
                };
                let params = RenderGlyphParams {
                    font_id: run.font_id,
                    glyph_id: glyph.id,
                    font_size: layout.font_size,
                    scale_factor: scale,
                    is_emoji: glyph.is_emoji,
                    subpixel_variant: point(0, 0),
                    subpixel_rendering: false,
                    dilation: letters.fonts.glyph_dilation_for_color(style.color),
                };
                if let Some(tile) = letters.glyph(self, params, style.color) {
                    let center = p(x, baseline + f32::from(glyph.position.y)) + tile.center;
                    if clip.contains(&pt(center)) {
                        let corner = self.map(center) - tile.span * 0.5;
                        let b = Bounds::new(pt(corner), size(px(tile.span.x), px(tile.span.y)));
                        if b.intersects(&w.content_mask().bounds) {
                            let _ = w.paint_image(b, b, px(0.).into(), tile.image, 0, false);
                        }
                    }
                }
                if style.underline.is_some() || style.strikethrough.is_some() {
                    let next_x = run
                        .glyphs
                        .get(glyph_ix + 1)
                        .or_else(|| layout.runs.get(run_ix + 1)?.glyphs.first())
                        .map_or(layout.width, |g| g.position.x);
                    let width = next_x - glyph.position.x;
                    for y in [
                        style.underline.map(|_| baseline + em * 0.1),
                        style.strikethrough.map(|_| baseline - em * 0.32),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        let bar = Bounds::new(pt(p(x, y)), size(width, px(1.)));
                        self.fill(bar.intersect(&clip), style.color, w);
                    }
                }
            }
        }
    }
}
