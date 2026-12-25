//! Markdown exchange through disposable Go-compatible files and the real importer.
#![cfg(feature = "desktop")]

use base64::prelude::*;
use image::{DynamicImage, ImageFormat};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    path::Path,
};
use videron_map::{
    board::{Command, DropAt},
    note_export::Format,
    note_import::{Batch, Mode},
    p,
    save_layout::Layout,
    storage::{OpenFile, Store},
};

const BINARY: &[u8] = b"\0\xff\x83\x02\r\n";

fn project(root: &Path) -> (OpenFile, Vec<u8>) {
    let mut buffer = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(5, 3)
        .write_to(&mut buffer, ImageFormat::Png)
        .unwrap();
    let png = buffer.into_inner();
    let data_url = format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&png));
    let space = json!({
        "format":"videron.space", "version":1, "space":{
            "name":"Workspace",
            "areas":[
                {"id":"child","name":"Field work","parentId":"project"},
                {"id":"project","name":"Project"},
                {"id":"other","name":"Sibling"}
            ],
            "notes":[
                {"id":"index","areaId":"project","title":"Index (1)","tags":["roadmap"],
                    "links":["north","south","outside"],"body":[
                        {"type":"paragraph","listStyle":"task","taskState":"done",
                            "runs":[{"text":"Packed","bold":true}]}
                    ]},
                {"id":"north","areaId":"child","title":"Plan A","links":["index"],"body":[
                    {"type":"paragraph","runs":[{"text":"North"}]},
                    {"type":"image","alt":"Site map.png","src":data_url},
                    {"type":"attachment","name":"Raw data.dat","data":BASE64_STANDARD.encode(BINARY)}
                ]},
                {"id":"south","areaId":"child","title":"Plan A","links":["north"],"body":[
                    {"type":"paragraph","runs":[{"text":"South"}]}
                ]},
                {"id":"outside","areaId":"other","title":"Unrelated","body":[],"links":[]}
            ]
        }
    });
    let path = root.join("Videron.space");
    fs::write(&path, space.to_string()).unwrap();
    (Store::open(&path, None).unwrap(), png)
}

fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut result = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.file_type().unwrap().is_dir() {
            for (file, data) in files(&entry.path()) {
                result.insert(format!("{name}/{file}"), data);
            }
        } else {
            result.insert(name, fs::read(entry.path()).unwrap());
        }
    }
    result
}

fn contents(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut result = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        assert!(entry.enclosed_name().is_some());
        if entry.is_dir() {
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        assert!(result.insert(entry.name().to_owned(), data).is_none());
    }
    result
}

fn reimport(path: &Path, mode: Mode, png: &[u8]) {
    let batch = Batch::read(&[path.to_owned()], mode, p(0., 0.), &|| false).unwrap();
    let preview = batch.preview();
    assert_eq!((preview.notes, preview.folders, preview.links), (3, 1, 4));
    assert_eq!(
        (preview.images, preview.attachments, preview.unresolved),
        (1, 1, 0)
    );
    let wrapper = batch.destination().to_owned();
    let target = tempfile::tempdir().unwrap();
    let saved = target.path().join("Videron.space");
    let blank = Store::create_workspace(&saved, "Recovered", None).unwrap();
    blank.store.import_notes(batch).unwrap();
    let reopened = Store::open(&saved, None).unwrap();
    let maps = &reopened.file.maps;
    let root = maps.iter().find(|map| map.id == wrapper).unwrap();
    assert_eq!(root.markers.len(), 1);
    let child = &maps[root.markers[0].target];
    assert_eq!(child.title, "Field work");
    assert_eq!(child.scene.nodes.len(), 2);
    let find = |marker: &str| {
        reopened
            .store
            .public_notes()
            .find(|note| note["plain"].as_str().unwrap().contains(marker))
            .unwrap_or_else(|| panic!("missing {marker} in {mode:?}"))
    };
    let index = find("Packed");
    let north = find("North");
    let south = find("South");
    assert_eq!(index["title"], "Index (1)");
    assert_eq!(index["areaId"], wrapper);
    for note in [north, south] {
        assert_eq!(note["title"], "Plan A");
        assert_eq!(note["areaId"], child.id);
    }
    assert_ne!(north["id"], south["id"]);
    assert_eq!(index["links"], json!([north["id"], south["id"]]));
    assert_eq!(north["links"], json!([index["id"]]));
    assert_eq!(south["links"], json!([north["id"]]));
    assert_eq!(index["tags"], json!(["roadmap"]));
    let task = index["body"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["taskState"] == "done")
        .unwrap();
    assert_eq!(task["runs"][0]["bold"], true);
    let body = north["body"].as_array().unwrap();
    let image = body.iter().find(|b| b["type"] == "image").unwrap();
    assert_eq!(
        image["src"],
        format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png))
    );
    let file = body.iter().find(|b| b["type"] == "attachment").unwrap();
    assert_eq!(file["name"], "Raw data.dat");
    assert_eq!(file["data"], BASE64_STANDARD.encode(BINARY));
}

#[test]
fn selected_branch_round_trips_identically_as_folder_and_zip() {
    let tmp = tempfile::tempdir().unwrap();
    let (opened, png) = project(tmp.path());
    let store = opened.store;
    let original = fs::read(store.path()).unwrap();
    let whole = store.export_preview("").unwrap();
    assert_eq!((whole.notes, whole.folders), (4, 3));
    let preview = store.export_preview("project").unwrap();
    assert_eq!((preview.notes, preview.folders), (3, 1));
    let batch = store.export_notes("project", false, &|| false).unwrap();
    let summary = batch.summary();
    assert_eq!(
        (
            summary.notes,
            summary.links,
            summary.images,
            summary.attachments
        ),
        (3, 4, 1, 1)
    );
    let folder = batch.write(Format::Folder, tmp.path(), &|| false).unwrap();
    let archive = tmp.path().join("Копия.zip");
    batch.write(Format::Zip, &archive, &|| false).unwrap();
    let tree = files(&folder);
    assert_eq!(tree, contents(&archive));
    assert_eq!(tree.len(), 5);
    assert_eq!(tree["_attachments/Site map.png"], png);
    assert_eq!(tree["_attachments/Raw data.dat.bin"], BINARY);
    let text = |file: &str| std::str::from_utf8(&tree[file]).unwrap();
    let index = text("Index (1).md");
    assert!(index.contains("- [x] **Packed**"));
    assert!(index.contains("(./Field%20work/Plan%20A.md)"));
    assert!(index.contains("(./Field%20work/Plan%20A%20%282%29.md)"));
    assert!(!index.contains("Unrelated"));
    let north = text("Field work/Plan A.md");
    assert!(north.contains("(../Index%20%281%29.md)"));
    assert!(north.contains("(../_attachments/Site%20map.png)"));
    assert!(north.contains("[Raw data.dat](../_attachments/Raw%20data.dat.bin)"));
    assert!(text("Field work/Plan A (2).md").contains("(./Plan%20A.md)"));
    reimport(&folder, Mode::Folder, &png);
    reimport(&archive, Mode::Zip, &png);
    assert_eq!(fs::read(store.path()).unwrap(), original);
}

#[test]
fn preview_freezes_unsaved_folder_membership_and_titles_without_saving() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut opened, _) = project(tmp.path());
    let store = &mut opened.store;
    let original = fs::read(store.path()).unwrap();
    let (maps, board) = (&mut opened.file.maps, &mut opened.file.board);
    let from = maps.iter().position(|m| m.id == "other").unwrap();
    let to = maps.iter().position(|m| m.id == "project").unwrap();
    maps[from].scene.nodes[0].selected = true;
    board
        .run(
            maps,
            from,
            Command::Move {
                target: DropAt::Folder(to),
                leader: Some("outside".into()),
            },
        )
        .unwrap();
    store.rename("outside", None, "Pending title").unwrap();
    let source = store.export_source(&Layout::capture(maps)).unwrap();
    assert_eq!(source.preview("project").unwrap().notes, 4);
    board.history_with_store(maps, false, store).unwrap();
    store.rename("outside", None, "Later edit").unwrap();
    let latest = store.export_source(&Layout::capture(maps)).unwrap();
    assert_eq!(latest.preview("project").unwrap().notes, 3);

    let batch = source.build("project", false, &|| false).unwrap();
    assert_eq!(batch.summary().links, 5);
    let folder = batch.write(Format::Folder, tmp.path(), &|| false).unwrap();
    assert!(folder.join("Pending title.md").is_file());
    let index = fs::read_to_string(folder.join("Index (1).md")).unwrap();
    assert!(index.contains("[Pending title](./Pending%20title.md)"));
    assert_eq!(store.public_title("outside"), Some("Later edit"));
    assert_eq!(fs::read(store.path()).unwrap(), original);
}

#[test]
fn encrypted_go_workspace_requires_consent_and_excludes_an_open_private_note() {
    const FILE_PASSWORD: &str = "workspace-fixture-only";
    const NOTE_PASSWORD: &str = "document-fixture-only";
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let original = include_bytes!("../fixtures/protected/encrypted/Videron.space");
    fs::write(&path, original).unwrap();
    let store = Store::open(&path, Some(FILE_PASSWORD)).unwrap().store;
    let private = store.unlock("log", NOTE_PASSWORD).unwrap();
    let preview = store.export_preview("").unwrap();
    assert_eq!((preview.notes, preview.skipped_protected), (1, 1));
    assert!(store.export_notes("", false, &|| false).is_err());
    let batch = store.export_notes("", true, &|| false).unwrap();
    let summary = batch.summary();
    assert_eq!(
        (summary.notes, summary.skipped_protected, summary.links),
        (1, 1, 0)
    );
    assert_eq!((summary.images, summary.omitted_drawings), (1, 1));
    let folder = batch.write(Format::Folder, tmp.path(), &|| false).unwrap();
    let tree = files(&folder);
    assert_eq!(tree.len(), 2);
    let text = std::str::from_utf8(&tree["Схема пути.md"]).unwrap();
    assert!(text.contains("18 км"));
    assert!(text.contains("Запасы"));
    assert!(tree.contains_key("_attachments/coast.png"));
    for secret in [
        private.title(),
        FILE_PASSWORD,
        NOTE_PASSWORD,
        "videron.note",
    ] {
        assert!(!text.contains(secret));
    }
    assert!(fs::read(&path).unwrap().as_slice() == original);
}

#[test]
fn legacy_credentials_and_cached_text_stay_out_of_public_markdown() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let mut fixture: Value =
        serde_json::from_slice(include_bytes!("../fixtures/protected/open/Videron.space")).unwrap();
    // Older files can contain public credentials blocks that the current
    // editor will refuse to save. Keep the Go fixture's real sealed record.
    let space = &mut fixture["space"];
    space.as_object_mut().unwrap().shift_remove("_videronSync");
    space["areas"] = json!([{"id":"private","name":"Private"}]);
    space["notes"][0]["areaId"] = "private".into();
    space["notes"][1] = json!({
        "id":"scheme","title":"Visible","links":["log"],"plain":"secret-cache",
        "body":[
            {"type":"paragraph","runs":[{"text":"Public paragraph"}]},
            {"type":"credentials","entries":[{"password":"secret-password"}]},
            {"type":"drawing","board":{"elements":[
                {"type":"text","text":"secret-stale","body":[
                    {"type":"credentials","entries":[{"login":"secret-login"}]}
                ]}
            ]}}
        ]
    });
    fs::write(&path, fixture.to_string()).unwrap();
    let store = Store::open(&path, None).unwrap().store;
    let empty = store.export_preview("private").unwrap();
    assert_eq!((empty.notes, empty.skipped_protected), (0, 1));
    assert!(store.export_notes("private", false, &|| false).is_err());
    let preview = store.export_preview("").unwrap();
    assert_eq!(
        (
            preview.notes,
            preview.skipped_protected,
            preview.redacted_credentials
        ),
        (1, 1, 2)
    );
    let batch = store.export_notes("", false, &|| false).unwrap();
    assert_eq!(batch.summary().redacted_credentials, 2);
    assert_eq!(batch.summary().links, 0);
    let folder = batch.write(Format::Folder, tmp.path(), &|| false).unwrap();
    let tree = files(&folder);
    assert_eq!(tree.len(), 1);
    let text = std::str::from_utf8(&tree["Visible.md"]).unwrap();
    assert!(text.contains("Public paragraph"));
    assert_eq!(text.matches("Учётные данные исключены").count(), 2);
    assert!(!text.contains("secret-"));
}

#[test]
fn missing_scope_cancellation_and_busy_zip_leave_source_and_destination_intact() {
    let tmp = tempfile::tempdir().unwrap();
    let store = project(tmp.path()).0.store;
    let output = tmp.path().join("Output");
    fs::create_dir(&output).unwrap();
    let archive = output.join("Existing.zip");
    fs::write(&archive, b"keep original bytes").unwrap();
    let before = files(tmp.path());
    assert!(store.export_preview("missing").is_err());
    assert!(store.export_notes("missing", false, &|| false).is_err());
    assert!(store.export_notes("", false, &|| true).is_err());
    let batch = store.export_notes("", false, &|| false).unwrap();
    assert!(batch.write(Format::Zip, &archive, &|| false).is_err());
    assert!(batch.write(Format::Folder, &output, &|| true).is_err());
    assert!(
        batch
            .write(Format::Zip, &output.join("Cancelled.zip"), &|| true)
            .is_err()
    );
    assert_eq!(files(tmp.path()), before);
    assert_eq!(fs::read_dir(output).unwrap().count(), 1);
}

#[test]
fn shared_images_and_reserved_asset_folder_do_not_collide_or_fetch_remote_content() {
    let tmp = tempfile::tempdir().unwrap();
    let (open, png) = project(tmp.path());
    let path = open.store.path().to_path_buf();
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let space = &mut doc["space"];
    space["areas"][1]["name"] = "_attachments".into();
    let image = space["notes"][1]["body"][1].clone();
    space["notes"][0]["body"] =
        json!([image,{"type":"image","alt":"Remote","src":"https://example.invalid/path.png"}]);
    fs::write(&path, doc.to_string()).unwrap();
    let opened = Store::open(&path, None).unwrap();
    let batch = opened.store.export_notes("", false, &|| false).unwrap();
    assert_eq!(
        (batch.summary().images, batch.summary().skipped_images),
        (1, 1)
    );
    let folder = batch.write(Format::Folder, tmp.path(), &|| false).unwrap();
    let tree = files(&folder);
    assert_eq!(tree["_attachments/Site map.png"], png);
    assert_eq!(tree.keys().filter(|name| name.ends_with(".png")).count(), 1);
    let index = std::str::from_utf8(&tree["_attachments (2)/Index (1).md"]).unwrap();
    assert!(index.contains("](../_attachments/Site%20map.png)"));
    assert!(index.contains("Remote") && !index.contains("example.invalid"));
    let north = std::str::from_utf8(&tree["_attachments (2)/Field work/Plan A.md"]).unwrap();
    assert!(north.contains("](../../_attachments/Site%20map.png)"));
}

#[test]
fn english_roundtrip_changes_generated_captions_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut doc, _) = project(tmp.path());
    let en = videron_map::i18n::Translator::new("en", None);
    doc.store.rename("north", None, "Без названия").unwrap();
    doc.store.rename("south", None, "").unwrap();
    let source = doc
        .store
        .export_source(&Layout::capture(&doc.file.maps))
        .unwrap();
    let batch = source
        .build_localized("project", false, &en, &|| false)
        .unwrap();
    let folder = batch.write(Format::Folder, tmp.path(), &|| false).unwrap();
    let tree = files(&folder);
    assert!(tree.contains_key("Field work/Без названия.md"));
    assert!(tree.contains_key("Field work/Untitled.md"));
    assert!(
        std::str::from_utf8(&tree["Index (1).md"])
            .unwrap()
            .contains("## Related notes")
    );
    let imported =
        Batch::read_localized(&[folder], Mode::Folder, p(0., 0.), &en, &|| false).unwrap();
    assert_eq!(imported.preview().name, "Import · Project");
    assert_eq!(imported.preview().notes, 3);
}
