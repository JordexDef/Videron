//! Small offline PNGs for the rich clipboard. Only the public diagram and
//! numbered raster data reach this module. The text export is independent of
//! these optional previews, including when a drawing exceeds a work limit.
use crate::{
    Pos,
    legacy_content::{Drawing, Item, Kind},
    p,
};
use image::{ImageDecoder, ImageFormat, ImageReader};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Cursor;
use tiny_skia::{
    Color, FillRule, FilterQuality, IntSize, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Rect, Stroke, Transform,
};

mod ink;
mod sheets;
#[cfg(test)]
mod tests;
mod text;

const WIDTH: u32 = 960;
const HEIGHT: u32 = 640;

fn color(rgb: u32) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color::from_rgba8(r, g, b, 255)
}

fn paint(rgb: u32) -> Paint<'static> {
    let mut result = Paint::default();
    result.set_color(color(rgb));
    result
}

fn dark(rgb: u32) -> bool {
    let [_, r, g, b] = rgb.to_be_bytes();
    let linear = |c: u8| {
        let v = c as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b) <= 0.18
}

// Keep the temporary board bounded even for sparse tables, redundant points,
// or many small strings. Check before cloning anything.
fn charge(v: &Value, remaining: &mut usize, depth: usize) -> Option<()> {
    if depth > 6 {
        return None;
    }
    *remaining = remaining.checked_sub(40)?;
    match v {
        Value::Array(values) => {
            for value in values {
                charge(value, remaining, depth + 1)?
            }
        }
        Value::Object(map) => {
            for (key, value) in map {
                *remaining = remaining.checked_sub(key.len())?;
                charge(value, remaining, depth + 1)?;
            }
        }
        Value::String(s) => *remaining = remaining.checked_sub(s.len())?,
        Value::Number(n) if n.as_str().len() > 64 => return None,
        _ => {}
    }
    Some(())
}

fn project(
    objects: &[Value],
    background: Option<&str>,
    cancel: &dyn Fn() -> bool,
) -> Option<Drawing> {
    if objects.len() > 4096 {
        return None;
    }
    let mut remaining = 8 * 1024 * 1024;
    let mut elements = Vec::with_capacity(objects.len());
    for object in objects {
        if cancel() || object["points"].as_array().is_some_and(|p| p.len() > 4096) {
            return None;
        }
        charge(object, &mut remaining, 0)?;
        let mut element = object.clone();
        if element["type"] == "table"
            && let Some(cells) = element["cells"].as_object_mut()
        {
            for cell in cells.values_mut() {
                if cell.is_object() {
                    *cell = cell["value"].take();
                }
                // A formula's result may itself start with '='. Project it as
                // literal text, never as a new calculation on this board.
                if let Some(s) = cell.as_str().filter(|s| s.starts_with('=')) {
                    *cell = format!("'{s}").into();
                }
            }
        }
        elements.push(element);
    }
    let mut board = json!({"background": background.filter(|s| s.len() <= 9)});
    board["elements"] = Value::Array(elements);
    Drawing::for_preview(&board)
}

struct Canvas<'a> {
    pixels: Pixmap,
    // All primitives use the current item's unrotated pixel coordinates.
    transform: Transform,
    zoom: f32,
    dark: bool,
    cancel: &'a dyn Fn() -> bool,
    glyphs_left: usize,
    image_pixels_left: u64,
    image_bytes_left: usize,
    length_left: usize,
}

// In extended WebP the VP8 decoder can allocate its frame *before* checking
// that it matches the outer canvas. Only accept a single bounded still image.
fn webp_frame(data: &[u8]) -> Option<(u32, u32)> {
    let mut chunks = data.get(12..)?;
    let mut frame = None;
    for _ in 0..128 {
        if chunks.is_empty() {
            return frame;
        }
        let len = u32::from_le_bytes(chunks.get(4..8)?.try_into().ok()?) as usize;
        let payload = chunks.get(8..8usize.checked_add(len)?)?;
        match &chunks[..4] {
            b"ANMF" | b"ANIM" => return None,
            b"VP8 " if frame.is_none() => {
                let w = u16::from_le_bytes(payload.get(6..8)?.try_into().ok()?);
                let h = u16::from_le_bytes(payload.get(8..10)?.try_into().ok()?);
                frame = Some((u32::from(w & 0x3fff), u32::from(h & 0x3fff)));
            }
            b"VP8L" if frame.is_none() => {
                let n = u32::from_le_bytes(payload.get(1..5)?.try_into().ok()?);
                frame = Some(((n & 0x3fff) + 1, ((n >> 14) & 0x3fff) + 1));
            }
            b"VP8 " | b"VP8L" => return None,
            _ => {}
        }
        chunks = &chunks[8 + len..];
        if len % 2 == 1 && !chunks.is_empty() {
            chunks = &chunks[1..];
        }
    }
    None
}

impl Canvas<'_> {
    fn rect(&mut self, pos: Pos, size: Pos, rgb: u32) {
        if let Some(r) = Rect::from_xywh(pos.x, pos.y, size.x, size.y) {
            self.pixels.fill_rect(r, &paint(rgb), self.transform, None);
        }
    }

    fn fill(&mut self, path: &Path, rgb: u32) {
        self.pixels
            .fill_path(path, &paint(rgb), FillRule::Winding, self.transform, None);
    }

    fn stroke(&mut self, path: &Path, width: f32, rgb: u32, dash: Option<tiny_skia::StrokeDash>) {
        let style = Stroke {
            width: width.max(0.65),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            dash,
            ..Default::default()
        };
        self.pixels
            .stroke_path(path, &paint(rgb), &style, self.transform, None);
    }

    fn image(&mut self, src: &str, size: Pos) -> Option<()> {
        self.image_bytes_left = self.image_bytes_left.checked_sub(src.len())?;
        let data = super::raster(src)?;
        let format = image::guess_format(&data).ok()?;
        if !matches!(
            format,
            ImageFormat::Png
                | ImageFormat::Jpeg
                | ImageFormat::Gif
                | ImageFormat::Bmp
                | ImageFormat::WebP
        ) {
            return None;
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(48 * 1024 * 1024);
        let mut reader = ImageReader::with_format(Cursor::new(&data), format);
        reader.limits(limits);
        let decoder = reader.into_decoder().ok()?;
        let (w, h) = decoder.dimensions();
        let pixels = u64::from(w) * u64::from(h);
        if pixels == 0
            || pixels > 8_388_608
            || decoder.total_bytes() > 32 * 1024 * 1024
            || (format == ImageFormat::WebP && webp_frame(&data) != Some((w, h)))
            || (self.cancel)()
        {
            return None;
        }
        self.image_pixels_left = self.image_pixels_left.checked_sub(pixels)?;
        let mut rgba = image::DynamicImage::from_decoder(decoder)
            .ok()?
            .into_rgba8()
            .into_raw();
        for row in rgba.chunks_mut(w as usize * 4) {
            if (self.cancel)() {
                return None;
            }
            for px in row.chunks_exact_mut(4) {
                let alpha = u16::from(px[3]);
                if alpha < 255 {
                    for c in &mut px[..3] {
                        *c = ((u16::from(*c) * alpha + 127) / 255) as u8;
                    }
                }
            }
        }
        let image = Pixmap::from_vec(rgba, IntSize::from_wh(w, h)?)?;
        let style = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        };
        let transform = self
            .transform
            .pre_scale(size.x / w as f32, size.y / h as f32);
        self.pixels
            .draw_pixmap(0, 0, image.as_ref(), &style, transform, None);
        Some(())
    }

    fn item(&mut self, item: &Item, raw: &Value, src: Option<&str>) -> Option<()> {
        let size = item.size * self.zoom;
        let ink = item
            .stroke
            .unwrap_or(if self.dark { 0xd4d4d4 } else { 0x232323 });
        match &item.kind {
            Kind::Image(_) => {
                if src.and_then(|s| self.image(s, size)).is_none() {
                    let label = raw["image"].as_str().unwrap_or("Image");
                    self.text(label, Pos::default(), size, 13., ink, "center", false);
                }
            }
            Kind::Table(table) => self.table(table, size),
            Kind::Chart(chart) => self.chart(chart, size),
            Kind::Path { .. } => self.line(item, ink)?,
            Kind::Unsupported => {}
            _ => {
                let text = matches!(item.kind, Kind::Text);
                let mut inset = Pos::default();
                if text {
                    if let Some(fill) = item.fill {
                        self.rect(Pos::default(), size, fill);
                    }
                    if let Some(border) = raw["frameBorder"]
                        .as_str()
                        .and_then(crate::ink_color::parse_hex)
                        && let Some(r) = Rect::from_xywh(0., 0., size.x, size.y)
                    {
                        self.stroke(&PathBuilder::from_rect(r), self.zoom, border, None);
                    }
                    if raw["frameBorder"].is_string() || raw["frameBackground"].is_string() {
                        inset = p(12., 9.) * self.zoom;
                    }
                } else {
                    self.shape(item, ink, size)?;
                }
                let align = if text { &item.align[..] } else { "center" };
                let fallback = if item.stroke.is_none() && item.fill.is_some_and(dark) {
                    0xd4d4d4
                } else {
                    ink
                };
                self.text(
                    &item.label,
                    inset,
                    size - inset * 2.,
                    item.font * self.zoom,
                    item.label_color.unwrap_or(fallback),
                    align,
                    text,
                );
            }
        }
        Some(())
    }
}

pub(super) fn render(
    objects: &[Value],
    background: Option<&str>,
    images: &HashMap<String, &str>,
    cancel: &dyn Fn() -> bool,
) -> Option<Vec<u8>> {
    let scene = project(objects, background, cancel)?;
    let viewport = p(WIDTH as f32, HEIGHT as f32);
    let room = viewport - p(1., 1.) * (0.14 * viewport.y);
    let zoom = (room.x / scene.size.x).min(room.y / scene.size.y).min(3.);
    let offset = (viewport - scene.size * zoom) * 0.5;
    let paper = scene.paper.unwrap_or(0xfafafa);
    let mut canvas = Canvas {
        pixels: Pixmap::new(WIDTH, HEIGHT)?,
        transform: Transform::identity(),
        zoom,
        dark: dark(paper),
        cancel,
        glyphs_left: 32_768,
        image_pixels_left: 16_777_216,
        image_bytes_left: 24 * 1024 * 1024,
        length_left: 300_000,
    };
    canvas.pixels.fill(color(paper));
    let mut area = 48_000_000usize;
    for (item, raw) in scene.items.iter().zip(objects) {
        if cancel() {
            return None;
        }
        let size = item.size * zoom;
        area = area.checked_sub((size.x * size.y) as usize)?;
        let pos = offset + (item.position - scene.origin) * zoom;
        canvas.transform = Transform::from_rotate_at(item.angle, size.x * 0.5, size.y * 0.5)
            .post_translate(pos.x, pos.y);
        let src = raw["image"]
            .as_str()
            .and_then(|label| images.get(label).copied());
        canvas.item(item, raw, src)?;
    }
    if cancel() {
        return None;
    }
    // The paper is opaque, so premultiplied and straight RGBA are identical.
    use image::ImageEncoder;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            canvas.pixels.data(),
            WIDTH,
            HEIGHT,
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    (!cancel()).then_some(png)
}
