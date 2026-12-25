//! Excalidraw v2 JSON bridge. Only embedded raster media and the supported
//! Videron customData records cross the boundary. Never resolve external files.
mod lz_string;
mod obsidian;
use crate::{Pos, canvas_model as cm, p};
use base64::prelude::*;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, &'static str>;
const MAX_BYTES: usize = 24 * 1024 * 1024;
const INVALID: &str = "Некорректный файл Excalidraw";
const UNSUPPORTED: &str = "В рисунке есть неподдерживаемые объекты или изображения";
const LARGE: &str = "Слишком большой рисунок для обмена";
const SHEET: &[&str] = &[
    "rows",
    "cols",
    "cells",
    "name",
    "headerRows",
    "headerCols",
    "showName",
    "showRowNumbers",
    "showColumnLetters",
    "tableId",
    "range",
    "chartType",
];
const STYLE: &[&str] = &[
    "strokeStyle",
    "fillStyle",
    "roughness",
    "groupIds",
    "locked",
    "seed",
];
const FONT: &[&str] = &[
    "fontSize",
    "fontFamily",
    "textAlign",
    "autoResize",
    "lineHeight",
];
const RICH: &[&str] = &["body", "frameBackground", "frameBorder"];
const BINDINGS: [&str; 2] = ["startBinding", "endBinding"];

fn fields(to: &mut Value, from: &Value, fields: &[&str]) {
    for &k in fields {
        if let Some(v) = from.get(k).filter(|v| !v.is_null()) {
            to[k] = v.clone()
        }
    }
}
fn id(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 256
                && !s.chars().any(|c| c.is_control() || matches!(c, '/' | '\\'))
        })
        .ok_or(INVALID)
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64().filter(|n| n.abs() <= 16_777_216.).ok_or(INVALID)
}
fn pair(v: &Value) -> Result<Pos> {
    if v.as_array().is_none_or(|a| a.len() != 2) {
        return Err(INVALID);
    }
    Ok(p(number(&v[0])? as f32, number(&v[1])? as f32))
}
fn color(v: &Value, fallback: &str) -> String {
    match v
        .as_str()
        .and_then(|s| s.strip_prefix('#'))
        .filter(|s| s.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        Some(s) if s.len() == 6 => format!("#{s}"),
        Some(s) if s.len() == 3 => {
            format!("#{}", s.chars().flat_map(|c| [c, c]).collect::<String>())
        }
        _ => fallback.to_owned(),
    }
}
// The shared clipboard filter validates the base64 data, media type and byte
// limit. Check the signature too, before sharing with an external renderer.
fn raster(v: &Value) -> Result<()> {
    raster_url(v.as_str().ok_or(UNSUPPORTED)?)
}

pub(crate) fn raster_url(url: &str) -> Result<()> {
    let comma = url
        .bytes()
        .take(33)
        .position(|b| b == b',')
        .ok_or(UNSUPPORTED)?;
    let (header, data) = (&url[..comma], &url[comma + 1..]);
    let prefix = BASE64_STANDARD
        .decode(data.get(..16).ok_or(UNSUPPORTED)?)
        .map_err(|_| UNSUPPORTED)?;
    let valid = match header.to_ascii_lowercase().as_str() {
        "data:image/png;base64" => prefix.starts_with(b"\x89PNG\r\n\x1a\n"),
        "data:image/jpeg;base64" | "data:image/jpg;base64" => prefix.starts_with(b"\xff\xd8\xff"),
        "data:image/gif;base64" => prefix.starts_with(b"GIF89a") || prefix.starts_with(b"GIF87a"),
        "data:image/webp;base64" => prefix.starts_with(b"RIFF") && prefix.ends_with(b"WEBP"),
        "data:image/bmp;base64" => prefix.starts_with(b"BM"),
        "data:image/avif;base64" => prefix.ends_with(b"ftypavif") || prefix.ends_with(b"ftypavis"),
        _ => false,
    };
    if valid { Ok(()) } else { Err(UNSUPPORTED) }
}
fn clean<'a>(items: impl Iterator<Item = &'a Value>) -> Result<Vec<Value>> {
    let items = cm::clean_objects(items).ok_or(UNSUPPORTED)?;
    for e in &items {
        if e["type"] == "image" {
            raster(&e["src"])?
        }
        for b in e["body"].as_array().into_iter().flatten() {
            if b["type"] == "image" {
                raster(&b["src"])?
            }
        }
    }
    Ok(items)
}
fn display(body: &[Value]) -> String {
    let mut text = String::new();
    for (i, b) in body.iter().enumerate() {
        if i > 0 {
            text.push('\n')
        }
        if b["type"] == "paragraph"
            && matches!(b["listStyle"].as_str(), Some("task" | "task-choice"))
        {
            text.push_str(match b["taskState"].as_str() {
                Some("done") => "☑ ",
                Some("cancelled") if b["listStyle"] == "task-choice" => "☒ ",
                _ => "☐ ",
            })
        }
        match b["type"].as_str() {
            Some("image") => text.push_str(b["alt"].as_str().unwrap_or("")),
            Some("code") => text.push_str(b["text"].as_str().unwrap_or("")),
            _ => {
                for run in b["runs"].as_array().into_iter().flatten() {
                    text.push_str(run["text"].as_str().unwrap_or(""))
                }
            }
        }
    }
    text
}

fn read_path(src: &Value, e: &mut Value, budget: &mut usize) -> Result<()> {
    let raw = src["points"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or(INVALID)?;
    *budget = budget.checked_sub(raw.len()).ok_or(LARGE)?;
    let mut pts = raw.iter().map(pair).collect::<Result<Vec<_>>>()?;
    let pen = e["type"] == "pen";
    if pen {
        if src["customData"]["videronStroke"] != "uniform" {
            e["strokeProfile"] = "freehand".into();
            if src["simulatePressure"] != true
                && src["pressures"]
                    .as_array()
                    .is_some_and(|p| p.len() == pts.len())
            {
                e["pressures"] = src["pressures"].clone()
            }
        }
    } else if src["elbowed"] != true && pts.len() > 2 {
        let curve = &src["customData"]["videronCurve"];
        if src["roundness"].is_object() {
            e["smoothPoints"] = (1..pts.len() - 1).collect::<Vec<_>>().into();
        } else if curve["version"] == 1
            && let Some((knots, smooth)) = read_curve(curve, &pts)
        {
            pts = knots;
            e["smoothPoints"] = smooth.into();
        }
    }
    let mut min = pts[0];
    let mut max = min;
    for &q in &pts {
        min = min.min(q);
        max = max.max(q)
    }
    let size = (max - min).max(p(1., 1.));
    e["x"] = (number(&src["x"])? + f64::from(min.x)).into();
    e["y"] = (number(&src["y"])? + f64::from(min.y)).into();
    e["w"] = size.x.into();
    e["h"] = size.y.into();
    e["points"] = pts
        .into_iter()
        .map(|q| json!([(q.x - min.x) / size.x, (q.y - min.y) / size.y]))
        .collect();
    Ok(())
}

fn decode_scene(raw: &[u8]) -> Result<Value> {
    if raw.len() > MAX_BYTES {
        return Err(LARGE);
    }
    let source = obsidian::payload(raw)?;
    serde_json::from_slice(&source).map_err(|_| INVALID)
}

pub fn import(raw: &[u8]) -> Result<Value> {
    import_doc(&decode_scene(raw)?)
}

pub(crate) fn basic_shape(kind: &str) -> bool {
    matches!(
        kind,
        "rectangle" | "ellipse" | "diamond" | "line" | "arrow" | "text" | "freedraw"
    )
}

/// Only for a read-only cover. Never replace a stored attachment or the
/// editable source with this projection. The normal import remains strict.
pub fn preview(raw: &[u8]) -> Result<(Value, bool)> {
    let mut doc = decode_scene(raw)?;
    let mut items = doc.get_mut("elements").ok_or(INVALID)?.take();
    let elements = items.as_array_mut().ok_or(INVALID)?;
    let mut partial = false;
    elements.retain(|el| {
        if el["isDeleted"] == true {
            return false;
        }
        let visible = match el["type"].as_str() {
            Some("image") if el["customData"]["videronSheet"]["version"] == 1 => true,
            Some("image") => el["fileId"]
                .as_str()
                .and_then(|id| doc["files"][id]["dataURL"].as_str())
                .is_some_and(|url| raster_url(url).is_ok()),
            Some(kind) => basic_shape(kind),
            None => false,
        };
        partial |= !visible;
        visible
    });
    if elements.is_empty() {
        return Err(UNSUPPORTED);
    }
    doc["elements"] = items;
    Ok((import_doc(&doc)?, partial))
}

#[cfg(feature = "desktop")]
pub(crate) fn compressed_scene(source: &str, max_bytes: usize) -> Result<String> {
    lz_string::decode(source, max_bytes.min(MAX_BYTES))
}

/// Convert an already decoded scene, including bundled Obsidian images.
/// The caller has applied the same limits on scene and embedded image sizes.
pub(crate) fn import_doc(doc: &Value) -> Result<Value> {
    if doc["type"] != "excalidraw" || doc["version"] != 2 {
        return Err(INVALID);
    }
    let mut items = Vec::new();
    let mut ids = HashMap::new();
    let mut links = Vec::new();
    let mut labels = Vec::new();
    let mut image_budget = MAX_BYTES;
    let mut points_budget = 200_000;
    let mut version = 1;
    for src in doc["elements"].as_array().ok_or(INVALID)? {
        if src["isDeleted"] == true {
            continue;
        }
        let n = items.len();
        if n >= 8190 {
            return Err(LARGE);
        }
        let key = id(&src["id"])?;
        if ids.insert(key, n).is_some() {
            return Err(INVALID);
        }
        let meta = &src["customData"];
        let sheet = &meta["videronSheet"];
        let kind = match src["type"].as_str().ok_or(INVALID)? {
            "rectangle" | "image"
                if sheet["version"] == 1
                    && matches!(sheet["type"].as_str(), Some("table" | "chart")) =>
            {
                sheet["type"].as_str().ok_or(INVALID)?
            }
            "rectangle" => "rect",
            "freedraw" => "pen",
            k @ ("image" | "text" | "diamond" | "ellipse" | "line" | "arrow") => k,
            _ => return Err(UNSUPPORTED),
        };
        let mut e = json!({"id":key,"type":kind,"x":number(&src["x"])?,"y":number(&src["y"])?,
            "w":number(&src["width"])?.max(1.),"h":number(&src["height"])?.max(1.),"angle":src["angle"].as_f64().unwrap_or(0.).to_degrees(),
            "stroke":color(&src["strokeColor"],"#222222"),"fill":color(&src["backgroundColor"],"none"),"lineWidth":src["strokeWidth"].as_f64().unwrap_or(2.)});
        fields(&mut e, src, STYLE);
        match kind {
            "table" | "chart" => {
                version = 2;
                fields(&mut e, sheet, SHEET)
            }
            "rect" | "diamond" => e["rounded"] = src["roundness"].is_object().into(),
            "pen" | "arrow" | "line" => {
                read_path(src, &mut e, &mut points_budget)?;
                for k in BINDINGS {
                    if let Some(target) = src[k]["elementId"].as_str() {
                        links.push((n, k, target, pair(&src[k]["fixedPoint"]).ok()))
                    }
                }
            }
            "image" => {
                let file = id(&src["fileId"])?;
                let data = doc["files"][file]["dataURL"].as_str().ok_or(UNSUPPORTED)?;
                image_budget = image_budget.checked_sub(data.len()).ok_or(LARGE)?;
                e["src"] = data.into();
                fields(&mut e, meta, &["alt"]);
            }
            "text" => {
                let text = src["originalText"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .or_else(|| src["text"].as_str())
                    .ok_or(INVALID)?;
                e["text"] = text.into();
                fields(&mut e, src, FONT);
                let rich = &meta["videronRichText"];
                if rich["version"] == 1
                    && rich["body"]
                        .as_array()
                        .is_some_and(|body| display(body) == text)
                {
                    fields(&mut e, rich, RICH);
                } else {
                    // Native Excalidraw text bounds describe the glyph line.
                    // A Videron panel would cover the paper and clip the text.
                    e["frameBackground"] = "none".into();
                    e["frameBorder"] = "none".into();
                    e["fixedStroke"] = true.into();
                    if !text.is_empty()
                        && let Some(container) = src["containerId"].as_str()
                    {
                        labels.push((n, container, meta["videronLabelFontSize"].as_f64()));
                    }
                }
            }
            _ => {}
        }
        items.push(e)
    }
    let mut absorbed = HashSet::new();
    for (n, key, size) in labels {
        let Some(&j) = ids.get(key) else { continue };
        if !matches!(
            items[j]["type"].as_str(),
            Some("rect" | "diamond" | "ellipse")
        ) || items[j]["label"].is_string()
        {
            continue;
        }
        items[j]["label"] = items[n]["text"].clone();
        items[j]["fontSize"] = size
            .or_else(|| items[n]["fontSize"].as_f64())
            .unwrap_or(20.)
            .into();
        items[j]["fontFamily"] = items[n]["fontFamily"].clone();
        if items[j]["stroke"] != items[n]["stroke"] {
            items[j]["labelColor"] = items[n]["stroke"].clone()
        }
        absorbed.insert(n);
    }
    for (i, k, key, fixed) in links {
        if let Some(&j) = ids.get(key)
            && i != j
            && !absorbed.contains(&j)
        {
            let path = cm::points(&items[i]);
            let q = if k == "startBinding" {
                path.first()
            } else {
                path.last()
            }
            .ok_or(INVALID)?;
            items[i][k] = cm::import_binding(&items[j], fixed, *q)
        }
    }
    if items.len() - absorbed.len() > 4095 {
        return Err(LARGE);
    }
    let clean = clean(
        items
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (!absorbed.contains(&i)).then_some(e)),
    )?;
    let mut board = json!({"version":version,"background":color(&doc["appState"]["viewBackgroundColor"],"#ffffff")});
    board["elements"] = clean.into();
    Ok(board)
}

// Mixed sharp and rounded joins are a polyline outside Videron. Keep the
// editable knots only while the external samples still describe that curve.
fn sample(a: Pos, c: Option<(Pos, Pos)>, b: Pos, t: f32) -> Pos {
    let s = 1. - t;
    match c {
        None => a * s + b * t,
        Some((u, v)) => {
            a * (s * s * s) + u * (3. * s * s * t) + v * (3. * s * t * t) + b * (t * t * t)
        }
    }
}
fn read_curve(meta: &Value, pts: &[Pos]) -> Option<(Vec<Pos>, Vec<usize>)> {
    let indices = |k: &str| {
        meta[k]
            .as_array()?
            .iter()
            .map(|n| usize::try_from(n.as_u64()?).ok())
            .collect::<Option<Vec<_>>>()
    };
    let ids = indices("knotIndices")?;
    let smooth = indices("smoothPoints")?;
    if ids.len() < 3
        || ids[0] != 0
        || ids.last() != Some(&(pts.len() - 1))
        || ids.windows(2).any(|p| p[1] <= p[0])
        || smooth.is_empty()
        || smooth.iter().any(|&i| i == 0 || i >= ids.len() - 1)
    {
        return None;
    }
    let knots = ids.iter().map(|&i| pts[i]).collect::<Vec<_>>();
    for ((a, c, b), pair) in
        cm::connector_segments(&knots, smooth.iter().copied()).zip(ids.windows(2))
    {
        let n = pair[1] - pair[0];
        for i in 1..n {
            if (sample(a, c, b, i as f32 / n as f32) - pts[pair[0] + i]).norm2() > 0.02 * 0.02 {
                return None;
            }
        }
    }
    Some((knots, smooth))
}

fn write_path(e: &Value, s: &mut Value, budget: &mut usize) -> Result<()> {
    let size = p(number(&e["w"])? as f32, number(&e["h"])? as f32);
    let mut pts = e["points"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .map(|v| {
            let p0 = pair(v)?;
            Ok(p(p0.x * size.x, p0.y * size.y))
        })
        .collect::<Result<Vec<_>>>()?;
    let first = *pts.first().ok_or(INVALID)?;
    let pen = e["type"] == "pen";
    if !pen && let Some(smooth) = e["smoothPoints"].as_array().filter(|s| !s.is_empty()) {
        if smooth.len() == pts.len().saturating_sub(2) {
            s["roundness"] = json!({"type":2});
        } else {
            let mut ids = vec![0];
            let mut sampled = vec![first];
            for (a, c, b) in cm::connector_segments(
                &pts,
                smooth.iter().filter_map(|n| n.as_u64().map(|i| i as usize)),
            ) {
                if let Some((u, v)) = c {
                    let bend = (a - u * 2. + v)
                        .norm2()
                        .max((u - v * 2. + b).norm2())
                        .sqrt();
                    let n = (1.5 * bend).sqrt().ceil().min(128.) as usize;
                    for i in 1..n {
                        sampled.push(sample(a, c, b, i as f32 / n as f32))
                    }
                }
                sampled.push(b);
                ids.push(sampled.len() - 1);
                if sampled.len() > *budget {
                    return Err(LARGE);
                }
            }
            pts = sampled;
            s["customData"] =
                json!({"videronCurve":{"version":1,"knotIndices":ids,"smoothPoints":smooth}});
        }
    }
    *budget = budget.checked_sub(pts.len()).ok_or(LARGE)?;
    s["x"] = (number(&e["x"])? + f64::from(first.x)).into();
    s["y"] = (number(&e["y"])? + f64::from(first.y)).into();
    s["points"] = pts
        .iter()
        .map(|v| json!([v.x - first.x, v.y - first.y]))
        .collect();
    if pen {
        let pressures = e["pressures"].as_array().filter(|a| a.len() == pts.len());
        s["simulatePressure"] = pressures.is_none().into();
        s["pressures"] = pressures.cloned().unwrap_or_default().into();
        s["lastCommittedPoint"] = s["points"][pts.len() - 1].clone();
        if e["strokeProfile"] != "freehand" {
            s["customData"] = json!({"videronStroke":"uniform"})
        }
    } else {
        s["elbowed"] = false.into();
        s["startArrowhead"] = Value::Null;
        s["endArrowhead"] = if e["type"] == "arrow" {
            "arrow".into()
        } else {
            Value::Null
        };
        s["lastCommittedPoint"] = Value::Null;
        for key in BINDINGS {
            let b = &e[key];
            s[key] = if b.is_object() {
                json!({"elementId":id(&b["id"])?,"fixedPoint":[b["u"],b["v"]],"focus":0,"gap":0,"mode":"orbit"})
            } else {
                Value::Null
            };
        }
    }
    Ok(())
}

fn write_text(e: &Value, s: &mut Value, label: bool) {
    let text = if label {
        e["label"].clone()
    } else if let Some(body) = e["body"].as_array() {
        let mut rich = json!({"version":1});
        fields(&mut rich, e, RICH);
        s["customData"]["videronRichText"] = rich;
        display(body).into()
    } else {
        e["text"].as_str().unwrap_or("").into()
    };
    s["text"] = text.clone();
    s["originalText"] = text;
    s["fontSize"] = 20.into();
    s["fontFamily"] = 2.into();
    s["textAlign"] = "left".into();
    s["lineHeight"] = 1.25.into();
    s["autoResize"] = false.into();
    s["verticalAlign"] = "top".into();
    s["containerId"] = Value::Null;
    fields(s, e, FONT);
    s["baseline"] = s["fontSize"].clone();
    if label {
        s["textAlign"] = "center".into();
        s["verticalAlign"] = "middle".into();
        s["containerId"] = e["id"].clone();
        s["backgroundColor"] = "transparent".into();
        s["roundness"] = Value::Null;
        if e["labelColor"].is_string() {
            s["strokeColor"] = e["labelColor"].clone()
        }
    }
}

/// A local folder reference can occur as a standalone text object or in a run.
/// A missing label (or the full path as the label) becomes just the basename.
fn redact_folder(obj: &mut Value) {
    if let Some(path) = obj.as_object_mut().and_then(|o| o.remove("folderPath"))
        && let Some(path) = path.as_str()
        && obj["text"]
            .as_str()
            .is_none_or(|s| s.is_empty() || s == path)
    {
        obj["text"] = path
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .into()
    }
}

pub fn export(board: &Value) -> Result<Vec<u8>> {
    if board
        .get("version")
        .is_some_and(|v| !matches!(v.as_u64(), Some(1 | 2)))
        || crate::legacy_note::private(board)
    {
        return Err(UNSUPPORTED);
    }
    let original = board["elements"].as_array().ok_or(INVALID)?;
    if original.len() > 4095 {
        return Err(LARGE);
    }
    // Keep link labels but exclude local paths when sharing a rich text area.
    let mut safe: Vec<_> = original.iter().map(Cow::Borrowed).collect();
    for item in &mut safe {
        if item["type"] != "text" {
            continue;
        }
        let has_path = item.get("folderPath").is_some()
            || item["body"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|b| b["runs"].as_array().into_iter().flatten())
                .any(|r| r.get("folderPath").is_some());
        if !has_path {
            continue;
        }
        let e = item.to_mut();
        redact_folder(e);
        if let Some(blocks) = e.get_mut("body").and_then(Value::as_array_mut) {
            for b in blocks {
                if let Some(runs) = b.get_mut("runs").and_then(Value::as_array_mut) {
                    for r in runs {
                        redact_folder(r);
                    }
                }
            }
        }
    }
    let items = clean(safe.iter().map(|e| e.as_ref()))?;
    drop(safe);
    let mut ids = items
        .iter()
        .map(|e| Ok(id(&e["id"])?.to_owned()))
        .collect::<Result<HashSet<_>>>()?;
    let mut files = json!({});
    let mut file_ids = HashMap::new();
    let mut links: HashMap<&str, Vec<Value>> = HashMap::new();
    let mut elements = Vec::new();
    let mut budget = 200_000;
    let mut bytes = MAX_BYTES;
    let now = std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_millis() as u64;
    let paper = color(&board["background"], "#fafafa");
    for e in &items {
        let kind = match e["type"].as_str().ok_or(INVALID)? {
            "rect" | "table" | "chart" => "rectangle",
            "pen" => "freedraw",
            k => k,
        };
        let stroke = if e["stroke"] == "#d4d4d4"
            && e["fixedStroke"] != true
            && board["background"].is_null()
        {
            "#232323".into()
        } else {
            color(&e["stroke"], "#222222")
        };
        let mut s = json!({"id":e["id"],"type":kind,"x":number(&e["x"])?,"y":number(&e["y"])?,
            "width":number(&e["w"])?,"height":number(&e["h"])?,"angle":e["angle"].as_f64().unwrap_or(0.).to_radians(),
            "strokeColor":stroke,"backgroundColor":color(&e["fill"],"transparent"),"fillStyle":"solid",
            "strokeWidth":e["lineWidth"].as_f64().unwrap_or(2.),"strokeStyle":"solid","roughness":0,"opacity":100,
            "roundness":null,"seed":1,"version":1,"versionNonce":1,"isDeleted":false,"groupIds":[]});
        fields(&mut s, e, STYLE);
        if e["groupIds"].is_null() && e["groupId"].is_string() {
            s["groupIds"] = json!([e["groupId"]])
        }
        s["locked"] = (e["locked"] == true).into();
        s["created"] = now.into();
        s["updated"] = now.into();
        for key in ["index", "frameId", "link"] {
            s[key] = Value::Null
        }
        if e["rounded"] == true {
            s["roundness"] = if kind == "diamond" {
                json!({"type":2})
            } else {
                json!({"type":3,"value":12})
            }
        }
        let mut label = None;
        match kind {
            "arrow" | "line" | "freedraw" => {
                write_path(e, &mut s, &mut budget)?;
                for key in BINDINGS {
                    if let Some(target) = e[key]["id"].as_str() {
                        let linked = links.entry(target).or_default();
                        if linked.last().is_none_or(|v| v["id"] != e["id"]) {
                            linked.push(json!({"id":e["id"],"type":"arrow"}));
                        }
                    }
                }
            }
            "text" => write_text(e, &mut s, false),
            "image" => {
                let src = e["src"].as_str().ok_or(UNSUPPORTED)?;
                // Bound the expanded document, not only its shared file table.
                bytes = bytes.checked_sub(src.len()).ok_or(LARGE)?;
                let file = match file_ids.entry(src) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let mut random = [0; 20];
                        getrandom::fill(&mut random)
                            .map_err(|_| "Не удалось создать идентификатор изображения")?;
                        entry.insert(
                            random
                                .iter()
                                .map(|n| format!("{n:02x}"))
                                .collect::<String>(),
                        )
                    }
                };
                if files.get(file.as_str()).is_none() {
                    files[file.as_str()] = json!({"id":file,"mimeType":src[5..].split(';').next(),"dataURL":src,"created":now});
                }
                s["fileId"] = file.clone().into();
                s["customData"] = json!({"alt":e["alt"].as_str().unwrap_or("")});
                s["scale"] = json!([1, 1]);
                s["status"] = "saved".into();
                s["crop"] = Value::Null;
            }
            _ if matches!(e["type"].as_str(), Some("table" | "chart")) => {
                let mut sheet = json!({"version":1,"type":e["type"]});
                fields(&mut sheet, e, SHEET);
                s["customData"]["videronSheet"] = sheet;
            }
            _ if e["label"].as_str().is_some_and(|s| !s.is_empty()) => {
                let key = id(&e["id"])?;
                let mut name = format!("{key}-label");
                while !ids.insert(name.clone()) {
                    name.push('-')
                }
                if name.len() > 256 {
                    return Err(INVALID);
                }
                links
                    .entry(key)
                    .or_default()
                    .push(json!({"id":name,"type":"text"}));
                let mut l = s.clone();
                l["id"] = name.into();
                l["type"] = "text".into();
                write_text(e, &mut l, true);
                label = Some(l)
            }
            _ => {}
        }
        elements.push(s);
        elements.extend(label);
    }
    for e in &mut elements {
        e["boundElements"] = links.remove(id(&e["id"])?).unwrap_or_default().into()
    }
    let mut doc = json!({"type":"excalidraw","version":2,"source":"Videron","appState":{"viewBackgroundColor":paper}});
    doc["elements"] = elements.into();
    doc["files"] = files;
    let raw = serde_json::to_vec(&doc).map_err(|_| INVALID)?;
    if raw.len() > MAX_BYTES {
        return Err(LARGE);
    }
    Ok(raw)
}
