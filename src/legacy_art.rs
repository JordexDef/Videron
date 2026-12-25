//! Read-only projection of the old mapInk array. Coordinates are local to
//! the containing map. Joining folders and groups is the caller's job.
use crate::{
    ink::{Ink, InkColor, InkShape, InkStyle},
    ink_color::parse_hex,
    p,
};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug)]
pub struct Artwork {
    pub ink: Ink,
    pub area: Option<String>,
    pub group: Option<String>,
}

const INVALID: &str = "Повреждены данные рисунка на карте";
const UNSUPPORTED: &str = "Тип или оформление рисунка на карте пока не поддерживается";
const TOO_LARGE: &str = "Превышен размер рисунков или подписей на карте";
const MAX_COORD: f64 = 16_777_216.; // Same precision limit as legacy grids.

fn identifier(value: &Value) -> Result<&str, &'static str> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .ok_or(INVALID)
}

fn reference(value: &Value) -> Result<Option<String>, &'static str> {
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(identifier(value)?.to_owned()))
}

fn coordinate(value: &Value) -> Result<f32, &'static str> {
    let n = value
        .as_f64()
        .filter(|n| n.abs() <= MAX_COORD)
        .ok_or(INVALID)?;
    Ok(n as f32)
}

fn style(item: &Value) -> Result<InkStyle, &'static str> {
    if item.get("fill").is_some_and(|v| v != "none")
        || item.get("strokeStyle").is_some_and(|v| v != "solid")
        || item.get("strokeProfile").is_some_and(|v| v != "freehand")
        || item.get("angle").is_some_and(|v| v.as_f64() != Some(0.))
    {
        return Err(UNSUPPORTED);
    }
    let flag = |name: &str| {
        item.get(name)
            .map_or(Ok(false), |v| v.as_bool().ok_or(INVALID))
    };
    let fixed = flag("fixedStroke")?;
    let color = match item.get("stroke") {
        None => InkColor::Theme(0),
        Some(v) => {
            let hex = v
                .as_str()
                .filter(|s| s.starts_with('#') && s.len() == 7)
                .ok_or(INVALID)?;
            // board-theme.js stored the automatic pen as a literal grey.
            if hex == "#d4d4d4" && !fixed {
                InkColor::Theme(0)
            } else {
                InkColor::Rgb(parse_hex(hex).ok_or(INVALID)?)
            }
        }
    };
    Ok(InkStyle {
        color,
        width: item
            .get("lineWidth")
            .map_or(Ok(2.), coordinate)?
            .clamp(0.4, 40.),
        glow: flag("glow")?,
    })
}

/// Keep paint order and reject the entire batch if a layer cannot be read.
/// The original centreline, profile and any recorded pressure samples travel
/// together when the stroke is moved, resized or restored from undo.
pub fn parse(items: &[Value]) -> Result<Vec<Artwork>, &'static str> {
    if items.len() > 100_000 {
        return Err(TOO_LARGE);
    }
    let mut samples = 1_000_000usize;
    let mut text_bytes = 4 * 1024 * 1024usize;
    let mut ids = HashSet::new();
    let mut result = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        // A protected envelope must never expose an adjacent plaintext label.
        if ["sealed", "vault", "password"]
            .iter()
            .any(|key| item.get(key).is_some())
        {
            return Err(UNSUPPORTED);
        }
        if !ids.insert(identifier(&item["id"])?) {
            return Err("Повторяющийся идентификатор рисунка на карте");
        }
        let origin = p(coordinate(&item["x"])?, coordinate(&item["y"])?);
        let span = p(coordinate(&item["w"])?, coordinate(&item["h"])?);
        if span.x <= 0. || span.y <= 0. {
            return Err(INVALID);
        }
        let shape = match item["type"].as_str() {
            Some("rect") => InkShape::Rect(span),
            Some("ellipse") => InkShape::Ellipse(span),
            Some("pen") => {
                let raw = item["points"]
                    .as_array()
                    .filter(|v| !v.is_empty())
                    .ok_or(INVALID)?;
                samples = samples.checked_sub(raw.len()).ok_or(TOO_LARGE)?;
                // pointsInBox stores normalized samples, including single dots.
                let mut points = Vec::with_capacity(raw.len());
                for sample in raw {
                    let pair = sample.as_array().filter(|v| v.len() == 2).ok_or(INVALID)?;
                    let x = coordinate(&pair[0])?;
                    let y = coordinate(&pair[1])?;
                    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                        return Err(INVALID);
                    }
                    points.push(p(x * span.x, y * span.y));
                }
                let profile = crate::stroke::Profile::from_element(item, points.len());
                InkShape::Pen(crate::ink::PenStroke::from(points).with_profile(profile))
            }
            Some("text") => {
                let text = item["text"].as_str().ok_or(INVALID)?;
                text_bytes = text_bytes.checked_sub(text.len()).ok_or(TOO_LARGE)?;
                if text.len() > 65_536 {
                    return Err(TOO_LARGE);
                }
                if text.trim().is_empty() {
                    return Err(INVALID);
                }
                let text = text
                    .replace("\r\n", "\n")
                    .replace(['\r', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
                let size = item
                    .get("fontSize")
                    .map_or(Ok(22.), coordinate)?
                    .clamp(8., 180.);
                InkShape::Text {
                    text: text.into(),
                    size,
                }
            }
            _ => return Err(UNSUPPORTED),
        };
        result.push(Artwork {
            ink: Ink {
                id: (1 << 62) | index as u64,
                origin,
                shape,
                style: style(item)?,
            },
            area: reference(&item["areaId"])?,
            group: reference(&item["mapGroupId"])?,
        });
    }
    Ok(result)
}
