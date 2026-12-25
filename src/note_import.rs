//! Offline import. The picker supplies paths only to the reader. A preview
//! owns all of its bytes, so confirmation never reopens a changed file.
use crate::storage::fresh_id;
use serde_json::Value;
use std::path::PathBuf;
mod parse;
mod source;
pub(crate) use source::raster_type;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Folder,
    Zip,
    File,
    Files,
}

#[derive(Debug)]
pub struct Source {
    pub path: String,
    pub text: String,
    pub image: Option<String>,
    pub attachment: Option<Vec<u8>>,
}
#[derive(Debug)]
pub struct Input {
    pub name: String,
    pub files: Vec<Source>,
    pub skipped: usize,
}
#[derive(Debug)]
pub struct Parsed {
    pub notes: Vec<Document>,
    pub images: usize,
    pub skipped: usize,
    pub unresolved: usize,
}
#[derive(Debug)]
pub struct Document {
    pub path: String,
    pub note: Value,
    pub links: Vec<String>,
}

mod files;
use crate::{Pos, p, storage::timestamp_ms};
use serde_json::json;
use std::collections::{HashMap, HashSet};

const CANCELLED: &str = "Импорт отменён";
const LIMIT: &str = "Слишком много объектов. Выберите папку поменьше";
const BAD: &str = "Не удалось подготовить импорт";
const NO_FILES: &str = "Нет подходящих документов. Выберите Markdown, Excalidraw, CSV или TSV";
const MISSING: &str = "Папка назначения больше не доступна";

#[derive(Debug)]
pub struct Preview {
    pub name: String,
    pub notes: usize,
    pub folders: usize,
    pub images: usize,
    pub links: usize,
    pub attachments: usize,
    pub unresolved: usize,
    pub skipped: usize,
    pub sample: Vec<String>,
}

pub struct Batch {
    summary: Preview,
    areas: Vec<Value>,
    notes: Vec<Value>,
    parent: String,
    pub(crate) session: Option<ImportSession>,
}

/// A dragged batch belongs to one open workspace, even if a different
/// workspace is later opened from the same path with identical folder IDs.
#[derive(Clone)]
pub struct ImportSession(pub(crate) std::sync::Weak<()>);

fn label(name: &str, limit: usize) -> String {
    name.trim()
        .chars()
        .take(limit)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn folder(name: &str, parent: &str) -> Result<Value> {
    Ok(
        json!({"id":fresh_id()?,"name":label(name,80),"color":"#a7b9cf","mapStyle":"folder",
        "folderLayoutVersion":1,"parentId":(!parent.is_empty()).then_some(parent)}),
    )
}

// Each page owns a distinct coordinate system. Grid spacing stays independent
// of the size and depth of every other branch.
fn tile(i: usize, count: usize) -> Pos {
    let columns = ((count as f32 * 1.28).sqrt().ceil() as usize)
        .min(count)
        .max(1);
    let rows = count.div_ceil(columns);
    let width = columns.min(count - i / columns * columns);
    p(
        ((i % columns) as f32 - (width - 1) as f32 / 2.) * 164.,
        ((i / columns) as f32 - (rows - 1) as f32 / 2.) * 144.,
    )
}

impl Batch {
    /// Import a vault, export archive or selection of documents into a new map folder.
    pub fn read(paths: &[PathBuf], mode: Mode, at: Pos, cancel: &dyn Fn() -> bool) -> Result<Self> {
        Self::read_localized(
            paths,
            mode,
            at,
            &crate::i18n::Translator::new("ru", None),
            cancel,
        )
    }

    pub fn read_localized(
        paths: &[PathBuf],
        mode: Mode,
        at: Pos,
        language: &crate::i18n::Translator,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self> {
        let input = source::scan(paths, mode, cancel)?;
        let mut parsed = parse::convert(input.files, cancel)?;
        parsed.skipped += input.skipped;
        let name = language.format("Импорт · {s}", &[("s", &input.name)]);
        Self::layout(parsed, Some(&name), String::new(), at, cancel)
    }

    /// The folder's “Add files” action keeps loose files directly on that map.
    pub fn add_files(
        paths: &[PathBuf],
        parent: &str,
        at: Pos,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self> {
        let parsed = files::read(source::loose(paths, cancel)?, cancel)?;
        Self::layout(parsed, None, parent.to_owned(), at, cancel)
    }

    /// Dropping files onto a folder is never an instruction to open a project.
    /// Inspect the bytes from the same bounded read used to build the preview.
    pub fn dropped_files(
        paths: &[PathBuf],
        parent: &str,
        at: Pos,
        session: ImportSession,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self> {
        let parsed = files::prepare(source::loose(paths, cancel)?, true, cancel)?;
        let mut batch = Self::layout(parsed, None, parent.to_owned(), at, cancel)?;
        batch.session = Some(session);
        Ok(batch)
    }

    /// Only a single JSON dropped on the main surface can open a project.
    /// None delegates a recognized project to the regular workspace opener.
    /// A data document keeps the exact bytes that passed classification.
    pub fn dropped_json(
        path: &std::path::Path,
        at: Pos,
        session: ImportSession,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Option<Self>> {
        let item = source::loose_file(path, crate::legacy_history::ENVELOPE_SIZE, cancel)?;
        let project = match std::str::from_utf8(&item.1) {
            Ok(text) => files::workspace_json(text.trim_start_matches('\u{feff}'))?,
            Err(_) => {
                let text = files::decode(&item.1).ok_or(crate::legacy_grid::BAD_FORMAT)?;
                if files::workspace_json(&text)? {
                    // The workspace opener only accepts UTF-8.
                    return Err(crate::legacy_grid::BAD_FORMAT);
                }
                false
            }
        };
        if cancel() {
            return Err(CANCELLED);
        }
        if project {
            return Ok(None);
        }
        if item.1.len() > source::LOOSE_LIMIT {
            return Err(source::TOO_MUCH);
        }
        let parsed = files::read(vec![item], cancel)?;
        let mut batch = Self::layout(parsed, None, String::new(), at, cancel)?;
        batch.session = Some(session);
        Ok(Some(batch))
    }

    fn layout(
        parsed: Parsed,
        name: Option<&str>,
        parent: String,
        at: Pos,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self> {
        if parsed.notes.is_empty() {
            return Err(NO_FILES);
        }
        let mut summary = Preview {
            name: name.map(|s| label(s, 80)).unwrap_or_default(),
            notes: parsed.notes.len(),
            folders: 0,
            images: parsed.images,
            links: 0,
            attachments: 0,
            skipped: parsed.skipped,
            unresolved: parsed.unresolved,
            sample: Vec::new(),
        };
        let mut areas = Vec::new();
        if name.is_some() {
            areas.push(folder(&summary.name, &parent)?);
            areas[0]["anchor"] = json!({"x":at.x,"y":at.y});
        }
        let mut paths = HashMap::<String, usize>::new();
        let mut children = vec![Vec::<usize>::new()];
        let mut owners = Vec::with_capacity(parsed.notes.len());
        let mut counts = vec![0usize];
        for doc in &parsed.notes {
            if cancel() {
                return Err(CANCELLED);
            }
            let mut page = 0;
            if let Some((dir, _)) = doc.path.rsplit_once('/') {
                if name.is_none() {
                    return Err(BAD);
                }
                let mut offset = 0;
                for part in dir.split('/') {
                    let key = &dir[..offset + part.len()];
                    offset += part.len() + 1;
                    if let Some(&known) = paths.get(key) {
                        page = known;
                        continue;
                    }
                    if areas.len() >= 6000 {
                        return Err(LIMIT);
                    }
                    let index = areas.len();
                    let area = folder(
                        parse::clean_name(part),
                        areas[page]["id"].as_str().ok_or(BAD)?,
                    )?;
                    areas.push(area);
                    paths.insert(key.into(), index);
                    children[page].push(index);
                    page = index;
                    children.push(Vec::new());
                    counts.push(0);
                }
            }
            counts[page] += 1;
            owners.push(page);
            summary.links += doc.links.len();
            summary.attachments += doc.note["body"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|b| b["type"] == "attachment")
                .count();
            if summary.sample.len() < 4 {
                summary.sample.push(label(&doc.path, 128))
            }
        }
        summary.folders = areas.len().saturating_sub(1);
        let mut next = Vec::with_capacity(children.len());
        for (page, folders) in children.into_iter().enumerate() {
            counts[page] += folders.len();
            next.push(folders.len());
            for (i, child) in folders.into_iter().enumerate() {
                let pos = tile(i, counts[page]);
                areas[child]["anchor"] = json!({"x":pos.x,"y":pos.y});
            }
        }
        let now = timestamp_ms();
        let mut notes = Vec::with_capacity(summary.notes);
        for (doc, page) in parsed.notes.into_iter().zip(owners) {
            if cancel() {
                return Err(CANCELLED);
            }
            let i = next[page];
            next[page] += 1;
            let (owner, pos) = if name.is_some() {
                (
                    areas[page]["id"].as_str().ok_or(BAD)?,
                    tile(i, counts[page]),
                )
            } else {
                // The first loose file lands exactly under the pointer. A
                // short final row starts at the same x as the previous rows.
                let pos = at + p((i % 5) as f32 * 110., (i / 5) as f32 * 110.);
                if pos.x.abs() > 16_777_216. || pos.y.abs() > 16_777_216. {
                    return Err("Недостаточно места на краю карты");
                }
                (parent.as_str(), pos)
            };
            let mut note = doc.note;
            note["areaId"] = if owner.is_empty() {
                Value::Null
            } else {
                owner.into()
            };
            note["links"] = Value::Array(doc.links.into_iter().map(Value::String).collect());
            note["pinned"] = false.into();
            note["opens"] = 0.into();
            note["x"] = pos.x.into();
            note["y"] = pos.y.into();
            note["created"] = now.into();
            note["modified"] = now.into();
            notes.push(note);
        }
        if !at.x.is_finite()
            || !at.y.is_finite()
            || at.x.abs() > 16_700_000.
            || at.y.abs() > 16_700_000.
        {
            return Err("Недостаточно места на краю карты");
        }
        Ok(Self {
            summary,
            areas,
            notes,
            parent,
            session: None,
        })
    }
    pub fn preview(&self) -> &Preview {
        &self.summary
    }
    pub fn destination(&self) -> &str {
        self.areas
            .first()
            .and_then(|f| f["id"].as_str())
            .unwrap_or(&self.parent)
    }
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.notes.len(), self.areas.len())
    }
    pub(crate) fn insert(mut self, space: &mut Value) -> Result<()> {
        let areas = space["areas"].as_array_mut().ok_or(BAD)?;
        if !self.parent.is_empty()
            && !areas
                .iter()
                .any(|a| a["id"] == self.parent && !a["grid"].is_object())
        {
            return Err(MISSING);
        }
        if let Some(root) = self.areas.first_mut() {
            let names = areas
                .iter()
                .filter(|a| a["parentId"].as_str().unwrap_or_default().is_empty())
                .filter_map(|a| a["name"].as_str())
                .collect::<HashSet<_>>();
            let mut candidate = self.summary.name.clone();
            let mut k = 2;
            while names.contains(candidate.as_str()) {
                let suffix = format!(" · {k}");
                candidate = label(&self.summary.name, 80 - suffix.chars().count()) + &suffix;
                k += 1;
            }
            root["name"] = candidate.into();
        }
        areas.append(&mut self.areas);
        space["notes"]
            .as_array_mut()
            .ok_or(BAD)?
            .append(&mut self.notes);
        Ok(())
    }
}
