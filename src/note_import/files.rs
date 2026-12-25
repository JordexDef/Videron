//! Loose files are never executed. Binary files and undecodable text are
//! retained verbatim as attachments, including empty files.
use super::*;
use crate::storage::{import_data, import_text};
use crate::{legacy_grid::BAD_FORMAT, vault};
use base64::prelude::*;
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

const PROJECT_FILE: &str = "Файл пространства нельзя добавить в папку";

// A damaged project must not be copied into an ordinary data note. Inspect
// the envelope first and let the existing reader validate candidate headers
// without consulting any credential manager or opening a referenced path.
pub(super) fn workspace_json(text: &str) -> Result<bool> {
    fn field<'de, D, T>(d: D) -> std::result::Result<Option<T>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        T::deserialize(d).map(Some)
    }
    #[derive(Deserialize)]
    struct Header<'a> {
        #[serde(default, borrow, deserialize_with = "field")]
        vault: Option<&'a RawValue>,
        #[serde(borrow)]
        encrypted: Option<&'a RawValue>,
        #[serde(borrow)]
        kdf: Option<&'a RawValue>,
        #[serde(borrow)]
        cipher: Option<&'a RawValue>,
        #[serde(borrow)]
        format: Option<&'a RawValue>,
        #[serde(borrow)]
        space: Option<&'a RawValue>,
        #[serde(borrow)]
        version: Option<&'a RawValue>,
        #[serde(borrow)]
        active: Option<&'a RawValue>,
        #[serde(default, borrow, deserialize_with = "field")]
        spaces: Option<&'a RawValue>,
        #[serde(default, borrow, deserialize_with = "field")]
        areas: Option<&'a RawValue>,
        #[serde(default, borrow, deserialize_with = "field")]
        notes: Option<&'a RawValue>,
    }
    if !text.trim_start().starts_with('{') {
        serde_json::from_str::<&RawValue>(text).map_err(|_| BAD_FORMAT)?;
        return Ok(false);
    }
    let h = serde_json::from_str::<Header>(text).map_err(|_| BAD_FORMAT)?;
    let tag = |v: &RawValue| {
        (v.get().len() <= 128)
            .then(|| serde_json::from_str::<String>(v.get()).ok())
            .flatten()
    };
    if let Some(raw) = h.vault {
        let scope = tag(raw).ok_or(BAD_FORMAT)?;
        if !matches!(scope.as_str(), vault::PROJECT | vault::SPACE) {
            return Err(BAD_FORMAT);
        }
        vault::Envelope::parse(text.as_bytes(), &scope).map_err(|_| BAD_FORMAT)?;
        return Ok(true);
    }
    if h.encrypted.is_some_and(|v| v.get() == "true") || h.kdf.is_some() && h.cipher.is_some() {
        return Err(BAD_FORMAT);
    }
    let project = h
        .format
        .and_then(tag)
        .is_some_and(|s| s.starts_with("videron."))
        || h.space.is_some() && h.version.is_some()
        || h.spaces.is_some() && (h.active.is_some() || h.version.is_some())
        || h.areas.is_some() && h.notes.is_some();
    if !project {
        return Ok(false);
    }
    let document = crate::legacy_grid::workspace(text).map_err(|_| BAD_FORMAT)?;
    if document.notes.is_none() || document.areas.is_none() {
        return Err(BAD_FORMAT);
    }
    Ok(true)
}

fn language(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "txt" | "log" => "text",
        "json" => "json",
        "jsonl" | "ndjson" => "jsonl",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" => "typescript",
        "py" => "python",
        "sql" => "sql",
        "html" | "htm" => "html",
        "css" => "css",
        _ => return None,
    })
}

pub(super) fn decode(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let endian = if bytes[0] == 255 {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        return char::decode_utf16(bytes[2..].chunks_exact(2).map(|p| endian([p[0], p[1]])))
            .collect::<std::result::Result<String, _>>()
            .ok();
    }
    std::str::from_utf8(bytes)
        .ok()
        .filter(|s| !s.contains('\0'))
        .map(|s| s.trim_start_matches('\u{feff}').to_owned())
}

pub(super) fn read(items: Vec<(String, Vec<u8>)>, cancel: &dyn Fn() -> bool) -> Result<Parsed> {
    prepare(items, false, cancel)
}

pub(super) fn prepare(
    items: Vec<(String, Vec<u8>)>,
    dropped: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<Parsed> {
    let mut notes = Vec::new();
    let mut docs = Vec::new();
    let mut images = 0;
    let mut order = HashMap::new();
    for (name, bytes) in items {
        if cancel() {
            return Err(CANCELLED);
        }
        if order.insert(name.clone(), order.len()).is_some() {
            return Err("Повторяются имена файлов. Выберите папку целиком");
        }
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        if dropped && ext == "space" {
            return Err(PROJECT_FILE);
        }
        let lang = language(&ext);
        let formatted = matches!(
            ext.as_str(),
            "md" | "markdown" | "excalidraw" | "csv" | "tsv"
        );
        let mut note = if matches!(
            ext.as_str(),
            "png" | "gif" | "jpeg" | "jpg" | "bmp" | "webp" | "avif"
        ) && let Some(src) = source::data_url(&bytes)
        {
            images += 1;
            docs.push(Source {
                path: name.clone(),
                text: String::new(),
                image: Some(src.clone()),
                attachment: None,
            });
            import_text(&name, vec![json!({"type":"image","src":src,"alt":name})])?
        } else if (lang.is_some() || formatted)
            && let Some(text) = decode(&bytes)
        {
            if let Some(lang) = lang {
                if dropped && lang == "json" && workspace_json(&text)? {
                    return Err(PROJECT_FILE);
                }
                import_data(&name, &text, lang)?
            } else {
                docs.push(Source {
                    path: name,
                    text,
                    image: None,
                    attachment: None,
                });
                continue;
            }
        } else {
            import_text(
                &name,
                vec![json!({"type":"attachment","name":name,"data":BASE64_STANDARD.encode(bytes)})],
            )?
        };
        note["id"] = fresh_id()?.into();
        notes.push(Document {
            path: name,
            note,
            links: Vec::new(),
        });
    }
    let mut parsed = parse::convert(docs, cancel)?;
    // Resolve links to selected delimited files in the same pass as Markdown,
    // but keep their extension like every other loose data file.
    for item in &mut parsed.notes {
        if item.note["type"] == "data" {
            item.note["title"] = item.path.as_str().into();
        }
    }
    parsed.notes.append(&mut notes);
    parsed
        .notes
        .sort_by_key(|item| order.get(&item.path).copied());
    parsed.images += images;
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Store;
    use std::{fs, path::Path};

    fn fixture(dir: &Path) -> Store {
        let target = dir.join("Target");
        fs::create_dir(&target).unwrap();
        Store::create_workspace(&target.join("Videron.space"), "Fixture", None)
            .unwrap()
            .store
    }

    #[test]
    fn folder_drop_distinguishes_project_headers_from_data() {
        for header in [
            r#"{"notes":[],"areas":[]}"#,
            r#"{"version":1,"active":"demo","spaces":{"demo":{"notes":[],"areas":[]}}}"#,
            r#"{"version":3,"active":"a","spaces":{"a":{"areas":[],"notes":[]}}}"#,
            r#"{"format":"videron.space","version":1,"space":{"notes":[],"areas":[]}}"#,
        ] {
            assert_eq!(workspace_json(header), Ok(true));
        }
        for data in [
            r#"{"version":3,"active":true,"value":7}"#,
            r#"{"format":"weather","notes":["port"]}"#,
            r#"{"nested":{"notes":[],"areas":[]}}"#,
            r#"[{"vault":"videron.project"}]"#,
            "null",
        ] {
            assert_eq!(workspace_json(data), Ok(false));
        }
        for damaged in [
            r#"{"vault":"videron.project"}"#,
            r#"{"vault":"videron\u002espace"}"#,
            r#"{"vault":"bogus","version":3}"#,
            r#"{"vault":null}"#,
            r#"{"version":3,"active":"p","spaces":null}"#,
            r#"{"kdf":"argon2id","cipher":"aes-256-gcm"}"#,
            r#"{"encrypted":true}"#,
            r#"{"notes":"text","areas":["land","sea"]}"#,
            r#"{"version":3,"active":"missing","spaces":{}}"#,
            r#"{"format":"videron.space","space":{}}"#,
            r#"{"version":3,"active":"a","spaces":"#,
        ] {
            assert_eq!(workspace_json(damaged), Err(BAD_FORMAT));
        }
    }

    #[test]
    fn main_map_classifies_json_before_opening_or_importing() {
        let dir = tempfile::tempdir().unwrap();
        let store = fixture(dir.path());
        let path = dir.path().join("drop.json");
        let read = || Batch::dropped_json(&path, p(-7., 8.), store.import_session(), &|| false);
        fs::write(&path, r#"{"notes":[],"areas":[]}"#).unwrap();
        assert!(read().unwrap().is_none());
        fs::write(&path, r#"{"vault":"unknown"}"#).unwrap();
        assert!(matches!(read(), Err(BAD_FORMAT)));
        let document = "{\"heading\":127}\r\n";
        fs::write(&path, document).unwrap();
        let preview = read().unwrap().unwrap();
        fs::write(&path, "[]").unwrap();
        assert_eq!(preview.destination(), "");
        assert_eq!(preview.notes[0]["dataLanguage"], "json");
        assert_eq!(preview.notes[0]["dataText"], document);
        assert_eq!(preview.notes[0]["x"].as_f64(), Some(-7.));
        assert_eq!(preview.notes[0]["y"].as_f64(), Some(8.));
    }

    #[test]
    fn folder_drop_keeps_input_order_and_wraps_after_five_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = fixture(dir.path());
        let sentinel = dir.path().join("not-executed");
        let script = format!(
            "from pathlib import Path\r\nPath({}).touch()\r\n",
            json!(sentinel)
        );
        let json = "{ \"port\": 99 }\r\n";
        let files = ["a.JSON", "b.Py", "c.txt", "d.txt", "e.txt", "f.txt"]
            .map(|name| dir.path().join(name));
        for (path, text) in files.iter().zip([json, &script, "c", "d", "e", "f"]) {
            fs::write(path, text).unwrap();
        }
        let batch = Batch::dropped_files(
            &files,
            "port",
            p(-73., 15.),
            store.import_session(),
            &|| false,
        )
        .unwrap();
        assert_eq!(batch.preview().notes, 6);
        assert_eq!(batch.destination(), "port");
        assert_eq!(batch.notes[0]["dataLanguage"], "json");
        assert_eq!(batch.notes[0]["dataText"], json);
        assert_eq!(batch.notes[1]["dataLanguage"], "python");
        assert_eq!(batch.notes[1]["dataText"], script);
        assert!(!sentinel.exists());
        for (note, (x, y)) in batch.notes.iter().zip([
            (-73., 15.),
            (37., 15.),
            (147., 15.),
            (257., 15.),
            (367., 15.),
            (-73., 125.),
        ]) {
            assert_eq!(note["areaId"], "port");
            assert_eq!(note["x"].as_f64(), Some(x));
            assert_eq!(note["y"].as_f64(), Some(y));
        }
    }

    #[test]
    fn folder_drop_rejects_an_entire_mixed_batch_with_a_project() {
        let dir = tempfile::tempdir().unwrap();
        let store = fixture(dir.path());
        let text = dir.path().join("first.py");
        fs::write(&text, "heading = 127").unwrap();
        for (name, bytes) in [
            (
                "project.JSON",
                "\u{feff}{\"version\":3,\"active\":\"p\",\"spaces\":{\"p\":{\"areas\":[],\"notes\":[]}}}",
            ),
            ("saved.SPACE", "unknown format"),
        ] {
            let project = dir.path().join(name);
            fs::write(&project, bytes).unwrap();
            let batch = Batch::dropped_files(
                &[text.clone(), project],
                "",
                Pos::default(),
                store.import_session(),
                &|| false,
            );
            assert!(matches!(batch, Err(PROJECT_FILE)));
        }
    }

    #[test]
    fn folder_drop_cannot_cross_a_reopen_of_the_same_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let store = fixture(dir.path());
        let path = dir.path().join("port.json");
        fs::write(&path, "[]").unwrap();
        let batch =
            Batch::dropped_files(&[path], "", Pos::default(), store.import_session(), &|| {
                false
            })
            .unwrap();
        let before = fs::read(store.path()).unwrap();
        let reopened = Store::open(store.path(), None).unwrap().store;
        assert!(store.clone().accepts_import(&store.import_session()));
        assert!(!reopened.accepts_import(&store.import_session()));
        assert!(matches!(
            reopened.import_notes(batch),
            Err("Импорт отменён")
        ));
        assert_eq!(fs::read(store.path()).unwrap(), before);
    }
}
