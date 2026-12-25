//! One immutable version, without a password, vault key or editor handle.
use super::{BAD_NOTE, PrivateNote, Result, SearchSource, Store};
use crate::ai_copy;
use serde_json::Value;
use std::sync::Arc;

pub struct CopySource {
    id: String,
    source: SearchSource,
    unlocked: Option<Arc<Value>>,
}

impl Store {
    pub fn copy_source(&self, id: &str, private: Option<&PrivateNote>) -> Result<CopySource> {
        let source = self.search_source();
        let unlocked = if source.public_note(id).is_some() {
            None
        } else {
            let note = private.ok_or(BAD_NOTE)?;
            let sealed = self.note(id)?["sealed"].as_str().ok_or(BAD_NOTE)?;
            if note.id() != id || !note.access.matches(self, id, sealed) {
                return Err(BAD_NOTE);
            }
            Some(note.record.clone())
        };
        Ok(CopySource {
            id: id.into(),
            source,
            unlocked,
        })
    }
}

impl CopySource {
    pub fn prepare(&self, rich: bool, cancel: &dyn Fn() -> bool) -> Result<ai_copy::Copy> {
        let value = self
            .unlocked
            .as_deref()
            .or_else(|| self.source.public_note(&self.id))
            .ok_or(BAD_NOTE)?;
        ai_copy::prepare(value, rich, cancel)
    }

    pub fn current(&self, store: &Store, private: Option<&PrivateNote>) -> bool {
        if !Arc::ptr_eq(&self.source.original.session, &store.original.session) {
            return false;
        }
        // For public notes the worker receives the visible snapshot, which
        // can differ from the on-disk language of a built-in example.
        let Some(old) = &self.unlocked else {
            return self.source.public_note(&self.id).is_some_and(|before| {
                store
                    .search_source()
                    .public_note(&self.id)
                    .is_some_and(|now| std::ptr::eq(before, now))
            });
        };
        let Some(i) = self.source.original.index.get(&self.id) else {
            return false;
        };
        let original = self
            .source
            .edits
            .get(i)
            .map(Arc::as_ref)
            .unwrap_or_else(|| &self.source.original.space()["notes"][*i]);
        store
            .note(&self.id)
            .is_ok_and(|v| std::ptr::eq(original, v))
            && private.is_some_and(|note| Arc::ptr_eq(&note.record, old))
    }
}
