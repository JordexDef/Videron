//! Canvas edits operate on the original JSON. The caller owns undo and can
//! perform a whole gesture against the same snapshot before committing once.
//! Selection indices refer to the current paint order. Commands that change it
//! return the indices to keep selected.
use crate::{Pos, p};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

mod clipboard;
pub(crate) use clipboard::clean as clean_objects;
pub use clipboard::{
    COPY_PREFIX, ClipboardSelection, SheetCut, copy, copy_selection, paste, paste_clipboard,
    paste_selection,
};
pub(crate) use paths::import_binding;
mod commands;
mod inline;
mod paths;
mod references;
pub use commands::{Command, command, group_members};
pub use inline::{
    can_edit_inline, direct_sheet_block, inline_board, remove_direct_item, with_inline_board,
};
pub use paths::{
    can_bind, connector_segments, corner_style, midpoints, move_point, points, remove_point,
    rounded_outline, set_corner_style, snap_ends,
};
pub(crate) use references::unique as unique_table_name;
pub use references::{
    Reference as FormulaReference, formula_refs, refs as formula_tokens, rename_table, table_name,
};

fn elements(board: &Value) -> &[Value] {
    board["elements"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
fn elements_mut(board: &mut Value) -> Option<&mut Vec<Value>> {
    board.get_mut("elements")?.as_array_mut()
}
fn uid() -> String {
    // IDs are local to the board. The fallback keeps editing available even
    // when the OS random source is temporarily unavailable.
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        use std::{
            sync::atomic::{AtomicU64, Ordering},
            time::SystemTime,
        };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        return format!("{stamp:x}-{:x}", NEXT.fetch_add(1, Ordering::Relaxed));
    }
    format!("{:032x}", u128::from_be_bytes(bytes))
}

fn num(v: &Value, default: f32) -> f32 {
    v.as_f64()
        .map(|n| n as f32)
        .filter(|n| n.abs() <= 16_777_216.)
        .unwrap_or(default)
}
fn valid(a: Pos) -> bool {
    a.x.is_finite() && a.y.is_finite()
}
fn turn(a: Pos, angle: f32) -> Pos {
    // Keep axis-aligned edges exact, including on very wide sheets.
    match angle {
        0. => return a,
        90. | -270. => return p(-a.y, a.x),
        -90. | 270. => return p(a.y, -a.x),
        180. | -180. => return a * -1.,
        _ => {}
    }
    let (s, c) = angle.to_radians().sin_cos();
    p(c * a.x - s * a.y, s * a.x + c * a.y)
}
fn mul(a: Pos, b: Pos) -> Pos {
    p(a.x * b.x, a.y * b.y)
}
const UV: [Pos; 4] = [p(0., 0.), p(1., 0.), p(1., 1.), p(0., 1.)];
const HALF: Pos = p(0.5, 0.5);

#[derive(Clone, Copy)]
struct Frame {
    center: Pos,
    size: Pos,
    angle: f32,
}
/// Match the cell sizes used by legacy_content and document_paint. A
/// north-west resize must never displace the opposite visible corner.
fn table_min(e: &Value) -> Pos {
    let w = e["cols"].as_f64().unwrap_or(4.).clamp(1., 52.).trunc() as f32 * 72.
        + if e["showRowNumbers"] == false {
            0.
        } else {
            30.
        };
    let h = e["rows"].as_f64().unwrap_or(5.).clamp(1., 500.).trunc() as f32 * 26.
        + if e["showName"] == false { 0. } else { 33. }
        + if e["showColumnLetters"] == false {
            0.
        } else {
            24.
        };
    p(w, h)
}

pub const TABLE_MAX: Pos = p(65536., 65536.);

/// Visible unrotated dimensions, including legacy sheets without explicit sizes.
pub fn object_size(e: &Value) -> Pos {
    if e["type"] == "table" {
        return p(
            e["w"].as_f64().unwrap_or(450.) as f32,
            e["h"].as_f64().unwrap_or(205.) as f32,
        )
        .max(table_min(e))
        .min(TABLE_MAX);
    }
    p(num(&e["w"], 100.), num(&e["h"], 64.)).max(p(1., 1.))
}

impl Frame {
    fn of(e: &Value) -> Self {
        let size = object_size(e);
        let center = p(num(&e["x"], 0.), num(&e["y"], 0.)) + size * 0.5;
        Self {
            center,
            size,
            angle: num(&e["angle"], 0.) % 360.,
        }
    }
    fn at(self, uv: Pos) -> Pos {
        self.center + turn(mul(uv - HALF, self.size), self.angle)
    }
    fn offset(self, pos: Pos) -> Pos {
        turn(pos - self.center, -self.angle)
    }
    fn relative(self, pos: Pos) -> Pos {
        let q = self.offset(pos);
        p(q.x / self.size.x, q.y / self.size.y) + HALF
    }
    fn write(self, e: &mut Value) {
        let origin = self.center - self.size * 0.5;
        e["x"] = origin.x.into();
        e["y"] = origin.y.into();
        e["w"] = self.size.x.into();
        e["h"] = self.size.y.into();
        e["angle"] = self.angle.into();
    }
}

/// Canvas coordinates to unscaled model units from the object's top left.
pub fn local_point(e: &Value, world: Pos) -> Pos {
    let f = Frame::of(e);
    f.offset(world) + f.size * 0.5
}

/// Inverse of local_point, also valid outside the element (handles, drag).
pub fn world_point(e: &Value, local: Pos) -> Pos {
    let f = Frame::of(e);
    f.center + turn(local - f.size * 0.5, f.angle)
}

/// The JSON stores the *unrotated* origin. When rows or headers change,
/// preserve the visible corner captured before changing the sheet structure.
pub fn set_size_at(e: &mut Value, size: Pos, origin: Pos) {
    if !e.is_object() || !valid(size) || !valid(origin) {
        return;
    }
    let size = if e["type"] == "table" {
        size.max(table_min(e)).min(TABLE_MAX)
    } else {
        size.max(p(1., 1.))
    };
    let angle = num(&e["angle"], 0.) % 360.;
    let half = size * 0.5;
    let xy = origin + (turn(half, angle) - half);
    if xy.x != num(&e["x"], 0.) {
        e["x"] = xy.x.into();
    }
    if xy.y != num(&e["y"], 0.) {
        e["y"] = xy.y.into();
    }
    e["w"] = size.x.into();
    e["h"] = size.y.into();
}

pub fn resize_from_origin(e: &mut Value, size: Pos) {
    let origin = world_point(e, Pos::default());
    set_size_at(e, size, origin);
}

pub fn corners(e: &Value) -> [Pos; 4] {
    let frame = Frame::of(e);
    UV.map(|q| frame.at(q))
}

fn extent(mut pts: impl Iterator<Item = Pos>) -> Option<(Pos, Pos)> {
    let first = pts.next()?;
    Some(pts.fold((first, first), |(a, b), pt| (a.min(pt), b.max(pt))))
}

pub fn bounds(board: &Value, sel: &[usize]) -> Option<(Pos, Pos)> {
    let items = elements(board);
    extent(sel.iter().filter_map(|&i| items.get(i)).flat_map(corners))
}
pub fn locked(board: &Value, sel: &[usize]) -> bool {
    let items = elements(board);
    sel.iter().any(|&i| {
        items
            .get(i)
            .is_none_or(|e| !e.is_object() || e["locked"] == true)
    })
}

pub fn can_rotate(board: &Value, sel: &[usize]) -> bool {
    !sel.is_empty() && !locked(board, sel)
}

pub fn new_element(kind: &str, samples: &[Pos]) -> Value {
    if samples.iter().any(|&q| !valid(q)) {
        return Value::Null;
    }
    let start = samples.first().copied().unwrap_or_default();
    let end = samples.last().copied().unwrap_or(start);
    let id = uid();
    let mut e =
        json!({"id":id,"type":kind,"angle":0,"stroke":"#d4d4d4","fill":"none","lineWidth":2});
    let drag = end - start;
    let tap = drag.norm2() < 9.;
    let mut size = p(drag.x.abs(), drag.y.abs()).max(p(1., 1.));
    if kind == "text" {
        e["body"] = json!([{"type":"paragraph","runs":[]}]);
        e["text"] = "".into();
        e["fontSize"] = 16.into();
        e["fontFamily"] = 2.into();
        e["textAlign"] = "left".into();
        e["lineHeight"] = 1.3.into();
        e["autoResize"] = false.into();
        size = if tap {
            p(360., 160.)
        } else {
            size.max(p(150., 72.))
        };
    } else if matches!(
        kind,
        "rect" | "ellipse" | "diamond" | "line" | "arrow" | "pen"
    ) {
        let seed = id
            .bytes()
            .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
        e["seed"] = ((seed & 0x7fff_ffff).max(1)).into();
        e["roughness"] = u8::from(kind != "pen").into();
        e["fillStyle"] = "hachure".into();
        e["strokeStyle"] = "solid".into();
        if matches!(kind, "rect" | "diamond") {
            e["rounded"] = true.into();
        }
        if matches!(kind, "pen" | "arrow" | "line") {
            if kind == "pen" {
                e["strokeProfile"] = "freehand".into();
            }
            if kind != "pen" && tap && samples.len() <= 2 {
                paths::set_points(&mut e, &[start + p(0., 45.), start + p(100., 0.)]);
            } else if samples.is_empty() {
                paths::set_points(&mut e, &[start]);
            } else {
                paths::set_points(&mut e, samples);
            }
            return e;
        }
        if tap {
            size = p(100., 68.);
        }
    }
    let origin = start
        - p(
            if !tap && drag.x < 0. { size.x } else { 0. },
            if !tap && drag.y < 0. { size.y } else { 0. },
        );
    Frame {
        center: origin + size * 0.5,
        size,
        angle: 0.,
    }
    .write(&mut e);
    e
}
pub fn append(board: &mut Value, mut element: Value) -> Option<usize> {
    if !element["type"].is_string() || !board.is_object() {
        return None;
    }
    if board.get("elements").is_none() {
        if board.get("strokes").is_some() {
            return None;
        }
        board["elements"] = json!([]);
    }
    let sheet = matches!(element["type"].as_str(), Some("table" | "chart"));
    let items = elements_mut(board)?;
    if items.len() >= 4095 {
        return None;
    }
    if element["id"].as_str().is_none_or(str::is_empty)
        || items.iter().any(|item| item["id"] == element["id"])
    {
        element["id"] = uid().into();
    }
    if element["type"] == "table" {
        let mut used = items
            .iter()
            .filter(|e| e["type"] == "table")
            .map(|e| references::table_name(e).to_lowercase())
            .collect();
        element["name"] = references::unique(&mut used, references::table_name(&element)).into();
    }
    let index = items.len();
    items.push(element);
    if board.get("version").is_none() || sheet && board["version"] == 1 {
        board["version"] = if sheet { 2 } else { 1 }.into();
    }
    Some(index)
}

/// Topmost object wins, including locked objects (so they can be unlocked).
pub fn hit(board: &Value, at: Pos, tolerance: f32) -> Option<usize> {
    hit_at_zoom(board, at, tolerance, 1.)
}
pub fn hit_at_zoom(board: &Value, at: Pos, tolerance: f32, zoom: f32) -> Option<usize> {
    elements(board).iter().rposition(|e| {
        if !e.is_object() {
            return false;
        }
        let frame = Frame::of(e);
        let width = num(&e["lineWidth"], 2.).clamp(0.4, 40.);
        let pen = e["type"] == "pen";
        let tol = tolerance.max(0.)
            + if pen {
                (width * 2.125).max(0.325 / zoom)
            } else {
                width * 0.5
            };
        let delta = frame.offset(at);
        let r = frame.size * 0.5 + p(tol, tol);
        let x = delta.x.abs() / r.x;
        let y = delta.y.abs() / r.y;
        match e["type"].as_str() {
            // Non-curved strokes are enclosed by their unit boxes. Reject
            // distant samples before decoding thousands of pen coordinates.
            Some("pen") => {
                if x.max(y) > 1. {
                    return false;
                }
                let pts = paths::points(e);
                let profile = crate::stroke::Profile::from_element(e, pts.len());
                crate::stroke::Trace::new(&pts, &profile, 0, width, zoom).hit(at, tolerance.max(0.))
            }
            Some("line" | "arrow") => {
                (x.max(y) <= 1. || e["smoothPoints"].is_array()) && paths::hit_path(e, at, tol)
            }
            Some("ellipse") => x * x + y * y <= 1.,
            Some("diamond") => x + y <= 1.,
            _ => x <= 1. && y <= 1.,
        }
    })
}

/// The two world axes have already passed the bounds test. Test the other
/// two separating axes in local space to exclude empty rotated corners.
fn crosses_local_axes(e: &Value, lo: Pos, hi: Pos) -> bool {
    let f = Frame::of(e);
    if f.angle % 90. == 0. {
        return true;
    }
    let half = (hi - lo) * 0.5;
    let (sin, cos) = f.angle.to_radians().sin_cos();
    let d = f.offset(lo + half);
    d.x.abs() <= f.size.x * 0.5 + cos.abs() * half.x + sin.abs() * half.y
        && d.y.abs() <= f.size.y * 0.5 + sin.abs() * half.x + cos.abs() * half.y
}

/// Dragging left selects by intersection. Dragging right requires enclosure.
/// The entire outer group is a single target, even with nested groups.
pub fn marquee(board: &Value, a: Pos, b: Pos) -> Vec<usize> {
    let lo = a.min(b);
    let hi = a.max(b);
    let mut selected = vec![];
    let mut groups = HashMap::<&str, Vec<usize>>::new();
    let mut consider = |ids: &[usize]| {
        if locked(board, ids) {
            return;
        }
        let Some((l, h)) = bounds(board, ids) else {
            return;
        };
        let hit = if b.x < a.x {
            h.x >= lo.x
                && l.x <= hi.x
                && h.y >= lo.y
                && l.y <= hi.y
                && (ids.len() > 1 || crosses_local_axes(&elements(board)[ids[0]], lo, hi))
        } else {
            l.x >= lo.x && h.x <= hi.x && l.y >= lo.y && h.y <= hi.y
        };
        if hit {
            selected.extend_from_slice(ids)
        }
    };
    for (i, e) in elements(board).iter().enumerate() {
        if let Some(id) = commands::outer(e) {
            groups.entry(id).or_default().push(i)
        } else {
            consider(&[i])
        }
    }
    for ids in groups.values() {
        consider(ids)
    }
    selected.sort_unstable();
    selected
}

fn frame(board: &Value, sel: &[usize]) -> Option<Frame> {
    if sel.is_empty() || locked(board, sel) {
        return None;
    }
    if let &[i] = sel {
        return Some(Frame::of(&elements(board)[i]));
    }
    let (a, b) = bounds(board, sel)?;
    Some(Frame {
        center: (a + b) * 0.5,
        size: (b - a).max(p(1., 1.)),
        angle: 0.,
    })
}

fn transform(board: &mut Value, sel: &[usize], mut apply: impl FnMut(&mut Value)) {
    let items = elements_mut(board).unwrap();
    let ids = sel
        .iter()
        .filter_map(|&i| items[i]["id"].as_str().map(str::to_owned))
        .collect::<HashSet<_>>();
    for &i in sel {
        let e = &mut items[i];
        for key in paths::BINDINGS {
            if let Some(id) = e[key]["id"].as_str()
                && !ids.contains(id)
            {
                e.as_object_mut().unwrap().remove(key);
            }
        }
        apply(e);
    }
    paths::refresh_bindings(items);
}

/// Realign attached arrows after an editor changes an object's geometry
/// directly, e.g. adding rows or growing a text frame.
pub fn refresh_bindings(board: &mut Value) {
    if let Some(items) = elements_mut(board) {
        paths::refresh_bindings(items);
    }
}

pub fn translate(board: &mut Value, sel: &[usize], delta: Pos) -> bool {
    if sel.is_empty() || locked(board, sel) || !valid(delta) || delta == Pos::default() {
        return false;
    }
    transform(board, sel, |e| {
        e["x"] = (num(&e["x"], 0.) + delta.x).into();
        e["y"] = (num(&e["y"], 0.) + delta.y).into();
    });
    true
}

pub fn rotate(board: &mut Value, sel: &[usize], degrees: f32) -> bool {
    if !degrees.is_finite() || degrees % 360. == 0. {
        return false;
    }
    let Some(box_) = frame(board, sel) else {
        return false;
    };
    transform(board, sel, |e| {
        let f = Frame::of(e);
        if f.center != box_.center {
            let xy = box_.center + turn(f.center - box_.center, degrees) - f.size * 0.5;
            e["x"] = xy.x.into();
            e["y"] = xy.y.into();
        }
        e["angle"] = ((f.angle + degrees) % 360.).into();
    });
    true
}

/// Drag a corner clockwise from the top left. The opposite world-space corner
/// stays fixed, even on a rotated object or proportionally scaled group.
pub fn resize(
    board: &mut Value,
    sel: &[usize],
    corner: usize,
    target: Pos,
    keep_ratio: bool,
) -> bool {
    if corner >= 4 || !valid(target) {
        return false;
    }
    let Some(source) = frame(board, sel) else {
        return false;
    };
    let anchor = source.at(UV[(corner + 2) % 4]);
    let direction = UV[corner] * 2. - p(1., 1.);
    let mut size = mul(direction, turn(target - anchor, -source.angle)).max(p(8., 8.));
    let first = &elements(board)[sel[0]];
    let keep = keep_ratio
        || sel.len() > 1
        || first["type"] == "image"
        || first["type"] == "text" && !first["body"].is_array();
    let minimum = |e: &Value| match e["type"].as_str() {
        Some("table") => table_min(e).max(p(185., 125.)),
        Some("chart") => p(185., 125.),
        Some("text") if e["body"].is_array() => p(150., 72.),
        _ => p(1., 1.),
    };
    if keep {
        let mut floor = 8. / source.size.x.max(source.size.y);
        let mut ceiling = f32::INFINITY;
        for &i in sel {
            let item = &elements(board)[i];
            let min = minimum(item);
            let old = Frame::of(item).size;
            if item["type"] == "table" {
                ceiling = ceiling.min(TABLE_MAX.x / old.x).min(TABLE_MAX.y / old.y);
            }
            // A one-unit stroke is allowed to shrink relative to its group.
            if min.x > 1. || min.y > 1. {
                floor = floor.max(min.x / old.x).max(min.y / old.y);
            }
        }
        // A legacy object can already be smaller than the editor minimum.
        // Don't enlarge the whole group just by grabbing its handle.
        size = source.size
            * (size.dot(source.size) / source.size.norm2()).clamp(floor.min(1.), ceiling);
    } else {
        size = size.max(minimum(first).min(source.size));
        if first["type"] == "table" {
            size = size.min(TABLE_MAX);
        }
    }
    if (size - source.size).norm2() < 1e-8 {
        return false;
    }
    let next = Frame {
        center: anchor + turn(mul(direction, size) * 0.5, source.angle),
        size,
        ..source
    };
    let factor = p(size.x / source.size.x, size.y / source.size.y);
    transform(board, sel, |e| {
        let old = Frame::of(e);
        let f = Frame {
            center: next.at(source.relative(old.center)),
            size: mul(old.size, factor).max(p(1., 1.)),
            angle: old.angle,
        };
        f.write(e);
        if e["type"] == "text" && !e["body"].is_array() {
            e["fontSize"] = (num(&e["fontSize"], 22.) * factor.x).clamp(8., 180.).into();
        }
    });
    true
}
