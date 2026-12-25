//! End-to-end import checks using only disposable, local Go-compatible workspaces.
#![cfg(feature = "desktop")]

use base64::prelude::*;
use image::{DynamicImage, ImageFormat};
use serde_json::json;
use std::{cell::Cell, fs, io::Cursor, path::Path};
use videron_map::{
    note_import::{Batch, Mode},
    p,
    storage::{OpenFile, Store},
};

fn workspace(root: &Path, password: Option<&str>) -> OpenFile {
    let dir = root.join("Target");
    fs::create_dir(&dir).unwrap();
    Store::create_workspace(&dir.join("Videron.space"), "Fixture", password)
        .unwrap()
        .store
        .create_note("Keep", "Existing", None, 0., 0.)
        .unwrap()
}

fn note_id<'a>(file: &'a OpenFile, title: &str) -> &'a str {
    &file
        .file
        .maps
        .iter()
        .flat_map(|m| &m.scene.nodes)
        .find(|n| n.title == title)
        .unwrap_or_else(|| panic!("missing {title}"))
        .id
}

// Check the whole workspace, including the hidden history and recovery files.
fn sealed_files(dir: &Path, markers: &[&[u8]]) -> usize {
    let mut files = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files += sealed_files(&path, markers);
        } else {
            files += 1;
            let bytes = fs::read(&path).unwrap();
            for marker in markers {
                assert!(
                    memchr::memmem::find(&bytes, marker).is_none(),
                    "plaintext in {path:?}"
                );
            }
        }
    }
    files
}

#[test]
fn encrypted_vault_round_trip_keeps_tree_links_image_and_undo_private() {
    const PASSWORD: &str = "disposable-passphrase-8104";
    const BODY: &str = "PrivateObsidianBody9972";
    const PROJECT: &str = "InternalProject8496";
    const IDEA: &str = "PrivateIdeaFolder2184";
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("Vault");
    let ideas = vault.join("Research").join(IDEA);
    for dir in [&ideas, &vault.join("Elsewhere"), &vault.join("Assets")] {
        fs::create_dir_all(dir).unwrap();
    }
    let mut raster = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(5, 3)
        .write_to(&mut raster, ImageFormat::Png)
        .unwrap();
    let bytes = raster.into_inner();
    let payload = BASE64_STANDARD.encode(&bytes);
    fs::write(vault.join("Assets/graph.png"), &bytes).unwrap();
    fs::write(
        ideas.join("Plan.md"),
        format!("{BODY}\n\n[[Elsewhere/{PROJECT}|Project]]\n\n![[Assets/graph.png]]\n"),
    )
    .unwrap();
    fs::write(
        vault.join(format!("Elsewhere/{PROJECT}.md")),
        format!("[Plan](../Research/{IDEA}/Plan.md)\n"),
    )
    .unwrap();

    let original = workspace(tmp.path(), Some(PASSWORD));
    let path = original.store.path();
    let keep = note_id(&original, "Keep");
    let batch = Batch::read(
        std::slice::from_ref(&vault),
        Mode::Folder,
        p(380., 0.),
        &|| false,
    )
    .unwrap();
    let preview = batch.preview();
    assert_eq!(
        (
            preview.notes,
            preview.folders,
            preview.links,
            preview.images,
            preview.unresolved
        ),
        (2, 3, 2, 1, 0)
    );
    let destination = batch.destination().to_owned();
    // Confirmation must use the exact bytes that were previewed.
    fs::rename(&vault, tmp.path().join("Unmounted")).unwrap();
    let (done, undo) = original.store.import_notes(batch).unwrap();
    assert!(done.store.can_undo_import(&undo));
    let markers = [
        PASSWORD.as_bytes(),
        BODY.as_bytes(),
        PROJECT.as_bytes(),
        IDEA.as_bytes(),
        payload.as_bytes(),
        bytes.as_slice(),
    ];
    assert!(sealed_files(path.parent().unwrap(), &markers) >= 3);
    assert!(Store::open(path, None).is_err());
    assert!(Store::open(path, Some("incorrect")).is_err());
    let check = Store::open(path, Some(PASSWORD)).unwrap();
    assert!(check.store.encrypted());
    assert!(matches!(&check.history, Some(Ok(_))));
    assert!(!check.store.can_undo_import(&undo));
    let maps = &check.file.maps;
    let child = |index: usize, title: &str| {
        maps[index]
            .markers
            .iter()
            .find(|m| m.title == title)
            .unwrap()
            .target
    };
    let wrapper = child(0, "Импорт · Vault");
    assert_eq!(maps[wrapper].id, destination);
    let branch = child(child(wrapper, "Research"), IDEA);
    let other = child(wrapper, "Elsewhere");
    let plan = note_id(&check, "Plan");
    let project = note_id(&check, PROJECT);
    assert_eq!(maps[branch].scene.nodes[0].id, plan);
    assert_eq!(maps[other].scene.nodes[0].id, project);
    let record = check.store.editor_note(plan).unwrap();
    assert!(record["plain"].as_str().unwrap().contains(BODY));
    assert_eq!(record["links"], json!([project]));
    assert_eq!(
        check.store.editor_note(project).unwrap()["links"],
        json!([plan])
    );
    let image = record["body"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == "image")
        .unwrap();
    assert_eq!(image["src"], format!("data:image/png;base64,{payload}"));

    let restored = done.store.undo_import(&undo).unwrap();
    assert!(!restored.store.can_undo_import(&undo));
    let after = Store::open(path, Some(PASSWORD)).unwrap();
    assert_eq!(after.file.maps.len(), 1);
    assert_eq!(after.store.current_space().notes, 1);
    assert_eq!(after.store.editor_note(keep).unwrap()["plain"], "Existing");
    assert!(sealed_files(path.parent().unwrap(), &markers) >= 3);
}

#[test]
fn loose_files_use_existing_folder_keep_bytes_and_never_execute_code() {
    let tmp = tempfile::tempdir().unwrap();
    let original = workspace(tmp.path(), None);
    let md = tmp.path().join("Start.md");
    fs::write(&md, "Welcome").unwrap();
    let initial = Batch::read(&[md], Mode::File, p(400., 0.), &|| false).unwrap();
    let parent = initial.destination().to_owned();
    let (folder, _) = original.store.import_notes(initial).unwrap();
    let first = note_id(&folder, "Start");
    let sentinel = tmp.path().join("must-not-exist");
    let python = format!(
        "from pathlib import Path\nPath({}).touch()\n",
        json!(sentinel)
    );
    let csv = "name,value\nOne,7\nTwo,12";
    let raw = b"\xff\0\x01\x83";
    let names = ["script.py", "data.csv", "bytes.bin", "broken.txt"];
    let paths = names.map(|n| tmp.path().join(n));
    for (path, data) in paths
        .iter()
        .zip([python.as_bytes(), csv.as_bytes(), raw, raw])
    {
        fs::write(path, data).unwrap();
    }
    let batch = Batch::add_files(&paths, &parent, p(100., 80.), &|| false).unwrap();
    assert_eq!(batch.destination(), parent);
    assert_eq!((batch.preview().notes, batch.preview().attachments), (4, 2));
    let (added, undo) = folder.store.import_notes(batch).unwrap();
    let check = Store::open(added.store.path(), None).unwrap();
    assert_eq!(check.file.maps.len(), 2);
    let map = check.file.maps.iter().find(|m| m.id == parent).unwrap();
    assert_eq!(map.scene.nodes.len(), 5);
    for (name, lang, body) in [
        ("script.py", "python", python.as_str()),
        ("data.csv", "csv", csv),
    ] {
        let note = check.store.data_note(note_id(&check, name)).unwrap();
        assert_eq!(note["dataLanguage"], lang);
        assert_eq!(note["dataText"], body);
    }
    for name in &names[2..] {
        let note = check.store.editor_note(note_id(&check, name)).unwrap();
        let file = &note["body"][0];
        assert_eq!(file["type"], "attachment");
        assert_eq!(file["name"], *name);
        assert_eq!(file["data"], BASE64_STANDARD.encode(raw));
    }
    assert!(!sentinel.exists());
    let restored = added.store.undo_import(&undo).unwrap();
    assert_eq!(restored.store.current_space().folders, 1);
    assert_eq!(restored.store.current_space().notes, 2);
    assert_eq!(
        restored.store.editor_note(first).unwrap()["plain"],
        "Welcome"
    );
}

#[test]
fn cancellation_and_missing_destination_leave_disk_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let original = workspace(tmp.path(), None);
    let path = original.store.path();
    let before = fs::read(path).unwrap();
    let docs = ["One.md", "Two.md", "Three.md"].map(|s| tmp.path().join(s));
    for doc in &docs {
        fs::write(doc, "fixture").unwrap();
    }
    let calls = Cell::new(0);
    let result = Batch::read(&docs, Mode::Files, p(0., 0.), &|| {
        calls.set(calls.get() + 1);
        calls.get() >= 3
    });
    assert!(matches!(result, Err("Импорт отменён")));
    let lost = Batch::add_files(&docs, "deleted-folder", p(0., 0.), &|| false).unwrap();
    assert!(original.store.import_notes(lost).is_err());
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(
        Store::open(path, None).unwrap().store.current_space().notes,
        1
    );
}

#[test]
fn undo_refuses_pending_edits_and_concurrent_disk_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let original = workspace(tmp.path(), None);
    let doc = tmp.path().join("New.md");
    fs::write(&doc, "Original content").unwrap();
    let batch = Batch::read(&[doc], Mode::File, p(0., 0.), &|| false).unwrap();
    let (mut added, undo) = original.store.import_notes(batch).unwrap();
    let path = original.store.path();
    let id = note_id(&added, "New").to_owned();
    // A second writer commits while the importing client still has the receipt.
    let other = Store::open(path, None)
        .unwrap()
        .store
        .create_note("Later", "Keep new", None, 0., 0.)
        .unwrap();
    let before = fs::read(path).unwrap();
    assert!(added.store.can_undo_import(&undo));
    assert!(added.store.undo_import(&undo).is_err());
    added.store.rename(&id, None, "Pending").unwrap();
    assert!(!added.store.can_undo_import(&undo));
    assert!(added.store.undo_import(&undo).is_err());
    assert_eq!(added.store.editor_note(&id).unwrap()["title"], "Pending");
    assert_eq!(fs::read(path).unwrap(), before);
    let saved = Store::open(path, None).unwrap();
    assert_eq!(saved.store.current_space().notes, 3);
    assert_eq!(
        saved.store.editor_note(&id).unwrap()["plain"],
        "Original content"
    );
    assert_eq!(
        saved.store.editor_note(note_id(&other, "Later")).unwrap()["plain"],
        "Keep new"
    );
}

#[test]
fn repeated_zip_import_keeps_links_within_each_copy() {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    let tmp = tempfile::tempdir().unwrap();
    let original = workspace(tmp.path(), None);
    let path = tmp.path().join("Архив.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (name, body) in [
        ("Export/План.md", "[[Идеи]]"),
        ("Export/Идеи.md", "[План](План.md)"),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let read = || {
        Batch::read(std::slice::from_ref(&path), Mode::Zip, p(400., 0.), &|| {
            false
        })
        .unwrap()
    };
    let (one, _) = original.store.import_notes(read()).unwrap();
    let (two, receipt) = one.store.import_notes(read()).unwrap();
    let check = Store::open(original.store.path(), None).unwrap();
    let maps = &check.file.maps;
    let mut unique = std::collections::HashSet::new();
    for title in ["Импорт · Архив", "Импорт · Архив · 2"] {
        let map = maps.iter().find(|m| m.title == title).unwrap();
        // A generic ZIP carries its own Export folder, unlike a wrapped
        // vault identified by its .obsidian directory.
        assert_eq!(map.markers.len(), 1);
        let folder = &maps[map.markers[0].target];
        assert_eq!(folder.title, "Export");
        let nodes = &folder.scene.nodes;
        assert_eq!(nodes.len(), 2);
        for i in 0..2 {
            assert!(unique.insert(&nodes[i].id));
            let note = check.store.editor_note(&nodes[i].id).unwrap();
            assert_eq!(note["links"], json!([nodes[1 - i].id]));
        }
    }
    let undone = two.store.undo_import(&receipt).unwrap();
    assert_eq!(undone.store.current_space().folders, 2);
    assert_eq!(note_id(&undone, "План"), note_id(&one, "План"));
}

#[test]
fn bulk_import_checks_every_history_record_before_publishing_a_revision() {
    const SECRET: &str = "bulk-attachment-title-81";
    const PASSWORD: &str = "bulk-fixture-password-81";
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("Vault");
    fs::create_dir(&vault).unwrap();
    for index in 0..160 {
        fs::write(
            vault.join(format!("Note{index:03}.md")),
            format!("{SECRET}/{index}"),
        )
        .unwrap();
    }
    let read = || {
        Batch::read(
            std::slice::from_ref(&vault),
            Mode::Folder,
            p(200., 0.),
            &|| false,
        )
        .unwrap()
    };
    let initial = workspace(tmp.path(), Some(PASSWORD));
    let path = initial.store.path();
    let record_dir = path.parent().unwrap().join(".videron-sync");
    let archive = fs::read_dir(&record_dir)
        .unwrap()
        .filter_map(|d| d.ok().map(|d| d.path()))
        .find(|p| p.join("objects").is_dir())
        .unwrap();
    let before = fs::read(path).unwrap();
    let revisions = || fs::read_dir(archive.join("revisions")).unwrap().count();
    let count = revisions();
    let object = fs::read_dir(archive.join("objects"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let original = fs::read(&object).unwrap();
    fs::write(&object, b"damaged fixture").unwrap();
    assert!(initial.store.import_notes(read()).is_err());
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(revisions(), count);
    fs::write(object, original).unwrap();
    let (done, undo) = initial.store.import_notes(read()).unwrap();
    let check = Store::open(path, Some(PASSWORD)).unwrap();
    assert_eq!(check.store.current_space().notes, 161);
    assert!(matches!(check.history, Some(Ok(_))));
    assert_eq!(revisions(), count + 1);
    assert!(sealed_files(&record_dir, &[SECRET.as_bytes()]) >= 160);
    let restored = done.store.undo_import(&undo).unwrap();
    assert_eq!(restored.store.current_space().notes, 1);
}

#[test]
fn excalidraw_embedded_files_are_bound_to_the_approved_vault_and_survive_restart() {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    let temp = tempfile::tempdir().unwrap();
    let vault = temp.path().join("Vault");
    let zip_path = temp.path().join("Backup.zip");
    let mut image = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(5, 3)
        .write_to(&mut image, ImageFormat::Png)
        .unwrap();
    let expected = format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(image.get_ref())
    );
    let drawing = r##"# Excalidraw Data
## Embedded Files
asset: ![map](../Media/map%20preview.png)
## Drawing
~~~json
{"type":"excalidraw","version":2,"elements":[{"id":"photo","type":"image","x":0,"y":0,"width":24,"height":18,"fileId":"asset"}]}
~~~
"##;
    let name = "Plan/Scene.excalidraw.md";
    let mut archive = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
    for (path, source) in [
        (name, drawing.as_bytes()),
        ("Media/map preview.png", image.get_ref().as_slice()),
    ] {
        let target = vault.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, source).unwrap();
        archive
            .start_file(format!("Vault/{path}"), SimpleFileOptions::default())
            .unwrap();
        archive.write_all(source).unwrap();
    }
    archive.finish().unwrap();
    let one = Batch::read(&[vault.join(name)], Mode::File, p(0., 0.), &|| false).unwrap();
    assert_eq!(one.preview().images, 0);
    assert!(one.preview().skipped > 0);
    let batches = [(&vault, Mode::Folder), (&zip_path, Mode::Zip)].map(|(path, mode)| {
        Batch::read(std::slice::from_ref(path), mode, p(0., 0.), &|| false).unwrap()
    });
    fs::rename(&vault, temp.path().join("Detached")).unwrap();
    fs::rename(&zip_path, temp.path().join("Detached.zip")).unwrap();
    for batch in batches {
        assert_eq!(batch.preview().images, 1);
        assert_eq!(batch.preview().skipped, 0);
        let dir = tempfile::tempdir().unwrap();
        let original = workspace(dir.path(), None);
        let (done, _) = original.store.import_notes(batch).unwrap();
        let reopened = Store::open(done.store.path(), None).unwrap();
        let note = reopened
            .store
            .editor_note(note_id(&reopened, "Scene"))
            .unwrap();
        assert_eq!(note["body"][0]["board"]["elements"][0]["src"], expected);
    }
}
