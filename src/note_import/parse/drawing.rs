//! Decode the Obsidian envelope without interpreting its generated text as
//! additional notes, tags or links. Media comes only from the batch index.
use super::{Result, Scope, extension, filename};
use crate::canvas_exchange;
use base64::prelude::*;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::HashMap;

pub(super) struct Drawing<'a> {
    pub before: &'a str,
    pub after: &'a str,
    pub blocks: Vec<Value>,
}
struct Section<'a> {
    before: &'a str,
    metadata: &'a str,
    after: &'a str,
    scene: &'a str,
    compressed: bool,
}

fn heading(line: &str) -> Option<&str> {
    line.trim_end()
        .strip_prefix("## ")
        .or_else(|| line.trim_end().strip_prefix("# "))
}

fn section<'a>(path: &str, text: &'a str) -> Option<Section<'a>> {
    if extension(path).eq_ignore_ascii_case("excalidraw") {
        return Some(Section {
            before: "",
            metadata: "",
            after: "",
            scene: text,
            compressed: false,
        });
    }
    let named = path
        .rsplit_once('.')
        .is_some_and(|(stem, _)| extension(stem).eq_ignore_ascii_case("excalidraw"));
    if !named
        && !text
            .strip_prefix("---\n")
            .and_then(|s| s.split_once("\n---\n"))
            .is_some_and(|(meta, _)| {
                meta.lines().any(|line| {
                    line.split_once(':').is_some_and(|(k, _)| {
                        k.trim_end().eq_ignore_ascii_case("excalidraw-plugin")
                    })
                })
            })
    {
        return None;
    }
    let mut metadata = None;
    let mut drawing = None;
    let mut fence = None;
    let mut offset = 0;
    for row in text.split_inclusive('\n') {
        let from = offset;
        offset += row.len();
        let line = row.trim_end();
        if let Some((marker, count, start, format)) = fence {
            if line.len() >= count && line.bytes().all(|c| c == marker) {
                if let Some((heading, compressed)) = format {
                    let before = text[..metadata.unwrap_or(heading)].trim_end();
                    let before = if before == "%%" {
                        ""
                    } else {
                        before.strip_suffix("\n%%").unwrap_or(before)
                    };
                    let after = &text[offset..];
                    let after = if after
                        .lines()
                        .next()
                        .is_some_and(|line| line.trim_end() == "%%")
                    {
                        after.split_once('\n').map_or("", |(_, suffix)| suffix)
                    } else {
                        after
                    };
                    return Some(Section {
                        before,
                        metadata: &text[metadata.unwrap_or(heading)..heading],
                        after,
                        scene: text[start..from].trim(),
                        compressed,
                    });
                }
                fence = None;
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        let marker = line.as_bytes()[0];
        let count = line.bytes().take_while(|&b| b == marker).count();
        if matches!(marker, b'`' | b'~') && count >= 3 {
            let info = line[count..].trim();
            let format = drawing
                .take()
                .and_then(|i| match info.to_ascii_lowercase().as_str() {
                    "compressed-json" => Some((i, true)),
                    "json" => Some((i, false)),
                    _ => None,
                });
            fence = Some((marker, count, offset, format));
        } else {
            drawing = None;
            if let Some(label) = heading(line) {
                if label.eq_ignore_ascii_case("Drawing") {
                    drawing = Some(from)
                } else if [
                    "Excalidraw Data",
                    "Text Elements",
                    "Embedded Files",
                    "Element Links",
                ]
                .iter()
                .any(|key| label.eq_ignore_ascii_case(key))
                {
                    metadata.get_or_insert(from);
                }
            }
        }
    }
    None
}

/// Only resolve against the already approved batch. Duplicated file ids
/// with different targets are ambiguous, even if one of the files exists.
fn media<'a>(scope: &Scope<'_>, metadata: &'a str) -> HashMap<&'a str, Option<usize>> {
    let mut in_files = false;
    let mut files = HashMap::new();
    let mut fence = None;
    for line in metadata.lines() {
        let line = line.trim();
        if let Some((marker, count)) = fence {
            if line.len() >= count && line.bytes().all(|c| c == marker) {
                fence = None
            }
            continue;
        }
        if let Some(&marker @ (b'`' | b'~')) = line.as_bytes().first() {
            let count = line.bytes().take_while(|&b| b == marker).count();
            if count >= 3 {
                fence = Some((marker, count));
                continue;
            }
        }
        if let Some(name) = heading(line) {
            in_files = name.eq_ignore_ascii_case("Embedded Files");
            continue;
        }
        if !in_files {
            continue;
        }
        let Some((id, dest)) = line.split_once(':') else {
            continue;
        };
        let id = id.trim();
        if id.is_empty()
            || id.len() > 256
            || id
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        {
            continue;
        }
        let Some((address, wiki)) = super::inline::embedded_file(dest) else {
            continue;
        };
        let index = scope
            .batch
            .images
            .resolve(&address, scope.path, wiki, false);
        files
            .entry(id)
            .and_modify(|previous| {
                if *previous != index {
                    *previous = None
                }
            })
            .or_insert(index);
    }
    files
}

fn decode(scope: &mut Scope<'_>, section: &Section<'_>) -> Option<(Value, usize)> {
    let limit = (16 << 20).min(scope.budget.scene_bytes);
    let source = if section.compressed {
        Cow::Owned(canvas_exchange::compressed_scene(section.scene, limit).ok()?)
    } else {
        Cow::Borrowed(section.scene.trim_start_matches('\u{feff}'))
    };
    if source.len() > limit {
        return None;
    }
    scope.budget.scene_bytes -= source.len();
    let mut doc: Value = serde_json::from_str(&source).ok()?;
    drop(source);
    if doc["type"] != "excalidraw" || doc["version"] != 2 {
        return None;
    }
    let mut files = doc["files"].take();
    if !files.is_object() {
        files = json!({})
    }
    let metadata = media(scope, section.metadata);
    let mut remaining = scope.budget.image_bytes;
    let mut images = 0;
    let mut omitted = 0;
    let mut items = doc["elements"].take();
    let elements = items.as_array_mut()?;
    elements.retain(|element| {
        if element["isDeleted"] == true {
            return false;
        }
        let importable = match element["type"].as_str() {
            Some(kind) if canvas_exchange::basic_shape(kind) => true,
            Some("image") if element["customData"]["videronSheet"]["version"] == 1 => true,
            Some("image") => {
                let Some(id) = element["fileId"].as_str() else {
                    omitted += 1;
                    return false;
                };
                let acceptable =
                    |src: &&str| src.len() <= remaining && canvas_exchange::raster_url(src).is_ok();
                let bytes = if let Some(src) = files[id]["dataURL"].as_str().filter(acceptable) {
                    Some(src.len())
                } else if let Some(&Some(i)) = metadata.get(id)
                    && let Some(src) = scope.batch.files[i].image.as_deref().filter(acceptable)
                {
                    // A stale or external URL in the scene is not fetched. A
                    // matching local image may still exist in Embedded Files.
                    files[id] = json!({"dataURL":src});
                    Some(src.len())
                } else {
                    None
                };
                if let Some(len) = bytes {
                    images += 1;
                    remaining -= len;
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if !importable {
            omitted += 1
        }
        importable
    });
    if elements.is_empty() && omitted > 0 {
        return None;
    }
    doc["elements"] = items;
    doc["files"] = files;
    let board = canvas_exchange::import_doc(&doc).ok()?;
    scope.budget.image_bytes = remaining;
    scope.budget.images += images;
    Some((board, omitted))
}

pub(super) fn read<'a>(
    scope: &mut Scope<'_>,
    text: &'a str,
    original: &str,
) -> Result<Option<Drawing<'a>>> {
    let Some(section) = section(scope.path, text) else {
        return Ok(None);
    };
    let mut blocks = Vec::new();
    let message = if let Some((board, omitted)) = decode(scope, &section) {
        let mut block = json!({"type":"drawing","presentation":"drawing"});
        block["board"] = board;
        if omitted == 0 {
            block["sourceFormat"] = "excalidraw".into();
        }
        blocks.push(block);
        scope.budget.skipped += omitted;
        (omitted != 0)
            .then_some("Часть объектов не удалось отобразить. Исходный рисунок сохранён ниже.")
    } else {
        scope.budget.skipped += 1;
        Some("Не удалось открыть рисунок Excalidraw. Исходный файл сохранён ниже.")
    };
    if let Some(message) = message {
        blocks.push(json!({"type":"paragraph","runs":[{"text":message}]}));
        let mut attachment = json!({"type":"attachment","name":filename(scope.path)});
        attachment["data"] = BASE64_STANDARD.encode(original).into();
        blocks.push(attachment)
    }
    scope.check()?;
    Ok(Some(Drawing {
        before: section.before,
        after: section.after,
        blocks,
    }))
}
