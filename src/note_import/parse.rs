//! Resolve references only against the chosen batch. Parse the note bodies
//! before publishing anything, using the editor's own search/tag summary.
mod drawing;
mod inline;
mod markdown;
mod references;
#[cfg(test)]
mod tests;

use super::{CANCELLED, Document, Parsed, Result, Source, fresh_id};
use references::{Index, filename};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

const TOO_LARGE: &str = "Слишком много блоков или ссылок. Разделите импорт на части";

struct Budget {
    // Limit the generated representation as well as input bytes. A tiny
    // image reference can occur thousands of times in a single document.
    image_bytes: usize,
    attachment_bytes: usize,
    scene_bytes: usize,
    href_bytes: usize,
    nodes: usize,
    images: usize,
    skipped: usize,
    unresolved: usize,
}

impl Budget {
    fn new() -> Self {
        Self {
            image_bytes: 32 << 20,
            attachment_bytes: 24 << 20,
            scene_bytes: 32 << 20,
            href_bytes: 32 << 20,
            nodes: 250_000,
            images: 0,
            skipped: 0,
            unresolved: 0,
        }
    }

    fn count(&mut self, n: usize) -> Result<()> {
        self.nodes = self.nodes.checked_sub(n).ok_or(TOO_LARGE)?;
        Ok(())
    }
}

struct Batch<'a> {
    files: &'a [Source],
    ids: Vec<String>,
    docs: Index<'a>,
    images: Index<'a>,
    attachments: Index<'a>,
}

struct Scope<'a> {
    batch: &'a Batch<'a>,
    path: &'a str,
    budget: &'a mut Budget,
    cancel: &'a dyn Fn() -> bool,
    seen: HashSet<usize>,
    links: Vec<String>,
}

impl Scope<'_> {
    fn check(&self) -> Result<()> {
        if (self.cancel)() {
            Err(CANCELLED)
        } else {
            Ok(())
        }
    }

    fn link(&mut self, address: &str, wiki: bool) -> Result<bool> {
        let Some(i) = self.batch.docs.resolve(address, self.path, wiki, true) else {
            return Ok(false);
        };
        if self.batch.files[i].path != self.path && self.seen.insert(i) {
            self.budget.count(1)?;
            self.links.push(self.batch.ids[i].clone());
        }
        Ok(true)
    }
}

fn extension(path: &str) -> &str {
    filename(path).rsplit_once('.').map_or("", |(_, ext)| ext)
}

fn supported(path: &str) -> bool {
    matches!(
        extension(path).to_ascii_lowercase().as_str(),
        "md" | "markdown" | "excalidraw" | "csv" | "tsv"
    )
}

/// Remove only the export suffix in display names. Keep paths intact in
/// the reference index, including the IDs distinguishing same-name pages.
pub(super) fn clean_name(name: &str) -> &str {
    static NOTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i) [0-9a-f]{32}(?:_all)?$").unwrap());
    NOTION
        .find(name)
        .map_or(name, |suffix| &name[..suffix.start()])
}

fn file_title(path: &str, drawing: bool) -> String {
    let name = filename(path);
    let mut stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    if drawing && extension(stem).eq_ignore_ascii_case("excalidraw") {
        stem = stem.rsplit_once('.').unwrap().0;
    }
    clean_name(stem)
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(500)
        .collect()
}

pub(super) fn convert(files: Vec<Source>, cancel: &dyn Fn() -> bool) -> Result<Parsed> {
    let mut batch = Batch {
        files: &files,
        ids: Vec::with_capacity(files.len()),
        docs: Index::default(),
        images: Index::default(),
        attachments: Index::default(),
    };
    let mut budget = Budget::new();
    for (i, file) in files.iter().enumerate() {
        if cancel() {
            return Err(CANCELLED);
        }
        if let Some(src) = file.image.as_deref() {
            if crate::canvas_exchange::raster_url(src).is_ok() {
                batch.images.insert(&file.path, i, false)?;
            }
        } else if file.attachment.is_some() {
            batch.attachments.insert(&file.path, i, false)?;
        } else if supported(&file.path) {
            batch.docs.insert(&file.path, i, true)?;
            batch.ids.push(fresh_id()?);
            continue;
        } else {
            budget.skipped += 1;
        }
        batch.ids.push(String::new());
    }
    let mut notes = Vec::with_capacity(files.len());
    for (file, id) in files.iter().zip(&batch.ids) {
        if id.is_empty() {
            continue;
        }
        let mut scope = Scope {
            batch: &batch,
            path: &file.path,
            budget: &mut budget,
            cancel,
            seen: HashSet::new(),
            links: Vec::new(),
        };
        scope.check()?;
        let lang = extension(&file.path).to_ascii_lowercase();
        let mut note = if matches!(lang.as_str(), "csv" | "tsv") {
            let mut note =
                crate::storage::import_data(&file_title(&file.path, false), &file.text, &lang)?;
            note["dataHasHeader"] = true.into();
            note
        } else {
            markdown::read(&mut scope, &file.text)?
        };
        note["id"] = id.as_str().into();
        notes.push(Document {
            path: file.path.clone(),
            note,
            links: scope.links,
        });
    }
    Ok(Parsed {
        notes,
        images: budget.images,
        skipped: budget.skipped,
        unresolved: budget.unresolved,
    })
}
