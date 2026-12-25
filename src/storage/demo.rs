//! Read-only text for the built-in Go demo. References are the content fields
//! from frontend/data.js createDemo("ru"), createDemo("en") and the two
//! Russian examples that used an older palette. They contain no runtime IDs,
//! timestamps, coordinates, links or user preferences.
use super::Store;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, Weak},
};

const FIRST_LOOSE: usize = 23;
const COUNT: usize = FIRST_LOOSE + 4;
static SAMPLES: LazyLock<Vec<Value>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../fixtures/demo-v01-content.json"))
        .expect("bundled Videron sample texts")
});

fn uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn same_document(note: &Value, sample: &Value) -> bool {
    ["title", "plain", "bodyVersion", "tags", "body"]
        .iter()
        .all(|&key| {
            note.get(key)
                .is_some_and(|field| sample.get(key) == Some(field))
        })
}

type Rows = HashMap<usize, Arc<Value>>;

pub(super) struct Projection {
    original: Arc<Rows>,
    // A link or excerpt can change while the body still matches the demo.
    // Keep a stable snapshot per edited record for search and async copy.
    edited: Mutex<HashMap<usize, LocalizedEdit>>,
}

struct LocalizedEdit {
    source: Weak<Value>,
    visible: Arc<Value>,
}

fn localized(note: &Value, sample: &Value) -> Arc<Value> {
    let mut record = note.clone();
    for field in ["title", "plain", "body", "tags", "weight"] {
        record[field] = sample[field].clone();
    }
    Arc::new(record)
}

impl Store {
    /// Display only. The caller must take identity and metadata from the
    /// original record. Leave the working document, save queue and undo log
    /// alone. A subsequent user edit goes through the normal editor pipeline.
    pub fn demo_content(&self, id: &str, locale: &str) -> Option<&Value> {
        if self.active() != Some("demo") || self.original.index.len() < COUNT {
            return None;
        }
        let slot = *self.original.index.get(id)?;
        if slot >= COUNT {
            return None;
        }
        let samples = &*SAMPLES;
        let sample = &samples[slot];
        // v0.1 assigned the four ungrouped samples random UUIDs. Never infer
        // their identity from the title or a shifted slot. A pending deletion
        // does not shift any slots. editor_note rejects the deleted ID itself.
        if (sample["id"] != id && !(slot >= FIRST_LOOSE && uuid(id)))
            || samples[..FIRST_LOOSE].iter().enumerate().any(|(i, item)| {
                let key = item["id"].as_str().unwrap();
                self.original.index.get(key) != Some(&i)
            })
        {
            return None;
        }
        let note = self.editor_note(id)?;
        if note.get("type").is_some_and(|kind| kind != "text")
            || (self.edits.contains_key(&slot) && !same_document(note, self.original_note(slot)))
            || !["ru", "en", "legacy"]
                .iter()
                .filter_map(|&lang| sample.get(lang))
                .any(|reference| same_document(note, reference))
        {
            return None;
        }
        sample.get(if locale == "ru" { "ru" } else { "en" })
    }

    /// Keep a stable record identity for repeated searches in one language.
    /// Edits made since switching language always win over the projection.
    pub(super) fn projected_edits(&self) -> Arc<HashMap<usize, Arc<Value>>> {
        let Some(samples) = &self.demo_projection else {
            return self.edits.clone();
        };
        if self.edits.is_empty() {
            return samples.original.clone();
        }
        let mut edits = self.edits.clone();
        let rows = Arc::make_mut(&mut edits);
        let mut cache = samples.edited.lock().unwrap_or_else(|e| e.into_inner());
        for (&slot, sample) in samples.original.iter() {
            let Some(current) = self.edits.get(&slot) else {
                rows.insert(slot, sample.clone());
                continue;
            };
            if let Some(entry) = cache.get(&slot)
                && entry.source.as_ptr() == Arc::as_ptr(current)
            {
                rows.insert(slot, entry.visible.clone());
                continue;
            }
            // Only project metadata-only edits of a still public sample.
            if let Some(id) = current["id"].as_str()
                && let Some(note) = self.editor_note(id)
                && note.get("type").is_none_or(|kind| kind == "text")
                && same_document(note, self.original_note(slot))
            {
                let visible = localized(note, sample);
                rows.insert(slot, visible.clone());
                cache.insert(
                    slot,
                    LocalizedEdit {
                        source: Arc::downgrade(current),
                        visible,
                    },
                );
            }
        }
        edits
    }

    /// Localize map labels, search and Markdown export together. Keep the
    /// original IDs, links, extensions and every durable layout field.
    pub fn project_demo_text(&mut self, maps: &mut [crate::folders::FolderMap], locale: &str) {
        if self.active() != Some("demo") || self.original.index.len() < COUNT {
            return;
        }
        let mut projected = HashMap::new();
        for node in maps.iter_mut().flat_map(|map| &mut map.scene.nodes) {
            if !node.locked
                && let Some(sample) = self.demo_content(&node.id, locale)
            {
                node.title = sample["title"].as_str().unwrap().to_owned();
                node.plain = sample["plain"].as_str().unwrap().to_owned();
                let slot = self.original.index[&node.id];
                let original = self.original_note(slot);
                if !same_document(original, sample) {
                    projected.insert(slot, localized(original, sample));
                }
            }
        }
        // Map search keys its live results on the public content revision.
        if !projected.is_empty() || self.demo_projection.is_some() {
            self.metrics.invalidate();
        }
        self.demo_projection = (!projected.is_empty()).then(|| {
            Arc::new(Projection {
                original: Arc::new(projected),
                edited: Mutex::default(),
            })
        });
    }
}

#[cfg(test)]
mod tests;
