//! A pin belongs to its public note, just like in the Go client. Store
//! only the fragment address, never text, pixels or an editor snapshot.
use super::*;
use crate::reading_fragments;

const FIELD: &str = "mapExcerpt";

// Missing from a checkpoint means unchanged. Explicitly clearing a pin
// must remove the property (Go also distinguishes absence from null).
#[derive(serde::Serialize, Deserialize)]
pub(super) enum Change {
    Set(Value),
    Clear,
}

impl Change {
    pub fn between(base: &Value, next: &Value) -> Option<Self> {
        (base.get(FIELD) != next.get(FIELD))
            .then(|| next.get(FIELD).cloned().map_or(Self::Clear, Self::Set))
    }

    pub fn apply(self, note: &mut Value) -> Result<()> {
        if legacy_note::private(note) {
            return Err(BAD_NOTE);
        }
        let fields = note.as_object_mut().ok_or(BAD_NOTE)?;
        match self {
            Self::Set(pref) => {
                // A user may have edited or moved the pinned paragraph after
                // picking it. Restoring a checkpoint requires a valid address,
                // not an exact match against the new body.
                if !valid_address(&pref) {
                    return Err(BAD_NOTE);
                }
                fields.insert(FIELD.into(), pref);
            }
            Self::Clear => {
                fields.shift_remove(FIELD);
            }
        }
        Ok(())
    }
}

fn valid_address(pref: &Value) -> bool {
    pref.as_object().is_some_and(|o| o.len() == 3)
        && pref["key"]
            .as_str()
            .is_some_and(|k| (1..=600).contains(&k.len()))
        && pref["path"]
            .as_str()
            .is_some_and(|p| (1..=80).contains(&p.len()))
        && matches!(
            pref["kind"].as_str(),
            Some("text" | "code" | "drawing" | "table" | "image")
        )
}

impl Store {
    pub fn set_map_excerpt(&mut self, id: &str, pref: Option<Value>) -> Result<()> {
        let current = self.public_note(id).ok_or(BAD_NOTE)?;
        crate::locked_note::validate(current)?;
        if let Some(p) = &pref
            && (!valid_address(p)
                || !reading_fragments::fragments(current)
                    .iter()
                    .any(|f| p["key"] == f.key && p["path"] == f.path && p["kind"] == f.kind))
        {
            return Err(BAD_NOTE);
        }
        if current.get(FIELD) == pref.as_ref() {
            return Ok(());
        }
        // A running checkpoint or save can still own the previous version.
        // Copy an edited record only when it is shared with a snapshot.
        let index = self.original.index[id];
        let change = pref.map_or(Change::Clear, Change::Set);
        if let Some(record) = Arc::make_mut(&mut self.edits).get_mut(&index) {
            change.apply(Arc::make_mut(record))?;
        } else {
            let mut record = self.original_note(index).clone();
            change.apply(&mut record)?;
            Arc::make_mut(&mut self.edits).insert(index, Arc::new(record));
        }
        // A display preference must not reorder tiles sorted by edit time.
        self.pending = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, Store, Layout, Value) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let note = json!({
            "id": "n", "title": "Title", "modified": 8, "bodyVersion": 1,
            "links": [], "tags": [], "plugin": {"custom": 9},
            "body": [
                {"type": "paragraph", "runs": [{"text": "first"}]},
                {"type": "paragraph", "runs": [{"text": "second"}]}
            ]
        });
        let pref = reading_fragments::fragments(&note)[1].preference();
        fs::write(&path, json!({"areas": [], "notes": [note]}).to_string()).unwrap();
        let opened = Store::open(&path, None).unwrap();
        let layout = Layout::capture(&opened.file.maps);
        (dir, opened.store, layout, pref)
    }

    #[test]
    fn pins_survive_editor_changes_and_an_older_save_finishing() {
        let (_dir, mut store, layout, pref) = setup();
        let original = store.note("n").unwrap().clone();
        let mut earlier = store.clone();
        store.set_map_excerpt("n", Some(pref.clone())).unwrap();
        assert_eq!(store.note("n").unwrap()["modified"], 8);
        assert_eq!(earlier.note("n").unwrap(), &original);
        earlier.save(&layout).unwrap();
        store.acknowledge(earlier).unwrap();
        assert!(store.changed(&layout));
        let body = original["body"].as_array().unwrap();
        store.edit_note("n", "Edited", &body[..1]).unwrap();
        // The text editor restores only text when undoing the edit.
        store.edit_note("n", "Title", body).unwrap();
        store.save(&layout).unwrap();
        let mut reopened = Store::open(store.path(), None).unwrap().store;
        let saved = reopened.note("n").unwrap();
        assert_eq!(saved[FIELD], pref);
        assert_eq!(saved["plugin"], original["plugin"]);
        assert_eq!(saved["body"], original["body"]);
        reopened.set_map_excerpt("n", Some(pref)).unwrap();
        assert!(!reopened.changed(&layout));
        reopened.set_map_excerpt("n", None).unwrap();
        reopened.save(&layout).unwrap();
        let saved = Store::open(store.path(), None).unwrap().store;
        assert!(saved.note("n").unwrap().get(FIELD).is_none());
    }

    #[test]
    fn invalid_or_outdated_fragment_choices_are_atomic() {
        let (_dir, mut store, layout, mut pref) = setup();
        let original = store.note("n").unwrap().clone();
        assert!(store.set_map_excerpt("unknown", None).is_err());
        pref["extra"] = "body".into();
        assert!(store.set_map_excerpt("n", Some(pref.clone())).is_err());
        pref.as_object_mut().unwrap().shift_remove("extra");
        pref["path"] = "body/0".into();
        assert!(store.set_map_excerpt("n", Some(pref)).is_err());
        assert!(store.set_map_excerpt("n", Some(Value::Null)).is_err());
        assert_eq!(store.note("n").unwrap(), &original);
        assert!(!store.changed(&layout));
    }

    #[test]
    fn interrupted_pin_edit_and_unpin_are_recovered() {
        let (_dir, mut store, layout, pref) = setup();
        let path = store.path().to_owned();
        store.set_map_excerpt("n", Some(pref.clone())).unwrap();
        // The key describes the original text. A later edit should retain
        // the address for the reader's path fallback, including on recovery.
        let body = json!([
            {"type":"paragraph","runs":[{"text":"first"}]},
            {"type":"paragraph","runs":[{"text":"second, revised"}]}
        ]);
        store
            .edit_note("n", "Title", body.as_array().unwrap())
            .unwrap();
        assert_eq!(store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
        drop(store);
        let mut recovered = Store::open(&path, None).unwrap().store;
        assert!(recovered.recovered());
        let n = recovered.note("n").unwrap();
        assert_eq!(n[FIELD], pref);
        assert_eq!(n["body"], body);
        recovered.save(&layout).unwrap();
        recovered.set_map_excerpt("n", None).unwrap();
        assert_eq!(recovered.checkpoint(&layout).unwrap(), Checkpoint::Staged);
        drop(recovered);
        let resumed = Store::open(&path, None).unwrap().store;
        assert!(resumed.recovered());
        assert!(resumed.note("n").unwrap().get(FIELD).is_none());
    }

    #[test]
    fn encrypting_a_pinned_note_leaves_no_public_address() {
        let (_dir, mut store, layout, pref) = setup();
        store.set_map_excerpt("n", Some(pref.clone())).unwrap();
        let password = "test-only-note-key";
        let mut sealed = store.protect_note("n", password, &layout).unwrap().store;
        let wrapper = sealed.note("n").unwrap();
        assert!(wrapper.get(FIELD).is_none());
        assert!(sealed.public_note("n").is_none());
        assert!(!fs::read_to_string(sealed.path()).unwrap().contains(FIELD));
        let unlocked = sealed.unlock("n", password).unwrap();
        assert_eq!(unlocked.editor_note().unwrap()[FIELD], pref);
        assert!(sealed.set_map_excerpt("n", Some(pref)).is_err());
        assert!(sealed.set_map_excerpt("n", None).is_err());
        assert!(!sealed.changed(&layout));
    }
}
