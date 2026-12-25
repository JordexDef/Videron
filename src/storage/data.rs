//! Data notes keep one exact source string. The 240-unit map excerpt, rich
//! text body, and table view must never be treated as the source of truth.
use super::*;
use std::borrow::Cow;

fn editable(note: &Value) -> bool {
    note["type"] == "data"
        && !legacy_note::private(note)
        && note["locked"] != true
        && note["dataText"].is_string()
        && note.get("dataLanguage").is_none_or(Value::is_string)
        && note.get("dataHasHeader").is_none_or(Value::is_boolean)
        && note.get("bodyVersion").is_none_or(|v| v == 1)
        && note.get("title").is_none_or(Value::is_string)
        && ["body", "links", "tags"]
            .iter()
            .all(|k| note.get(*k).is_none_or(Value::is_array))
}

fn complete(note: &mut Value) {
    for k in ["body", "links", "tags"] {
        if note.get(k).is_none() {
            note[k] = json!([]);
        }
    }
}

// Older data imports may lack Go's required empty arrays. Fill in only
// omitted fields when sealing. Never repair malformed or future records.
pub(super) fn for_protection(note: &Value) -> Result<Cow<'_, Value>> {
    if !editable(note) {
        return Err(BAD_NOTE);
    }
    if ["title", "body", "links", "tags"]
        .into_iter()
        .all(|k| note.get(k).is_some())
    {
        return Ok(Cow::Borrowed(note));
    }
    let mut next = note.clone();
    if next.get("title").is_none() {
        next["title"] = "".into();
    }
    complete(&mut next);
    Ok(Cow::Owned(next))
}

fn valid_language(lang: &str) -> bool {
    matches!(
        lang,
        "text"
            | "json"
            | "jsonl"
            | "csv"
            | "tsv"
            | "javascript"
            | "typescript"
            | "python"
            | "sql"
            | "html"
            | "css"
    )
}

// Go's client uses JS source.length and source.slice(0,240). Avoid
// splitting a surrogate pair at the boundary, even in an emoji-heavy file.
fn summary(note: &mut Value, text: &str) {
    let units = if text.is_ascii() {
        text.len()
    } else {
        text.chars().count() + text.bytes().filter(|&b| b >= 0xf0).count()
    };
    let mut left = 240;
    let end = text
        .char_indices()
        .find_map(|(i, c)| {
            if c.len_utf16() > left {
                Some(i)
            } else {
                left -= c.len_utf16();
                None
            }
        })
        .unwrap_or(text.len());
    note["weight"] = units.into();
    note["plain"] = text[..end].into();
}

pub(super) fn initialize(note: &mut Value, text: &str, lang: &str) -> Result<()> {
    if !valid_language(lang) {
        return Err(BAD_NOTE);
    }
    if text.len() > legacy_history::SIZE {
        return Err(LARGE);
    }
    note["type"] = "data".into();
    note["dataLanguage"] = lang.into();
    note["dataText"] = text.into();
    summary(note, text);
    Ok(())
}

fn updated(
    previous: &Value,
    title: &str,
    language: &str,
    text: String,
    header: Option<bool>,
) -> Result<Value> {
    if !editable(previous) || (!valid_language(language) && previous["dataLanguage"] != language) {
        return Err(BAD_NOTE);
    }
    if text.len() > legacy_history::SIZE {
        return Err(LARGE);
    }
    // Cloning the whole old Value here would duplicate the largest field
    // of the document only to drop it again before the next checkpoint.
    let mut note = Value::Object(
        previous
            .as_object()
            .ok_or(BAD_NOTE)?
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "dataText" | "weight" | "plain" | "title"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    );
    note["title"] = title.into();
    complete(&mut note);
    note["dataLanguage"] = language.into();
    if let Some(header) = header {
        note["dataHasHeader"] = header.into();
    }
    summary(&mut note, &text);
    note["dataText"] = text.into();
    Ok(note)
}

impl Store {
    /// Public data-editor records only. Deliberately separate from editor_note,
    /// so block transfers and rich-text tools cannot mutate the data document.
    pub fn data_note(&self, id: &str) -> Option<&Value> {
        let note = self.note(id).ok()?;
        (editable(note) && crate::locked_note::validate(note).is_ok()).then_some(note)
    }

    pub fn edit_data_note(
        &mut self,
        id: &str,
        private: Option<&mut PrivateNote>,
        title: &str,
        language: &str,
        text: String,
    ) -> Result<()> {
        self.stage_note(id, private, title, |old| {
            Ok((updated(old, title, language, text, None)?, true))
        })
    }

    /// The table and source views share this preference. An absent field
    /// already means true in Go, so opening the grid need not add a flag.
    pub fn edit_data_with_header(
        &mut self,
        id: &str,
        private: Option<&mut PrivateNote>,
        title: &str,
        language: &str,
        text: String,
        header: bool,
    ) -> Result<()> {
        self.stage_note(id, private, title, |old| {
            let change =
                (old["dataHasHeader"].as_bool().unwrap_or(true) != header).then_some(header);
            Ok((updated(old, title, language, text, change)?, true))
        })
    }
}

impl PrivateNote {
    pub fn data_note(&self) -> Option<&Value> {
        editable(&self.record).then_some(self.record.as_ref())
    }
}

// Persist a single changed UTF-8 span, including the original line endings.
// Bounds refer to the committed note identified by the checkpoint digest.
// Comparing equal pages first makes a one-byte edit near either end cheap.
#[derive(serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change<'a> {
    start: usize,
    end: usize,
    #[serde(borrow)]
    insert: Cow<'a, str>,
    #[serde(borrow)]
    language: Cow<'a, str>,
    // Omitted in older journals and whenever only text or format changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    header: Option<bool>,
}

fn edges(a: &str, b: &str, limit: usize) -> (usize, usize) {
    const BLOCK: usize = 4096;
    let common = a.len().min(b.len()).min(limit);
    let mut start = 0;
    while start + BLOCK <= common
        && a.as_bytes()[start..start + BLOCK] == b.as_bytes()[start..start + BLOCK]
    {
        start += BLOCK;
    }
    while start < common && a.as_bytes()[start] == b.as_bytes()[start] {
        start += 1;
    }
    while !a.is_char_boundary(start) {
        start -= 1;
    }
    let mut tail = 0;
    while start + tail + BLOCK <= common
        && a.as_bytes()[a.len() - tail - BLOCK..a.len() - tail]
            == b.as_bytes()[b.len() - tail - BLOCK..b.len() - tail]
    {
        tail += BLOCK;
    }
    while start + tail < common
        && a.as_bytes()[a.len() - tail - 1] == b.as_bytes()[b.len() - tail - 1]
    {
        tail += 1;
    }
    while !a.is_char_boundary(a.len() - tail) {
        tail -= 1;
    }
    (start, tail)
}

impl<'a> Change<'a> {
    pub(super) fn between(previous: &Value, next: &'a Value) -> Option<Self> {
        let a = previous["dataText"].as_str()?;
        let b = next["dataText"].as_str()?;
        let language = next["dataLanguage"].as_str()?;
        let header = next["dataHasHeader"]
            .as_bool()
            .filter(|_| previous["dataHasHeader"] != next["dataHasHeader"]);
        let (start, tail) = edges(a, b, usize::MAX);
        if start == a.len()
            && start == b.len()
            && header.is_none()
            && ["dataLanguage", "plain", "weight", "tags", "body"]
                .into_iter()
                .all(|k| previous.get(k) == next.get(k))
        {
            return None;
        }
        Some(Self {
            start,
            end: a.len() - tail,
            insert: Cow::Borrowed(&b[start..b.len() - tail]),
            language: Cow::Borrowed(language),
            header,
        })
    }

    pub(super) fn apply(self, previous: &Value, title: &str) -> Result<Value> {
        let a = previous["dataText"].as_str().ok_or(BAD_NOTE)?;
        if a.get(self.start..self.end).is_none() {
            return Err(BAD_NOTE);
        }
        let total = a.len() - (self.end - self.start) + self.insert.len();
        if total > legacy_history::SIZE {
            return Err(LARGE);
        }
        let mut text = String::with_capacity(total);
        text.push_str(&a[..self.start]);
        text.push_str(&self.insert);
        text.push_str(&a[self.end..]);
        updated(previous, title, &self.language, text, self.header)
    }
}

/// Upper bound on growth relative to disk. The unchanged source is already
/// included in saved_bytes. Count escaped bytes conservatively, without
/// allocating and serializing another copy of a multi-megabyte string.
pub(super) fn growth(base: &Value, next: &Value, available: usize) -> Result<usize> {
    let a = base["dataText"].as_str().ok_or(BAD_NOTE)?;
    let b = next["dataText"].as_str().ok_or(BAD_NOTE)?;
    let mut bytes = 32;
    for (field, val) in next.as_object().ok_or(BAD_NOTE)? {
        if field != "dataText" {
            let item = Zeroizing::new(serde_json::to_vec(&(field, val)).map_err(|_| BAD)?);
            bytes += item.len() + 1;
        }
    }
    // Each matching byte saves 5 in the worst-case estimate:
    // 6 * (new - matched) - (old - matched). Stop comparing as soon as
    // there's room. UTF-8 edge alignment can discard at most 3 per end.
    let budget = available.saturating_sub(bytes);
    let needed = (6 * b.len() + 1)
        .saturating_sub(a.len() + budget)
        .div_ceil(5);
    let (start, tail) = if needed == 0 {
        (0, 0)
    } else {
        edges(a, b, needed + 6)
    };
    let insert = &b[start..b.len() - tail];
    let removed = a.len() - start - tail;
    let mut bound = 6 * insert.len();
    if bound.saturating_sub(removed) >= budget && !insert.is_empty() {
        // Count in narrow lanes for vectorisation. A complete chunk of
        // escaped bytes still fits exactly in u16 before widening.
        let escapes: usize = insert
            .as_bytes()
            .chunks(u16::MAX as usize)
            .map(|part| {
                part.iter()
                    .map(|&b| u16::from(b < 32 || matches!(b, b'"' | b'\\')))
                    .sum::<u16>() as usize
            })
            .sum();
        bound = insert.len() + 5 * escapes;
    }
    Ok(bytes + bound.saturating_sub(removed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::full_text::{self, Kind};
    use std::{fs, sync::atomic::AtomicBool};
    fn open(note: Value) -> (tempfile::TempDir, OpenFile) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        fs::write(&path,json!({"areas":[],"notes":[note,{"id":"other","type":"text","title":"Peer","body":[]}]}).to_string()).unwrap();
        let file = Store::open(&path, None).unwrap();
        (dir, file)
    }
    #[test]
    fn data_creation_matches_go_without_rich_text_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let blank = Store::create_personal(&path)
            .unwrap()
            .store
            .create_data_note("", "", "text", None, -5., 18.)
            .unwrap();
        let id = &blank.file.maps[0].scene.nodes[0].id;
        let note = blank.store.data_note(id).unwrap();
        assert_eq!(note["body"], json!([]));
        assert_eq!(note["dataLanguage"], "text");
        assert_eq!(note["dataText"], "");
        assert_eq!(note["weight"], 0);
        assert!(blank.store.editor_note(id).is_none());
        assert!(
            blank
                .store
                .create_data_note("", "", "bad", None, 0., 0.)
                .is_err()
        );
        let demo = blank.store.add_demo().unwrap();
        let text = format!("{}🌊в\r\n\t🦀\n\r", "я".repeat(239));
        let added = demo
            .store
            .create_data_note("sample.json", &text, "csv", Some("references"), 2., 3.)
            .unwrap();
        let node = added
            .file
            .maps
            .iter()
            .find(|m| m.id == "references")
            .unwrap()
            .scene
            .nodes
            .last()
            .unwrap();
        let saved = Store::open(&path, None).unwrap();
        let data = saved.store.data_note(&node.id).unwrap();
        assert_eq!(data["type"], "data");
        assert_eq!(data["dataText"], text);
        assert_eq!(data["plain"], "я".repeat(239));
        assert_eq!(data["weight"], text.encode_utf16().count());
        assert_eq!(data["dataLanguage"], "csv");
        assert_eq!(data["areaId"], "references");
        assert!(data.get("dataHasHeader").is_none());
    }

    #[test]
    fn legacy_data_checkpoint_restores_exact_text_and_format_including_beyond_excerpt() {
        let tail = "tail\t🐳\r\n".repeat(15000);
        let old = format!("{}а{tail}", "one\n".repeat(10000));
        let new = old.replace('а', "б");
        let title = "A".repeat(520);
        let ext = json!({"color":"#fefefe","active":true});
        let (_dir, mut file) = open(
            json!({"id":"d","type":"data","title":title,"dataText":old,"dataLanguage":"csv","dataHasHeader":false,"extra":ext,"tags":["Manual"],"links":["other"],"body":[]}),
        );
        let layout = Layout::capture(&file.file.maps);
        let path = file.store.path().to_owned();
        let snap = file.store.search_source();
        assert!(file.store.edit_note("d", "lost", &[]).is_err());
        assert!(
            file.store
                .edit_data_note("other", None, "lost", "text", "".into())
                .is_err()
        );
        assert!(
            file.store
                .edit_data_note("d", None, "bad\nname", "text", "".into())
                .is_err()
        );
        file.store
            .edit_data_note("d", None, &title, "tsv", new.clone())
            .unwrap();
        assert_eq!(snap.public_note("d").unwrap()["dataText"], old);
        let now = file.store.data_note("d").unwrap();
        let hits = full_text::find([(0, 0, now)], "бtail", &AtomicBool::new(false)).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, Kind::Data);
        assert_eq!(file.store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
        let dir = path.parent().unwrap();
        let journal = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .find(|f| f.file_name().to_string_lossy().ends_with(".pending"))
            .unwrap();
        assert!(journal.metadata().unwrap().len() < 2048);
        drop(file);
        let mut restored = Store::open(&path, None).unwrap();
        assert!(
            restored.store.recovered(),
            "{:?}",
            restored.store.recovery_warning()
        );
        let check = |note: &Value| {
            assert_eq!(note["title"], title);
            assert_eq!(note["dataLanguage"], "tsv");
            assert_eq!(note["dataText"], new);
            assert_eq!(note["dataHasHeader"], false);
            assert_eq!(note["tags"], json!(["Manual"]));
            assert_eq!(note["links"], json!(["other"]));
            assert_eq!(note["extra"], ext);
        };
        check(restored.store.data_note("d").unwrap());
        restored.store.save(&layout).unwrap();
        drop(restored);
        check(
            Store::open(&path, None)
                .unwrap()
                .store
                .data_note("d")
                .unwrap(),
        );
    }

    #[test]
    fn header_only_changes_replay_in_both_directions_without_rewriting_source() {
        let source = "alpha,1\r\nbeta,2\r\n".repeat(12_000);
        let mut initial = json!({
            "id":"d", "type":"data", "title":"rows", "links":["other"],
            "tags":["x"], "body":[], "custom":{"x":5}
        });
        initialize(&mut initial, &source, "csv").unwrap();
        let (_dir, mut file) = open(initial);
        let path = file.store.path().to_owned();
        let layout = Layout::capture(&file.file.maps);
        file.store
            .edit_data_with_header("d", None, "rows", "csv", source.clone(), true)
            .unwrap();
        assert!(
            file.store
                .data_note("d")
                .unwrap()
                .get("dataHasHeader")
                .is_none()
        );
        for header in [false, true] {
            file.store
                .edit_data_with_header("d", None, "rows", "csv", source.clone(), header)
                .unwrap();
            assert_eq!(file.store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
            drop(file);
            let pending = fs::read_dir(path.parent().unwrap())
                .unwrap()
                .flatten()
                .find(|f| f.file_name().to_string_lossy().ends_with(".pending"))
                .unwrap();
            assert!(pending.metadata().unwrap().len() < 2048);
            file = Store::open(&path, None).unwrap();
            assert!(
                file.store.recovered(),
                "{:?}",
                file.store.recovery_warning()
            );
            assert_eq!(file.store.data_note("d").unwrap()["dataHasHeader"], header);
            file.store.save(&layout).unwrap();
            drop(file);
            file = Store::open(&path, None).unwrap();
            let saved = file.store.data_note("d").unwrap();
            assert_eq!(saved["dataHasHeader"], header);
            assert_eq!(saved["dataText"], source);
            assert_eq!(saved["custom"], json!({"x": 5}));
            assert_eq!(saved["tags"], json!(["x"]));
            assert_eq!(saved["links"], json!(["other"]));
        }
    }

    #[test]
    fn change_clamps_unicode_boundaries_and_rejects_bad_offsets() {
        for old in ["🟣", "ё", "み", "a\r\n🌱", "", "пять\n"] {
            for new in ["🟨", "а", "み", "a\r\na", "", "пять\n"] {
                let base =
                    json!({"id":"x","type":"data","dataLanguage":"csv","dataText":old,"body":[]});
                let after = updated(&base, "test", "jsonl", new.into(), None).unwrap();
                let delta = Change::between(&base, &after).unwrap();
                let staged = delta.apply(&base, "test").unwrap();
                assert_eq!(staged, after);
                let before_len = serde_json::to_vec(&base).unwrap().len();
                assert!(
                    before_len + growth(&base, &after, legacy_history::SIZE).unwrap()
                        >= serde_json::to_vec(&after).unwrap().len()
                );
            }
        }
        let base = json!({"id":"x","type":"data","dataText":"й"});
        for (start, end) in [(0, 1), (3, 2), (0, 3)] {
            let change = Change {
                start,
                end,
                insert: "a".into(),
                language: "json".into(),
                header: None,
            };
            assert!(change.apply(&base, "test").is_err());
        }
    }

    #[test]
    fn language_only_edit_and_private_data_recover_with_undo_and_no_public_source() {
        let (_dir, file) = open(
            json!({"id":"d","type":"data","dataText":"private payload","title":"private title"}),
        );
        let path = file.store.path().to_owned();
        let layout = Layout::capture(&file.file.maps);
        let mut store = file
            .store
            .protect_note("d", "private-data-123", &layout)
            .unwrap()
            .store;
        let mut private = store.unlock("d", "private-data-123").unwrap();
        assert!(store.data_note("d").is_none());
        assert!(store.search_source().public_note("d").is_none());
        assert!(store.pack_undo("d", None, false, &"private undo").is_none());
        let undo = store
            .pack_undo("d", Some(&private), false, &"private undo")
            .unwrap();
        let mut stale = private.clone();
        store
            .edit_data_with_header(
                "d",
                Some(&mut private),
                "private title",
                "csv",
                "private edit\r\n".into(),
                false,
            )
            .unwrap();
        assert_eq!(private.data_note().unwrap()["dataHasHeader"], false);
        assert!(store.note("d").unwrap().get("dataHasHeader").is_none());
        assert!(
            store
                .edit_data_note("d", Some(&mut stale), "", "text", "bad".into())
                .is_err()
        );
        assert!(
            store
                .edit_data_note("d", None, "", "text", "bad".into())
                .is_err()
        );
        store.checkpoint(&layout).unwrap();
        for f in fs::read_dir(path.parent().unwrap()).unwrap().flatten() {
            if f.file_type().unwrap().is_file()
                && !f.file_name().to_string_lossy().ends_with(".lock")
            {
                assert!(
                    !String::from_utf8_lossy(&fs::read(f.path()).unwrap()).contains("private ")
                );
            }
        }
        drop((store, private, stale));
        let mut restored = Store::open(&path, None).unwrap();
        assert!(
            restored.store.recovered(),
            "{:?}",
            restored.store.recovery_warning()
        );
        let unlocked = restored.store.unlock("d", "private-data-123").unwrap();
        let record = unlocked.data_note().unwrap();
        assert_eq!(record["dataText"], "private edit\r\n");
        assert_eq!(record["dataLanguage"], "csv");
        assert_eq!(record["dataHasHeader"], false);
        assert_eq!(
            restored
                .store
                .unpack_undo::<String>("d", Some(&unlocked), false, undo)
                .as_deref(),
            Some("private undo")
        );
        restored.store.save(&layout).unwrap();
        assert!(
            Store::open(&path, None)
                .unwrap()
                .store
                .data_note("d")
                .is_none()
        );
    }

    #[test]
    fn growth_never_undercounts_control_characters_or_partial_utf8_matches() {
        let mut old = json!({"type":"data"});
        let mut next = old.clone();
        let same = "🎨".repeat(25_000);
        old["dataText"] = format!("{same}\r\n{same}").into();
        for change in ["\0".repeat(131070), "\n".repeat(8192), "y".to_string()] {
            next["dataText"] = format!("{same}{change}{same}").into();
            let a = serde_json::to_vec(&old).unwrap().len();
            let b = serde_json::to_vec(&next).unwrap().len();
            for budget in [0, 5, 8192, b.saturating_sub(a), b + 1, legacy_history::SIZE] {
                assert!(a + growth(&old, &next, budget).unwrap() >= b);
            }
        }
    }

    #[test]
    fn private_workspace_journal_roundtrip_and_bad_format_do_not_replace_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Videron.space");
        let password = "workspace-example-pass";
        let initial = Store::create_workspace(&path, "Workspace", Some(password)).unwrap();
        let mut file = initial
            .store
            .create_data_note("rows.txt", "", "text", None, 0., 0.)
            .unwrap();
        let id = file.file.maps[0].scene.nodes[0].id.clone();
        let layout = Layout::capture(&file.file.maps);
        let source = "afternoon-private-data\r\nПример\t42\r";
        file.store
            .edit_data_with_header(&id, None, "rows.txt", "tsv", source.into(), false)
            .unwrap();
        assert_eq!(
            file.store
                .edit_data_note(&id, None, "rows.txt", "invalid", "rejected".into()),
            Err(BAD_NOTE)
        );
        assert_eq!(file.store.data_note(&id).unwrap()["dataText"], source);
        file.store.checkpoint(&layout).unwrap();
        drop(file);
        let journal = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .find(|f| f.file_name().to_string_lossy().ends_with(".pending"))
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&fs::read(journal.path()).unwrap())
                .contains("afternoon-private-data")
        );
        let mut restored = Store::open(&path, Some(password)).unwrap();
        assert!(
            restored.store.recovered(),
            "{:?}",
            restored.store.recovery_warning()
        );
        assert_eq!(restored.store.data_note(&id).unwrap()["dataText"], source);
        restored.store.flush(&layout).unwrap();
        assert!(
            !fs::read_to_string(&path)
                .unwrap()
                .contains("afternoon-private-data")
        );
        let saved = Store::open(&path, Some(password)).unwrap();
        assert_eq!(saved.store.data_note(&id).unwrap()["dataLanguage"], "tsv");
        assert_eq!(saved.store.data_note(&id).unwrap()["dataHasHeader"], false);
        assert_eq!(saved.store.data_note(&id).unwrap()["dataText"], source);
    }

    #[test]
    fn data_format_only_replay_and_history_cannot_cross_note_kinds() {
        let (_dir, mut file) = open(
            json!({"id":"d","type":"data","title":"","dataText":"a,b\r","dataLanguage":"text","tags":[],"links":[],"body":[],"plain":"a,b\r","weight":4}),
        );
        let path = file.store.path().to_owned();
        let layout = Layout::capture(&file.file.maps);
        let history = file.store.pack_undo("d", None, false, &1).unwrap();
        assert!(file.store.pack_undo("d", None, true, &1).is_none());
        file.store
            .edit_data_note("d", None, "", "csv", "a,b\r".into())
            .unwrap();
        file.store.checkpoint(&layout).unwrap();
        drop(file);
        let mut restored = Store::open(&path, None).unwrap();
        assert!(restored.store.recovered());
        assert_eq!(
            restored.store.data_note("d").unwrap()["dataLanguage"],
            "csv"
        );
        restored.store.save(&layout).unwrap();
        drop(restored);
        fs::write(
            &path,
            json!({"areas":[],"notes":[{"id":"d","type":"text","title":"","body":[]}]}).to_string(),
        )
        .unwrap();
        let other = Store::open(&path, None).unwrap();
        assert!(!history.matches(&other.store, "d"));
        assert!(
            other
                .store
                .unpack_undo::<i32>("d", None, false, history)
                .is_none()
        );
    }
}
