//! Worker-only projection for the existing GPUI thumbnail painter. Rebuild
//! an allowlisted scene rather than cloning remote objects. Never evaluate
//! cell expressions, open paths, preserve encoded files or resolve targets.
use super::{Comparison, clip, coordinates, displayed, kind, list, scalar};
use crate::legacy_content::{Drawing, protected};
use base64::prelude::*;
use image::{ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use serde_json::{Value, json};
use std::{fmt, io::Cursor, sync::Arc};

const MAX_SCENES: usize = 2;
type Pictures = Vec<Option<RgbaImage>>;

#[derive(Clone)]
pub struct Preview {
    pub row: usize,
    pub drawings: [Option<Arc<Drawing>>; 2],
    pub images: [Arc<Pictures>; 2],
}
impl fmt::Debug for Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Preview")
            .field("row", &self.row)
            .finish_non_exhaustive()
    }
}

fn thumbnail(src: &str, pixels: &mut u64) -> Option<RgbaImage> {
    if src.len() > 2 * 1024 * 1024 || *pixels == 0 {
        return None;
    }
    let (header, data) = src.split_once(',')?;
    if header.len() > 32 {
        return None;
    }
    let format = match header.to_ascii_lowercase().as_str() {
        "data:image/png;base64" => ImageFormat::Png,
        "data:image/jpeg;base64" | "data:image/jpg;base64" => ImageFormat::Jpeg,
        _ => return None,
    };
    let bytes = BASE64_STANDARD.decode(data).ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    let area = u64::from(w) * u64::from(h);
    if area == 0 || decoder.total_bytes() > 24 * 1024 * 1024 {
        return None;
    }
    *pixels = pixels.checked_sub(area)?;
    let mut image = image::DynamicImage::from_decoder(decoder)
        .ok()?
        .thumbnail(288, 136)
        .into_rgba8();
    for p in image.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(image)
}

fn caption(item: &Value) -> String {
    let Some(blocks) = item["body"].as_array() else {
        return clip(displayed(item).unwrap_or_default(), 160);
    };
    let lines = blocks
        .iter()
        .take(6)
        .filter(|b| {
            matches!(
                kind(b),
                "heading" | "subheading" | "paragraph" | "code" | "quote"
            )
        })
        .map(|b| {
            if let Some(runs) = b["runs"].as_array() {
                runs.iter()
                    .take(32)
                    .filter_map(displayed)
                    .flat_map(str::chars)
                    .take(100)
                    .map(super::clean)
                    .collect()
            } else {
                clip(displayed(b).unwrap_or_default(), 100)
            }
        })
        .collect::<Vec<String>>();
    lines.join("\n")
}

fn table(item: &Value, out: &mut Value) {
    // Limit both sparse values and the grid itself. The aligned difference
    // list separately covers cells beyond this top-left window.
    for (k, default, limit) in [("rows", 5, 6), ("cols", 4, 5)] {
        let n = item[k].as_u64().unwrap_or(default);
        out[k] = n.min(limit).into();
    }
    out["name"] = clip(item["name"].as_str().unwrap_or_default(), 40).into();
    let mut values = serde_json::Map::new();
    if let Some(cells) = item["cells"].as_object() {
        for (address, value) in cells {
            let Some((r, c)) = coordinates(address) else {
                continue;
            };
            if r >= 6 || c >= 5 {
                continue;
            }
            if let Some(text) = scalar(value) {
                // Quoting forces all cells through the literal path, including
                // a formula or a string that already begins with a quote.
                values.insert(address.clone(), format!("'{}", clip(&text, 30)).into());
            }
        }
    }
    out["cells"] = values.into();
}

fn project(input: &Value, single: bool, images: &mut Pictures) -> Option<Arc<Drawing>> {
    let elements = if single {
        std::slice::from_ref(input)
    } else {
        input["elements"].as_array()?.as_slice()
    };
    if elements.is_empty() || elements.len() > 96 {
        return None;
    }
    let mut objects = Vec::with_capacity(elements.len());
    let mut left = 2048usize;
    let mut pixels = 4_000_000;
    for item in elements {
        let ty = kind(item);
        if !matches!(
            ty,
            "rect"
                | "rectangle"
                | "ellipse"
                | "diamond"
                | "line"
                | "arrow"
                | "pen"
                | "text"
                | "table"
                | "image"
        ) {
            return None;
        }
        let mut out = json!({"type":if ty=="rectangle" {"rect"} else {ty}});
        for k in ["x", "y", "w", "h", "angle", "lineWidth", "fontSize", "seed"] {
            if let Some(n) = item[k]
                .as_f64()
                .filter(|n| n.is_finite() && n.abs() <= 16_777_216.)
            {
                out[k] = n.into();
            }
        }
        for k in [
            "rounded",
            "fixedStroke",
            "showName",
            "showRowNumbers",
            "showColumnLetters",
        ] {
            if let Some(v) = item[k].as_bool() {
                out[k] = v.into();
            }
        }
        for k in ["fill", "stroke", "labelColor"] {
            if let Some(s) = item[k]
                .as_str()
                .filter(|s| s.len() == 7 && crate::legacy_note::swatch(s).is_some())
            {
                out[k] = s.into();
            }
        }
        match ty {
            "text" => out["text"] = caption(item).into(),
            "image" => {
                if images.len() >= 4 {
                    return None;
                }
                let pic = thumbnail(item["src"].as_str()?, &mut pixels)?;
                if single {
                    out["w"] = pic.width().into();
                    out["h"] = pic.height().into();
                }
                images.push(Some(pic));
            }
            "table" => table(item, &mut out),
            "pen" | "arrow" | "line" => {
                let points = list(&item["points"]);
                left = left.checked_sub(points.len())?;
                let mut clean = Vec::with_capacity(points.len());
                for point in points {
                    let x = point[0].as_f64()?;
                    let y = point[1].as_f64()?;
                    if x.abs() > 8. || y.abs() > 8. {
                        return None;
                    }
                    clean.push(json!([x, y]));
                }
                out["points"] = clean.into();
            }
            _ => {}
        }
        if !matches!(ty, "text" | "image" | "table")
            && let Some(s) = item["label"].as_str()
        {
            out["label"] = clip(s, 64).into();
        }
        objects.push(out);
    }
    let mut board = json!({"background":input["background"].as_str().filter(|s|s.len()==7)});
    board["elements"] = objects.into();
    Drawing::for_preview(&board).map(Arc::new)
}

impl Comparison {
    pub(super) fn preview(&mut self, row: usize, pair: [&Value; 2], single: bool) {
        if row >= self.rows.len() || pair.into_iter().any(protected) {
            return;
        }
        let mut images = [vec![], vec![]];
        let mut unsupported = false;
        let drawings = [0, 1].map(|i| {
            let item = pair[i];
            if item.is_null() || (!single && item["elements"].as_array().is_some_and(Vec::is_empty))
            {
                return None;
            }
            let d = if self.previews.len() < MAX_SCENES {
                project(item, single, &mut images[i])
            } else {
                None
            };
            if d.is_none() {
                unsupported = true;
                images[i].clear();
            }
            d
        });
        if drawings.iter().any(Option::is_some) {
            self.previews.push(Preview {
                row,
                drawings,
                images: images.map(Arc::new),
            });
        }
        if unsupported {
            let message = if single && pair.iter().any(|v| kind(v) == "image") {
                "Изображение недоступно"
            } else {
                "Предпросмотр холста недоступен"
            };
            let at = self.rows[row].at.clone();
            self.notice(message, &at, pair);
        }
    }
}
