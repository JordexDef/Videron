//! Library and note creation operations. Only a file path chosen by the local
//! caller is ever opened here.
use super::*;
use std::collections::HashSet;

const BAD_NAME: &str = "Введите название от 1 до 80 символов";
const UNAVAILABLE: &str = "Пространство недоступно";
const NOT_EMPTY: &str = "Для нового пространства выберите пустую папку";
const RANDOM: &str = "Не удалось создать идентификатор";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpaceInfo {
    /// Empty only for a standalone workspace.
    pub id: String,
    pub name: String,
    pub notes: usize,
    /// Map folders, including nested folders but excluding grids.
    pub folders: usize,
}

fn name(raw: &str) -> Result<&str> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(BAD_NAME);
    }
    Ok(name)
}

fn info(id: &str, space: &Value) -> SpaceInfo {
    let name = space["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(match id {
            "personal" => "Личное",
            "demo" => "Пример карты",
            "" => "Пространство",
            _ => id,
        });
    SpaceInfo {
        id: id.into(),
        name: name.into(),
        notes: space["notes"].as_array().map_or(0, Vec::len),
        folders: space["areas"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|area| !area["grid"].is_object())
            .count(),
    }
}

fn inline(doc: &Value, id: &str) -> bool {
    let space = &doc["spaces"][id];
    !matches!(id, "" | "__proto__" | "constructor" | "prototype")
        && (doc["version"] == 3 || matches!(id, "personal" | "demo"))
        && space.get("folder").is_none()
        && space.get("vault").is_none()
        && space["encrypted"] != true
        && space["notes"].is_array()
        && space["areas"].is_array()
}

fn blank(name: &str) -> Value {
    json!({"name": name, "notes": [], "areas": []})
}

pub(crate) fn new_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| RANDOM)?;
    bytes[6] = 0x40 | (bytes[6] & 0x0f);
    bytes[8] = 0x80 | (bytes[8] & 0x3f);
    Ok(bytes
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let sep = if matches!(i, 4 | 6 | 8 | 10) { "-" } else { "" };
            format!("{sep}{b:02x}")
        })
        .collect())
}

fn insert_blank(doc: &mut Value, name: &str) -> Result<()> {
    // IDs participate in the namespace for remembered note keys. Even when
    // deleting the last space, never re-use "personal" or the removed ID.
    let id = new_id()?;
    if doc["spaces"].get(&id).is_some() {
        return Err(RANDOM);
    }
    doc["spaces"][&id] = blank(name);
    doc["active"] = id.into();
    Ok(())
}

// Existing map links use the materialized tag list, not the paragraph text.
pub(super) fn note_tags(title: &str, plain: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    // Tags and URL exclusions cannot span LF. Avoid scanning every URL
    // and every Unicode word in an entire journal for a few tagged entries.
    [title, plain]
        .into_iter()
        .filter(|text| text.contains('#'))
        .flat_map(|text| text.split('\n'))
        .filter(|line| line.contains('#'))
        .flat_map(crate::note_tags::matches)
        .map(|(_, tag)| tag)
        .filter(|tag| seen.insert(tag.clone()))
        .collect()
}

#[derive(Clone, Copy)]
pub(super) enum Initial<'a> {
    Text(&'a str),
    #[cfg(feature = "desktop")]
    Extension(&'a str),
    Checklist,
    Canvas(&'a str),
    Quick(&'a str),
    Data(&'a str, &'a str),
}

pub(super) fn note_text(text: &str) -> Result<String> {
    if text.encode_utf16().count() > 256 * 1024 || text.contains('\0') {
        return Err("Недопустимый текст или превышен лимит в 262 144 символа");
    }
    Ok(if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    })
}

pub(super) fn text_paragraphs(plain: &str) -> Result<Vec<Value>> {
    let mut body = Vec::new();
    if !plain.is_empty() {
        for line in plain.split('\n') {
            if body.len() >= 4096 {
                return Err("Слишком много абзацев. Максимум 4096");
            }
            let runs = if line.is_empty() {
                vec![]
            } else {
                vec![json!({"text":line})]
            };
            body.push(json!({"type":"paragraph","runs":runs}));
        }
    }
    Ok(body)
}

/// Kinds offered when inserting directly into a grid or a stage track.
/// Data carries a language, and text can carry an initial paragraph.
#[derive(Clone, Copy, Debug)]
pub enum CellKind<'a> {
    Text(&'a str),
    Canvas,
    Quick,
    Data(&'a str),
    Checklist,
}

pub(super) struct Insert<'a> {
    title: &'a str,
    initial: Initial<'a>,
    area: Option<&'a str>,
    slot: Option<usize>,
    at: crate::Pos,
}

impl Insert<'_> {
    pub(super) fn record(self, space: &Value) -> Result<Value> {
        let Self {
            title,
            initial,
            area,
            slot,
            at: crate::Pos { x, y },
        } = self;
        match initial {
            // The extension API uses JavaScript string length. Keep the native
            // editor's existing title limit for all other creation paths.
            #[cfg(feature = "desktop")]
            Initial::Extension(_) => {
                if title.encode_utf16().count() > 512 || title.contains(['\r', '\n', '\0']) {
                    return Err("Название должно занимать одну строку до 512 символов");
                }
            }
            _ => check_note_title(title)?,
        }
        if !x.is_finite() || !y.is_finite() || x.abs() > 16_777_216. || y.abs() > 16_777_216. {
            return Err("Координаты заметки выходят за допустимые границы карты");
        }
        if let Some(id) = area
            && !space["areas"]
                .as_array()
                .ok_or(BAD)?
                .iter()
                .any(|a| a["id"] == id && a["grid"].is_object() == slot.is_some())
        {
            return Err("Папка недоступна");
        }
        // Match Go's plain-text insertion path, including blank paragraphs.
        let plain = match initial {
            Initial::Text(text) | Initial::Canvas(text) => note_text(text)?,
            #[cfg(feature = "desktop")]
            Initial::Extension(text) => note_text(text)?,
            Initial::Quick(text) => quick::normalize(text)?,
            Initial::Checklist | Initial::Data(..) => String::new(),
        };
        let now = timestamp_ms();
        let mut body = Vec::new();
        if matches!(initial, Initial::Checklist) {
            body.push(json!({"type":"paragraph","listStyle":"task","runs":[]}));
        } else if matches!(initial, Initial::Quick(_)) {
            if !plain.is_empty() {
                body.push(quick::entry(&plain, now)?);
            }
        } else {
            body = text_paragraphs(&plain)?;
        }
        let mut note = json!({
            "id":new_id()?, "title":title, "bodyVersion":1, "tags":note_tags(title, &plain),
            "links":[], "weight":plain.encode_utf16().count(), "x":x, "y":y,
            "pinned":false, "areaId":area, "opens":0, "created":now, "modified":now
        });
        if let Some(slot) = slot {
            note["slot"] = slot.into();
        }
        if matches!(initial, Initial::Canvas(_)) {
            // Go requires a body array on every note, but the editable canvas
            // lives solely in board. Keep any supplied text in a rich frame.
            let mut elements = Vec::new();
            if !body.is_empty() {
                elements.push(json!({
                    "id":new_id()?, "type":"text", "x":0, "y":0, "w":420,
                    "h":32 + body.len() * 28, "fontSize":18, "text":plain, "body":body
                }));
                note["weight"] = (plain.encode_utf16().count() + 32).into();
            }
            note["type"] = "canvas".into();
            note["board"] = json!({"version":2, "elements":elements});
            note["body"] = json!([]);
        } else {
            if matches!(initial, Initial::Quick(_)) {
                note["type"] = "quick".into();
                note["appearance"] = json!({"icon":"phosphor/lightning"});
            }
            note["body"] = Value::Array(body);
        }
        note["plain"] = plain.into();
        if let Initial::Data(text, language) = initial {
            data::initialize(&mut note, text, language)?;
        }
        Ok(note)
    }
}

pub(super) enum Edit<'a> {
    #[cfg(feature = "desktop")]
    Import(Box<crate::note_import::Batch>),
    #[cfg(feature = "desktop")]
    Paste(Vec<Value>),
    #[cfg(feature = "desktop")]
    RemoveImport(&'a super::UndoImport),
    Switch(&'a str),
    Create(&'a str),
    Rename(&'a str, &'a str),
    Delete(&'a str),
    Note(Insert<'a>),
    Demo,
}

fn active_record(doc: &mut Value) -> Result<&mut Value> {
    match doc["active"].as_str().map(str::to_owned) {
        Some(id) => doc["spaces"].get_mut(&id).ok_or(UNAVAILABLE),
        None => Ok(doc),
    }
}
/// Keep the fallback logic identical for ordinary deletion and extraction
/// into a folder. Moving the original Value avoids cloning large attachments.
pub(super) fn take_inline(doc: &mut Value, id: &str) -> Result<Value> {
    if !inline(doc, id) {
        return Err(UNAVAILABLE);
    }
    if doc["active"] == id {
        let fallback = doc["spaces"]
            .as_object()
            .ok_or(BAD)?
            .keys()
            .find(|k| k.as_str() != id && inline(doc, k))
            .cloned();
        if let Some(other) = fallback {
            doc["active"] = other.into();
        } else {
            insert_blank(doc, "Личное")?;
        }
    }
    doc["version"] = 3.into();
    doc["spaces"]
        .as_object_mut()
        .ok_or(BAD)?
        .shift_remove(id)
        .ok_or(UNAVAILABLE)
}

impl Edit<'_> {
    pub(super) fn apply(self, doc: &mut Value) -> Result<()> {
        match self {
            #[cfg(feature = "desktop")]
            Self::Import(batch) => return batch.insert(active_record(doc)?),
            #[cfg(feature = "desktop")]
            Self::Paste(notes) => {
                active_record(doc)?["notes"]
                    .as_array_mut()
                    .ok_or(BAD)?
                    .extend(notes);
                return Ok(());
            }
            #[cfg(feature = "desktop")]
            Self::RemoveImport(undo) => return undo.remove(active_record(doc)?),
            Self::Note(insert) => {
                let space = active_record(doc)?;
                let record = insert.record(space)?;
                space["notes"].as_array_mut().ok_or(BAD)?.push(record);
                return Ok(());
            }
            Self::Rename("", raw) if doc.get("spaces").is_none() => {
                doc["name"] = name(raw)?.into();
                return Ok(());
            }
            _ if !doc["spaces"].is_object() => return Err(UNAVAILABLE),
            Self::Switch(id) | Self::Rename(id, _) if !inline(doc, id) => {
                return Err(UNAVAILABLE);
            }
            Self::Switch(id) => {
                doc["active"] = id.into();
                return Ok(());
            }
            Self::Create(raw) => insert_blank(doc, name(raw)?)?,
            Self::Rename(id, raw) => doc["spaces"][id]["name"] = name(raw)?.into(),
            Self::Delete(id) => {
                take_inline(doc, id)?;
                if id == "demo" {
                    doc["demoHidden"] = true.into();
                }
            }
            Self::Demo => {
                if doc["spaces"].get("demo").is_some() || doc["demoHidden"] == true {
                    return Err(UNAVAILABLE);
                }
                let mut demo = parse(include_bytes!("../fixtures/legacy.space"))?["space"].take();
                demo.as_object_mut().ok_or(BAD)?.shift_remove(MARKER);
                demo["name"] = "Пример карты".into();
                doc["spaces"]["demo"] = demo;
                doc["active"] = "demo".into();
            }
        }
        doc["version"] = 3.into();
        Ok(())
    }
}

impl Store {
    /// Create once. The caller must distinguish a missing file from any
    /// unreadable, locked or corrupt library, which must never be replaced.
    pub fn create_personal(path: &Path) -> Result<OpenFile> {
        let document = json!({
            "version":3, "active":"personal", "spaces":{"personal":blank("Личное")},
            "plugins":[],
            "view":{"labels":true,"links":true,"grid":true,"reading":true,"manualLayout":false}
        });
        let path = legacy_history::checked_path(path)?;
        let bytes = serde_json::to_vec(&document).map_err(|_| BAD)?;
        atomic_file::write(&path, &bytes, None)?;
        Self::project(path, &bytes, &bytes, None, None)
    }

    /// Like Go's workspacestore.Create, initialize a lineage without a head.
    /// The first subsequent edit writes both the base and the child revision.
    pub fn create_workspace(path: &Path, raw: &str, password: Option<&str>) -> Result<OpenFile> {
        let name = name(raw)?;
        let path = legacy_history::checked_path(path)?;
        if path.file_name().is_none_or(|s| s != "Videron.space") {
            return Err("Файл пространства должен называться Videron.space");
        }
        let dir = path.parent().ok_or(legacy_history::UNSAFE)?;
        legacy_history::Directory::root(dir)?;
        if std::fs::read_dir(dir)
            .map_err(|_| "Не удалось прочитать папку")?
            .next()
            .is_some()
        {
            return Err(NOT_EMPTY);
        }
        let key = password.map(Key::new).transpose()?.map(Arc::new);
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| RANDOM)?;
        let lineage: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut space = blank(name);
        space[MARKER] = json!({"lineage":lineage});
        if let Some(key) = key {
            let raw = Zeroizing::new(serde_json::to_vec(&space).map_err(|_| BAD)?);
            let sealed = key.seal(SPACE, "", &raw)?;
            atomic_file::write(&path, sealed.as_bytes(), None)?;
            Self::project(path, sealed.as_bytes(), &raw, Some(SPACE), Some(key))
        } else {
            let document = json!({"format":SPACE,"version":1,"space":space});
            let bytes = serde_json::to_vec(&document).map_err(|_| BAD)?;
            atomic_file::write(&path, &bytes, None)?;
            Self::project(path, &bytes, &bytes, None, None)
        }
    }

    /// External links stay in the document. Never follow or edit them using
    /// an ID from this list, even if a link also contains an inline payload.
    pub fn catalog(&self) -> Vec<SpaceInfo> {
        let doc = &self.original.document;
        doc["spaces"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(id, _)| inline(doc, id))
            .map(|(id, space)| {
                if self.active() == Some(id.as_str()) {
                    self.current_space()
                } else {
                    info(id, space)
                }
            })
            .collect()
    }

    pub fn spaces(&self) -> Vec<(String, String)> {
        self.catalog().into_iter().map(|s| (s.id, s.name)).collect()
    }

    fn current_record(&self) -> &Value {
        let doc = &self.original.document;
        if let Some(id) = self.active() {
            &doc["spaces"][id]
        } else {
            doc
        }
    }

    pub fn current_space(&self) -> SpaceInfo {
        let mut current = info(self.active().unwrap_or_default(), self.current_record());
        current.notes -= self.removed.len();
        current
    }

    pub(super) fn create_on_map(
        &self,
        title: &str,
        initial: Initial<'_>,
        folder: Option<&str>,
        x: f32,
        y: f32,
    ) -> Result<OpenFile> {
        self.change_space(Edit::Note(Insert {
            title,
            initial,
            area: folder,
            slot: None,
            at: crate::p(x, y),
        }))
    }

    /// The slot and the new note are committed in the same revision. As with
    /// the other create methods, flush layout changes before calling this.
    pub fn create_in_cell(
        &self,
        title: &str,
        kind: CellKind<'_>,
        folder: Option<&str>,
        grid: u64,
        slot: usize,
    ) -> Result<OpenFile> {
        let layout = self
            .saved_layout
            .as_deref()
            .unwrap_or(&self.original.layout);
        let at = layout.vacant_cell(folder, grid, slot)?;
        // Resolve against the original namespace, even if a save has just
        // assigned a disk UUID to this grid or removed an earlier area.
        let area = self.grid_metric_id(grid);
        let initial = match kind {
            CellKind::Text(text) => Initial::Text(text),
            CellKind::Canvas => Initial::Canvas(""),
            CellKind::Quick => Initial::Quick(""),
            CellKind::Data(language) => Initial::Data("", language),
            CellKind::Checklist => Initial::Checklist,
        };
        self.change_space(Edit::Note(Insert {
            title,
            initial,
            area: Some(&area),
            slot: Some(slot),
            at,
        }))
    }

    /// Append to the target map and return the validated, committed session.
    /// The caller can select its last node using the new persistent note ID.
    pub fn create_note(
        &self,
        title: &str,
        text: &str,
        folder: Option<&str>,
        x: f32,
        y: f32,
    ) -> Result<OpenFile> {
        self.create_on_map(title, Initial::Text(text), folder, x, y)
    }

    pub fn create_canvas(
        &self,
        title: &str,
        text: &str,
        folder: Option<&str>,
        x: f32,
        y: f32,
    ) -> Result<OpenFile> {
        self.create_on_map(title, Initial::Canvas(text), folder, x, y)
    }

    /// An empty quick note has no placeholder block. A multiline initial
    /// capture creates one entry, exactly as if added later from the map.
    pub fn create_quick_note(
        &self,
        title: &str,
        text: &str,
        folder: Option<&str>,
        x: f32,
        y: f32,
    ) -> Result<OpenFile> {
        self.create_on_map(title, Initial::Quick(text), folder, x, y)
    }

    pub fn create_data_note(
        &self,
        title: &str,
        text: &str,
        language: &str,
        folder: Option<&str>,
        x: f32,
        y: f32,
    ) -> Result<OpenFile> {
        self.create_on_map(title, Initial::Data(text, language), folder, x, y)
    }

    /// Persist the first empty task atomically with the new note.
    pub fn create_checklist(&self, folder: Option<&str>, x: f32, y: f32) -> Result<OpenFile> {
        self.create_on_map("", Initial::Checklist, folder, x, y)
    }

    pub fn demo_available(&self) -> bool {
        let doc = &self.original.document;
        self.library() && doc["spaces"].get("demo").is_none() && doc["demoHidden"] != true
    }

    pub fn add_demo(&self) -> Result<OpenFile> {
        self.change_space(Edit::Demo)
    }

    pub fn create_space(&self, name: &str) -> Result<OpenFile> {
        self.change_space(Edit::Create(name))
    }

    pub fn rename_space(&self, id: &str, name: &str) -> Result<OpenFile> {
        self.change_space(Edit::Rename(id, name))
    }

    pub fn delete_space(&self, id: &str) -> Result<OpenFile> {
        self.change_space(Edit::Delete(id))
    }

    pub fn switch(&self, id: &str) -> Result<OpenFile> {
        self.change_space(Edit::Switch(id))
    }

    /// Flush the current map before calling this. The fresh projection is
    /// validated before publication, including for a switch or active deletion.
    pub(super) fn change_space(&self, edit: Edit<'_>) -> Result<OpenFile> {
        // An open-time repair can be committed atomically with the catalogue
        // change. Pending user edits and recovery records still require a flush.
        if self.pending || self.journal.lock().map_err(|_| BAD)?.is_some() {
            return Err("Сначала сохраните изменения");
        }
        let workspace_edit = match &edit {
            Edit::Rename("", _) | Edit::Note(_) => true,
            #[cfg(feature = "desktop")]
            Edit::Import(_) | Edit::Paste(_) | Edit::RemoveImport(_) => true,
            _ => false,
        };
        if !self.library() && !workspace_edit {
            return Err(UNAVAILABLE);
        }
        if let Edit::Switch(id) = edit
            && self.active() == Some(id)
        {
            let current = if self.encrypted() {
                self.access().ok_or(LOCKED)?.reopen(&self.path)?
            } else {
                Self::open(&self.path, None)?
            };
            if current.store.digest != self.digest {
                return Err(legacy_history::CHANGED);
            }
            return Ok(current);
        }
        let layout = self
            .saved_layout
            .as_deref()
            .unwrap_or(&self.original.layout);
        let (_, fresh) = self.clone().commit(layout, true, Some(edit))?;
        fresh.ok_or(BAD)
    }
}
