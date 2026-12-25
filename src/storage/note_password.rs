//! Note protection changes authenticate the current envelope even if an
//! unlocked editor, a session key or a remembered device key is available.
use super::*;

impl Store {
    /// None removes only this note's password. The returned projection must
    /// replace the existing one after success, just like protect_note.
    pub fn change_note_password(
        &self,
        id: &str,
        current: &str,
        new_password: Option<&str>,
        layout: &Layout,
    ) -> Result<OpenFile> {
        let wrapper = self.note(id)?;
        let private = self.unlock(id, current)?;
        let mut record = Arc::unwrap_or_clone(private.record);

        // unlock already overlays links and appearance (including resets).
        // The map can move a locked note or ungroup it without changing its
        // ciphertext. Never restore a stale seat or group on removal.
        for field in [
            "x",
            "y",
            "pinned",
            "areaId",
            "slot",
            "mapGroupId",
            "opens",
            "created",
            "modified",
        ] {
            if let Some(value) = wrapper.get(field) {
                record[field] = value.clone();
            } else if matches!(field, "areaId" | "slot" | "mapGroupId") {
                record.as_object_mut().ok_or(BAD_NOTE)?.shift_remove(field);
            }
        }
        let migrated_label = migrate_map_label(wrapper, &mut record)?;
        let replacement = if let Some(password) = new_password {
            // Reuse only the existing public fields. Older notes can have
            // private style fields that were never visible on their map.
            let key = Key::new(password)?;
            let raw = Zeroizing::new(serde_json::to_vec(&record).map_err(|_| BAD_NOTE)?);
            with_ciphertext(wrapper, key.seal(NOTE, id, &raw)?, migrated_label)?
        } else {
            // Blocking public credentials also applies inside encrypted files.
            crate::locked_note::validate(&record)?;
            record
        };
        self.commit_note_protection(id, replacement, layout)
    }

    pub(super) fn commit_note_protection(
        &self,
        id: &str,
        replacement: Value,
        layout: &Layout,
    ) -> Result<OpenFile> {
        let mut next = self.clone();
        Arc::make_mut(&mut next.edits).insert(self.original.index[id], Arc::new(replacement));
        let (_, fresh) = next.commit(layout, true, None)?;
        fresh.ok_or(BAD_NOTE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const CURRENT: &str = "document-fixture-only";
    const NEW: &str = "new-note-fixture-only";
    const LIBRARY: &str = "workspace-fixture-only";

    #[test]
    fn rotation_preserves_pending_edits_and_rejects_stale_access() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.json");
        let mut wrapper = crate::locked_note::protect(
            &json!({
                "id":"a", "title":"Private title", "tags":[], "links":[],
                "body":[{"type":"code","text":"Private text"}],
                "mapGroupId":"12345678-0000-4000-abcd-000000000001",
                "slot":2,"areaId":"old","x":1,"y":1,
                "appearance":{"shape":"square","extension":"Secret extension"},
                "custom":{"type":"credentials"}
            }),
            CURRENT,
        )
        .unwrap();
        let fields = wrapper.as_object_mut().unwrap();
        for removed in ["slot", "areaId", "mapGroupId", "appearance"] {
            fields.shift_remove(removed);
        }
        wrapper["mapLabel"] = json!("Old alias");
        wrapper["x"] = json!(75);
        fs::write(
            &path,
            json!({"areas":[],"notes":[wrapper,{"id":"b","title":"Peer","body":[]}]}).to_string(),
        )
        .unwrap();
        let mut open = Store::open(&path, None).unwrap();
        let old = open.store.unlock("a", CURRENT).unwrap().access();
        open.store.set_link("a", "b", true).unwrap();
        open.store.rename("b", None, "Pending").unwrap();
        open.file.maps[0]
            .scene
            .nodes
            .iter_mut()
            .find(|n| n.id == "a")
            .unwrap()
            .pos
            .y = 95.;
        let layout = Layout::capture(&open.file.maps);
        let original = fs::read(&path).unwrap();
        assert!(matches!(
            open.store
                .change_note_password("a", "incorrect", Some(NEW), &layout),
            Err(vault::PASSWORD)
        ));
        assert!(matches!(
            open.store
                .change_note_password("a", CURRENT, Some("short"), &layout),
            Err(vault::WEAK)
        ));
        assert_eq!(fs::read(&path).unwrap(), original);
        let rotated = open
            .store
            .change_note_password("a", CURRENT, Some(NEW), &layout)
            .unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        for secret in [
            "Private title",
            "Old alias",
            "Private text",
            "Secret extension",
            NEW,
        ] {
            assert!(!saved.contains(secret));
        }
        assert!(rotated.store.note("a").unwrap().get("appearance").is_none());
        assert!(rotated.store.reopen_note("a", &old).is_err());
        assert!(rotated.store.unlock("a", CURRENT).is_err());
        assert!(
            open.store
                .change_note_password("a", CURRENT, None, &layout)
                .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), saved);

        let rotated = Store::open(&path, None).unwrap();
        let layout = Layout::capture(&rotated.file.maps);
        let clear = rotated
            .store
            .change_note_password("a", NEW, None, &layout)
            .unwrap();
        assert!(!clear.store.protected("a"));
        assert_eq!(clear.store.public_title("b"), Some("Pending"));
        let note = clear.store.note("a").unwrap();
        assert_eq!(note["title"], "Private title");
        assert_eq!(note["legacyMapLabel"], "Old alias");
        assert_eq!(note["links"], json!(["b"]));
        assert_eq!(note["appearance"]["extension"], "Secret extension");
        assert_eq!(note["x"].as_f64(), Some(75.));
        assert_eq!(note["y"].as_f64(), Some(95.));
        for field in ["areaId", "slot", "mapGroupId", "mapLabel", "sealed"] {
            assert!(note.get(field).is_none());
        }
    }

    #[test]
    fn old_library_keeps_its_password_and_credentials_require_their_own() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.json");
        fs::write(
            &path,
            include_bytes!("../../fixtures/protected/v047/library.json"),
        )
        .unwrap();
        let mut open = Store::open(&path, Some(LIBRARY)).unwrap();
        let layout = Layout::capture(&open.file.maps);
        let id = "compat-note";
        let mut note = open.store.unlock(id, CURRENT).unwrap();
        let entry = json!({"type":"credentials","entries":[{"resource":"site","login":"user","password":"fixture-secret"}]});
        open.store
            .edit_private_note(&mut note, "New title", std::slice::from_ref(&entry))
            .unwrap();
        let rotated = open
            .store
            .change_note_password(id, CURRENT, Some(NEW), &layout)
            .unwrap();
        let bytes = fs::read(&path).unwrap();
        let layout = Layout::capture(&rotated.file.maps);
        let mut store = rotated.store;
        assert!(matches!(
            store.change_note_password(id, CURRENT, None, &layout),
            Err(vault::PASSWORD)
        ));
        assert!(matches!(
            store.change_note_password(id, NEW, None, &layout),
            Err(e) if e.contains("учётных данных")
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let mut private = store.unlock(id, NEW).unwrap();
        assert!(private.record["body"][0] == entry);
        assert!(!private.can_remove_password());
        let empty = json!({"type":"credentials","entries":[]});
        store
            .edit_private_note(&mut private, "New title", &[empty])
            .unwrap();
        assert!(!private.can_remove_password());
        store
            .edit_private_note(&mut private, "New title", &[])
            .unwrap();
        assert!(private.can_remove_password());
        // Session reconciliation must discard the inverse deletion even
        // though this library itself remains password-protected.
        let history = store.pack_undo(id, Some(&private), false, &entry).unwrap();
        assert!(history.matches(&store, id));
        let clear = store.change_note_password(id, NEW, None, &layout).unwrap();
        assert!(!history.matches(&clear.store, id));
        assert!(
            clear
                .store
                .unpack_undo::<Value>(id, None, false, history)
                .is_none()
        );
        assert!(clear.store.encrypted());
        assert!(Store::open(&path, None).is_err());
        let reopened = Store::open(&path, Some(LIBRARY)).unwrap();
        assert_eq!(reopened.store.public_title(id), Some("New title"));
        assert_eq!(reopened.store.note(id).unwrap()["body"], json!([]));
    }

    #[test]
    fn nested_canvas_credentials_do_not_become_public() {
        let element = json!({"type":"text","body":[{"type":"credentials","entries":[]}]});
        let board = json!({"version":2,"elements":[element]});
        assert!(crate::locked_note::validate(&json!({"type":"canvas","board":board})).is_err());
        assert!(
            crate::locked_note::validate(&json!({"body":[{"type":"drawing","board":board}]}))
                .is_err()
        );
    }
}
