//! Quick notes retain the full rich paragraphs. A capture only prepends
//! one entry. Opening in the editor repairs legacy identities in memory.
use super::*;

pub(super) fn normalize(raw: &str) -> Result<String> {
    // Match JavaScript String.trim(), including a pasted byte order mark.
    let text = raw.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}');
    catalog::note_text(text)
}

pub(super) fn entry(text: &str, now: u64) -> Result<Value> {
    Ok(json!({
        "type":"paragraph", "id":catalog::new_id()?, "created":now,
        "runs":[{"text":text}]
    }))
}

/// Prepare the same single paragraph for both map and editor capture.
pub fn new_quick_entry(text: &str) -> Result<Value> {
    let text = normalize(text)?;
    if text.is_empty() {
        return Err("Введите текст записи");
    }
    entry(&text, timestamp_ms())
}

pub(super) fn supported(note: &Value) -> bool {
    note["type"] == "quick"
        && !legacy_note::private(note)
        && note["locked"] != true
        && note.get("bodyVersion").is_none_or(|v| v == 1)
        && note.get("body").is_none_or(Value::is_array)
        && note.get("title").is_none_or(Value::is_string)
}

// Never load an opaque block into a paragraph-only editor that would drop
// it on the next save. A map capture can still preserve such a record intact.
pub(super) fn compatible(body: &[Value]) -> bool {
    body.iter().all(|block| {
        block["type"] == "paragraph"
            && !legacy_note::private(block)
            && block["runs"].as_array().is_some_and(|runs| {
                runs.iter().all(|run| {
                    run["text"].is_string()
                        && run.get("type").is_none_or(|t| t == "text")
                        && !legacy_note::private(run)
                })
            })
    })
}

pub(super) fn editable(note: &Value) -> bool {
    supported(note)
        && note["body"].as_array().is_none_or(|body| compatible(body))
        && (note["body"].as_array().is_some_and(|b| !b.is_empty())
            || note.get("plain").is_none_or(Value::is_string))
}

fn valid_time(value: &Value) -> bool {
    // The representable range of Date in the Go client's WebView.
    value
        .as_f64()
        .is_some_and(|v| v.abs() <= 8_640_000_000_000_000.)
}

pub(super) fn repair_entries(body: &mut [Value], created: &Value) {
    let fallback = if valid_time(created) {
        created
    } else {
        &Value::Null
    };
    let len = body.len();
    let mut reserved = HashSet::with_capacity(len);
    let mut missing = Vec::new();
    for (index, block) in body.iter_mut().enumerate() {
        if !valid_time(&block["created"]) {
            block["created"] = fallback.clone();
        }
        if !block["id"]
            .as_str()
            .is_some_and(|id| !id.is_empty() && reserved.insert(id))
        {
            missing.push(index);
        }
    }
    // Reserve real IDs first, including those after a missing one. Count
    // from the tail so an unsaved legacy ID survives new captures above it.
    let repairs: Vec<_> = missing
        .into_iter()
        .map(|index| {
            let mut id = format!("legacy-entry-{}", len - 1 - index);
            while reserved.contains(id.as_str()) {
                id.push('-');
            }
            (index, id)
        })
        .collect();
    for (index, id) in repairs {
        body[index]["id"] = id.into();
    }
}

/// Use on a record returned by Store::editor_note or PrivateNote::editor_note.
/// A new, empty quick note has no synthetic, editable blank paragraph.
pub fn quick_editor_body(note: &Value) -> Vec<Value> {
    if !editable(note) {
        return Vec::new();
    }
    let mut body = entries(note, None);
    repair_entries(&mut body, &note["created"]);
    body
}

// Keep existing IDs and times as-is, even when an older editor supplied
// neither. A text-only imported note still has content worth preserving.
fn entries(note: &Value, first: Option<Value>) -> Vec<Value> {
    let old = note["body"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut body = Vec::with_capacity(old.len() + usize::from(first.is_some()));
    body.extend(first);
    if old.is_empty() {
        if let Some(text) = note["plain"].as_str().filter(|s| !s.is_empty()) {
            body.push(json!({"type":"paragraph","runs":[{"text":text}]}));
        }
    } else {
        body.extend_from_slice(old);
    }
    body
}

pub(super) fn renamed(note: &Value, title: &str) -> Result<Value> {
    editor::updated_quick(note, title, entries(note, None))
}

// Plain-only imports can be protected before their first editor write. Go
// requires these fields inside the envelope. Keep existing manual tags and
// leave invalid or unsupported records to the normal protection validator.
pub(super) fn for_protection(note: &Value) -> Result<std::borrow::Cow<'_, Value>> {
    if note["type"] == "quick"
        && ["title", "body", "tags", "links"]
            .iter()
            .any(|k| note.get(*k).is_none())
        && editable(note)
    {
        let mut next = renamed(note, note["title"].as_str().unwrap_or_default())?;
        if let Some(tags) = note.get("tags") {
            next["tags"].clone_from(tags);
        }
        return Ok(std::borrow::Cow::Owned(next));
    }
    Ok(std::borrow::Cow::Borrowed(note))
}

impl Store {
    // The small recovery delta can fit even when the final file won't.
    // Quick entries and data notes grow the plain text index. Check before committing
    // so the capture field remains editable on failure.
    pub(super) fn check_note_size(
        &self,
        index: usize,
        note: &Arc<Value>,
        single_capture: bool,
    ) -> Result<()> {
        let limit = legacy_history::SIZE;
        if !self.recovered
            && self.removed == self.saved_removed
            && self.changed_routes().is_none()
            && self.metrics.area_changes().is_none()
        {
            // Even duplicating all existing text and adding a fully escaped
            // 256 Ki-unit entry leaves ample room in a small document.
            if single_capture && !self.has_pending_changes() && self.saved_bytes < limit / 3 {
                return Ok(());
            }
            // Count only dirty records, even on a second capture during a save.
            // Not deducting the replaced records gives a conservative bound.
            let dirty = self.edits.iter().filter_map(|(i, n)| {
                (*i != index && !self.saved_edits.get(i).is_some_and(|s| Arc::ptr_eq(s, n)))
                    .then_some((*i, n))
            });
            let mut bound = self.saved_bytes;
            for (slot, record) in dirty.chain(std::iter::once((index, note))) {
                if record["type"] == "data" {
                    let saved = self
                        .saved_edits
                        .get(&slot)
                        .map(Arc::as_ref)
                        .unwrap_or_else(|| self.original_note(slot));
                    // Only the final candidate can spend the remaining
                    // budget without crowding out other pending records.
                    let available = if slot == index {
                        limit.saturating_sub(bound)
                    } else {
                        0
                    };
                    bound += data::growth(saved, record, available)?;
                } else {
                    let bytes =
                        Zeroizing::new(serde_json::to_vec(record.as_ref()).map_err(|_| BAD)?);
                    bound += bytes.len();
                }
                if bound >= limit {
                    break;
                }
            }
            if bound < limit {
                return Ok(());
            }
        }
        let mut candidate = self.clone();
        Arc::make_mut(&mut candidate.edits).insert(index, note.clone());
        let layout = self
            .saved_layout
            .as_deref()
            .unwrap_or(&self.original.layout);
        let raw = if self.removed.is_empty() && *layout == self.original.layout {
            candidate.serialize_notes(false, None)?
        } else {
            candidate.serialize_patched(layout, false, None)?
        };
        if raw.len() > limit {
            return Err(LARGE);
        }
        if self.original.outer.is_some() {
            candidate.encode(&raw, None)?;
        }
        Ok(())
    }

    /// Called while rendering the map. Only inspect the record header here.
    pub fn can_add_quick_entry(&self, id: &str) -> bool {
        self.note(id).is_ok_and(supported)
    }

    /// Stage a single capture for the same checkpoint and save pipeline as
    /// editor writes. Undo, search and in-flight saves keep immutable snapshots.
    pub fn add_quick_entry(&mut self, id: &str, text: &str) -> Result<()> {
        let current = self.note(id)?;
        if !supported(current) {
            return Err(BAD_NOTE);
        }
        let title = current["title"].as_str().unwrap_or_default();
        let first = new_quick_entry(text)?;
        let now = first["created"].clone();
        let body = entries(current, Some(first));
        let mut next = editor::updated_quick(current, title, body)?;
        next["modified"] = now;
        let index = self.original.index[id];
        let next = Arc::new(next);
        self.check_note_size(index, &next, true)?;
        Arc::make_mut(&mut self.edits).insert(index, next);
        self.metrics.invalidate();
        self.pending = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::full_text::{self, Kind, Options, Target};
    use std::{fs, sync::atomic::AtomicBool};

    fn open(notes: Value) -> (tempfile::TempDir, OpenFile) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        fs::write(&path, json!({"areas":[], "notes": notes}).to_string()).unwrap();
        (dir, Store::open(&path, None).unwrap())
    }

    #[test]
    fn quick_creation_uses_go_defaults_and_one_entry_for_multiple_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let start = Store::create_personal(&path).unwrap();
        let blank = start
            .store
            .create_quick_note("", " \t\r\n", None, 2., -9.)
            .unwrap();
        let node = &blank.file.maps[0].scene.nodes[0];
        let record = blank.store.public_note(&node.id).unwrap();
        assert_eq!(record["type"], "quick");
        assert_eq!(record["body"], json!([]));
        assert_eq!(record["weight"], 0);
        assert_eq!(node.appearance.icon, Some("phosphor/lightning"));
        assert!(blank.store.can_add_quick_entry(&node.id));
        assert!(quick_editor_body(blank.store.editor_note(&node.id).unwrap()).is_empty());
        let demo = blank.store.add_demo().unwrap();
        let created = demo
            .store
            .create_quick_note(
                "Дневник #Лето",
                "\u{feff} 🪴 #ЛЕТО\r\n\r#Сад\r",
                Some("references"),
                30.,
                17.,
            )
            .unwrap();
        let page = created
            .file
            .maps
            .iter()
            .find(|m| m.id == "references")
            .unwrap();
        let node = page.scene.nodes.last().unwrap();
        assert_eq!(node.pos, crate::p(30., 17.));
        let plain = "🪴 #ЛЕТО\n\n#Сад";
        let saved = Store::open(&path, None).unwrap();
        let n = saved.store.public_note(&node.id).unwrap();
        assert_eq!(n["areaId"], "references");
        assert_eq!(n["tags"], json!(["лето", "сад"]));
        assert_eq!(n["plain"], plain);
        assert_eq!(n["weight"], plain.encode_utf16().count());
        assert_eq!(n["bodyVersion"], 1);
        assert_eq!(n["body"].as_array().unwrap().len(), 1);
        let entry = &n["body"][0];
        assert_eq!(entry["type"], "paragraph");
        assert_eq!(entry["runs"], json!([{"text":plain}]));
        assert_eq!(entry["created"], n["created"]);
        assert_eq!(entry["id"].as_str().unwrap().len(), 36);
        assert_ne!(entry["id"], n["id"]);
    }

    #[test]
    fn quick_legacy_title_allows_body_edits_and_replay_but_not_invalid_renames() {
        let title = "ж".repeat(501);
        let (_dir, mut file) = open(json!([{"id":"q","type":"quick","title":title,"body":[]}]));
        let layout = Layout::capture(&file.file.maps);
        let store = &mut file.store;
        let path = store.path().to_owned();
        store.add_quick_entry("q", "First").unwrap();
        let mut entries = quick_editor_body(store.editor_note("q").unwrap());
        entries[0]["runs"][0]["text"] = "Second".into();
        store.edit_note("q", &title, &entries).unwrap();
        assert!(
            store
                .edit_note("q", &format!("{title}!"), &entries)
                .is_err()
        );
        let snapshot = store.clone();
        entries[0]["runs"][0]["text"] = "Third".into();
        store.edit_note("q", &title, &entries).unwrap();
        assert_eq!(snapshot.public_note("q").unwrap()["plain"], "Second");
        drop(snapshot); // Release the cloned store's lease before simulating a restart.
        assert_eq!(store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
        drop(file);
        let restored = Store::open(&path, None).unwrap();
        assert!(
            restored.store.recovered(),
            "{:?}",
            restored.store.recovery_warning()
        );
        let note = restored.store.editor_note("q").unwrap();
        assert_eq!(note["title"], title);
        assert_eq!(note["plain"], "Third");
    }

    #[test]
    fn quick_capture_keeps_legacy_entries_across_an_inflight_save_and_recovery() {
        let old = json!([
            {"type":"paragraph","runs":[{"text":"#За","bold":true},{"text":"кат"}]},
            {"type":"paragraph","id":"dup","created":18,"runs":[{"text":"#Ссылка","href":"https://example.test/"}]},
            {"type":"paragraph","id":"dup","plugin":{"k":2},"runs":[{"text":"#ТолькоПуть","folderPath":"abc"}]}
        ]);
        let (_dir, mut file) = open(json!([
            {"id":"q", "type":"quick", "title":"#Море", "created":17, "modified":18,
             "links":["two"], "tags":["stale"], "plain":"stale", "body":old, "extra":{"a":1}},
            {"id":"two","title":"Second"}
        ]));
        let layout = Layout::capture(&file.file.maps);
        let store = &mut file.store;
        let path = store.path().to_owned();
        let snapshot = store.search_source();
        store.add_quick_entry("q", "  Первая\r\n#День ").unwrap();
        let mut earlier = store.clone();
        store.add_quick_entry("q", "#ДЕНЬ 🌅").unwrap();
        assert_eq!(snapshot.public_note("q").unwrap()["body"], old);
        assert_eq!(
            earlier.public_note("q").unwrap()["body"][0]["runs"][0]["text"],
            "Первая\n#День"
        );
        let n = store.public_note("q").unwrap().clone();
        let body = n["body"].as_array().unwrap();
        assert_eq!(body[2..], old.as_array().unwrap()[..]);
        assert_ne!(body[0]["id"], body[1]["id"]);
        assert_eq!(n["created"], 17);
        assert_eq!(n["modified"], body[0]["created"]);
        assert_eq!(n["extra"], json!({"a":1}));
        assert_eq!(n["links"], json!(["two"]));
        assert_eq!(n["tags"], json!(["море", "день", "закат"]));
        assert_eq!(
            n["plain"],
            "#ДЕНЬ 🌅\nПервая\n#День\n#Закат\n#Ссылка\n#ТолькоПуть"
        );
        assert_eq!(
            n["weight"],
            n["plain"].as_str().unwrap().encode_utf16().count()
        );
        earlier.save(&layout).unwrap();
        store.acknowledge(earlier).unwrap();
        assert_eq!(store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
        drop(file);
        let mut reopened = Store::open(&path, None).unwrap();
        assert!(reopened.store.recovered());
        assert_eq!(reopened.store.public_note("q"), Some(&n));
        reopened.store.flush(&layout).unwrap();
        let reopened = Store::open(&path, None).unwrap();
        let record = reopened.store.public_note("q").unwrap();
        assert_eq!(record, &n);
        let hits = full_text::occurrences(
            record,
            "день",
            Options {
                kind: Some(Kind::Quick),
                ..Default::default()
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(hits[0].location.field, Target::Block(0));
        assert_eq!(hits[1].location.field, Target::Block(1));
        assert_eq!(hits[1].line, 2);
    }

    #[test]
    fn quick_capture_preserves_plain_only_import_and_rejects_bad_inputs_atomically() {
        let (_dir, mut f) = open(json!([
            {"id":"q","type":"quick","plain":"старая #Запись"},
            {"id":"text","title":"обычная"},
            {"id":"future","type":"quick","bodyVersion":2},
            {"id":"locked","type":"quick","locked":true},
            {"id":"secret","type":"quick","vault":{}}
        ]));
        let layout = Layout::capture(&f.file.maps);
        assert!(!supported(&json!({"type":"quick","body":"не массив"})));
        for id in ["missing", "text", "future", "locked", "secret"] {
            assert!(!f.store.can_add_quick_entry(id));
            assert!(f.store.add_quick_entry(id, "запись").is_err());
        }
        for text in ["  \r\n\u{feff}", "x\0y", &"🍎".repeat(131_073)] {
            assert!(f.store.add_quick_entry("q", text).is_err());
        }
        assert_eq!(
            quick_editor_body(f.store.editor_note("q").unwrap())[0]["runs"][0]["text"],
            "старая #Запись"
        );
        assert!(!f.store.changed(&layout));
        f.store.add_quick_entry("q", "новая").unwrap();
        f.store.rename("q", None, "#Лента").unwrap();
        let n = f.store.public_note("q").unwrap();
        assert_eq!(n["plain"], "новая\nстарая #Запись");
        assert_eq!(n["tags"], json!(["лента", "запись"]));
        assert_eq!(n["links"], json!([]));
        assert_eq!(n["body"][1]["runs"][0]["text"], "старая #Запись");
    }

    #[test]
    fn oversized_capture_preserves_previous_entry_and_recovery() {
        let (_dir, mut file) = open(json!([{"id":"q","type":"quick","title":"Log"}]));
        let layout = Layout::capture(&file.file.maps);
        // Unknown fields count towards the final document size too.
        Arc::get_mut(&mut file.store.original).unwrap().document["extra"] =
            Value::String("x".repeat(legacy_history::SIZE - 16 * 1024));
        file.store.add_quick_entry("q", "first").unwrap();
        file.store.save(&layout).unwrap();
        let path = file.store.path.clone();
        file.store.add_quick_entry("q", "second").unwrap();
        file.store.checkpoint(&layout).unwrap();
        assert_eq!(
            file.store.add_quick_entry("q", &"x".repeat(9 * 1024)),
            Err(LARGE)
        );
        let mut edited = quick_editor_body(file.store.editor_note("q").unwrap());
        edited.insert(0, new_quick_entry(&"y".repeat(9 * 1024)).unwrap());
        assert_eq!(file.store.edit_note("q", "Log", &edited), Err(LARGE));
        assert_eq!(
            file.store.public_note("q").unwrap()["plain"],
            "second\nfirst"
        );
        drop(file);
        let mut restored = Store::open(&path, None).unwrap();
        assert_eq!(
            restored.store.public_note("q").unwrap()["plain"],
            "second\nfirst"
        );
        restored.store.add_quick_entry("q", "shorter").unwrap();
    }

    #[test]
    fn quick_plain_only_can_be_protected_before_its_first_edit() {
        let (_dir, file) = open(json!([{"id":"q","type":"quick","plain":"Первый #день"}]));
        let layout = Layout::capture(&file.file.maps);
        let password = "separate-password";
        let mut protected = file.store.protect_note("q", password, &layout).unwrap();
        let mut private = protected.store.unlock("q", password).unwrap();
        let note = private.editor_note().unwrap();
        assert_eq!(note["links"], json!([]));
        assert_eq!(note["tags"], json!(["день"]));
        assert_eq!(
            quick_editor_body(note)[0]["runs"][0]["text"],
            "Первый #день"
        );
        protected
            .store
            .edit_private_note(&mut private, "", &[])
            .unwrap();
        assert!(quick_editor_body(private.editor_note().unwrap()).is_empty());
        protected.store.flush(&layout).unwrap();
        let reopened = Store::open(file.store.path(), None).unwrap();
        let private = reopened.store.unlock("q", password).unwrap();
        assert_eq!(private.editor_note().unwrap()["body"], json!([]));
    }

    #[test]
    fn quick_capture_round_trips_in_protected_workspace_and_respects_note_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Videron.space");
        let password = "local-test-password";
        let start = Store::create_workspace(&path, "Workspace", Some(password)).unwrap();
        let mut file = start.store.create_quick_note("", "", None, 0., 0.).unwrap();
        let id = file.file.maps[0].scene.nodes[0].id.clone();
        let layout = Layout::capture(&file.file.maps);
        let message = "private-quick-capture-test";
        file.store.add_quick_entry(&id, message).unwrap();
        file.store.flush(&layout).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains(message));
        let reopened = Store::open(&path, Some(password)).unwrap();
        assert_eq!(reopened.store.public_note(&id).unwrap()["plain"], message);
        let mut locked = reopened
            .store
            .protect_note(&id, "separate-password", &layout)
            .unwrap();
        assert!(!locked.store.can_add_quick_entry(&id));
        assert!(locked.store.add_quick_entry(&id, "blocked").is_err());
        assert!(locked.store.public_note(&id).is_none());
        assert!(locked.store.editor_note(&id).is_none());
        assert!(locked.store.edit_note(&id, "", &[]).is_err());
        let mut private = locked.store.unlock(&id, "separate-password").unwrap();
        let mut body = quick_editor_body(private.editor_note().unwrap());
        let old = private.clone();
        let history = locked
            .store
            .pack_undo(&id, Some(&private), false, &body)
            .unwrap();
        assert!(locked.store.pack_undo(&id, None, false, &body).is_none());
        body.insert(0, new_quick_entry("Другой #день").unwrap());
        body[1]["runs"][0]["bold"] = true.into();
        locked
            .store
            .edit_private_note(&mut private, "Дневник", &body)
            .unwrap();
        assert!(
            locked
                .store
                .pack_undo(&id, Some(&old), false, &body)
                .is_none()
        );
        let record = private.editor_note().unwrap();
        assert_eq!(record["body"], json!(body));
        assert_eq!(record["tags"], json!(["день"]));
        assert_eq!(
            locked.store.checkpoint(&layout).unwrap(),
            Checkpoint::Staged
        );
        drop(locked);
        let mut restored = Store::open(&path, Some(password)).unwrap();
        assert!(restored.store.recovered());
        let private = restored.store.unlock(&id, "separate-password").unwrap();
        assert_eq!(quick_editor_body(private.editor_note().unwrap()), body);
        let undo = restored
            .store
            .unpack_undo::<Vec<Value>>(&id, Some(&private), false, history)
            .unwrap();
        assert_eq!(undo, quick_editor_body(old.editor_note().unwrap()));
        restored.store.flush(&layout).unwrap();
        let disk = fs::read_to_string(&path).unwrap();
        assert!(!disk.contains(message) && !disk.contains("Другой"));
        let saved = Store::open(&path, Some(password)).unwrap();
        let private = saved.store.unlock(&id, "separate-password").unwrap();
        assert_eq!(quick_editor_body(private.editor_note().unwrap()), body);
    }

    #[test]
    fn quick_editor_repairs_identity_once_and_preserves_legacy_content_when_capturing() {
        let old = json!([
            {"type":"paragraph","runs":[{"text":"#За","bold":true},{"text":"кат","italic":true}]},
            {"type":"paragraph","id":"dup","created":18,"runs":[{"text":"#Ссылка","href":"https://example.test/"}]},
            {"type":"paragraph","id":"dup","created":"bad","runs":[{"text":"🪴"}],"plugin":{"x":2}},
            {"type":"paragraph","id":"legacy-entry-3","created":8640000000000001_i64,"runs":[]}
        ]);
        let (_dir, mut file) = open(json!([
            {"id":"q","type":"quick","title":"Дневник","created":17,"modified":20,
             "links":["two"],"tags":[],"plain":"stale","body":old,"extra":{"a":1}},
            {"id":"two","title":"Сосед"}
        ]));
        let layout = Layout::capture(&file.file.maps);
        let before = quick_editor_body(file.store.editor_note("q").unwrap());
        assert_eq!(before[0]["id"], "legacy-entry-3-");
        assert_eq!(before[1]["id"], "dup");
        assert_eq!(before[1]["created"], 18);
        assert_eq!(before[2]["id"], "legacy-entry-1");
        assert_eq!(before[3]["id"], "legacy-entry-3");
        for i in [0, 2, 3] {
            assert_eq!(before[i]["created"], 17);
        }
        assert!(!file.store.changed(&layout));
        file.store.add_quick_entry("q", "С карты").unwrap();
        let note = file.store.editor_note("q").unwrap();
        assert_eq!(
            note["body"].as_array().unwrap()[1..],
            old.as_array().unwrap()[..]
        );
        let mut body = quick_editor_body(note);
        assert_eq!(body[1..], before);
        body.swap(1, 3);
        file.store.edit_note("q", "#Лето", &body).unwrap();
        body[0]["runs"][0]["color"] = "#00ff00".into();
        file.store.edit_note("q", "#Лето", &body).unwrap();
        let updated = file.store.editor_note("q").unwrap().clone();
        assert_eq!(updated["body"], json!(body));
        assert_eq!(updated["created"], 17);
        assert_eq!(updated["extra"], json!({"a":1}));
        assert_eq!(updated["links"], json!(["two"]));
        assert_eq!(updated["tags"], json!(["лето", "закат"]));
        let plain = "С карты\n🪴\n#Ссылка\n#Закат\n";
        assert_eq!(updated["plain"], plain);
        assert_eq!(updated["weight"], plain.encode_utf16().count());
        let path = file.store.path.clone();
        file.store.checkpoint(&layout).unwrap();
        drop(file);
        let mut file = Store::open(&path, None).unwrap();
        assert!(file.store.recovered());
        assert_eq!(file.store.editor_note("q"), Some(&updated));
        file.store.flush(&layout).unwrap();
        assert_eq!(
            Store::open(&path, None).unwrap().store.editor_note("q"),
            Some(&updated)
        );
    }

    #[test]
    fn undated_legacy_entries_are_repaired_lazily_and_survive_reopen() {
        let (_dir, mut file) = open(json!([{"id":"q","type":"quick","title":"Old",
            "body":[{"type":"paragraph","runs":[{"text":"entry"}]}]}]));
        let path = file.store.path().to_owned();
        let original = fs::read(&path).unwrap();
        let mut body = quick_editor_body(file.store.editor_note("q").unwrap());
        assert_eq!(body[0].get("created"), Some(&Value::Null));
        assert!(body[0]["id"].as_str().is_some_and(|id| !id.is_empty()));
        assert_eq!(fs::read(&path).unwrap(), original);
        body[0]["runs"][0]["text"] = "updated".into();
        file.store.edit_note("q", "Old", &body).unwrap();
        file.store.save(&Layout::capture(&file.file.maps)).unwrap();
        let reopened = Store::open(&path, None).unwrap();
        assert_eq!(
            reopened.store.editor_note("q").unwrap()["body"],
            json!(body)
        );
    }

    #[test]
    fn quick_editor_clear_does_not_restore_stale_plain_text() {
        let (_dir, mut file) = open(json!([{"id":"q","type":"quick","plain":"старая #запись"}]));
        let layout = Layout::capture(&file.file.maps);
        let legacy = quick_editor_body(file.store.editor_note("q").unwrap());
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0]["created"], Value::Null);
        file.store.add_quick_entry("q", "Заголовок").unwrap();
        assert_eq!(
            quick_editor_body(file.store.editor_note("q").unwrap())[1..],
            legacy
        );
        file.store.edit_note("q", "#Пусто", &[]).unwrap();
        let path = file.store.path.clone();
        file.store.checkpoint(&layout).unwrap();
        drop(file);
        let mut file = Store::open(&path, None).unwrap();
        assert!(file.store.recovered());
        let note = file.store.editor_note("q").unwrap();
        assert_eq!(note["body"], json!([]));
        assert_eq!(note["plain"], "");
        assert_eq!(note["weight"], 0);
        assert_eq!(note["tags"], json!(["пусто"]));
        assert!(quick_editor_body(note).is_empty());
        assert!(new_quick_entry(" \r\n").is_err());
        assert!(new_quick_entry("x\0y").is_err());
        let entry = new_quick_entry("  Новая\r\nстрока  ").unwrap();
        assert_eq!(entry["runs"][0]["text"], "Новая\nстрока");
        file.store.edit_note("q", "Пусто", &[entry]).unwrap();
        assert_eq!(
            file.store.editor_note("q").unwrap()["plain"],
            "Новая\nстрока"
        );
    }

    #[test]
    fn quick_editor_rejects_non_text_and_sensitive_blocks_without_replacing_the_record() {
        for blocked in [
            json!({"type":"table","runs":[]}),
            json!({"type":"image","runs":[]}),
            json!({"type":"drawing","runs":[]}),
            json!({"type":"credentials","runs":[]}),
            json!({"type":"paragraph","runs":[{"password":"secret","text":"private"}]}),
            json!({"type":"paragraph","sealed":"private","runs":[]}),
            json!({"type":"paragraph","runs":"bad"}),
        ] {
            let record = json!({"id":"q","type":"quick","body":[blocked]});
            assert!(!editable(&record));
            assert!(editor::updated(&record, "", Some(std::borrow::Cow::Borrowed(&[]))).is_err());
            let (_dir, mut file) = open(json!([{"id":"q","type":"quick","title":"safe"}]));
            assert!(
                file.store
                    .edit_note("q", "changed", std::slice::from_ref(&blocked))
                    .is_err()
            );
            file.store.add_quick_entry("q", "safe").unwrap();
            assert!(file.store.edit_note("q", "changed", &[blocked]).is_err());
            let note = file.store.editor_note("q").unwrap();
            assert_eq!(note["plain"], "safe");
            assert_eq!(note["title"], "safe");
        }
    }
}
