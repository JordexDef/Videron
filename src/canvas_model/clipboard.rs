//! Exchange selected canvas objects, not a document or its undo history.
//! A clipboard payload is untrusted. Reject the entire paste on unsupported
//! data. Only an exact match for this canvas's pending cut can reuse object IDs.
use super::*;
use base64::prelude::*;
use sha2::{Digest, Sha256};

pub const COPY_PREFIX: &str = "Videron canvas objects\n";
const MAX_BYTES: usize = 24 * 1024 * 1024;
const MAX_COORD: f64 = 16_777_216.;

fn image(src: &Value) -> bool {
    let Some((header, data)) = src.as_str().and_then(|s| s.split_once(',')) else {
        return false;
    };
    let header = header.to_ascii_lowercase();
    matches!(
        header
            .strip_prefix("data:image/")
            .and_then(|s| s.strip_suffix(";base64")),
        Some("png" | "jpeg" | "jpg" | "gif" | "webp" | "bmp" | "avif")
    ) && !data.is_empty()
        && data.len() <= 16 * 1024 * 1024 * 4 / 3 + 4
        && BASE64_STANDARD.decode(data).is_ok()
}

fn link(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() <= 4096
            && ["http://", "https://", "mailto:"]
                .iter()
                .any(|prefix| s.starts_with(prefix) && s.len() > prefix.len())
            && !s.chars().any(|c| c.is_whitespace() || c.is_control())
    })
}

fn fields(v: &Value, keys: &[&str]) -> Option<Value> {
    if crate::legacy_note::private(v) || v.get("folderPath").is_some() {
        return None;
    }
    crate::locked_note::validate(v).ok()?;
    let mut out = json!({});
    for &key in keys {
        if let Some(x) = v.get(key) {
            let limit = if key == "seed" {
                i32::MAX as f64
            } else {
                MAX_COORD
            };
            if x.is_object()
                || x.is_array()
                || x.is_number() && x.as_f64().is_none_or(|a| a.abs() > limit)
            {
                return None;
            }
            out[key] = x.clone();
        }
    }
    Some(out)
}
fn rich(block: &Value) -> Option<Value> {
    let mut out = fields(block, &["type"])?;
    match block["type"].as_str()? {
        "paragraph" | "heading" | "subheading" | "quote" => {
            out = fields(block, &["type", "indent", "listStyle", "taskState"])?;
            let runs = block["runs"].as_array()?;
            out["runs"] = runs
                .iter()
                .map(|run| {
                    let r = fields(
                        run,
                        &["text", "bold", "italic", "underline", "color", "href"],
                    )?;
                    if !r["text"].is_string() || r.get("href").is_some_and(|v| !link(v)) {
                        return None;
                    }
                    Some(r)
                })
                .collect::<Option<Vec<_>>>()?
                .into();
        }
        "divider" => {}
        "image" if image(&block["src"]) => {
            out = fields(block, &["type", "alt", "src", "w", "h", "width", "height"])?
        }
        "code" => out = fields(block, &["type", "text", "language"])?,
        _ => return None,
    }
    Some(out)
}
fn element(e: &Value) -> Option<Value> {
    let mut out = fields(
        e,
        &[
            "id",
            "type",
            "x",
            "y",
            "w",
            "h",
            "angle",
            "stroke",
            "fixedStroke",
            "fill",
            "lineWidth",
            "locked",
            "groupId",
            "seed",
            "rounded",
            "strokeStyle",
            "fillStyle",
            "roughness",
            "fontSize",
            "fontFamily",
            "labelColor",
        ],
    )?;
    if let Some(path) = e.get("groupIds") {
        if !path.as_array()?.iter().all(Value::is_string) {
            return None;
        }
        out["groupIds"] = path.clone();
    }
    let kind = e["type"].as_str()?;
    let extra: &[&str] = match kind {
        "rect" | "diamond" | "ellipse" => &["label"],
        "line" | "arrow" | "pen" => {
            let pts = e["points"].as_array()?;
            if pts.is_empty()
                || pts.iter().any(|pt| {
                    !pt.as_array().is_some_and(|v| {
                        v.len() == 2
                            && v.iter()
                                .all(|n| n.as_f64().is_some_and(|f| (0.0..=1.0).contains(&f)))
                    })
                })
            {
                return None;
            }
            out["points"] = e["points"].clone();
            for key in ["smoothPoints", "pressures"] {
                if let Some(arr) = e.get(key) {
                    if !arr.as_array()?.iter().all(Value::is_number) {
                        return None;
                    }
                    out[key] = arr.clone();
                }
            }
            for key in paths::BINDINGS {
                if let Some(b) = e.get(key) {
                    if !b["id"].is_string()
                        || !["u", "v"]
                            .iter()
                            .all(|&k| b[k].as_f64().is_some_and(|f| (-0.001..=1.001).contains(&f)))
                    {
                        return None;
                    }
                    out[key] = fields(b, &["id", "u", "v", "site"])?;
                }
            }
            &["strokeProfile"]
        }
        "image" if image(&e["src"]) => &["src", "alt"],
        "text" => {
            if let Some(body) = e.get("body") {
                out["body"] = body
                    .as_array()?
                    .iter()
                    .map(rich)
                    .collect::<Option<Vec<_>>>()?
                    .into();
            }
            &[
                "frameBackground",
                "frameBorder",
                "text",
                "textAlign",
                "autoResize",
                "lineHeight",
            ]
        }
        "table" => {
            for key in ["headerCols", "headerRows"] {
                if let Some(arr) = e.get(key) {
                    if !arr.as_array()?.iter().all(Value::is_number) {
                        return None;
                    }
                    out[key] = arr.clone();
                }
            }
            if let Some(cells) = e.get("cells") {
                if cells.as_object()?.iter().any(|(k, v)| {
                    k.len() > 5
                        || !k.bytes().all(|b| b.is_ascii_alphanumeric())
                        || !(v.is_number() || v.is_string())
                }) {
                    return None;
                }
                out["cells"] = cells.clone();
            }
            &[
                "name",
                "showName",
                "rows",
                "cols",
                "showRowNumbers",
                "showColumnLetters",
            ]
        }
        "chart" => &["tableId", "range", "chartType"],
        _ => return None,
    };
    out.as_object_mut()?
        .append(fields(e, extra)?.as_object_mut()?);
    Some(out)
}

pub(crate) fn clean<'a>(items: impl Iterator<Item = &'a Value>) -> Option<Vec<Value>> {
    let mut ids = HashSet::new();
    let mut pts = 0;
    let mut cells = 0;
    items
        .map(|e| {
            if let Some(id) = e["id"].as_str()
                && !ids.insert(id)
            {
                return None;
            }
            if e["type"] == "table" {
                cells += num(&e["rows"], 5.).clamp(1., 500.) as usize
                    * num(&e["cols"], 4.).clamp(1., 52.) as usize;
            }
            pts += e["points"].as_array().map_or(0, Vec::len);
            if pts > 200_000 || cells > 120_000 {
                return None;
            }
            element(e)
        })
        .collect()
}

struct ChangedCell {
    address: String,
    before: Value,
    after: Value,
}

/// Kept by one editor, outside both the clipboard payload and the undo stack.
pub struct SheetCut {
    digest: [u8; 32],
    changed: HashMap<String, Vec<ChangedCell>>,
}

impl SheetCut {
    fn new(text: &str, before: &Value, after: &Value) -> Self {
        let originals = elements(before)
            .iter()
            .filter(|t| t["type"] == "table")
            .filter_map(|t| Some((t["id"].as_str()?, t["cells"].as_object()?)))
            .collect::<HashMap<_, _>>();
        let mut changed = HashMap::new();
        for table in elements(after).iter().filter(|t| t["type"] == "table") {
            let Some(id) = table["id"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(old) = originals.get(id) else {
                continue;
            };
            let mut cells = Vec::new();
            for (address, before) in *old {
                let after = &table["cells"][address];
                if before != after
                    && after.is_string()
                    && before.as_str().is_some_and(|s| s.starts_with('='))
                {
                    cells.push(ChangedCell {
                        address: address.clone(),
                        before: before.clone(),
                        after: after.clone(),
                    });
                }
            }
            if !cells.is_empty() {
                changed.insert(id.to_owned(), cells);
            }
        }
        Self {
            digest: Sha256::digest(text).into(),
            changed,
        }
    }

    fn matches(&self, text: &str, current: &[Value], incoming: &[Value]) -> bool {
        if self.digest != <[u8; 32]>::from(Sha256::digest(text)) {
            return false;
        }
        // Undo may already have returned one or more objects to the board.
        let occupied = current
            .iter()
            .filter_map(|e| e["id"].as_str())
            .collect::<HashSet<_>>();
        incoming.iter().all(|e| {
            e["id"]
                .as_str()
                .is_some_and(|id| !id.is_empty() && !occupied.contains(id))
        })
    }

    fn restore(&self, items: &mut [Value], names: &references::Names) {
        for table in items.iter_mut().filter(|t| t["type"] == "table") {
            let Some(changes) = table["id"].as_str().and_then(|id| self.changed.get(id)) else {
                continue;
            };
            for change in changes {
                if table["cells"][&change.address] == change.after {
                    let cell = &mut table["cells"][&change.address];
                    *cell = change.before.clone();
                    references::rewrite_cell(cell, names);
                }
            }
        }
    }
}

pub struct ClipboardSelection {
    pub text: String,
    pub deletion: Option<(Value, Vec<usize>)>,
    pub sheet_cut: Option<SheetCut>,
}

pub fn copy(board: &Value, sel: &[usize]) -> Option<String> {
    Some(copy_selection(board, sel, false)?.text)
}

pub fn copy_selection(board: &Value, sel: &[usize], cut: bool) -> Option<ClipboardSelection> {
    if sel.is_empty() || sel.len() > 4095 {
        return None;
    }
    let mut sel = sel.to_vec();
    sel.sort_unstable();
    sel.dedup();
    let items = elements(board);
    if *sel.last()? >= items.len() {
        return None;
    }
    let selected = clean(sel.iter().map(|&i| &items[i]))?;
    let version = if selected
        .iter()
        .any(|e| matches!(e["type"].as_str(), Some("table" | "chart")))
    {
        2
    } else {
        1
    };
    let mut data = json!({"version":version});
    let cut = cut && !locked(board, &sel);
    if cut && version == 2 {
        data["cutId"] = uid().into();
    }
    data["elements"] = selected.into();
    let text = format!("{COPY_PREFIX}{data}");
    if text.len() > MAX_BYTES {
        return None;
    }
    let mut sheet_cut = None;
    let deletion = cut.then(|| {
        let mut after = board.clone();
        let retained = command(&mut after, &sel, Command::Delete);
        if version == 2 && retained.is_empty() {
            sheet_cut = Some(SheetCut::new(&text, board, &after));
        }
        (after, retained)
    });
    Some(ClipboardSelection {
        text,
        deletion,
        sheet_cut,
    })
}

fn insert(
    board: &mut Value,
    items: Vec<Value>,
    offset: Pos,
    restore: Option<&SheetCut>,
) -> Vec<usize> {
    let Some(dest) = elements_mut(board) else {
        return vec![];
    };
    let start = dest.len();
    if items.is_empty() || start + items.len() > 4095 || !valid(offset) {
        return vec![];
    }
    let version2 = items
        .iter()
        .any(|e| matches!(e["type"].as_str(), Some("table" | "chart")));
    let (copies, names) = commands::copies(dest, items, offset, restore.is_some());
    if let Some(cut) = restore {
        cut.restore(dest, &names);
    }
    dest.extend(copies);
    let end = dest.len();
    if version2 {
        board["version"] = 2.into();
    }
    (start..end).collect()
}
pub fn paste(board: &mut Value, items: &[Value], offset: Pos) -> Vec<usize> {
    if items.len() > 4095 {
        return vec![];
    }
    let Some(items) = clean(items.iter()) else {
        return vec![];
    };
    insert(board, items, offset, None)
}

/// Keep visible items near their source, center off-screen pastes in the new
/// view. The camera center is in world units, viewport dimensions in pixels.
pub fn paste_clipboard(
    board: &mut Value,
    text: &str,
    center: Pos,
    viewport: Pos,
    zoom: f32,
) -> Vec<usize> {
    paste_selection(board, text, center, viewport, zoom, &mut None)
}

pub fn paste_selection(
    board: &mut Value,
    text: &str,
    center: Pos,
    viewport: Pos,
    zoom: f32,
    pending: &mut Option<SheetCut>,
) -> Vec<usize> {
    if text.len() > MAX_BYTES || !zoom.is_finite() || zoom <= 0. {
        return vec![];
    }
    let Some(payload) = text.strip_prefix(COPY_PREFIX) else {
        return vec![];
    };
    let Ok(data) = serde_json::from_str::<Value>(payload) else {
        return vec![];
    };
    let items = elements(&data);
    if !matches!(data["version"].as_u64(), Some(1 | 2))
        || crate::legacy_note::private(&data)
        || items.len() > 4095
    {
        return vec![];
    }
    let Some(items) = clean(items.iter()) else {
        return vec![];
    };
    let Some((lo, hi)) = extent(items.iter().flat_map(corners)) else {
        return vec![];
    };
    let radius = viewport * (0.5 / zoom);
    let offset = if hi.x > center.x - radius.x
        && hi.y > center.y - radius.y
        && lo.x < center.x + radius.x
        && lo.y < center.y + radius.y
    {
        p(18., 18.) * (1. / zoom)
    } else {
        center - (lo + hi) * 0.5
    };
    let restore = pending
        .as_ref()
        .filter(|cut| cut.matches(text, elements(board), &items));
    let inserted = insert(board, items, offset, restore);
    if restore.is_some() && !inserted.is_empty() {
        *pending = None;
    }
    inserted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_content::{Block, Kind, Source};

    fn scene() -> Value {
        json!({"version":2,"elements":[
            {"type":"table","id":"source","name":"План","cells":{"A1":"21","A2":"5"}},
            {"type":"table","id":"total","name":"Итог","cells":{
                "A1":"='План'::$A$1*2","B1":"=План!A2","C1":"=#REF!"
            }},
            {"type":"chart","id":"plot","tableId":"source","range":"A1:A2"}
        ]})
    }

    fn put(board: &mut Value, text: &str, cut: &mut Option<SheetCut>) -> Vec<usize> {
        paste_selection(board, text, p(0., 0.), p(800., 600.), 1., cut)
    }

    #[test]
    fn sheet_cut_restores_chart_and_formula_once_even_after_undoing_paste() {
        let mut copy = copy_selection(&scene(), &[0], true).unwrap();
        assert!(!copy.text.contains("Итог"));
        let (mut board, selected) = copy.deletion.unwrap();
        assert!(selected.is_empty());
        assert_eq!(board["elements"][0]["cells"]["A1"], "=#REF!*2");
        let mut undo = board.clone();
        assert_eq!(put(&mut board, &copy.text, &mut copy.sheet_cut), [2]);
        assert_eq!(board["elements"][2]["id"], "source");
        assert!(copy.sheet_cut.is_none());
        assert!(board.get("cutId").is_none());
        let doc = Source::from_note(json!({"type":"canvas","board":board}))
            .unwrap()
            .open();
        let Block::Drawing(drawing) = &doc.blocks[0] else {
            panic!()
        };
        let Kind::Table(total) = &drawing.items[0].kind else {
            panic!()
        };
        let Kind::Chart(chart) = &drawing.items[1].kind else {
            panic!()
        };
        assert_eq!(total.cell(0, 0).number, Some(42.));
        assert_eq!(chart.message, None);
        assert_eq!(chart.series[0].1, [Some(21.), Some(5.)]);
        assert_eq!(put(&mut board, &copy.text, &mut copy.sheet_cut), [3]);
        assert_ne!(board["elements"][3]["id"], "source");
        assert_eq!(board["elements"][1]["tableId"], "source");
        assert_eq!(put(&mut undo, &copy.text, &mut copy.sheet_cut), [2]);
        assert_ne!(undo["elements"][2]["id"], "source");
        assert_eq!(undo["elements"][0]["cells"]["A1"], "=#REF!*2");
    }

    #[test]
    fn returning_table_uses_allocated_name_and_preserves_edits_made_after_cut() {
        let mut copy = copy_selection(&scene(), &[0], true).unwrap();
        let (mut board, _) = copy.deletion.unwrap();
        board["elements"][0]["cells"]["B1"] = "=3+4".into();
        let new = json!({"type":"table","name":"План","cells":{"A1":"100"}});
        append(&mut board, new).unwrap();
        command(&mut board, &[0], Command::Front);
        assert_eq!(put(&mut board, &copy.text, &mut copy.sheet_cut), [3]);
        assert_eq!(board["elements"][3]["name"], "План 2");
        let cells = &board["elements"][2]["cells"];
        assert_eq!(cells["A1"], "='План 2'::$A$1*2");
        assert_eq!(cells["B1"], "=3+4");
        assert_eq!(cells["C1"], "=#REF!");
        let tables = crate::legacy_table::parse_all(elements(&board));
        assert_eq!(tables[2].as_ref().unwrap().cell(0, 0).number, Some(42.));
    }

    #[test]
    fn undoing_cut_or_pasting_to_another_editor_makes_an_independent_copy() {
        let mut board = scene();
        let mut copy = copy_selection(&board, &[0, 2], true).unwrap();
        let (mut other, _) = copy.deletion.unwrap();
        assert_eq!(put(&mut other, &copy.text, &mut None), [1, 2]);
        assert_ne!(other["elements"][1]["id"], "source");
        assert_eq!(other["elements"][2]["tableId"], other["elements"][1]["id"]);
        assert_eq!(other["elements"][0]["cells"]["A1"], "=#REF!*2");
        // The source board has returned to the state before Ctrl+X.
        assert_eq!(put(&mut board, &copy.text, &mut copy.sheet_cut), [3, 4]);
        assert_ne!(board["elements"][3]["id"], "source");
        assert_ne!(board["elements"][4]["id"], "plot");
        assert_eq!(board["elements"][4]["tableId"], board["elements"][3]["id"]);
        assert_eq!(board["elements"][2]["tableId"], "source");
    }

    #[test]
    fn modified_clipboard_or_failed_insertion_cannot_restore_links() {
        let mut copy = copy_selection(&scene(), &[0, 2], true).unwrap();
        let (mut board, _) = copy.deletion.unwrap();
        let unrelated = copy.text.replace(r#""21""#, r#""42""#);
        let mut other = board.clone();
        assert_eq!(put(&mut other, &unrelated, &mut copy.sheet_cut), [1, 2]);
        assert_ne!(other["elements"][1]["id"], "source");
        assert_eq!(other["elements"][0]["cells"]["A1"], "=#REF!*2");
        let mut full = board.clone();
        elements_mut(&mut full).unwrap().resize(4095, Value::Null);
        assert!(put(&mut full, &copy.text, &mut copy.sheet_cut).is_empty());
        assert_eq!(full["elements"][0], board["elements"][0]);
        assert_eq!(put(&mut board, &copy.text, &mut copy.sheet_cut), [1, 2]);
        assert_eq!(board["elements"][1]["id"], "source");
        assert_eq!(board["elements"][2]["id"], "plot");
        assert_eq!(board["elements"][2]["tableId"], "source");
    }

    #[test]
    fn locked_selection_is_copied_without_removing_anything() {
        let mut board = scene();
        board["elements"][2]["locked"] = true.into();
        let copied = copy_selection(&board, &[0, 2], true).unwrap();
        assert!(copied.deletion.is_none());
        assert!(copied.sheet_cut.is_none());
        assert_eq!(copied.text, copy(&board, &[0, 2]).unwrap());
        assert!(!copied.text.contains("cutId"));
    }
}
