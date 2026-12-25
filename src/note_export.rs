//! An Obsidian vault prepared from one public snapshot. The directory
//! and ZIP publishers consume exactly the same bytes and relative paths.
use crate::storage::SearchSource;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};
mod assets;
mod markdown;
pub(crate) use assets::raster;
pub(crate) use markdown::credentials;
mod names;
mod publish;
use names::{Names, relative, safe};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Не удалось проверить структуру экспорта";
const LIMIT: &str = "Слишком большой экспорт. Выберите отдельную папку";
const CANCELLED: &str = "Экспорт отменён";
const ASSETS: &str = "_attachments";
const MAX_ENTRIES: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Folder,
    Zip,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub notes: usize,
    pub folders: usize,
    pub images: usize,
    pub attachments: usize,
    pub links: usize,
    pub skipped_protected: usize,
    pub redacted_credentials: usize,
    pub skipped_images: usize,
    pub omitted_drawings: usize,
}

pub struct Batch {
    name: String,
    directories: Vec<String>,
    files: Vec<(String, Vec<u8>)>,
    summary: Summary,
}
impl Batch {
    pub fn summary(&self) -> &Summary {
        &self.summary
    }
    pub fn write(
        &self,
        format: Format,
        destination: &Path,
        cancel: &dyn Fn() -> bool,
    ) -> Result<PathBuf> {
        publish::write(self, format, destination, cancel)
    }
}

pub struct Folder {
    pub id: String,
    pub name: String,
    pub depth: usize,
    parent: usize,
    end: usize,
    total: Summary,
}
impl Folder {
    pub fn summary(&self) -> Summary {
        self.total
    }
}

pub struct Source {
    records: SearchSource,
    encrypted: bool,
    folders: Vec<Folder>,
    notes: Vec<(String, usize)>,
}

fn named<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value.trim()
    }
}

impl Source {
    // Preorder means every subtree is one interval. Aggregate counts in
    // reverse once so changing scope does not rescan note bodies.
    pub(crate) fn new(
        records: SearchSource,
        encrypted: bool,
        name: &str,
        areas: &Value,
        rows: &[Value],
    ) -> Result<Self> {
        let mut children: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
        let areas = areas.as_array().ok_or(INVALID)?;
        let mut ids = HashSet::new();
        for area in areas {
            let id = area["id"].as_str().ok_or(INVALID)?;
            if id.is_empty() || !ids.insert(id) {
                return Err(INVALID);
            }
        }
        for area in areas {
            let parent = area["parentId"]
                .as_str()
                .filter(|s| ids.contains(s))
                .unwrap_or_default();
            let name = named(area["name"].as_str().unwrap_or_default(), "Папка");
            children
                .entry(parent)
                .or_default()
                .push((area["id"].as_str().ok_or(INVALID)?, name));
        }
        let mut folders = Vec::with_capacity(areas.len() + 1);
        let mut stack = vec![("", named(name, "Videron"), 0, 0)];
        let mut by_id = HashMap::new();
        while let Some((id, name, parent, depth)) = stack.pop() {
            let i = folders.len();
            by_id.insert(id, i);
            folders.push(Folder {
                id: id.into(),
                name: name.into(),
                parent,
                depth,
                end: i + 1,
                total: Summary::default(),
            });
            if let Some(rows) = children.remove(id) {
                stack.extend(
                    rows.into_iter()
                        .rev()
                        .map(|(id, name)| (id, name, i, depth + 1)),
                );
            }
        }
        if folders.len() != areas.len() + 1 {
            return Err(INVALID);
        }
        let mut notes = Vec::with_capacity(rows.len());
        for row in rows {
            let id = row["id"].as_str().ok_or(INVALID)?;
            let index = row["areaId"]
                .as_str()
                .and_then(|id| by_id.get(id))
                .copied()
                .unwrap_or_default();
            let total = &mut folders[index].total;
            if let Some(note) = records.public_note(id) {
                total.notes += 1;
                total.redacted_credentials += markdown::credentials(note);
                notes.push((id.to_owned(), index));
            } else {
                total.skipped_protected += 1
            }
        }
        for i in (1..folders.len()).rev() {
            let child = &folders[i];
            let (total, end, parent) = (child.total, child.end, child.parent);
            let f = &mut folders[parent];
            f.total.notes += total.notes;
            f.total.skipped_protected += total.skipped_protected;
            f.total.redacted_credentials += total.redacted_credentials;
            f.total.folders += total.folders + 1;
            f.end = f.end.max(end);
        }
        Ok(Self {
            records,
            encrypted,
            folders,
            notes,
        })
    }

    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }
    pub fn encrypted(&self) -> bool {
        self.encrypted
    }
    fn index(&self, folder: &str) -> Result<usize> {
        self.folders
            .iter()
            .position(|f| f.id == folder)
            .ok_or("Папка не найдена")
    }
    pub fn preview(&self, folder: &str) -> Result<Summary> {
        Ok(self.folders[self.index(folder)?].total)
    }
    pub fn zip_name(&self, folder: &str) -> Result<String> {
        Ok(names::archive_name(&self.folders[self.index(folder)?].name))
    }

    pub fn build(&self, folder: &str, consent: bool, cancel: &dyn Fn() -> bool) -> Result<Batch> {
        self.build_localized(
            folder,
            consent,
            &crate::i18n::Translator::new("ru", None),
            cancel,
        )
    }

    pub fn build_localized(
        &self,
        folder: &str,
        consent: bool,
        language: &crate::i18n::Translator,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Batch> {
        if cancel() {
            return Err(CANCELLED);
        }
        let root = self.index(folder)?;
        let f = &self.folders[root];
        let summary = f.total;
        if summary.notes == 0 {
            return Err("Нет доступных заметок для экспорта");
        }
        if self.encrypted && !consent {
            return Err("Подтвердите создание копии без шифрования");
        }
        if summary.notes + summary.folders > MAX_ENTRIES {
            return Err(LIMIT);
        }

        let mut names = Names::default();
        let mut directories = Vec::with_capacity(summary.folders + 1);
        let directory = |i: usize| i.checked_sub(root).ok_or(INVALID);
        // Keep the selected folder as the empty path while resolving parents.
        directories.push(String::new());
        for folder in &self.folders[root + 1..f.end] {
            if cancel() {
                return Err(CANCELLED);
            }
            let parent = directories.get(directory(folder.parent)?).ok_or(INVALID)?;
            directories.push(names.path(parent, &folder.name, "")?);
        }
        let mut docs = Vec::with_capacity(summary.notes);
        let mut targets = HashMap::with_capacity(summary.notes);
        let untitled = language.text("Без названия");
        for (id, index) in &self.notes {
            if !(root..f.end).contains(index) {
                continue;
            }
            if cancel() {
                return Err(CANCELLED);
            }
            let note = self.records.public_note(id).ok_or(INVALID)?;
            let title = named(note["title"].as_str().unwrap_or_default(), untitled);
            let parent = directories.get(directory(*index)?).ok_or(INVALID)?;
            let path = names.path(parent, title, ".md")?;
            targets.insert(id.as_str(), docs.len());
            docs.push((id, note, title, path));
        }
        directories.remove(0);
        let batch = Batch {
            name: safe(&f.name),
            directories,
            files: Vec::with_capacity(summary.notes),
            summary,
        };
        let mut ctx = Context {
            batch,
            names,
            images: HashMap::new(),
            cancel,
            source: "",
            omitted_credentials: language.text("*Учётные данные исключены*"),
            size: 0,
        };
        for &(id, note, title, ref path) in &docs {
            ctx.source = path;
            let mut md = markdown::serialize(note, title, &mut ctx)?;
            let start = ctx.batch.summary.links;
            let mut seen = HashSet::new();
            for dest in note["links"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if dest == id || !seen.insert(dest) {
                    continue;
                }
                let Some(&j) = targets.get(dest) else {
                    continue;
                };
                ctx.check()?;
                if ctx.batch.summary.links == start {
                    md.push_str("\n\n## ");
                    md.push_str(language.text("Связанные заметки"));
                    md.push_str("\n\n")
                }
                let label = markdown::label(docs[j].2);
                let link = relative(path, &docs[j].3);
                ctx.limit(md.len() + label.len() + link.len() + 8)?;
                md.push_str(&format!("- [{label}]({link})\n"));
                ctx.batch.summary.links += 1;
            }
            if !md.ends_with('\n') {
                md.push('\n')
            }
            ctx.add(path.clone(), md.into_bytes())?;
        }
        ctx.check()?;
        Ok(ctx.batch)
    }
}

struct Context<'a> {
    omitted_credentials: &'a str,
    batch: Batch,
    names: Names,
    images: HashMap<[u8; 32], String>,
    cancel: &'a dyn Fn() -> bool,
    source: &'a str,
    size: usize,
}
impl Context<'_> {
    fn omit_drawing(&mut self) {
        self.batch.summary.omitted_drawings += 1
    }
    fn check(&self) -> Result<()> {
        if (self.cancel)() {
            Err(CANCELLED)
        } else {
            Ok(())
        }
    }
    fn limit(&self, len: usize) -> Result<()> {
        if len > 64 << 20 || self.size.saturating_add(len) > 128 << 20 {
            Err(LIMIT)
        } else {
            Ok(())
        }
    }
    fn add(&mut self, path: String, data: Vec<u8>) -> Result<()> {
        self.limit(data.len())?;
        if self.batch.files.len() + self.batch.directories.len() >= MAX_ENTRIES {
            return Err(LIMIT);
        }
        self.size += data.len();
        self.batch.files.push((path, data));
        Ok(())
    }
}
