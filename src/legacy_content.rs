//! Public, read-only media from Videron's inline note format. Data is owned by
//! the opened file, keyed by stable note ID, never by position in a map.
//! Only decode the requested note. Nothing here resolves a path or a URL.
use crate::{
    Pos,
    ink_color::parse_hex,
    legacy_note::{block_text, private},
    legacy_table::{self, Table},
    p,
};
use base64::prelude::*;
use serde_json::Value;
use std::sync::Arc;
mod chart;
pub use chart::{Chart, project as project_charts};

#[derive(Clone)]
pub struct Source(Arc<[u8]>);

/// Shared by the inline reader and Quick Look. Check nested text runs and
/// drawing elements as well as top-level credential and encrypted blocks.
pub fn protected(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.iter().any(protected),
        Value::Object(o) => private(v) || o.values().any(protected),
        _ => false,
    }
}

impl Source {
    pub fn from_note(note: Value) -> Option<Self> {
        Self::from_record(&note)
    }

    /// Build a preview after undo without cloning a note's embedded files.
    /// Keep a null placeholder for each protected block to preserve offsets.
    pub fn from_record(note: &Value) -> Option<Self> {
        if crate::legacy_note::private_note(note) {
            return None;
        }
        let bytes = match note["type"].as_str() {
            Some("canvas") => {
                #[derive(serde::Serialize)]
                struct Drawing<'a> {
                    r#type: &'static str,
                    board: &'a Value,
                }
                let board = note.get("board")?;
                if protected(board) {
                    return None;
                }
                serde_json::to_vec(&[Drawing {
                    r#type: "drawing",
                    board,
                }])
                .ok()?
            }
            None | Some("text" | "quick") => {
                let body = note["body"].as_array()?;
                if !body
                    .iter()
                    .any(|b| matches!(b["type"].as_str(), Some("image" | "attachment" | "drawing")))
                {
                    return None;
                }
                let blocks: Vec<_> = body
                    .iter()
                    .map(|block| (!protected(block)).then_some(block))
                    .collect();
                serde_json::to_vec(&blocks).ok()?
            }
            _ => return None,
        };
        Some(Self(bytes.into()))
    }
    pub fn open(&self) -> Document {
        let body: Vec<Value> = serde_json::from_slice(&self.0).unwrap_or_default();
        let mut doc = Document::default();
        let mut left = 4096usize;
        let boards = body
            .iter()
            .take(4096)
            .filter(|b| b["type"] == "drawing")
            .map(|b| {
                let elements = b["board"]["elements"]
                    .as_array()
                    .or_else(|| b["elements"].as_array())
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                if elements.len() > left {
                    return &[][..];
                }
                left -= elements.len();
                elements
            })
            .collect::<Vec<_>>();
        let mut boards = legacy_table::parse_boards(&boards).into_iter();
        let mut next = 0;
        let mut budget = Budget {
            items: 4096,
            points: 200_000,
            cells: 120_000,
        };
        let mut text_left = 128 * 1024;
        for (i, b) in body.iter().enumerate() {
            if i < next {
                continue;
            }
            if i >= 4096 {
                doc.clipped = true;
                break;
            }
            if !budget.take(1) {
                doc.clipped = true;
                break;
            }
            let kind = b["type"].as_str().unwrap_or_default();
            let block = match kind {
                "image" => doc.media(b, true).map(Block::Image),
                "attachment" => doc.media(b, false).map(Block::File),
                "drawing" => doc
                    .drawing(
                        b,
                        &mut budget,
                        boards.next().unwrap_or_default(),
                        |doc, img| doc.media(img, true),
                    )
                    .map(|d| Block::Drawing(Arc::new(d))),
                "divider" => Some(Block::Divider),
                "paragraph" | "heading" | "subheading" | "quote" | "code" => {
                    if text_left == 0 {
                        doc.clipped = true;
                        continue;
                    }
                    let mut end = i + 1;
                    if kind == "paragraph" && b["listStyle"].is_string() {
                        while end < body.len()
                            && body[end]["type"] == "paragraph"
                            && body[end]["listStyle"].is_string()
                        {
                            end += 1
                        }
                    }
                    next = end;
                    let mut text = block_text(&body[i..end]);
                    if text.ends_with('…') && text.encode_utf16().count() >= 24575 {
                        doc.clipped = true
                    }
                    if text.len() > text_left {
                        text.truncate(text.floor_char_boundary(text_left));
                        doc.clipped = true
                    }
                    text_left -= text.len();
                    Some(Block::Text {
                        kind: kind.into(),
                        text,
                    })
                }
                _ if b.is_null() => Some(Block::Warning("Защищённый блок скрыт")),
                _ => continue,
            };
            doc.blocks
                .push(block.unwrap_or(Block::Warning("Блок недоступен или повреждён")));
        }
        doc
    }
}

struct Budget {
    items: usize,
    points: usize,
    cells: usize,
}
impl Budget {
    fn take(&mut self, n: usize) -> bool {
        if n > self.items {
            return false;
        }
        self.items -= n;
        true
    }
}

#[derive(Default)]
pub struct Document {
    pub blocks: Vec<Block>,
    pub files: Vec<Attachment>,
    pub clipped: bool,
}
pub enum Block {
    Text { kind: String, text: String },
    Divider,
    Image(usize),
    File(usize),
    Drawing(Arc<Drawing>),
    Warning(&'static str),
}

pub struct Attachment {
    pub name: String,
    pub data: Arc<[u8]>,
    pub image: bool,
}

fn filename(name: &str, fallback: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean:String=base.chars().filter(|c|!c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|':'|'*'|'?'|'"'|'<'|'>'|'|')).take(160).collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    let stem = clean
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if clean.is_empty() || reserved {
        fallback.into()
    } else {
        clean.into()
    }
}

impl Document {
    fn media(&mut self, b: &Value, image: bool) -> Option<usize> {
        let (data, name) = if image {
            let (prefix, data) = b["src"].as_str()?.split_once(',')?;
            let lower = prefix.to_ascii_lowercase();
            let ext = lower.strip_prefix("data:image/")?.strip_suffix(";base64")?;
            if !matches!(
                ext,
                "png" | "jpeg" | "jpg" | "webp" | "bmp" | "gif" | "avif"
            ) {
                return None;
            }
            (
                data,
                filename(
                    b["fileName"]
                        .as_str()
                        .or_else(|| b["alt"].as_str())
                        .unwrap_or(""),
                    &format!("image.{ext}"),
                ),
            )
        } else {
            (
                b["data"].as_str()?,
                filename(b["name"].as_str().unwrap_or(""), "attachment"),
            )
        };
        let data = BASE64_STANDARD.decode(data).ok()?;
        if data.is_empty() && image {
            return None;
        }
        let i = self.files.len();
        self.files.push(Attachment {
            name,
            data: data.into(),
            image,
        });
        Some(i)
    }
}

pub struct Drawing {
    pub paper: Option<u32>,
    pub items: Vec<Item>,
    pub origin: Pos,
    pub size: Pos,
}

#[cfg(feature = "desktop")]
impl Drawing {
    /// Project a sanitized board with display values already substituted.
    /// Image slots follow object order and carry no attachment data.
    pub(crate) fn for_preview(board: &Value) -> Option<Self> {
        let mut images = 0usize..;
        Document::default().drawing(
            board,
            &mut Budget {
                items: 4096,
                points: 200_000,
                cells: 120_000,
            },
            legacy_table::parse_all(board["elements"].as_array()?),
            |_, _| images.next(),
        )
    }
}

pub struct Item {
    pub position: Pos,
    pub size: Pos,
    pub angle: f32,
    pub stroke: Option<u32>,
    pub fill: Option<u32>,
    pub width: f32,
    pub style: String,
    pub fill_style: String,
    pub seed: u32,
    pub roughness: f32,
    pub label: String,
    pub label_color: Option<u32>,
    pub font: f32,
    pub font_family: u64,
    /// Pairs of text-body row and decoded attachment index, in row order.
    pub text_images: Vec<(usize, usize)>,
    pub align: String,
    pub kind: Kind,
}
pub enum Kind {
    Table(Table),
    Chart(Chart),
    Image(usize),
    Text,
    Rect(bool),
    Diamond(bool),
    Ellipse,
    Path {
        points: Vec<Pos>,
        arrow: bool,
        pen: bool,
        profile: crate::stroke::Profile,
        smooth: Vec<usize>,
    },
    Unsupported,
}

fn num(v: &Value, default: f32) -> f32 {
    v.as_f64()
        .filter(|n| n.abs() <= 16_777_216.)
        .map_or(default, |n| n as f32)
}
fn color(v: &Value) -> Option<u32> {
    parse_hex(v.as_str()?.strip_prefix('#')?)
}
fn pair(v: &Value) -> Option<Pos> {
    let x = v.get(0)?.as_f64()?;
    let y = v.get(1)?.as_f64()?;
    (x.abs() <= 16_777_216. && y.abs() <= 16_777_216.).then(|| p(x as f32, y as f32))
}
// board-points.js seeds outlines from JS UTF-16 code units, not UTF-8 bytes.
fn sketch_seed(e: &Value) -> u32 {
    if let Some(seed @ 1..=0x7fff_ffff) = e["seed"].as_u64() {
        return seed as u32;
    }
    let hash = e["id"]
        .as_str()
        .unwrap_or_default()
        .encode_utf16()
        .fold(2_166_136_261_u32, |h, c| {
            (h ^ u32::from(c)).wrapping_mul(16_777_619)
        });
    (hash & 0x7fff_ffff).max(1)
}
fn bounds(points: &[Pos]) -> (Pos, Pos) {
    points
        .iter()
        .fold((points[0], points[0]), |(a, b), &v| (a.min(v), b.max(v)))
}
impl Item {
    /// Transform a whole stroke with one rotation, keeping camera translation
    /// separate for the pressure and smoothing calculations.
    pub fn path_points(&self, points: &[Pos]) -> Vec<Pos> {
        let (s, c) = self.angle.to_radians().sin_cos();
        let size = self.size;
        let centre = self.position + size * 0.5;
        points
            .iter()
            .map(|uv| {
                let x = (uv.x - 0.5) * size.x;
                let y = (uv.y - 0.5) * size.y;
                centre + p(c * x - s * y, s * x + c * y)
            })
            .collect()
    }
    pub fn at(&self, uv: Pos) -> Pos {
        let v = p((uv.x - 0.5) * self.size.x, (uv.y - 0.5) * self.size.y);
        let (s, c) = self.angle.to_radians().sin_cos();
        self.position + self.size * 0.5 + p(c * v.x - s * v.y, s * v.x + c * v.y)
    }
}

impl Document {
    /// Recompute a small live drawing without a JSON round trip or any raster
    /// decoding on the UI thread. A change to the set or order of source images,
    /// including images nested in text, requires a fresh background load.
    pub fn live_drawing(block: &Value, old: Option<(&Value, &Document)>) -> Option<Document> {
        if block["type"] != "drawing" {
            return None;
        }
        let elements = block["board"]["elements"].as_array()?;
        if elements.is_empty() || elements.len() > 128 {
            return None;
        }
        let mut points = 2048usize;
        let mut cells = 2048usize;
        let mut text = 65536usize;
        for e in elements {
            points = points.checked_sub(e["points"].as_array().map_or(0, Vec::len))?;
            if e["type"] == "table" {
                let values = e["cells"].as_object();
                cells = cells.checked_sub(values.map_or(0, serde_json::Map::len))?;
                for v in values.into_iter().flat_map(|m| m.values()) {
                    text = text.checked_sub(v.as_str().map_or(0, str::len))?;
                }
            }
            text = text.checked_sub(e["label"].as_str().map_or(0, str::len))?;
            if e["type"] == "text" {
                text = text.checked_sub(e["text"].as_str().map_or(0, str::len))?;
                for b in e["body"].as_array().into_iter().flatten() {
                    text = text.checked_sub(1 + b["text"].as_str().map_or(0, str::len))?;
                    for run in b["runs"].as_array().into_iter().flatten() {
                        text = text.checked_sub(1 + run["text"].as_str().map_or(0, str::len))?;
                    }
                }
            }
        }
        if protected(block) {
            return None;
        }
        let mut sources = old
            .into_iter()
            .flat_map(|(raw, _)| raw["board"]["elements"].as_array().into_iter().flatten())
            .flat_map(|item| {
                let own = (item["type"] == "image").then_some(item);
                let body = item["body"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(move |b| item["type"] == "text" && b["type"] == "image");
                own.into_iter().chain(body)
            });
        let mut next = Document::default();
        let mut budget = Budget {
            items: 128,
            points: 2048,
            cells: 120_000,
        };
        let mut fresh = false;
        let drawing = next.drawing(
            block,
            &mut budget,
            legacy_table::parse_all(elements),
            |document, img| {
                let previous = sources.next();
                let index = document.files.len();
                if let Some((_, page)) = old
                    && let Some(file) = page.files.get(index)
                    && file.image
                    && let Some(prev) = previous
                    && prev["src"] == img["src"]
                    && prev["alt"] == img["alt"]
                {
                    document.files.push(Attachment {
                        name: file.name.clone(),
                        data: file.data.clone(),
                        image: true,
                    });
                    Some(index)
                } else {
                    fresh = true;
                    None
                }
            },
        )?;
        if fresh
            || sources.next().is_some()
            || old.is_some_and(|(_, doc)| doc.files.len() != next.files.len())
        {
            return None;
        }
        next.blocks.push(Block::Drawing(Arc::new(drawing)));
        Some(next)
    }
    fn drawing(
        &mut self,
        b: &Value,
        budget: &mut Budget,
        tables: Vec<Option<Table>>,
        mut image: impl FnMut(&mut Self, &Value) -> Option<usize>,
    ) -> Option<Drawing> {
        let board = b.get("board").filter(|v| !v.is_null()).unwrap_or(b);
        let modern = board["elements"].as_array();
        let elements = modern.or_else(|| board["strokes"].as_array())?;
        let old = modern.is_none();
        let paper = color(&board["background"]);
        let mut items = Vec::new();
        let mut lo = p(f32::MAX, f32::MAX);
        let mut hi = p(f32::MIN, f32::MIN);
        if !budget.take(elements.len()) {
            self.clipped = true;
            return None;
        }
        let mut charts = chart::project(elements, &tables);
        let mut tables = tables.into_iter();
        for (index, e) in elements.iter().enumerate() {
            let table = tables.next().flatten();
            let mut ty = e[if old { "tool" } else { "type" }].as_str().unwrap_or("");
            let mut position = p(num(&e["x"], 0.), num(&e["y"], 0.));
            let mut size = p(num(&e["w"], 100.), num(&e["h"], 64.)).max(p(1., 1.));
            let mut points = vec![];
            if old || matches!(ty, "line" | "arrow" | "pen") {
                if let Some(raw) = e["points"].as_array() {
                    if raw.len() > budget.points {
                        self.clipped = true;
                        continue;
                    }
                    budget.points -= raw.len();
                    points.extend(raw.iter().filter_map(pair));
                }
                if old {
                    if points.is_empty() {
                        continue;
                    }
                    if !matches!(ty, "rect" | "ellipse" | "diamond" | "arrow" | "line") {
                        ty = "pen"
                    }
                    if ty != "pen" {
                        points = vec![points[0], *points.last()?]
                    }
                    let (a, z) = bounds(&points);
                    position = a;
                    size = (z - a).max(p(1., 1.));
                    for v in &mut points {
                        *v = p((v.x - a.x) / size.x, (v.y - a.y) / size.y)
                    }
                }
                if points.is_empty() {
                    points = vec![p(0., 0.), p(1., 1.)]
                }
            }
            let mut label = e["label"].as_str().unwrap_or("").to_string();
            let mut text_images = Vec::new();
            let kind = match ty {
                "rect" => Kind::Rect(e["rounded"] == true),
                "diamond" => Kind::Diamond(e["rounded"] == true),
                "ellipse" => Kind::Ellipse,
                "line" | "arrow" | "pen" => {
                    let smooth = e["smoothPoints"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|k| k.as_u64().map(|n| n as usize))
                        .collect();
                    Kind::Path {
                        profile: if ty == "pen" {
                            crate::stroke::Profile::from_element(e, points.len())
                        } else {
                            crate::stroke::Profile::Uniform
                        },
                        points,
                        arrow: ty == "arrow",
                        pen: ty == "pen",
                        smooth,
                    }
                }
                "chart" => Kind::Chart(charts.remove(&index).unwrap_or_default()),
                "table" => match table {
                    Some(t) if t.rows.saturating_mul(t.cols) <= budget.cells => {
                        budget.cells -= t.rows * t.cols;
                        size = p(
                            t.width.max(
                                t.cols as f32 * 72. + if t.show_row_numbers { 30. } else { 0. },
                            ),
                            t.height.max(
                                t.rows as f32 * 26.
                                    + if t.show_name { 33. } else { 0. }
                                    + if t.show_column_letters { 24. } else { 0. },
                            ),
                        );
                        Kind::Table(t)
                    }
                    _ => Kind::Unsupported,
                },
                "text" => {
                    label = if let Some(body) = e["body"].as_array() {
                        for (row, block) in body.iter().enumerate() {
                            if block["type"] == "image"
                                && let Some(slot) = image(self, block)
                            {
                                text_images.push((row, slot));
                            }
                        }
                        block_text(body)
                    } else {
                        e["text"].as_str().unwrap_or("").into()
                    };
                    Kind::Text
                }
                "image" => image(self, e).map_or(Kind::Unsupported, Kind::Image),
                _ => Kind::Unsupported,
            };
            let ink = color(&e[if old { "color" } else { "stroke" }]).unwrap_or(0xd4d4d4);
            let item = Item {
                position,
                size,
                angle: num(&e["angle"], 0.) % 360.,
                stroke: (ink != 0xd4d4d4 || paper.is_some() || e["fixedStroke"] == true)
                    .then_some(ink),
                width: num(&e[if old { "width" } else { "lineWidth" }], 2.).clamp(0.4, 40.),
                fill: color(&e["fill"]).or_else(|| color(&e["frameBackground"])),
                style: e["strokeStyle"].as_str().unwrap_or_default().into(),
                fill_style: e["fillStyle"].as_str().unwrap_or_default().into(),
                seed: sketch_seed(e),
                roughness: num(&e["roughness"], 0.).clamp(0., 3.),
                label,
                label_color: color(&e["labelColor"]),
                font: num(&e["fontSize"], if ty == "text" { 22. } else { 16. }).clamp(8., 180.),
                font_family: e["fontFamily"].as_u64().unwrap_or(2),
                text_images,
                align: e["textAlign"].as_str().unwrap_or("left").into(),
                kind,
            };
            for v in [p(0., 0.), p(1., 1.), p(0., 1.), p(1., 0.)] {
                let at = item.at(v);
                lo = lo.min(at);
                hi = hi.max(at);
            }
            if let Kind::Path { points, .. } = &item.kind {
                for &v in points {
                    let at = item.at(v);
                    lo = lo.min(at);
                    hi = hi.max(at)
                }
            }
            items.push(item);
        }
        if items.is_empty() {
            return None;
        }
        let margin = if items.len() == 1 && matches!(items[0].kind, Kind::Table(_)) {
            0.
        } else {
            items
                .iter()
                .map(|i| match &i.kind {
                    Kind::Path {
                        pen: true, profile, ..
                    } => i.width.max(profile.max_radius(i.width)),
                    _ => i.width,
                })
                .fold(12., f32::max)
        };
        let pad = p(margin, margin);
        Some(Drawing {
            paper,
            items,
            origin: lo - pad,
            size: hi - lo + pad * 2.,
        })
    }
}
