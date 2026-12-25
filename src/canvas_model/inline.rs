//! Conversion happens on opening a drawing. The owner keeps the original
//! block until the first edit, so browsing never rewrites an old document.
use super::{Value, json, references, table_name, uid};
use crate::legacy_note::private;

fn source(block: &Value) -> &Value {
    block.get("board").filter(|b| !b.is_null()).unwrap_or(block)
}

// direct-tables.js keeps charts between paragraphs even when deleting the
// last table leaves only a locked chart with a missing source.
fn sheet_items(items: &[Value]) -> bool {
    !items.is_empty()
        && items
            .iter()
            .all(|e| matches!(e["type"].as_str(), Some("table" | "chart")))
}

pub fn direct_sheet_block(block: &Value) -> bool {
    block["type"] == "drawing"
        && block["presentation"] != "drawing"
        && block["board"]["elements"]
            .as_array()
            .is_some_and(|items| sheet_items(items))
}

/// Remove a direct table and its unlocked charts, or just one chart.
/// The caller owns the block and the single undo step, including removal
/// of the block itself when the final object is gone.
pub fn remove_direct_item(block: &mut Value, index: usize) -> bool {
    if !direct_sheet_block(block)
        || protected(block)
        || block["locked"] == true
        || block["board"]["locked"] == true
        || !block["strokes"].is_null()
        || !block["board"]["strokes"].is_null()
        || block["board"]
            .get("version")
            .is_some_and(|v| !matches!(v.as_u64(), Some(1 | 2)))
    {
        return false;
    }
    let items = block["board"]["elements"].as_array_mut().unwrap();
    let Some(source) = items.get(index).filter(|e| e["locked"] != true) else {
        return false;
    };
    if source["type"] == "chart" {
        items.remove(index);
    } else {
        let name = table_name(source).to_lowercase();
        let id = source["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        // A missing ID cannot establish ownership. Two tables with the same
        // ID make it unsafe to decide which table owns a linked chart.
        if let Some(id) = &id
            && items.iter().enumerate().any(|(i, e)| {
                i != index && e["type"] == "table" && e["id"].as_str() == Some(id.as_str())
            })
        {
            return false;
        }
        items.remove(index);
        if let Some(id) = id {
            items.retain(|e| {
                e["type"] != "chart"
                    || e["locked"] == true
                    || e["tableId"].as_str() != Some(id.as_str())
            });
        }
        references::rewrite(items, &references::Names::from([(name, None)]));
    }
    block["board"]["version"] = 2.into();
    true
}

/// Cheap eligibility check for a toolbar drawn on every frame. Standalone
/// spreadsheet blocks keep their own editor, including pre-presentation files.
pub fn can_edit_inline(block: &Value) -> bool {
    if block["type"] != "drawing"
        || private(block)
        || !(block["presentation"].is_null() || block["presentation"] == "drawing")
    {
        return false;
    }
    let board = source(block);
    if private(board)
        || board
            .get("version")
            .is_some_and(|v| !matches!(v.as_u64(), Some(1 | 2)))
        || (!block["board"].is_null() && !block["strokes"].is_null())
    {
        return false;
    }
    match (board.get("elements"), board.get("strokes")) {
        (Some(Value::Array(items)), None | Some(Value::Null)) => {
            items.len() <= 4095 && (block["presentation"] == "drawing" || !sheet_items(items))
        }
        (None | Some(Value::Null), Some(Value::Array(strokes))) => strokes.len() <= 4095,
        _ => false,
    }
}

// As in legacy_content::Source, never expose hidden records inside text
// frames or other payloads that the preview deliberately excluded.
fn protected(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.iter().any(protected),
        Value::Object(o) => private(v) || o.values().any(protected),
        _ => false,
    }
}

fn point(pair: &Value) -> Option<[f64; 2]> {
    let [x, y] = pair.as_array()?.as_slice() else {
        return None;
    };
    let p = [x.as_f64()?, y.as_f64()?];
    p.iter().all(|n| n.abs() <= 16_777_216.).then_some(p)
}

// Go's board.js legacyElements and board-points.js pointsInBox. Coordinates
// are absolute in the old file. A reversed arrow must still point at its end.
fn legacy_element(stroke: &Value) -> Option<Value> {
    let kind = match stroke["tool"].as_str() {
        Some(t @ ("rect" | "ellipse" | "diamond" | "arrow" | "line")) => t,
        _ => "pen",
    };
    let samples = stroke["points"].as_array()?;
    let first = point(samples.first()?)?;
    let last = point(samples.last()?)?;
    let path = if kind == "pen" {
        samples.iter().map(point).collect::<Option<Vec<_>>>()?
    } else {
        vec![first, last]
    };
    let (mut x, mut y, mut right, mut bottom) = (first[0], first[1], first[0], first[1]);
    for &[a, b] in &path {
        x = x.min(a);
        y = y.min(b);
        right = right.max(a);
        bottom = bottom.max(b);
    }
    let w = (right - x).max(1.);
    let h = (bottom - y).max(1.);
    if w.max(h) > 16_777_216. {
        return None;
    }
    let color = stroke["color"]
        .as_str()
        .filter(|s| s.len() == 7 && s.starts_with('#') && crate::ink_color::parse_hex(s).is_some())
        .unwrap_or("#d4d4d4");
    let width = stroke["width"].as_f64().unwrap_or(2.).clamp(0.4, 40.);
    let mut element = json!({
        "id":uid(), "type":kind, "x":x, "y":y, "w":w, "h":h, "angle":0,
        "stroke":color, "lineWidth":width, "fill":"none"
    });
    if matches!(kind, "pen" | "arrow" | "line") {
        element["points"] = path
            .iter()
            .map(|[a, b]| json!([(a - x) / w, (b - y) / h]))
            .collect();
    }
    Some(element)
}

/// Return a complete editable scene or decline to edit it. A clipped preview
/// must never become the new source of a drawing.
pub fn inline_board(block: &Value) -> Option<Value> {
    if !can_edit_inline(block) || protected(block) {
        return None;
    }
    let raw = source(block);
    let mut points = 200_000usize;
    let mut cells = 120_000usize;
    let mut version = if raw["version"] == 2 { 2 } else { 1 };
    let elements = if let Some(items) = raw["elements"].as_array() {
        for item in items {
            match item["type"].as_str()? {
                "rect" | "ellipse" | "diamond" | "text" | "image" => {}
                "arrow" | "pen" | "line" => {
                    if let Some(path) = item.get("points") {
                        let path = path.as_array()?;
                        points = points.checked_sub(path.len())?;
                        if !path.iter().all(|p| point(p).is_some()) {
                            return None;
                        }
                    }
                }
                "chart" => version = 2,
                "table" => {
                    version = 2;
                    let rows = item["rows"].as_f64().unwrap_or(5.).clamp(1., 500.) as usize;
                    let cols = item["cols"].as_f64().unwrap_or(4.).clamp(1., 52.) as usize;
                    cells = cells.checked_sub(rows * cols)?;
                }
                _ => return None,
            }
        }
        if !block["board"].is_null() {
            // Preserve object order and unknown fields. In particular, do
            // not re-create tables, IDs or attachment metadata from a preview.
            let mut board = raw.clone();
            board["version"] = version.into();
            return Some(board);
        }
        items.clone()
    } else {
        raw["strokes"]
            .as_array()?
            .iter()
            .map(|stroke| {
                points = points.checked_sub(stroke["points"].as_array()?.len())?;
                legacy_element(stroke)
            })
            .collect::<Option<Vec<_>>>()?
    };
    let mut board = json!({"version":version,"elements":null});
    board["elements"] = Value::Array(elements);
    if block["board"].is_null() {
        if let Some(bg) = raw.get("background") {
            board["background"] = bg.clone();
        }
    } else {
        for (k, v) in raw.as_object()? {
            if !matches!(k.as_str(), "elements" | "strokes" | "version") {
                board[k] = v.clone();
            }
        }
    }
    Some(board)
}

/// Replace only the drawing payload, retaining the note's original frame,
/// dimensions and extension fields without cloning the previous scene.
pub fn with_inline_board(block: &Value, board: Value) -> Value {
    if !can_edit_inline(block) {
        return block.clone();
    }
    let fields = block.as_object().expect("checked drawing block");
    let mut result = Value::Object(
        fields
            .iter()
            .filter(|(k, _)| {
                !(k.as_str() == "strokes" || block["board"].is_null() && *k == "elements")
            })
            .map(|(k, v)| {
                (
                    k.clone(),
                    if k == "board" { Value::Null } else { v.clone() },
                )
            })
            .collect(),
    );
    result["presentation"] = "drawing".into();
    result["board"] = board;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_table_removal_tracks_only_local_unlocked_charts_and_formulas() {
        let mut block = json!({"type":"drawing","board":{"version":2,"extra":42,"elements":[
            {"type":"chart","id":"first","tableId":"cost","range":"A1:A2"},
            {"type":"table","id":"cost","name":"Costs","cells":{"A1":"3","A2":"7"}},
            {"type":"chart","id":"locked","tableId":"cost","locked":true,"range":"A1:A2","custom":"kept"},
            {"type":"table","id":"hours","name":"Hours","cells":{"A1":"=Costs::A1+1","A2":"7"}},
            {"type":"chart","id":"after","tableId":"cost","range":"A2"},
            {"type":"chart","id":"other","tableId":"hours","range":"A2"}
        ]}});
        let original = block.clone();
        assert!(direct_sheet_block(&block));
        assert!(!can_edit_inline(&block));
        assert!(remove_direct_item(&mut block, 1));
        let remaining = &block["board"]["elements"];
        assert_eq!(remaining.as_array().unwrap().len(), 3);
        assert_eq!(remaining[0], original["board"]["elements"][2]);
        assert_eq!(remaining[1]["id"], "hours");
        assert_eq!(remaining[1]["cells"]["A1"], "=#REF!+1");
        assert_eq!(remaining[1]["cells"]["A2"], "7");
        assert_eq!(remaining[2], original["board"]["elements"][5]);
        assert_eq!(block["board"]["extra"], 42);
        assert!(!remove_direct_item(&mut block, 0));
        assert!(remove_direct_item(&mut block, 2));
        assert_eq!(block["board"]["elements"][1]["id"], "hours");
        assert!(remove_direct_item(&mut block, 1));
        assert!(direct_sheet_block(&block));
        assert_eq!(block["board"]["elements"][0]["id"], "locked");
        let mut drawing = original;
        drawing["presentation"] = "drawing".into();
        assert!(!direct_sheet_block(&drawing));
        assert!(can_edit_inline(&drawing));
        assert!(!remove_direct_item(&mut drawing, 1));
    }

    #[test]
    fn direct_removal_does_not_infer_ownership_from_missing_or_ambiguous_ids() {
        let mut block = json!({"type":"drawing","board":{"elements":[
            {"type":"table","name":"Old"},{"type":"chart","id":"unlinked"}
        ]}});
        assert!(remove_direct_item(&mut block, 0));
        assert_eq!(block["board"]["elements"][0]["id"], "unlinked");
        for table in [
            json!({"type":"table","id":"x"}),
            json!({"type":"table","id":"unique","locked":true}),
            json!({"type":"table","id":"unique","sealed":"private"}),
            json!({"type":"rect"}),
        ] {
            let mut block = json!({"type":"drawing","board":{"elements":[
                table, {"type":"chart","tableId":"x"}, {"type":"table","id":"x"}
            ]}});
            let before = block.clone();
            assert!(!remove_direct_item(&mut block, 0));
            assert_eq!(block, before);
        }
    }

    #[test]
    fn old_absolute_points_keep_direction_and_frame_after_edit() {
        let block = json!({
            "type":"drawing","width":400,"height":90,"frame":{"width":315,"height":191},
            "extension":{"opacity":0.8},"strokes":[
                {"tool":"ellipse","points":[[82,72],[400,400],[20,10]],"color":"#629db1","width":3},
                {"tool":"arrow","points":[[18,12],[-4,12]]},
                {"tool":"pen","points":[[2,5],[2,1],[2,4]]}
            ]
        });
        let mut scene = inline_board(&block).unwrap();
        assert!(block.get("board").is_none());
        assert_eq!(block["strokes"].as_array().unwrap().len(), 3);
        assert_eq!(scene["version"], 1);
        let ellipse = &scene["elements"][0];
        assert_eq!(ellipse["type"], "ellipse");
        assert_eq!(ellipse["stroke"], "#629db1");
        assert_eq!(ellipse["lineWidth"].as_f64(), Some(3.));
        assert_eq!(ellipse["x"].as_f64(), Some(20.));
        assert_eq!(ellipse["w"].as_f64(), Some(62.));
        let arrow = &scene["elements"][1];
        assert_eq!(
            super::super::points(arrow),
            [crate::p(18., 12.), crate::p(-4., 12.)]
        );
        let pen = &scene["elements"][2];
        assert_eq!(
            super::super::points(pen),
            [crate::p(2., 5.), crate::p(2., 1.), crate::p(2., 4.)]
        );
        scene["elements"][0]["label"] = "Диаграмма".into();
        let changed = with_inline_board(&block, scene);
        assert_eq!(changed["presentation"], "drawing");
        assert!(changed.get("strokes").is_none());
        for key in ["frame", "width", "height", "extension"] {
            assert_eq!(changed[key], block[key]);
        }
        assert_eq!(inline_board(&changed).unwrap(), changed["board"]);
    }

    #[test]
    fn current_board_retains_opaque_data_and_table_presentation_matters() {
        let mut block = json!({"type":"drawing","board":{"version":2,
            "extra":{"note":"kept"},"background":"#404040",
            "elements":[{"type":"table","id":"t","name":"Costs","cells":{"A1":"=B2+1"},"custom":99}]
        }});
        assert!(inline_board(&block).is_none());
        block["presentation"] = "table".into();
        assert!(!can_edit_inline(&block));
        assert_eq!(with_inline_board(&block, json!({"elements":[]})), block);
        block["presentation"] = "drawing".into();
        let mut board = inline_board(&block).unwrap();
        assert_eq!(board, block["board"]);
        board["elements"][0]["x"] = 92.into();
        let result = with_inline_board(&block, board);
        block["board"]["elements"][0]["x"] = 92.into();
        assert_eq!(result, block);
    }

    #[test]
    fn unsupported_partial_and_protected_scenes_are_never_migrated() {
        for block in [
            json!({"type":"drawing","board":{"version":3,"elements":[]}}),
            json!({"type":"drawing","board":{"elements":[{"type":"unknown"}]}}),
            json!({"type":"drawing","board":{"elements":[{"type":"text","body":[{"type":"credentials"}]}]}}),
            json!({"type":"drawing","board":{"elements":[{"type":"text","body":[{"sealed":"unreadable"}]}]}}),
            json!({"type":"drawing","strokes":[{"tool":"pen","points":[[1,2],null]}]}),
            json!({"type":"drawing","board":{"elements":[]},"strokes":[{"points":[[1,2]]}]}),
            json!({"type":"drawing","board":{"elements":vec![json!({"type":"rect"});4096]}}),
        ] {
            assert!(inline_board(&block).is_none());
        }
    }
}
