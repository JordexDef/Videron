use super::{Context, Document, Result, Value, items, private, text, visible};
use crate::{canvas_model, legacy_table};
use serde_json::json;
use std::{
    collections::HashSet,
    fmt::{self, Write},
};

const LARGE: &str = "Слишком много данных на холсте заметки";
const LEGEND: &str = "Objects are ordered back to front. x/y are the top-left of the unrotated box, w/h its size, angle clockwise in degrees. Path points and binding u/v are fractions of the box.";

fn id(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 256
            && !s.contains(['/', '\\'])
            && !s.chars().any(char::is_control)
    })
}

fn color(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|c| c.is_ascii_hexdigit())
    })
}

fn coord(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.abs() <= 16_777_216.)
}

fn number(n: f64) -> Value {
    if n.fract() == 0. && n.abs() <= 9_007_199_254_740_991. {
        (n as i64).into()
    } else {
        n.into()
    }
}

fn board(block: &Value) -> &Value {
    block.get("board").filter(|v| !v.is_null()).unwrap_or(block)
}

fn elements(block: &Value) -> &[Value] {
    let b = board(block);
    if !visible(block) || !visible(b) {
        &[]
    } else if block["type"] == "table" {
        std::slice::from_ref(block)
    } else {
        items(&b["elements"])
    }
}

// On an element "locked" prevents moving a shape. It doesn't hide it.
fn public(e: &Value) -> bool {
    !private(e) && e["isDeleted"] != true && e.get("folderPath").is_none()
}

// Normalize only the visible sheets *before* evaluating any reference. Hidden
// objects must not become readable through a formula in a different drawing.
pub(super) fn sheets(blocks: &[Value], ctx: &Context<'_>) -> Result<Vec<Value>> {
    let mut boards = Vec::new();
    let mut bytes = 0usize;
    let mut remaining = 120_000usize;
    for block in blocks {
        ctx.check()?;
        if !matches!(text(&block["type"]), "drawing" | "canvas" | "table") {
            continue;
        }
        let mut tables = Vec::new();
        let mut names = HashSet::new();
        for raw in elements(block) {
            ctx.check()?;
            if raw["type"] != "table" || !public(raw) {
                continue;
            }
            let rows = raw["rows"].as_f64().unwrap_or(5.).clamp(1., 500.) as usize;
            let cols = raw["cols"].as_f64().unwrap_or(4.).clamp(1., 52.) as usize;
            remaining = remaining.checked_sub(rows * cols).ok_or(LARGE)?;
            let name: String = canvas_model::table_name(raw).chars().take(80).collect();
            let mut sheet = json!({
                "type":"table", "name":canvas_model::unique_table_name(&mut names, &name),
                "rows":rows, "cols":cols, "showName":raw["showName"] != false,
                "showRowNumbers":raw["showRowNumbers"] != false,
                "showColumnLetters":raw["showColumnLetters"] != false,
                "cells":{}
            });
            for (key, limit) in [("headerRows", rows), ("headerCols", cols)] {
                let mut seen = HashSet::new();
                sheet[key] = items(&raw[key])
                    .iter()
                    .filter_map(Value::as_u64)
                    .filter(|&n| n < limit as u64 && seen.insert(n))
                    .collect::<Vec<_>>()
                    .into();
            }
            if let Some(cells) = raw["cells"].as_object().filter(|_| visible(&raw["cells"])) {
                for (address, value) in cells {
                    ctx.check()?;
                    let Some((r, c)) =
                        legacy_table::coordinates(address).filter(|&(r, c)| r < rows && c < cols)
                    else {
                        continue;
                    };
                    let source = match value {
                        Value::String(s) if !s.is_empty() => s.as_str(),
                        Value::Number(n) => n.as_str(),
                        _ => continue,
                    };
                    bytes = bytes.saturating_add(source.len());
                    ctx.limit(bytes)?;
                    sheet["cells"][format!("{}{}", legacy_table::column(c), r + 1)] = source.into();
                }
            }
            tables.push(sheet);
        }
        if !tables.is_empty() {
            boards.push(tables);
        }
    }
    let slices: Vec<_> = boards.iter().map(Vec::as_slice).collect();
    let results = legacy_table::parse_boards(&slices);
    let mut sheets = Vec::new();
    for (mut sheet, table) in boards
        .into_iter()
        .flatten()
        .zip(results.into_iter().flatten())
    {
        ctx.check()?;
        let table = table.ok_or(LARGE)?;
        for (addr, source) in sheet["cells"].as_object_mut().unwrap() {
            if text(source).starts_with('=') {
                let (r, c) = legacy_table::coordinates(addr).unwrap();
                let cell = table.cell(r, c);
                let value = cell
                    .number
                    .map_or_else(|| Value::from(cell.text.as_str()), number);
                *source = json!({"formula": source, "value": value});
            }
        }
        sheet["headerRows"] = table.header_rows.into();
        sheet["headerCols"] = table.header_cols.into();
        sheets.push(sheet);
    }
    Ok(sheets)
}

fn path(raw: &Value, out: &mut Value, legacy: bool, ctx: &Context<'_>) -> Result<bool> {
    let input = items(&raw["points"]);
    if input.len() > 200_000 {
        return Err(LARGE);
    }
    let pen = out["type"] == "pen";
    let requested: HashSet<_> = items(&raw["smoothPoints"])
        .iter()
        .filter_map(Value::as_u64)
        .filter(|&i| i < input.len() as u64)
        .collect();
    let mut smooth = Vec::new();
    let mut points = Vec::new();
    for (i, p) in input.iter().enumerate() {
        ctx.check()?;
        if let [a, b] = items(p)
            && let (Some(x), Some(y)) = (coord(a), coord(b))
        {
            if !pen && !points.is_empty() && requested.contains(&(i as u64)) {
                smooth.push(points.len());
            }
            points.push([x, y]);
        }
    }
    if legacy {
        if points.is_empty() {
            return Ok(false);
        }
        if !pen {
            points = vec![points[0], points[points.len() - 1]];
        }
        for (i, key, size) in [(0, "x", "w"), (1, "y", "h")] {
            let min = points.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min);
            let max = points
                .iter()
                .map(|p| p[i])
                .fold(f64::NEG_INFINITY, f64::max);
            let extent = (max - min).max(1.);
            out[key] = number(min);
            out[size] = number(extent);
            for p in &mut points {
                p[i] = (p[i] - min) / extent;
            }
        }
    } else if points.is_empty() {
        points = vec![[0., 0.], [1., 1.]];
    } else if !pen && points.len() == 1 {
        points.push(points[0]);
    }
    if pen && raw["strokeProfile"] == "freehand" {
        out["strokeProfile"] = "freehand".into();
        let samples = items(&raw["pressures"]);
        if samples.len() == points.len()
            && let Some(values) = samples
                .iter()
                .map(|s| s.as_f64().map(|n| number(n.clamp(0., 1.))))
                .collect::<Option<Vec<_>>>()
        {
            out["pressures"] = Value::Array(values);
        }
    }
    if !pen && !legacy {
        smooth.retain(|i| i + 1 < points.len());
        if !smooth.is_empty() {
            out["smoothPoints"] = smooth.into();
        }
        for key in ["startBinding", "endBinding"] {
            let b = &raw[key];
            if visible(b)
                && let (Some(id), Some(u), Some(v)) = (id(&b["id"]), coord(&b["u"]), coord(&b["v"]))
            {
                out[key] = json!({"id":id, "u":number(u), "v":number(v)});
                if let Some(site @ 0..=7) = b["site"].as_u64() {
                    out[key]["site"] = site.into();
                }
            }
        }
    }
    if matches!(text(&out["type"]), "pen" | "line" | "arrow") {
        out["points"] = points
            .into_iter()
            .map(|[x, y]| Value::Array(vec![number(x), number(y)]))
            .collect();
    }
    Ok(true)
}

fn style(raw: &Value, out: &mut Value, legacy: bool) {
    out["stroke"] = color(&raw[if legacy { "color" } else { "stroke" }])
        .unwrap_or("#d4d4d4")
        .into();
    out["fill"] = color(&raw["fill"]).unwrap_or("none").into();
    out["lineWidth"] = number(
        coord(&raw[if legacy { "width" } else { "lineWidth" }])
            .unwrap_or(2.)
            .clamp(0.4, 40.),
    );
    if matches!(text(&out["type"]), "table" | "image" | "text" | "chart") {
        return;
    }
    out["roughness"] = number(coord(&raw["roughness"]).unwrap_or(0.).clamp(0., 3.));
    out["strokeStyle"] = match text(&raw["strokeStyle"]) {
        s @ ("dashed" | "dotted") => s,
        _ => "solid",
    }
    .into();
    out["fillStyle"] = match text(&raw["fillStyle"]) {
        s @ ("hachure" | "cross-hatch") => s,
        _ => "solid",
    }
    .into();
}

// JSON escapes can expand a single cell or label sixfold. Enforce the budget
// while writing, before allocating the entire escaped object.
struct JsonLine<'a, 'b> {
    ctx: &'a Context<'b>,
    before: usize,
    lines: &'a mut String,
}

impl Write for JsonLine<'_, '_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        self.ctx
            .limit(self.before + self.lines.len() + value.len())
            .map_err(|_| fmt::Error)?;
        self.lines.push_str(value);
        Ok(())
    }
}

impl Document<'_, '_> {
    pub(super) fn scene(
        &mut self,
        block: &Value,
        sheets: &mut impl Iterator<Item = Value>,
    ) -> Result<()> {
        let b = board(block);
        if !visible(b) {
            return Ok(());
        }
        let legacy = block["type"] != "table" && !b["elements"].is_array();
        let entries = if legacy {
            items(&b["strokes"])
        } else {
            elements(block)
        };
        if entries.len() > 120_000 {
            return Err(LARGE);
        }
        let background = color(&b["background"]);
        let mut ids = HashSet::new();
        let mut objects = Vec::new();
        let mut lines = String::from("{\n");
        if let Some(color) = background {
            writeln!(lines, "\"background\":\"{color}\",").unwrap();
        }
        lines.push_str("\"objects\":[\n");
        for (i, raw) in entries.iter().enumerate() {
            self.ctx.check()?;
            if !public(raw) {
                continue;
            }
            let kind = if legacy {
                match text(&raw["tool"]) {
                    t @ ("line" | "arrow" | "rect" | "ellipse" | "diamond") => t,
                    _ => "pen",
                }
            } else {
                match text(&raw["type"]) {
                    t @ ("line" | "arrow" | "rect" | "ellipse" | "diamond" | "pen" | "text"
                    | "image" | "chart" | "table") => t,
                    _ => continue,
                }
            };
            let mut out = if kind == "table" {
                sheets.next().ok_or(LARGE)?
            } else {
                json!({"type":kind})
            };
            let mut name = id(&raw["id"]).unwrap_or_default().to_owned();
            if name.is_empty() || !ids.insert(name.clone()) {
                name = format!("object-{}", i + 1);
                while !ids.insert(name.clone()) {
                    name.push('-');
                }
            }
            out["id"] = name.into();
            for (key, default) in [("x", 0.), ("y", 0.), ("angle", 0.), ("w", 100.), ("h", 64.)] {
                let n = coord(&raw[key]).unwrap_or(default);
                out[key] = number(if default > 0. { n.max(1.) } else { n });
            }
            if raw["locked"] == true {
                out["locked"] = true.into();
            }
            let path_ids = raw["groupIds"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(&raw["groupId"]));
            let mut seen = HashSet::new();
            let groups: Vec<_> = path_ids
                .iter()
                .filter_map(id)
                .filter(|s| seen.insert(*s))
                .collect();
            if !groups.is_empty() {
                out["groupIds"] = groups.into();
            }
            style(raw, &mut out, legacy);
            if (legacy || matches!(kind, "line" | "arrow" | "pen"))
                && !path(raw, &mut out, legacy, self.ctx)?
            {
                continue;
            }
            match kind {
                "line" | "arrow" | "pen" | "table" => (),
                "rect" | "ellipse" | "diamond" => {
                    if kind != "ellipse" {
                        out["rounded"] = (raw["rounded"] == true).into();
                    }
                    if let Some(label) = raw["label"].as_str().filter(|s| !s.is_empty()) {
                        self.ctx.limit(label.len())?;
                        out["label"] = label.into();
                        if let Some(n) = coord(&raw["fontSize"]) {
                            out["fontSize"] = number(n.clamp(8., 180.));
                        }
                        if let Some(c) = color(&raw["labelColor"]) {
                            out["labelColor"] = c.into();
                        }
                    }
                }
                "text" => {
                    // A frame's cached text can outlive a protected or erased body.
                    if let Some(body) = raw.get("body") {
                        let mut frame = Document {
                            ctx: self.ctx,
                            out: String::new(),
                        };
                        frame.blocks(items(body), true)?;
                        out["text"] = frame.out.into();
                    } else {
                        self.ctx.limit(text(&raw["text"]).len())?;
                        out["text"] = text(&raw["text"]).into();
                    }
                    out["fontSize"] =
                        number(coord(&raw["fontSize"]).unwrap_or(22.).clamp(8., 180.));
                    out["textAlign"] = match text(&raw["textAlign"]) {
                        s @ ("center" | "right") => s,
                        _ => "left",
                    }
                    .into();
                    for key in ["frameBorder", "frameBackground"] {
                        if let Some(c) =
                            color(&raw[key]).or_else(|| (raw[key] == "none").then_some("none"))
                        {
                            out[key] = c.into();
                        }
                    }
                }
                "image" => out["image"] = self.ctx.image(raw)?.into(),
                "chart" => {
                    out["tableId"] = id(&raw["tableId"]).unwrap_or_default().into();
                    let range = text(&raw["range"]);
                    let (a, b) = range.split_once(':').unwrap_or((range, range));
                    out["range"] = if range == "#REF!"
                        || (legacy_table::coordinates(a).is_some()
                            && legacy_table::coordinates(b).is_some())
                    {
                        range.to_ascii_uppercase().into()
                    } else {
                        "A1".into()
                    };
                    out["chartType"] = if raw["chartType"] == "bar" {
                        "bar"
                    } else {
                        "line"
                    }
                    .into();
                }
                _ => continue,
            }
            if !objects.is_empty() {
                lines.push_str(",\n");
            }
            let mut line = JsonLine {
                ctx: self.ctx,
                before: self.out.len(),
                lines: &mut lines,
            };
            if write!(line, "{out}").is_err() {
                self.ctx.check()?;
                return Err(LARGE);
            }
            objects.push(out);
        }
        lines.push_str("\n]}");
        let tables = objects.iter().filter(|o| o["type"] == "table").count();
        if objects.is_empty() {
            self.push("Empty drawing")?;
        } else if tables == objects.len() {
            self.push("Table")?;
        } else {
            let label = self.ctx.drawing(objects, background)?;
            self.push(&label)?;
        }
        self.push("\n\n")?;
        self.push(LEGEND)?;
        if tables > 0 {
            self.push(" Table header indices start at zero. Missing cell addresses are empty.")?;
        }
        self.push("\n\n")?;
        self.fenced(&lines, "json")
    }
}
