use super::{COUNT, FIRST_LOOSE, SAMPLES, Store};
use crate::{save_layout::Layout, storage::OpenFile};
use serde_json::{Value, json};
use std::{fs, path::Path};

const IDS: [&str; 4] = [
    "e82d3c4c-e956-4697-8bee-ae96dbd4121d",
    "1520ba19-37da-49e9-af50-b6cc9fb1590c",
    "9C067E50-CEBC-4990-8574-A3027DF7DF42",
    "d01880dd-9819-4705-874c-74bf523dfdd6",
];

fn library(lang: &str) -> Value {
    let notes: Vec<_> = SAMPLES
        .iter()
        .enumerate()
        .map(|(i, sample)| {
            let mut note = sample.get(lang).unwrap_or(&sample["ru"]).clone();
            note["id"] = if i < FIRST_LOOSE {
                sample["id"].clone()
            } else {
                IDS[i - FIRST_LOOSE].into()
            };
            note["links"] = if i == FIRST_LOOSE {
                json!([IDS[1]])
            } else {
                json!([])
            };
            note["x"] = (i * 50).into();
            note["y"] = 20.into();
            note["extension"] = json!({"user":"keep me"});
            note
        })
        .collect();
    json!({"version":3,"active":"demo","spaces":{"demo":{"notes":notes,"areas":[]}}})
}

fn open(path: &Path, doc: &Value) -> OpenFile {
    fs::write(path, doc.to_string()).unwrap();
    Store::open(path, None).unwrap()
}

#[test]
fn v01_uuid_demo_is_localized_without_writing_the_source_or_its_layout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let doc = library("legacy");
    let mut opened = open(&path, &doc);
    let maps = &mut opened.file.maps;
    let store = &mut opened.store;
    let labels = [
        "In the margins",
        "A note for tomorrow",
        "Horizon line",
        "An open question",
    ];
    for lang in ["en", "fr", "ru", "ru", "en"] {
        store.project_demo_text(maps, lang);
        for (i, &id) in IDS.iter().enumerate() {
            let sample = store.demo_content(id, lang).unwrap();
            let node = maps[0].scene.nodes.iter().find(|n| n.id == id).unwrap();
            assert_eq!(sample["title"], node.title);
            assert_eq!(sample["plain"], node.plain);
            if lang != "ru" {
                assert_eq!(node.title, labels[i]);
            } else {
                assert_eq!(
                    doc["spaces"]["demo"]["notes"][FIRST_LOOSE + i]["title"],
                    node.title
                );
            }
            assert_eq!(node.pos.x, ((FIRST_LOOSE + i) * 50) as f32);
        }
        let atlas = store.demo_content("demo-0-0", lang).unwrap();
        assert_eq!(atlas["body"][2]["strokes"][0]["color"], "#93969a");
        let palette = store.demo_content("demo-0-3", "ru").unwrap();
        assert!(palette["plain"].as_str().unwrap().starts_with("Серебряный"));
        assert!(!store.changed(&Layout::capture(maps)));
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), doc.to_string());
    maps[0].scene.nodes[0].pos.x += 8.;
    store.save(&Layout::capture(maps)).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let records = saved["spaces"]["demo"]["notes"].as_array().unwrap();
    assert_eq!(records.len(), COUNT);
    for (i, note) in records.iter().enumerate() {
        let original = &doc["spaces"]["demo"]["notes"][i];
        for field in [
            "title",
            "plain",
            "bodyVersion",
            "tags",
            "body",
            "weight",
            "links",
            "id",
            "extension",
        ] {
            assert_eq!(note[field], original[field], "{i} {field}");
        }
    }
    let next = Store::open(&path, None).unwrap();
    assert_eq!(
        next.store.demo_content(IDS[0], "en").unwrap()["title"],
        labels[0]
    );
    assert_eq!(
        next.store.demo_content(IDS[0], "ru").unwrap()["title"],
        "На полях"
    );
}

#[test]
fn v01_demo_requires_builtin_space_exact_documents_ids_and_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let en = library("en");
    let mut personal = en.clone();
    personal["spaces"]["personal"] = personal["spaces"]["demo"].clone();
    personal["active"] = "personal".into();
    assert!(
        open(&path, &personal)
            .store
            .demo_content(IDS[0], "ru")
            .is_none()
    );

    let mut prefix = en.clone();
    prefix["spaces"]["demo"]["notes"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    let opened = open(&path, &prefix);
    for id in IDS {
        assert!(opened.store.demo_content(id, "ru").is_none());
    }
    let mut mixed = en.clone();
    let notes = &mut mixed["spaces"]["demo"]["notes"];
    notes
        .as_array_mut()
        .unwrap()
        .swap(FIRST_LOOSE, FIRST_LOOSE + 1);
    notes[FIRST_LOOSE + 2]["id"] = "not-a-demo-uuid".into();
    let opened = open(&path, &mixed);
    for id in [IDS[0], IDS[1], "not-a-demo-uuid"] {
        assert!(opened.store.demo_content(id, "ru").is_none());
    }
    assert_eq!(
        opened.store.demo_content(IDS[3], "ru").unwrap()["title"],
        "Вопрос без ответа"
    );

    let mut altered = en.clone();
    let notes = &mut altered["spaces"]["demo"]["notes"];
    notes[FIRST_LOOSE]["body"][0]["runs"][0]["bold"] = true.into();
    notes[FIRST_LOOSE + 1]["tags"] = json!(["mine"]);
    notes[FIRST_LOOSE + 2]["locked"] = true.into();
    notes[FIRST_LOOSE + 3]["plain"] = "different".into();
    notes[0]["body"][2]["strokes"][0]["color"] = "#71959b".into();
    notes[1]["title"] = "Different title".into();
    notes[2].as_object_mut().unwrap().remove("bodyVersion");
    let opened = open(&path, &altered);
    for id in IDS.into_iter().chain(["demo-0-0", "demo-0-1", "demo-0-2"]) {
        assert!(opened.store.demo_content(id, "ru").is_none(), "{id}");
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), altered.to_string());
}

#[test]
fn v01_search_and_markdown_take_the_visible_demo_snapshot_only() {
    use crate::full_text;
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let mut doc = library("ru");
    doc["spaces"]["demo"]["notes"][FIRST_LOOSE + 3]["title"] = "Авторский заголовок".into();
    let mut opened = open(&path, &doc);
    let store = &mut opened.store;
    let maps = &mut opened.file.maps;
    let layout = Layout::capture(maps);
    let ru = store.search_source();
    store.project_demo_text(maps, "en");
    let en = store.search_source();
    #[cfg(feature = "desktop")]
    let export = store.export_source(&layout).unwrap();
    assert!(!ru.stamp().unchanged(&en, IDS[0]));
    assert!(en.stamp().unchanged(&store.search_source(), IDS[0]));
    let record = en.public_note(IDS[0]).unwrap();
    assert_eq!(record["links"], json!([IDS[1]]));
    assert_eq!(record["extension"]["user"], "keep me");
    assert_eq!(
        en.public_note(IDS[3]).unwrap()["title"],
        "Авторский заголовок"
    );
    let cancelled = AtomicBool::new(false);
    let hits = full_text::find([(0, 0, record)], "groups easier to find", &cancelled).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, IDS[0]);
    // Frozen exports must keep the requested language even when the user
    // changes it before the worker starts writing files.
    store.project_demo_text(maps, "ru");
    assert_eq!(
        store.search_source().public_note(IDS[0]).unwrap()["title"],
        "На полях"
    );
    #[cfg(feature = "desktop")]
    {
        use crate::note_export::Format;
        let batch = export.build("", false, &|| false).unwrap();
        let root = batch.write(Format::Folder, dir.path(), &|| false).unwrap();
        let md = fs::read_to_string(root.join("In the margins.md")).unwrap();
        assert!(md.contains("Open space on the map makes groups easier to find."));
        assert!(!root.join("На полях.md").exists());
        assert!(root.join("Авторский заголовок.md").is_file());
    }
    assert!(!store.changed(&layout));
    assert_eq!(fs::read_to_string(&path).unwrap(), doc.to_string());
}

#[test]
fn v01_demo_first_edit_survives_language_changes_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let doc = library("ru");
    let mut opened = open(&path, &doc);
    let id = IDS[0];
    let store = &mut opened.store;
    store.project_demo_text(&mut opened.file.maps, "en");
    let before = store.search_source();
    let sample = store.demo_content(id, "en").unwrap();
    let mut body = sample["body"].as_array().unwrap().clone();
    body[0]["runs"][0]["bold"] = true.into();
    store.edit_note(id, "In the margins", &body).unwrap();
    assert!(store.demo_content(id, "ru").is_none());
    let after_edit = store.search_source();
    assert!(!before.stamp().unchanged(&after_edit, id));
    assert_eq!(after_edit.public_note(id).unwrap()["body"], json!(body));
    assert_eq!(
        before.public_note(id).unwrap()["body"],
        SAMPLES[FIRST_LOOSE]["en"]["body"]
    );
    store.save(&Layout::capture(&opened.file.maps)).unwrap();
    let after = Store::open(&path, None).unwrap();
    assert!(after.store.demo_content(id, "ru").is_none());
    let record = after.store.editor_note(id).unwrap();
    assert_eq!(record["body"], json!(body));
    assert_eq!(record["title"], "In the margins");
    assert_eq!(record["links"], json!([IDS[1]]));
    assert_eq!(record["extension"]["user"], "keep me");
    assert!(after.store.demo_content(IDS[1], "en").is_some());
}

#[test]
fn metadata_edits_keep_the_same_language_and_never_save_the_translation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let doc = library("ru");
    let mut opened = open(&path, &doc);
    let store = &mut opened.store;
    let maps = &mut opened.file.maps;
    let id = IDS[0];
    store.project_demo_text(maps, "en");
    let initial = store.search_source();
    assert!(store.set_link(id, "demo-0-0", true).unwrap());
    assert_eq!(
        store.demo_content(id, "en").unwrap()["title"],
        "In the margins"
    );
    let linked = store.search_source();
    assert!(!initial.stamp().unchanged(&linked, id));
    assert!(linked.stamp().unchanged(&store.search_source(), id));
    assert_eq!(
        linked.public_note(id).unwrap()["links"],
        json!([IDS[1], "demo-0-0"])
    );
    assert_eq!(linked.public_note(id).unwrap()["title"], "In the margins");

    let selected = ["demo-0-0".to_owned()];
    store.set_deleted(&selected, true).unwrap();
    assert!(store.demo_content(&selected[0], "en").is_none());
    assert!(store.demo_content(IDS[2], "en").is_some());
    let deleted = store.search_source();
    assert_eq!(deleted.public_note(id).unwrap()["links"], json!([IDS[1]]));
    assert_eq!(deleted.public_note(id).unwrap()["title"], "In the margins");
    store.set_deleted(&selected, false).unwrap();
    for lang in ["ru", "en"] {
        store.project_demo_text(maps, lang);
        let source = store.search_source();
        assert_eq!(
            source.public_note(id).unwrap()["title"],
            SAMPLES[FIRST_LOOSE][lang]["title"]
        );
        assert_eq!(
            source.public_note(id).unwrap()["links"],
            json!([IDS[1], "demo-0-0"])
        );
    }
    store.save(&Layout::capture(maps)).unwrap();
    let after = Store::open(&path, None).unwrap();
    let record = after.store.editor_note(id).unwrap();
    assert_eq!(record["title"], "На полях");
    assert_eq!(record["body"], SAMPLES[FIRST_LOOSE]["ru"]["body"]);
    assert_eq!(record["links"], json!([IDS[1], "demo-0-0"]));
}

#[cfg(feature = "desktop")]
#[test]
fn translated_copy_checks_the_visible_version_including_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let mut opened = open(&dir.path().join("library.json"), &library("ru"));
    let store = &mut opened.store;
    let maps = &mut opened.file.maps;
    store.project_demo_text(maps, "en");
    let first = store.copy_source(IDS[0], None).unwrap();
    assert!(first.current(store, None));
    store.set_link(IDS[0], IDS[2], true).unwrap();
    assert!(!first.current(store, None));
    let linked = store.copy_source(IDS[0], None).unwrap();
    assert!(linked.current(store, None));
    store.set_link(IDS[1], IDS[2], true).unwrap();
    assert!(linked.current(store, None));
    store.project_demo_text(maps, "ru");
    assert!(!linked.current(store, None));
    let russian = store.copy_source(IDS[0], None).unwrap();
    store.set_deleted(&[IDS[0].to_owned()], true).unwrap();
    assert!(!russian.current(store, None));
}
