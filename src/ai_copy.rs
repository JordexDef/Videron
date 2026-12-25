//! Clipboard projection of one note. The image renderer receives the same
//! allow-listed objects as the JSON, never an editor document or a storage key.
use base64::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

mod preview;
mod text;
#[cfg(windows)]
pub mod windows;

type Result<T> = std::result::Result<T, &'static str>;
const MAX_BYTES: usize = 64 << 20;
const MEDIA_BUDGET: usize = 32 << 20;
const MAX_IMAGES: usize = 64;
const MAX_DRAWINGS: usize = 16;

pub struct Copy {
    pub text: String,
    pub html: Option<String>,
    pub images: usize,
    pub drawings: usize,
    pub embedded: usize,
    pub redacted: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Text,
    Rich,
    Agent,
}

struct Context<'a> {
    cancel: &'a dyn Fn() -> bool,
    target: Target,
    budget: usize,
    image_count: usize,
    drawing_count: usize,
    images: Vec<(String, String)>,
    drawings: Vec<(String, String)>,
}

fn raster(src: &str) -> Option<Vec<u8>> {
    if src.len() > (8usize << 20).div_ceil(3) * 4 + 32 {
        return None;
    }
    let (_, bytes) = crate::note_export::raster(src)?;
    (bytes.len() <= 8 << 20).then_some(bytes)
}

impl<'a> Context<'a> {
    fn new(cancel: &'a dyn Fn() -> bool) -> Self {
        Self {
            cancel,
            target: Target::Text,
            budget: MEDIA_BUDGET,
            image_count: 0,
            drawing_count: 0,
            images: Vec::new(),
            drawings: Vec::new(),
        }
    }

    fn check(&self) -> Result<()> {
        if (self.cancel)() {
            Err("Копирование отменено")
        } else {
            Ok(())
        }
    }

    fn limit(&self, len: usize) -> Result<()> {
        self.check()?;
        if len > MAX_BYTES {
            Err("Слишком большая заметка для буфера обмена")
        } else {
            Ok(())
        }
    }

    fn image(&mut self, block: &Value) -> Result<String> {
        self.check()?;
        if self.target == Target::Agent {
            return Ok("[Image omitted]".into());
        }
        self.image_count += 1;
        let n = self.image_count;
        let alt = block["alt"].as_str().unwrap_or("").trim();
        self.limit(alt.len())?;
        let label = if alt.is_empty() {
            format!("Image {n} (no description)")
        } else {
            format!("Image {n} — {alt}")
        };
        if self.target == Target::Rich
            && n <= MAX_IMAGES
            && let Some(src) = block["src"].as_str()
            && let Some(left) = self.budget.checked_sub(src.len() + label.len())
            && raster(src).is_some()
        {
            self.images.push((label.clone(), src.to_owned()));
            self.budget = left;
        }
        Ok(label)
    }

    fn drawing(&mut self, objects: Vec<Value>, background: Option<&str>) -> Result<String> {
        self.check()?;
        self.drawing_count += 1;
        let label = format!("Drawing {}", self.drawing_count);
        if self.target == Target::Rich && self.drawing_count <= MAX_DRAWINGS && self.budget > 1024 {
            let images: HashMap<_, _> = self
                .images
                .iter()
                .map(|(label, src)| (label.clone(), src.as_str()))
                .collect();
            if let Some(png) = preview::render(&objects, background, &images, self.cancel)
                && let Some(left) = self.budget.checked_sub(22 + png.len().div_ceil(3) * 4)
            {
                let mut src = String::from("data:image/png;base64,");
                BASE64_STANDARD.encode_string(png, &mut src);
                self.drawings.push((label.clone(), src));
                self.budget = left;
            }
        }
        self.check()?;
        Ok(label)
    }

    fn html(&self, text: &str) -> Option<String> {
        if self.images.is_empty() && self.drawings.is_empty() {
            return None;
        }
        // Oversized rich paste falls back to the complete text projection.
        let mut html = String::from("<pre>");
        escape(&mut html, text)?;
        html.push_str("</pre>");
        for (label, src) in self.images.iter().chain(&self.drawings) {
            html.push_str("<figure><figcaption>");
            escape(&mut html, label)?;
            html.push_str("</figcaption><img alt=\"");
            escape(&mut html, label)?;
            html.push_str("\" src=\"");
            if html.len() + src.len() + 16 > MAX_BYTES {
                return None;
            }
            // Only signatures matched to a fixed MIME and a validated base64
            // payload or our own PNG can reach this attribute.
            html.push_str(src);
            html.push_str("\"></figure>");
        }
        Some(html)
    }
}

fn escape(out: &mut String, s: &str) -> Option<()> {
    if out.len() + s.len() > MAX_BYTES {
        return None;
    }
    let mut start = 0;
    for (i, c) in s.bytes().enumerate() {
        let entity = match c {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            0 => " ",
            _ => continue,
        };
        if out.len() + (i - start) + entity.len() > MAX_BYTES {
            return None;
        }
        out.push_str(&s[start..i]);
        out.push_str(entity);
        start = i + 1;
    }
    if out.len() + (s.len() - start) > MAX_BYTES {
        return None;
    }
    out.push_str(&s[start..]);
    Some(())
}

fn markdown(note: &Value, ctx: &mut Context<'_>) -> Result<String> {
    let mut text = text::serialize(note, ctx)?;
    ctx.limit(text.len())?;
    if text.as_bytes().contains(&0) {
        text = text.replace('\0', " ");
    }
    Ok(text)
}

/// Reuse the text projection without clipboard media or link destinations.
/// The caller checks access to the public note before every read.
pub(crate) fn for_agent(note: &Value) -> Result<String> {
    let mut ctx = Context::new(&|| false);
    ctx.target = Target::Agent;
    markdown(note, &mut ctx)
}

pub fn prepare(note: &Value, rich: bool, cancel: &dyn Fn() -> bool) -> Result<Copy> {
    let mut ctx = Context::new(cancel);
    if rich {
        ctx.target = Target::Rich;
    }
    let text = markdown(note, &mut ctx)?;
    let html = ctx.html(&text);
    let embedded = if html.is_some() {
        ctx.images.len() + ctx.drawings.len()
    } else {
        0
    };
    let redacted = crate::note_export::credentials(note);
    ctx.check()?;
    Ok(Copy {
        text,
        html,
        images: ctx.image_count,
        drawings: ctx.drawing_count,
        embedded,
        redacted,
    })
}
