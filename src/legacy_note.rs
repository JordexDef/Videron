//! Read-only projection of an inline Videron note. Only public map fields and
//! display text are copied. Never deserialize a sealed payload or resolve links.
use crate::{Appearance, Node, content_radius, ink_color, p};
use serde_json::Value;

const LOCKED: &str = "Зашифрованная заметка";

pub fn private(item: &Value) -> bool {
    item.get("sealed").is_some()
        || item.get("vault").is_some()
        || item.get("password").is_some()
        || item["type"] == "credentials"
}

/// A lock flag on a shape only prevents editing. This stricter check is for
/// note records, never for individual items on the canvas.
pub(crate) fn private_note(note: &Value) -> bool {
    private(note) || note["locked"] == true
}

fn coordinate(value: &Value, fallback: f64) -> Result<f32, &'static str> {
    let n = value.as_f64().unwrap_or(fallback);
    if n.is_finite() && n.abs() <= 16_777_216. {
        Ok(n as f32)
    } else {
        Err("Координаты заметки выходят за допустимые границы карты")
    }
}

pub const NEUTRAL: u32 = 0xb3b3b3;

/// Older notes and area records can also use three-digit CSS colours.
pub(crate) fn swatch(value: &str) -> Option<u32> {
    let digits = value.trim().strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match digits.len() {
        6 => ink_color::parse_hex(digits),
        3 => {
            let rgb = u32::from_str_radix(digits, 16).ok()?;
            Some((((rgb & 0xf00) << 8) | ((rgb & 0xf0) << 4) | (rgb & 0xf)) * 17)
        }
        _ => None,
    }
}

pub(crate) fn inherited_tint(note: &Value, area: Option<&str>) -> u32 {
    area.and_then(swatch)
        .or_else(|| note["color"].as_str().and_then(swatch))
        .unwrap_or(NEUTRAL)
}

/// Map the custom tint, inherited area colour or legacy note colour, in
/// that order, to the four available theme-aware GPUI palette entries.
pub fn color(note: &Value, area: Option<&str>) -> usize {
    let custom = crate::appearance::color(&note["appearance"]["color"]);
    palette(custom.unwrap_or_else(|| inherited_tint(note, area)))
}

pub(crate) fn palette(rgb: u32) -> usize {
    let hsv = ink_color::Hsv::from_rgb(rgb);
    if hsv.s < 0.08 {
        return 0;
    }
    match (hsv.h * 360.) as u16 {
        70..=174 => 2,  // mint
        175..=243 => 1, // blue
        244..=324 => 0, // lilac
        _ => 3,         // warm
    }
}

pub fn auto_radius(note: &Value, locked: bool) -> f32 {
    if locked {
        return content_radius(0);
    }
    // JS measures source length in UTF-16, before clipping the displayed text.
    let mut length = note["weight"].as_f64().unwrap_or(0.) as usize;
    if let Some(text) = note["plain"].as_str() {
        length = length.max(text.encode_utf16().count());
    }
    if note["type"] == "data"
        && let Some(data) = note["dataText"].as_str()
    {
        length = length.max(data.encode_utf16().count());
    }
    content_radius(length)
}

/// A bounded text buffer keeps a million-line data note from being copied into
/// the scene and shaped in its entirety by the preview window.
struct Preview {
    text: String,
    remaining: usize,
}

impl Preview {
    fn push(&mut self, value: &str) {
        for ch in value.chars() {
            if self.remaining < ch.len_utf16() {
                if self.remaining == 0 {
                    self.text.pop();
                }
                self.text.push('…');
                self.remaining = 0;
                break;
            }
            self.remaining -= ch.len_utf16();
            self.text.push(ch);
        }
    }

    fn line(&mut self, value: &str) {
        if !self.text.is_empty() {
            self.push("\n");
        }
        self.push(value);
    }

    fn blocks(&mut self, blocks: &[Value], allow_drawing: bool) {
        let mut counters = [("", 0usize); 9];
        for block in blocks {
            if self.remaining == 0 {
                break;
            }
            let kind = block["type"].as_str().unwrap_or_default();
            let style = if kind == "paragraph" {
                block["listStyle"].as_str().unwrap_or_default()
            } else {
                ""
            };
            if style.is_empty() {
                counters.fill(("", 0));
            }
            match kind {
                "paragraph" | "heading" | "subheading" | "quote" => {
                    let Some(runs) = block["runs"].as_array() else {
                        continue;
                    };
                    self.line(if kind == "quote" { "› " } else { "" });
                    if !style.is_empty() {
                        let depth = block["indent"].as_u64().unwrap_or(0).min(8) as usize;
                        counters[depth + 1..].fill(("", 0));
                        let (previous, n) = counters[depth];
                        let ordinal = if previous == style { n + 1 } else { 1 };
                        counters[depth] = (style, ordinal);
                        self.push(&"  ".repeat(depth));
                        match style {
                            "bullet" => self.push("• "),
                            "decimal" => self.push(&format!("{ordinal}. ")),
                            "parenthesis" => self.push(&format!("{ordinal}) ")),
                            "task" | "task-choice" => {
                                self.push(match block["taskState"].as_str() {
                                    Some("done") => "☑ ",
                                    Some("cancelled") if style == "task-choice" => "☒ ",
                                    _ => "☐ ",
                                })
                            }
                            _ => {}
                        }
                    }
                    for run in runs {
                        if self.remaining == 0 {
                            break;
                        }
                        if !private(run)
                            && let Some(text) = run["text"].as_str()
                        {
                            self.push(text);
                        }
                    }
                }
                "code" => self.line(block["text"].as_str().unwrap_or_default()),
                "divider" => self.line("───"),
                "drawing" if allow_drawing => self.board(&block["board"]),
                _ => {}
            }
        }
    }

    fn board(&mut self, board: &Value) {
        if private(board) || board.get("board").is_some() {
            return;
        }
        let Some(elements) = board["elements"].as_array() else {
            return;
        };
        // Text frames have a cached text field that may predate protection.
        if elements
            .iter()
            .any(|e| private(e) || e["body"].as_array().is_some_and(|b| b.iter().any(private)))
        {
            return;
        }
        for element in elements {
            if self.remaining == 0 {
                break;
            }
            match element["type"].as_str() {
                Some("text") => match element.get("body") {
                    Some(Value::Array(body)) => self.blocks(body, false),
                    None => self.line(element["text"].as_str().unwrap_or_default()),
                    _ => {}
                },
                Some("rect" | "ellipse" | "diamond") => {
                    self.line(element["label"].as_str().unwrap_or_default())
                }
                Some("table") => self.line(element["name"].as_str().unwrap_or_default()),
                _ => {}
            }
        }
    }
}

pub fn block_text(blocks: &[Value]) -> String {
    let mut out = Preview {
        text: String::new(),
        remaining: 24576,
    };
    out.blocks(blocks, false);
    out.text.replace("\r\n", "\n").replace('\r', "\n")
}

fn preview(note: &Value) -> String {
    let body = match note.get("body") {
        None => &[][..],
        Some(Value::Array(blocks)) if !blocks.iter().any(private) => blocks,
        _ => return String::new(),
    };
    let mut out = Preview {
        text: String::new(),
        remaining: if note["type"] == "data" {
            16_384
        } else {
            24_576
        },
    };
    match note["type"].as_str() {
        Some("data") => out.push(note["dataText"].as_str().unwrap_or_default()),
        Some("canvas") => out.board(&note["board"]),
        None | Some("text" | "quick") => {
            if body.is_empty() {
                out.push(note["plain"].as_str().unwrap_or_default());
            } else {
                out.blocks(body, true);
            }
        }
        _ => {}
    }
    out.text.replace("\r\n", "\n").replace('\r', "\n")
}

// Map labels and search offsets use the same normalized display string.
pub(crate) fn display_title(note: &Value) -> std::borrow::Cow<'_, str> {
    let title = note["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Без названия");
    let breaks = ['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'];
    if title.contains(breaks) {
        title.replace(breaks, " ").into()
    } else {
        title.into()
    }
}

/// The workspace loader owns links, groups, area inheritance and grid seating.
pub fn parse(note: &Value, index: usize) -> Result<Node, &'static str> {
    let id = note["id"]
        .as_str()
        .filter(|id| !id.trim().is_empty())
        .ok_or("Некорректный идентификатор заметки")?;
    let locked = private_note(note);
    let title = if locked {
        LOCKED.to_owned()
    } else {
        display_title(note).into_owned()
    };
    let angle = index as f64 * 2.4;
    let distance = 52. * (index as f64).sqrt();
    let appearance = Appearance::read(&note["appearance"]);
    let auto_radius = auto_radius(note, locked);
    let tint = inherited_tint(note, None);
    Ok(Node {
        id: id.into(),
        group: None,
        title,
        plain: if locked { String::new() } else { preview(note) },
        pos: p(
            coordinate(&note["x"], angle.cos() * distance)?,
            coordinate(&note["y"], angle.sin() * distance)?,
        ),
        auto_radius,
        r: appearance.radius.map_or(auto_radius, f32::from),
        shape: appearance.shape,
        appearance,
        inherited_tint: Some(tint),
        color: palette(appearance.color.unwrap_or(tint)),
        selected: false,
        pinned: note["pinned"].as_bool().unwrap_or(false),
        locked,
    })
}
