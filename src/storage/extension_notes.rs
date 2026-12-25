//! Extension API v1. The host owns the selection and grants. Every request
//! resolves its ID again against the current public record, never a private
//! editor or a saved copy of the workspace.
use super::*;
use crate::folders::FolderMap;
use std::borrow::Cow;

#[cfg(test)]
mod tests;

const UNAVAILABLE: &str = "Выбранная заметка недоступна";
const MAX_READ: usize = 8 * 1024 * 1024;

fn items(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

// Legacy records can contain protected blocks without a sealed outer note.
// In that case even the cached plain text and tag index may contain secrets.
// Follow only editor containers, never arbitrary extension data.
pub(super) fn hidden(value: &Value) -> bool {
    legacy_note::private(value)
        || value["locked"] == true
        || value["isDeleted"] == true
        || value["folderPath"].as_str().is_some_and(|path| {
            !path.is_empty()
                && ["text", "label", "title", "name", "alt", "plain"]
                    .into_iter()
                    .any(|key| value[key].as_str().is_some_and(|s| s.contains(path)))
        })
        || value.get("board").is_some_and(hidden)
        || ["body", "elements", "runs", "strokes"]
            .into_iter()
            .any(|k| items(&value[k]).iter().any(hidden))
}

fn number(value: &Value, nonnegative: bool) -> Value {
    if value
        .as_f64()
        .is_some_and(|n| n.is_finite() && (!nonnegative || n >= 0.))
    {
        value.clone()
    } else {
        0.into()
    }
}

impl Store {
    /// Also true for a public quick note, which can be opened from a view.
    pub fn extension_visible(&self, id: &str) -> bool {
        self.note(id).is_ok_and(|note| !hidden(note))
    }

    fn extension_target(&self, id: &str) -> Result<(&Value, &'static str)> {
        let note = self.note(id).map_err(|_| UNAVAILABLE)?;
        if hidden(note) {
            return Err(UNAVAILABLE);
        }
        let kind = match note.get("type") {
            None => "text",
            Some(v) if v == "text" => "text",
            Some(v) if v == "canvas" => "canvas",
            Some(v) if v == "data" && note["dataText"].is_string() => "data",
            _ => return Err(UNAVAILABLE),
        };
        Ok((note, kind))
    }

    /// A quick note projects as text in metadata only.
    pub fn extension_note_type(&self, id: &str) -> Option<&'static str> {
        self.extension_target(id).ok().map(|(_, kind)| kind)
    }

    pub fn extension_snapshot(&self, maps: &[FolderMap]) -> Result<Value> {
        self.extension_snapshot_for(&Layout::capture(maps))
    }

    /// The window captures only placement. The host can project the visible
    /// records and encode the message on its worker without copying editors.
    pub fn extension_snapshot_for(&self, layout: &Layout) -> Result<Value> {
        let mut pending;
        // Use the writer's folder/grid identities, moves, renames and repairs.
        // Its layout patch needs every slot, including protected placeholders.
        let space = if layout == &self.original.layout && self.removed.is_empty() {
            self.original_space()
        } else {
            pending = json!({"areas":self.original_space()["areas"]});
            pending["notes"] = Value::Array(
                self.live_notes()
                    .map(|n| {
                        json!({
                            "id":n["id"], "areaId":n["areaId"], "slot":n["slot"],
                            "x":n["x"], "y":n["y"], "pinned":n["pinned"]
                        })
                    })
                    .collect(),
            );
            self.original
                .layout
                .apply_membership(layout, &mut pending, &self.removed)?;
            &pending
        };

        let areas = items(&space["areas"]);
        let area_ids: HashSet<_> = areas
            .iter()
            .filter(|a| !hidden(a))
            .filter_map(|a| a["id"].as_str())
            .collect();
        let area_id = |v: &Value| area_ids.get(v.as_str()?).copied();
        let areas: Vec<_> = areas
            .iter()
            .filter_map(|a| {
                let id = area_id(&a["id"])?;
                let color = a["color"]
                    .as_str()
                    .filter(|s| legacy_note::swatch(s).is_some());
                Some(
                    json!({"id":id, "name":a["name"].as_str().unwrap_or_default(),
                        "color":color, "parentId":area_id(&a["parentId"])}),
                )
            })
            .collect();
        let visible: HashSet<_> = self
            .live_notes()
            .filter(|n| !hidden(n))
            .filter_map(|n| n["id"].as_str())
            .collect();
        let mut notes = Vec::with_capacity(visible.len());
        for placement in items(&space["notes"]) {
            let id = placement["id"].as_str().ok_or(BAD_NOTE)?;
            if !visible.contains(id) {
                continue;
            }
            let note = self.note(id)?;
            let kind = match note["type"].as_str() {
                Some("canvas") => "canvas",
                Some("data") => "data",
                _ => "text",
            };
            let mut appearance = Value::Null;
            layout
                .appearance(id)
                .ok_or(BAD_NOTE)?
                .write(&mut appearance, None);
            let mut seen = HashSet::new();
            let links: Vec<_> = self
                .public_links(id)
                .filter(|id| visible.contains(id) && seen.insert(*id))
                .collect();
            notes.push(json!({
                "id":id, "title":legacy_note::display_title(note), "type":kind,
                "appearance":appearance, "tags":self.public_tags(id),
                "areaId":area_id(&placement["areaId"]), "pinned":placement["pinned"] == true,
                "opens":number(&note["opens"],true), "weight":number(&note["weight"],true),
                "x":number(&placement["x"],false), "y":number(&placement["y"],false),
                "links":links,
            }));
        }
        let mut result = json!({});
        result["notes"] = Value::Array(notes);
        result["areas"] = Value::Array(areas);
        Ok(result)
    }

    pub fn extension_read(&self, id: &str) -> Result<Value> {
        let (note, kind) = self.extension_target(id)?;
        let title = note["title"].as_str().unwrap_or_default();
        // Rebuild structured content from visible fields. The stored preview
        // can be abbreviated (data), stale, or include a local attachment path.
        let body = items(&note["body"]);
        let text = match kind {
            "data" => Cow::Borrowed(note["dataText"].as_str().ok_or(UNAVAILABLE)?),
            "canvas" if !items(&note["board"]["elements"]).is_empty() => {
                Cow::Owned(editor::board_plain(&note["board"]))
            }
            "text" if !body.is_empty() => Cow::Owned(editor::editor_plain(body)),
            _ => Cow::Borrowed(note["plain"].as_str().unwrap_or_default()),
        };
        if title
            .encode_utf16()
            .chain(text.encode_utf16())
            .take(MAX_READ + 1)
            .count()
            > MAX_READ
        {
            return Err("Эта заметка слишком велика для чтения расширением");
        }
        let mut result = json!({"id":id, "title":title, "type":kind});
        result["text"] = Value::String(text.into_owned());
        Ok(result)
    }

    /// Return the proposed body without publishing a change. The editor
    /// consumes the suffix as one undo step and persists through edit_note.
    pub fn extension_append_body(&self, id: &str, text: &str) -> Result<Vec<Value>> {
        let (note, kind) = self.extension_target(id)?;
        if kind != "text" || self.editor_note(id).is_none() {
            return Err("Добавить абзацы можно только в текстовую заметку");
        }
        if text.is_empty() {
            return Err("Некорректный запрос расширения");
        }
        let extra = catalog::text_paragraphs(&catalog::note_text(text)?)?;
        let old = items(&note["body"]);
        let mut body = Vec::with_capacity(old.len() + extra.len());
        if old.is_empty() {
            // Same representation as Editor::ordinary_body, including blank
            // lines in an old plain-only record.
            if let Some(plain) = note["plain"].as_str().filter(|s| !s.is_empty()) {
                body.extend(
                    plain
                        .split('\n')
                        .map(|line| json!({"type":"paragraph","runs":[{"text":line}]})),
                );
            }
        } else if old != [json!({"type":"paragraph","runs":[]})]
            && old != [json!({"type":"paragraph"})]
        {
            body.extend_from_slice(old);
        }
        body.extend(extra);
        Ok(body)
    }

    pub fn extension_create(
        &self,
        title: &str,
        text: &str,
        folder: Option<&str>,
        x: f32,
        y: f32,
    ) -> Result<OpenFile> {
        self.create_on_map(title, catalog::Initial::Extension(text), folder, x, y)
    }
}
