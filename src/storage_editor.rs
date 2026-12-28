//! Writable editor records. The scene and its previews are deliberately lossy.
//! Rebuild only the fields owned by the editor, retaining relationships,
//! layout, custom fields and all opaque blocks from the original document.
use super::*;

fn ordinary(note: &Value) -> bool {
    !legacy_note::private_note(note)
        && note.get("type").is_none_or(|v| v == "text")
        && note.get("bodyVersion").is_none_or(|v| v == 1)
        && note.get("body").is_none_or(Value::is_array)
}

// Some older imports omit the version. Never overwrite an unknown future
// format, and never reconstruct a canvas from a clipped display projection.
fn supported_board(board: &Value) -> bool {
    !legacy_note::private(board)
        && board["elements"].is_array()
        && board
            .get("version")
            .is_none_or(|v| matches!(v.as_u64(), Some(1 | 2)))
}

fn canvas(note: &Value) -> bool {
    !legacy_note::private_note(note)
        && note["type"] == "canvas"
        && supported_board(&note["board"])
        && note.get("body").is_none_or(Value::is_array)
}

pub(super) fn area_colors(space: &Value) -> HashMap<String, Option<u32>> {
    items(&space["areas"])
        .iter()
        .filter_map(|a| {
            Some((
                a["id"].as_str()?.to_owned(),
                a["color"].as_str().and_then(legacy_note::swatch),
            ))
        })
        .collect()
}

impl Store {
    /// Only expose public display metadata. No document text, URLs or secrets
    /// are needed to draw a tab. An icon ID is a catalogue key, never a path.
    pub fn tab_symbol(&self, id: &str) -> (&str, Option<&str>) {
        let Ok(n) = self.note(id) else {
            return ("text", None);
        };
        let kind = if legacy_note::private_note(n) {
            "text"
        } else {
            n["type"].as_str().unwrap_or("text")
        };
        (kind, self.saved_appearance(id).and_then(|a| a.icon))
    }

    /// The caller knows the current parent after a drag, before autosave.
    pub fn tab_color(&self, id: &str, parent: &str) -> u32 {
        self.saved_appearance(id)
            .and_then(|a| a.color)
            .unwrap_or_else(|| self.inherited_color(id, parent))
    }

    /// Also used by the live map and tabs when a custom tint is cleared.
    pub fn inherited_color(&self, id: &str, parent: &str) -> u32 {
        let Ok(n) = self.note(id) else {
            return legacy_note::NEUTRAL;
        };
        self.area_color(parent)
            .unwrap_or_else(|| legacy_note::inherited_tint(n, None))
    }

    pub fn area_color(&self, id: &str) -> Option<u32> {
        if id.is_empty() {
            return None;
        }
        // A newly created folder or grid already has its eventual disk
        // colour. An imported area with no colour uses the note's fallback.
        self.original
            .area_colors
            .get(id)
            .copied()
            .unwrap_or_else(|| legacy_note::swatch(crate::save_layout::NEW_AREA_COLOR))
    }

    pub fn grid_color(&self, grid: u64) -> Option<u32> {
        let areas = items(&self.original_space()["areas"]);
        grid.checked_sub(crate::legacy_grid::GRID_ID)
            .and_then(|i| areas.get(i as usize))
            .and_then(|area| area["id"].as_str())
            .map_or_else(
                || legacy_note::swatch(crate::save_layout::NEW_AREA_COLOR),
                |id| self.area_color(id),
            )
    }

    /// Recompute inherited colours after moves and undo, without decoding
    /// documents. Grid IDs point into the original area's array even after
    /// other areas have been deleted, moved or appended during this session.
    pub fn refresh_tints(&self, maps: &mut [crate::folders::FolderMap]) {
        for map in maps {
            if !std::mem::take(&mut map.scene.tints_dirty) || map.scene.nodes.is_empty() {
                continue;
            }
            let folder = map.color.or_else(|| self.area_color(&map.id));
            let mut seats = HashMap::new();
            for grid in &map.grids {
                let tint = grid.color.or_else(|| self.grid_color(grid.id));
                seats.extend(grid.slots.iter().flatten().map(|id| (id.as_str(), tint)));
            }
            for node in &mut map.scene.nodes {
                let tint = seats
                    .get(node.id.as_str())
                    .copied()
                    .unwrap_or(folder)
                    .unwrap_or_else(|| self.inherited_color(&node.id, ""));
                if node.inherited_tint != Some(tint) {
                    node.inherited_tint = Some(tint);
                    node.color = legacy_note::palette(node.appearance.color.unwrap_or(tint));
                }
            }
        }
    }

    /// Read directed edges from the public map record, including those of a
    /// protected note. Local scene edges lose direction and mix in tag links.
    pub fn public_links(&self, id: &str) -> impl Iterator<Item = &str> {
        self.note(id)
            .ok()
            .into_iter()
            .flat_map(|note| items(&note["links"]))
            .filter_map(Value::as_str)
    }

    /// Returns only the current, public editor record. A locked note needs
    /// its own capability, even inside a password-protected workspace.
    pub fn editor_note(&self, id: &str) -> Option<&Value> {
        let n = self.note(id).ok()?;
        if self.quick_cursor.as_ref().is_some_and(|c| c.matches(n)) {
            return Some(n);
        }
        ((ordinary(n) || canvas(n) || quick::editable(n))
            && crate::locked_note::validate(n).is_ok())
        .then_some(n)
    }

    pub fn edit_note(&mut self, id: &str, title: &str, body: &[Value]) -> Result<()> {
        let index = *self.original.index.get(id).ok_or(BAD_NOTE)?;
        if self.removed.contains(id) {
            return Err(BAD_NOTE);
        }
        // Consume the weak cursor before trying Arc::get_mut. Only a
        // successful editor write establishes a fresh validation boundary.
        let patch = self
            .quick_cursor
            .take()
            .and_then(|c| c.single_edit(self.edits.get(&index)?, title, body));
        if let Some(patch) = patch {
            let record = Arc::make_mut(&mut self.edits).get_mut(&index).unwrap();
            patch.apply(Arc::make_mut(record), body);
            self.quick_cursor = Some(QuickCursor::new(record, patch.row, patch.range.start));
            self.metrics.invalidate();
            self.pending = true;
            return Ok(());
        }
        // A pending record normally belongs to this editor alone. A running
        // checkpoint can also own it. Never mutate the checkpoint's snapshot.
        if let Some(map) = Arc::get_mut(&mut self.edits)
            && let Some(record) = map.get_mut(&index).and_then(Arc::get_mut)
            && let Some(previous) = record["body"].as_array()
            // Inserting an entry needs the size check on the staged copy.
            && (ordinary(record) || (body.len() <= previous.len() && quick::editable(record)))
        {
            check_edited_title(record, title)?;
            crate::locked_note::validate_public_body(body)?;
            if record["type"] == "quick" && !quick::compatible(body) {
                return Err(BAD_NOTE);
            }
            let (start, tail) = common_edges(previous, body);
            // The converted drawing and the original source coexist. Stage
            // its insertion, edits and redo before mutating a unique overlay.
            if body[start..body.len() - tail].iter().any(imported_drawing) {
                return self.update_note(id, None, title, Some(body));
            }
            patch_body(record, title, body, start, tail);
            self.metrics.invalidate();
            record["modified"] = timestamp_ms().into();
            self.pending = true;
        } else {
            self.update_note(id, None, title, Some(body))?;
        }
        let saved = &self.edits[&index];
        if saved["type"] == "quick" {
            self.quick_cursor = Some(QuickCursor::new(saved, 0, 0));
        }
        Ok(())
    }

    pub fn edit_private_note(
        &mut self,
        note: &mut PrivateNote,
        title: &str,
        body: &[Value],
    ) -> Result<()> {
        let id = note.id().to_owned();
        self.update_note(&id, Some(note), title, Some(body))
    }
}

impl PrivateNote {
    pub fn editor_note(&self) -> Option<&Value> {
        (ordinary(&self.record) || canvas(&self.record) || quick::editable(&self.record))
            .then_some(&self.record)
    }
}

// Do not clone the old base64 images a second time on each keystroke.
fn retained_fields(previous: &Value, payload: &str) -> Result<Value> {
    let fields = previous.as_object().ok_or(BAD_NOTE)?;
    Ok(Value::Object(
        fields
            .iter()
            .filter(|(k, _)| {
                *k != payload && !matches!(k.as_str(), "title" | "plain" | "tags" | "weight")
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    ))
}

// Object equality in serde_json ignores insertion order. Cell order, however,
// is observable in the plain-text projection and must survive recovery too.
pub(super) fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|((ka, va), (kb, vb))| ka == kb && same_value(va, vb))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_value(a, b))
        }
        _ => a == b,
    }
}

// One contiguous replacement between two non-overlapping identical spans.
// The live editor and the recovery journal use exactly the same boundaries.
pub(super) fn common_edges(old: &[Value], new: &[Value]) -> (usize, usize) {
    let start = old
        .iter()
        .zip(new)
        .take_while(|(a, b)| same_value(a, b))
        .count();
    let tail = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| same_value(a, b))
        .count();
    (start, tail)
}

// Only an editor write has checked every paragraph, repaired duplicate IDs
// and rebuilt the exact plain text and tag index. Imports, captures and
// recovery deliberately preserve unnormalised blocks, so a note ID alone
// cannot establish that invariant. Weak neither owns text nor permits
// mutation behind the cursor. Arc::make_mut detaches it on any other write.
#[derive(Clone)]
pub(super) struct QuickCursor {
    record: std::sync::Weak<Value>,
    row: usize,
    byte: usize,
}

struct QuickPatch {
    row: usize,
    range: std::ops::Range<usize>,
    plain: String,
    weight: u64,
}

impl QuickCursor {
    fn new(record: &Arc<Value>, row: usize, byte: usize) -> Self {
        Self {
            record: Arc::downgrade(record),
            row,
            byte,
        }
    }

    fn matches(&self, record: &Value) -> bool {
        std::ptr::eq(self.record.as_ptr(), record)
    }

    fn single_edit(self, note: &Value, title: &str, body: &[Value]) -> Option<QuickPatch> {
        if !self.matches(note) || note["title"] != title {
            return None;
        }
        let old = note["body"].as_array()?;
        if old.len() != body.len() {
            return None;
        }
        let (row, tail) = common_edges(old, body);
        if row + 1 + tail != body.len()
            || old[row]["id"] != body[row]["id"]
            || old[row].get("created") != body[row].get("created")
            || !quick::compatible(&body[row..=row])
        {
            return None;
        }
        let before = Summary::from_body(&old[row..=row]);
        let after = Summary::from_body(&body[row..=row]);
        // Tag matching never crosses LF. The same ordered, unique tags in
        // this paragraph leave global first occurrences unchanged.
        let tags = |s: &Summary| catalog::note_tags("", s.tagged.as_deref().unwrap_or(&s.plain));
        if tags(&before) != tags(&after) {
            return None;
        }
        let start = if row == self.row {
            self.byte
        } else {
            // Entries can contain newlines. Count the actual preceding runs
            // and the single separator per entry once when changing rows.
            row + old[..row]
                .iter()
                .flat_map(|b| items(&b["runs"]))
                .map(|r| text(&r["text"]).len())
                .sum::<usize>()
        };
        let range = start..start + before.plain.len();
        if note["plain"].as_str()?.get(range.clone())? != before.plain {
            return None;
        }
        let weight = note["weight"]
            .as_u64()?
            .checked_sub(before.plain.encode_utf16().count() as u64)?
            .checked_add(after.plain.encode_utf16().count() as u64)?;
        Some(QuickPatch {
            row,
            range,
            plain: after.plain,
            weight,
        })
    }
}

impl QuickPatch {
    fn apply(&self, record: &mut Value, body: &[Value]) {
        record["body"][self.row].clone_from(&body[self.row]);
        if let Value::String(plain) = &mut record["plain"] {
            plain.replace_range(self.range.clone(), &self.plain);
        }
        record["weight"] = self.weight.into();
        record["modified"] = timestamp_ms().into();
    }
}

pub(super) fn imported_drawing(block: &Value) -> bool {
    block["type"] == "drawing"
        && block["presentation"] == "drawing"
        && block["sourceFormat"] == "excalidraw"
}

// A Go extension or import can assign tags that never appeared in the text.
// Retain them for a tail append, its inverse and edits to a converted scene.
// Recovery may see an unchanged body after an append followed by undo.
fn preserve_tags(old: &[Value], new: &[Value], start: usize, tail: usize) -> bool {
    start == old.len().min(new.len())
        || matches!(
            (&old[start..old.len() - tail], &new[start..new.len() - tail]),
            ([before], [after]) if imported_drawing(before) && imported_drawing(after)
        )
}

fn external_tags(previous: &Value, title: &str) -> Vec<String> {
    if text(&previous["title"]) != title || items(&previous["tags"]).is_empty() {
        return Vec::new();
    }
    let mut known: std::collections::HashSet<_> =
        catalog::note_tags(title, text(&previous["plain"]))
            .into_iter()
            .collect();
    items(&previous["tags"])
        .iter()
        .filter_map(Value::as_str)
        .map(crate::note_tags::canonical)
        .filter(|t| !t.is_empty() && known.insert(t.clone()))
        .collect()
}
fn keep_external_tags(next: &mut Value, extra: Vec<String>) {
    if extra.is_empty() {
        return;
    }
    let Some(tags) = next["tags"].as_array_mut() else {
        return;
    };
    let known: std::collections::HashSet<_> = tags
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    tags.extend(
        extra
            .into_iter()
            .filter(|t| !known.contains(t))
            .map(Value::String),
    );
}
fn patch_body(record: &mut Value, title: &str, body: &[Value], start: usize, tail: usize) {
    let quick_created = (record["type"] == "quick").then(|| record["created"].clone());
    let old = record["body"].as_array_mut().expect("checked editor body");
    let end = old.len() - tail;
    let keep_tags = quick_created.is_none() && preserve_tags(old, body, start, tail);
    old.splice(start..end, body[start..body.len() - tail].iter().cloned());
    if let Some(created) = quick_created {
        quick::repair_entries(old, &created);
        if record.get("links").is_none() {
            record["links"] = json!([]);
        }
    }
    let extra = if keep_tags {
        external_tags(record, title)
    } else {
        Vec::new()
    };
    record["title"] = title.into();
    record["bodyVersion"] = 1.into();
    let mut plain = match record.get_mut("plain") {
        Some(Value::String(s)) => std::mem::take(s),
        _ => String::new(),
    };
    plain.clear();
    Summary::collect(body, plain).write(record, title);
    keep_external_tags(record, extra);
}

pub(super) fn updated(
    previous: &Value,
    title: &str,
    body: Option<std::borrow::Cow<'_, [Value]>>,
) -> Result<Value> {
    let Some(body) = body else {
        if quick::supported(previous) && previous["title"] != title {
            return quick::renamed(previous, title);
        }
        let mut next = previous.clone();
        next["title"] = title.into();
        return Ok(next);
    };
    if previous["type"] == "canvas" {
        // The editor uses a single drawing block for undo. This temporary
        // envelope must never be serialized into the ordinary note body.
        let [block] = body.as_ref() else {
            return Err(BAD_NOTE);
        };
        if block["type"] != "drawing" || legacy_note::private(block) {
            return Err(BAD_NOTE);
        }
        return updated_canvas(previous, title, block["board"].clone());
    }
    if previous["type"] == "quick" {
        if !quick::editable(previous) || !quick::compatible(&body) {
            return Err(BAD_NOTE);
        }
        let mut body = body.into_owned();
        quick::repair_entries(&mut body, &previous["created"]);
        return updated_quick(previous, title, body);
    }
    if !ordinary(previous) {
        return Err(BAD_NOTE);
    }
    let before = items(&previous["body"]);
    let (start, tail) = common_edges(before, &body);
    let keep_tags = preserve_tags(before, &body, start, tail);
    let mut next = retained_fields(previous, "body")?;
    let summary = Summary::from_body(&body);
    next["title"] = title.into();
    next["bodyVersion"] = 1.into();
    next["body"] = Value::Array(body.into_owned());
    summary.write(&mut next, title);
    if keep_tags {
        keep_external_tags(&mut next, external_tags(previous, title));
    }
    Ok(next)
}

// Capture and replay must preserve the exact legacy blocks. Only an explicit
// editor write above repairs their IDs, after checking the paragraph schema.
pub(super) fn updated_quick(previous: &Value, title: &str, body: Vec<Value>) -> Result<Value> {
    if !quick::supported(previous) {
        return Err(BAD_NOTE);
    }
    crate::locked_note::validate_public_body(&body)?;
    let mut next = retained_fields(previous, "body")?;
    let mut summary = Summary::from_body(&body);
    // Go quickNotePatch counts UTF-16 text units only.
    summary.media = 0;
    // Older plain-only imports may omit this mandatory Go checkNote field.
    if next.get("links").is_none() {
        next["links"] = json!([]);
    }
    next["title"] = title.into();
    next["bodyVersion"] = 1.into();
    next["body"] = Value::Array(body);
    summary.write(&mut next, title);
    Ok(next)
}

pub(super) fn updated_canvas(previous: &Value, title: &str, mut board: Value) -> Result<Value> {
    if !canvas(previous) || !supported_board(&board) {
        return Err(BAD_NOTE);
    }
    let elements = items(&board["elements"]);
    // Rich canvas frames do not support credentials. Never turn a nested
    // credentials payload into a searchable/public record by mistake.
    if elements.iter().any(|e| {
        e["type"] == "credentials"
            || (e["type"] == "text" && items(&e["body"]).iter().any(|b| b["type"] == "credentials"))
    }) {
        return Err(BAD_NOTE);
    }
    if board.get("version").is_none()
        || elements
            .iter()
            .any(|e| e["type"] == "table" || e["type"] == "chart")
    {
        board["version"] = 2.into();
    }
    let mut next = retained_fields(previous, "board")?;
    next["title"] = title.into();
    if previous.get("body").is_none() {
        next["body"] = json!([]);
    }
    let mut summary = Summary::default();
    summary.board(&board);
    summary.write(&mut next, title);
    next["board"] = board;
    Ok(next)
}

/// Text used by the Go search index. This deliberately excludes credentials
/// and visual list markers, but includes code, media labels and table cells.
pub fn editor_plain(body: &[Value]) -> String {
    Summary::from_body(body).plain
}

#[cfg(feature = "desktop")]
pub(super) fn board_plain(board: &Value) -> String {
    let mut summary = Summary::default();
    summary.board(board);
    summary.plain
}

// Go frontend/editor.js meta(), search-location.js and board-summary.js.
// Lists and checkboxes are structural, so they don't shift search offsets.
// Tags may span adjacent runs, but cannot include code or hyperlink labels.
#[derive(Default)]
struct Summary {
    plain: String,
    // Most paragraphs have identical display and tag text. Allocate the
    // second string only when an excluded run actually separates them.
    tagged: Option<String>,
    media: usize,
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

impl Summary {
    fn write(self, next: &mut Value, title: &str) {
        let units = if self.plain.is_ascii() {
            self.plain.len()
        } else {
            self.plain.encode_utf16().count()
        };
        next["weight"] = (units + self.media).into();
        next["tags"] =
            catalog::note_tags(title, self.tagged.as_deref().unwrap_or(&self.plain)).into();
        next["plain"] = self.plain.into();
    }

    fn from_body(body: &[Value]) -> Self {
        Self::collect(body, String::new())
    }

    fn collect(body: &[Value], plain: String) -> Self {
        let mut summary = Self {
            plain,
            ..Self::default()
        };
        for (index, block) in body.iter().enumerate() {
            if index != 0 {
                summary.text("\n");
            }
            summary.block(block);
        }
        summary
    }

    fn text(&mut self, s: &str) {
        self.plain.push_str(s);
        if let Some(tags) = &mut self.tagged {
            tags.push_str(s);
        }
    }

    fn distinct_text(&mut self, display: &str, tags: &str) {
        self.tagged
            .get_or_insert_with(|| self.plain.clone())
            .push_str(tags);
        self.plain.push_str(display);
    }

    fn block(&mut self, b: &Value) {
        if legacy_note::private(b) {
            return;
        }
        match text(&b["type"]) {
            "paragraph" | "heading" | "subheading" | "quote" => {
                for run in items(&b["runs"]) {
                    if legacy_note::private(run) {
                        self.distinct_text("", " ");
                        continue;
                    }
                    let value = text(&run["text"]);
                    if !crate::note_tags::prose_run(run) {
                        self.distinct_text(value, " ");
                    } else {
                        self.text(value);
                    }
                }
            }
            "code" => self.distinct_text(text(&b["text"]), ""),
            "image" => {
                self.media += 300;
                self.text(text(&b["alt"]));
            }
            "attachment" => {
                let name = text(&b["name"])
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or_default()
                    .replace(
                        [
                            '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}',
                            '\u{2067}', '\u{2068}', '\u{2069}',
                        ],
                        "",
                    )
                    .replace(char::is_control, "");
                let name = name.trim();
                self.text(if name.is_empty() { "attachment" } else { name });
            }
            "drawing" => {
                self.media += 150;
                self.board(b.get("board").unwrap_or(b));
            }
            _ => {}
        }
    }

    fn board(&mut self, board: &Value) {
        if legacy_note::private(board) {
            return;
        }
        self.media += items(&board["strokes"]).len() * 8;
        let mut points = 0;
        let mut have_text = false;
        for element in items(&board["elements"]) {
            if legacy_note::private(element) {
                continue;
            }
            let kind = text(&element["type"]);
            self.media += match kind {
                "image" => 300,
                "pen" => {
                    points += items(&element["points"]).len();
                    16
                }
                _ => 32,
            };
            let value = match kind {
                "text" => {
                    // Rich frames may retain an earlier text cache after protection.
                    if let Some(body) = element["body"].as_array() {
                        if body.iter().any(legacy_note::private) {
                            continue;
                        }
                        let mut frame = Summary::default();
                        for (i, b) in body.iter().enumerate() {
                            if i > 0 {
                                frame.text("\n");
                            }
                            if b["type"] != "drawing" {
                                frame.block(b);
                            }
                        }
                        if !frame.plain.is_empty() {
                            if have_text {
                                self.text("\n");
                            }
                            if let Some(tags) = &frame.tagged {
                                self.distinct_text(&frame.plain, tags);
                            } else {
                                self.text(&frame.plain);
                            }
                            have_text = true;
                        }
                        continue;
                    }
                    text(&element["text"])
                }
                "table" => text(&element["name"]),
                "image" => text(&element["alt"]),
                "rect" | "ellipse" | "diamond" => text(&element["label"]),
                _ => "",
            };
            if !value.is_empty() {
                if have_text {
                    self.text("\n");
                }
                self.text(value);
                have_text = true;
            }
            if kind == "table"
                && let Some(cells) = element["cells"].as_object()
            {
                for cell in cells.values() {
                    self.text("\n");
                    if let Value::Number(number) = cell {
                        self.text(&number.to_string());
                    } else {
                        self.text(text(cell));
                    }
                    have_text = true;
                }
            }
        }
        self.media += (points + 2) / 5;
    }
}

#[cfg(test)]
mod excalidraw_tests {
    use super::*;

    const TITLE: &str = "Flow.excalidraw";

    fn open() -> (tempfile::TempDir, OpenFile) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let fence = include_str!("../fixtures/obsidian/Flow.excalidraw.md")
            .split_once("```compressed-json")
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0;
        let body = json!([
            {"type":"heading","runs":[{"text":"Drawing"}]},
            {"type":"code","language":"auto","text":fence,"extension":{"untouched":true}}
        ]);
        let doc = json!({"areas":[],"notes":[
            {"id":"n","title":TITLE,"body":body,"links":["peer"],"tags":["external"],
             "created":17,"pinned":true,"extension":{"revision":3}},
            {"id":"peer","links":["n"]}
        ]});
        std::fs::write(&path, doc.to_string()).unwrap();
        (dir, Store::open(&path, None).unwrap())
    }

    fn drawing(label: &str) -> Value {
        json!({"type":"drawing","presentation":"drawing","sourceFormat":"excalidraw",
        "board":{"version":2,"elements":[
           {"type":"text","id":"label","text":label,"x":1,"y":2,"w":72,"h":28}
        ]}})
    }

    #[test]
    fn drawing_edits_recover_against_an_inflight_save_and_undo_to_the_exact_source() {
        let (_dir, mut file) = open();
        let layout = Layout::capture(&file.file.maps);
        let store = &mut file.store;
        let path = store.path().to_owned();
        let original = store.editor_note("n").unwrap().clone();
        let source = items(&original["body"]);
        let mut body = source.to_vec();
        body.push(drawing("#First"));
        store.edit_note("n", TITLE, &body).unwrap();
        let mut writer = store.clone();
        *body.last_mut().unwrap() = drawing("#Second");
        store.edit_note("n", TITLE, &body).unwrap();
        assert_eq!(
            writer.public_note("n").unwrap()["tags"],
            json!(["first", "external"])
        );
        writer.save(&layout).unwrap();
        store.acknowledge(writer).unwrap();
        assert_eq!(store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
        drop(file);

        let mut restored = Store::open(&path, None).unwrap();
        let store = &mut restored.store;
        assert!(store.recovered(), "{:?}", store.recovery_warning());
        let note = store.editor_note("n").unwrap();
        assert_eq!(items(&note["body"]), body);
        assert_eq!(note["tags"], json!(["second", "external"]));
        assert_eq!(note["plain"], editor_plain(&body));
        for key in [
            "id",
            "title",
            "links",
            "created",
            "pinned",
            "extension",
            "type",
        ] {
            assert_eq!(note.get(key), original.get(key), "{key}");
        }
        assert_eq!(store.public_links("peer").collect::<Vec<_>>(), ["n"]);
        store.flush(&layout).unwrap();

        // The editor publishes its original body on undo and the same
        // appended block on redo. Neither edit may duplicate the source.
        store.edit_note("n", TITLE, source).unwrap();
        assert_eq!(store.public_note("n").unwrap()["tags"], json!(["external"]));
        assert_eq!(items(&store.editor_note("n").unwrap()["body"]), source);
        store.edit_note("n", TITLE, &body).unwrap();
        *body.last_mut().unwrap() = drawing("#Third");
        store.edit_note("n", TITLE, &body).unwrap();
        store.flush(&layout).unwrap();
        let reopened = Store::open(&path, None).unwrap();
        let note = reopened.store.editor_note("n").unwrap();
        assert_eq!(items(&note["body"]), body);
        assert_eq!(note["tags"], json!(["third", "external"]));
        assert_eq!(note["links"], original["links"]);
    }

    #[test]
    fn oversized_scene_leaves_the_previous_overlay_and_recovery_intact() {
        let (_dir, mut file) = open();
        let layout = Layout::capture(&file.file.maps);
        let store = &mut file.store;
        let path = store.path().to_owned();
        Arc::get_mut(&mut store.original).unwrap().document["extra"] =
            Value::String("x".repeat(legacy_history::SIZE - 16 * 1024));
        store.save(&layout).unwrap();
        let mut body = items(&store.editor_note("n").unwrap()["body"]).to_vec();
        body.push(json!({"type":"paragraph","runs":[{"text":"Before"}]}));
        store.edit_note("n", TITLE, &body).unwrap();
        let before = store.editor_note("n").unwrap().clone();
        let large = drawing(&"x".repeat(9 * 1024));
        body.push(large.clone());
        assert_eq!(store.edit_note("n", TITLE, &body), Err(LARGE));
        assert_eq!(store.editor_note("n"), Some(&before));

        *body.last_mut().unwrap() = drawing("#Small");
        store.edit_note("n", TITLE, &body).unwrap();
        let saved = store.editor_note("n").unwrap().clone();
        assert_eq!(store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
        *body.last_mut().unwrap() = large;
        assert_eq!(store.edit_note("n", TITLE, &body), Err(LARGE));
        assert_eq!(store.editor_note("n"), Some(&saved));
        drop(file);
        let restored = Store::open(&path, None).unwrap();
        assert!(restored.store.recovered());
        assert_eq!(restored.store.editor_note("n"), Some(&saved));
    }
}

#[cfg(test)]
mod quick_tests {
    use super::*;

    #[test]
    fn quick_cursor_releases_its_weak_lease_and_expires_on_other_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let doc = json!({"areas":[],"notes":[{"id":"q","type":"quick"},{"id":"peer"}]});
        std::fs::write(&path, doc.to_string()).unwrap();
        let mut store = Store::open(&path, None).unwrap().store;
        let mut blocks = [
            new_quick_entry("🦉\nЛес").unwrap(),
            new_quick_entry("Тропа").unwrap(),
        ];
        store.edit_note("q", "Log", &blocks).unwrap();
        let index = store.original.index["q"];
        let first = Arc::as_ptr(&store.edits[&index]);
        blocks[1]["runs"][0]["text"] = "Тропа 2".into();
        store.edit_note("q", "Log", &blocks).unwrap();
        let cursor = store.quick_cursor.as_ref().unwrap();
        assert_eq!((cursor.row, cursor.byte), (1, "🦉\nЛес\n".len()));
        assert_eq!(Arc::as_ptr(&store.edits[&index]), first);
        assert_eq!(cursor.record.strong_count(), 1);
        let search = store.search_source();
        blocks[1]["runs"][0]["text"] = "Тропа 3".into();
        store.edit_note("q", "Log", &blocks).unwrap();
        assert_ne!(Arc::as_ptr(&store.edits[&index]), first);
        assert_eq!(
            search.public_note("q").unwrap()["plain"],
            "🦉\nЛес\nТропа 2"
        );
        store.set_link("q", "peer", true).unwrap();
        let stale = store.quick_cursor.as_ref().unwrap();
        assert!(!stale.matches(store.note("q").unwrap()));
        assert!(stale.record.upgrade().is_none());
        blocks[1]["runs"][0]["text"] = "Тропа 4".into();
        store.edit_note("q", "Log", &blocks).unwrap();
        assert_eq!(store.editor_note("q").unwrap()["links"], json!(["peer"]));
        store.add_quick_entry("q", "Новая запись").unwrap();
        assert!(
            !store
                .quick_cursor
                .as_ref()
                .unwrap()
                .matches(store.note("q").unwrap())
        );
        let mut next = quick_editor_body(store.editor_note("q").unwrap());
        next[1]["runs"][0]["text"] = "🦉".into();
        store.edit_note("q", "Log", &next).unwrap();
        assert_eq!(
            store.editor_note("q").unwrap()["plain"],
            "Новая запись\n🦉\nТропа 4"
        );
    }
}

#[cfg(test)]
mod tab_tests {
    use super::*;

    #[test]
    fn strokes_keep_cached_tints_and_stage_release_only_refreshes_its_page() {
        use crate::{
            board::Command,
            ink::{Ink, InkShape},
            p,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let data = json!({
            "areas":[{"id":"other","color":"#ffeedd"},
                {"id":"g","color":"#881144","grid":{"rows":1,"cols":2,"stages":["A","B"]}}],
            "notes":[{"id":"n","areaId":"g","slot":0,"color":"#224466"},{"id":"s","areaId":"other"}]
        });
        std::fs::write(&path, data.to_string()).unwrap();
        let mut opened = Store::open(&path, None).unwrap();
        let maps = &mut opened.file.maps;
        let board = &mut opened.file.board;
        let grid = maps[0].grids[0].id;
        let ink = Ink {
            id: 0,
            origin: p(5., 5.),
            shape: InkShape::Pen([p(0., 0.), p(90., 60.)].into()),
            style: Default::default(),
        };
        board.run(maps, 0, Command::Draw(ink)).unwrap();
        assert!(maps.iter().all(|m| !m.scene.tints_dirty));
        board
            .run(maps, 0, Command::DeleteStage(grid, 0, None))
            .unwrap();
        assert!(maps[0].scene.tints_dirty && !maps[1].scene.tints_dirty);
        opened.store.refresh_tints(maps);
        assert_eq!(maps[0].scene.nodes[0].inherited_tint, Some(0x224466));
        assert!(maps.iter().all(|m| !m.scene.tints_dirty));
        board.history(maps, false).unwrap();
        opened.store.refresh_tints(maps);
        assert_eq!(maps[0].scene.nodes[0].inherited_tint, Some(0x881144));
    }

    #[test]
    fn tab_art_is_scoped_to_the_active_space_and_live_parent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let project = |color: &str| {
            json!({
                "name":"Test", "areas":[{"id":"folder","color":color}],
                "notes":[
                    {"id":"custom", "type":"quick", "areaId":"folder",
                     "appearance":{"color":"#3fA018","icon":"lucide/flag"}},
                    {"id":"file", "type":"data","dataText":"1,2", "color":" #03f ",
                     "appearance":{"color":"#xxx","icon":"phosphor/robot"}},
                    {"id":"plain"}
                ]
            })
        };
        let document = json!({
            "version":3, "active":"one",
            "spaces": {"one":project("#ff0099"),"two":project("#224466")}
        });
        std::fs::write(&path, document.to_string()).unwrap();
        let first = Store::open(&path, None).unwrap().store;
        assert_eq!(first.tab_symbol("custom"), ("quick", Some("lucide/flag")));
        assert_eq!(first.tab_symbol("file"), ("data", Some("phosphor/robot")));
        assert_eq!(first.tab_symbol("plain"), ("text", None));
        assert_eq!(first.tab_color("custom", "folder"), 0x3fa018);
        assert_eq!(first.tab_color("file", "folder"), 0xff0099);
        assert_eq!(first.tab_color("file", ""), 0x0033ff);
        assert_eq!(first.tab_color("plain", ""), 0xb3b3b3);
        let second = first.switch("two").unwrap().store;
        assert_eq!(second.tab_color("file", "folder"), 0x224466);
        assert_eq!(first.tab_color("file", "folder"), 0xff0099);
    }
}
