//! Folder drops use the live store's session and a private temporary directory.
#![cfg(feature = "desktop")]

use base64::prelude::*;
use image::{DynamicImage, ImageFormat};
use serde_json::{Value, json};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};
use videron_map::{
    legacy_content::Source, note_export::Format, note_import::Batch, p, storage::Store,
};

fn workspace(root: &Path) -> Store {
    let path = root.join("Videron.space");
    let doc = json!({"name":"Local",
        "areas":[{"id":"port","name":"Harbor","folderLayoutVersion":1}],
        "notes":[{"id":"keep","title":"Existing","body":[]}]
    });
    fs::write(&path, doc.to_string()).unwrap();
    Store::open(&path, None).unwrap().store
}

fn prepare(store: &Store, paths: &[PathBuf]) -> Result<Batch, &'static str> {
    Batch::dropped_files(paths, "port", p(-40., 25.), store.import_session(), &|| {
        false
    })
}

// A 1x1 solid #276c83 still. Encoded with libaom-av1 and decoded once with
// libdav1d when preparing this fixture. No AVIF encoder or external tools
// are required by the test or by the client.
const AVIF: &str = concat!(
    "AAAAIGZ0eXBhdmlmAAAAAGF2aWZtaWYxbWlhZk1BMUEAAAD5bWV0YQAAAAAAAAAvaGRscgAAAAAA",
    "AAAAcGljdAAAAAAAAAAAAAAAAFBpY3R1cmVIYW5kbGVyAAAAAA5waXRtAAAAAAABAAAAHmlsb2MA",
    "AAAARAAAAQABAAAAAQAAASEAAAAaAAAAKGlpbmYAAAAAAAEAAAAaaW5mZQIAAAAAAQAAYXYwMUNv",
    "bG9yAAAAAGppcHJwAAAAS2lwY28AAAAUaXNwZQAAAAAAAAABAAAAAQAAABBwaXhpAAAAAAMICAgA",
    "AAAMYXYxQ4EgAAAAAAATY29scm5jbHgAAgACAAIAAAAAF2lwbWEAAAAAAAAAAQABBAECgwQAAAAi",
    "bWRhdAoEOAAGwTISFQAAAEgAAEADVJY+OkEjkU1A",
);

fn raster(format: ImageFormat) -> Vec<u8> {
    if format == ImageFormat::Avif {
        return BASE64_STANDARD.decode(AVIF).unwrap();
    }
    let mut buffer = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(3, 2)
        .write_to(&mut buffer, format)
        .unwrap();
    let bytes = buffer.into_inner();
    let decoded = image::load_from_memory_with_format(&bytes, format).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (3, 2));
    bytes
}

#[test]
fn dropped_images_and_attachments_reopen_and_export_byte_for_byte() {
    let temp = tempfile::tempdir().unwrap();
    let store = workspace(temp.path());
    let input = temp.path().join("input");
    fs::create_dir(&input).unwrap();
    let examples = [
        ("Buoy.png", Some("png"), raster(ImageFormat::Png)),
        ("Port.jpg", Some("jpeg"), raster(ImageFormat::Jpeg)),
        ("Chart.webp", Some("webp"), raster(ImageFormat::WebP)),
        ("Tide.gif", Some("gif"), raster(ImageFormat::Gif)),
        ("Route.bmp", Some("bmp"), raster(ImageFormat::Bmp)),
        ("Lake.avif", Some("avif"), raster(ImageFormat::Avif)),
        ("Глубина.raw", None, vec![0, 0x80, 0xff, 10, 0, 0xf7]),
        ("Недоступно.txt", None, vec![0xf0, 0x9f, 0xa6]),
        ("Blank.dat", None, Vec::new()),
    ];
    let paths = examples.each_ref().map(|(name, _, bytes)| {
        let file = input.join(name);
        fs::write(&file, bytes).unwrap();
        file
    });
    let batch = prepare(&store, &paths).unwrap();
    let preview = batch.preview();
    assert_eq!(
        (
            preview.notes,
            preview.images,
            preview.attachments,
            preview.skipped
        ),
        (9, 6, 3, 0)
    );
    assert_eq!(store.current_space().notes, 1);
    // Publishing the preview must not read its sources again.
    fs::rename(input, temp.path().join("detached")).unwrap();
    let (added, _) = store.import_notes(batch).unwrap();
    drop(added);
    let reopened = Store::open(store.path(), None).unwrap();
    let folder = reopened.file.maps.iter().find(|m| m.id == "port").unwrap();
    assert_eq!(folder.scene.nodes.len(), examples.len());
    let export = reopened
        .store
        .export_notes("port", false, &|| false)
        .unwrap();
    assert_eq!(
        (export.summary().images, export.summary().attachments),
        (6, 3)
    );
    let assets = export
        .write(Format::Folder, temp.path(), &|| false)
        .unwrap()
        .join("_attachments");
    for (name, mime, bytes) in examples {
        let node = folder.scene.nodes.iter().find(|n| n.title == name).unwrap();
        let record = reopened.store.editor_note(&node.id).unwrap();
        let block = &record["body"][0];
        let file_name = if let Some(mime) = mime {
            assert_eq!(block["type"], "image");
            assert_eq!(block["alt"], name);
            assert!(
                block["src"]
                    .as_str()
                    .unwrap()
                    .starts_with(&format!("data:image/{mime};base64,"))
            );
            name.to_owned()
        } else {
            assert_eq!(block["type"], "attachment");
            assert_eq!(block["name"], name);
            format!("{name}.bin")
        };
        let doc = Source::from_record(record).unwrap().open();
        let [file] = doc.files.as_slice() else {
            panic!("missing media in {name}")
        };
        assert_eq!(file.image, mime.is_some());
        assert_eq!(file.name, name);
        assert_eq!(file.data.as_ref(), bytes.as_slice(), "{name}");
        assert_eq!(fs::read(assets.join(file_name)).unwrap(), bytes, "{name}");
    }
}

#[test]
fn dropped_markdown_links_follow_each_new_copy_of_an_excalidraw_scene() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = workspace(temp.path());
    let drawing = json!({"type":"excalidraw","version":2,"elements":[
        {"id":"pier","type":"rectangle","x":10,"y":12,"width":44,"height":24}
    ]})
    .to_string();
    let paths = [
        ("Index.md", "[[Route]]\n\n[Plan](Jetty.excalidraw)"),
        ("Route.markdown", "[Back](Index.md)"),
        ("Jetty.excalidraw", drawing.as_str()),
    ]
    .map(|(name, content)| {
        let file = temp.path().join(name);
        fs::write(&file, content).unwrap();
        file
    });
    for _ in 0..2 {
        let batch = prepare(&store, &paths).unwrap();
        let preview = batch.preview();
        assert_eq!(
            (
                preview.notes,
                preview.links,
                preview.unresolved,
                preview.skipped
            ),
            (3, 3, 0, 0)
        );
        store = store.import_notes(batch).unwrap().0.store;
    }
    let file = Store::open(store.path(), None).unwrap();
    let doc: Value = serde_json::from_slice(&fs::read(store.path()).unwrap()).unwrap();
    let notes = doc["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 7);
    let mut seen = std::collections::HashSet::new();
    for copy in notes[1..].chunks_exact(3) {
        for note in copy {
            assert_eq!(note["areaId"], "port");
            assert!(seen.insert(note["id"].as_str().unwrap()));
        }
        let [index, route, sketch] = copy else {
            unreachable!()
        };
        assert_eq!(index["links"], json!([route["id"], sketch["id"]]));
        assert_eq!(route["links"], json!([index["id"]]));
        let reopened = file
            .store
            .editor_note(sketch["id"].as_str().unwrap())
            .unwrap();
        let block = &reopened["body"][0];
        assert_eq!(block["type"], "drawing");
        let first = &block["board"]["elements"][0];
        assert_eq!(first["type"], "rect");
        assert_eq!(first["w"].as_f64(), Some(44.));
        assert_eq!(first["h"].as_f64(), Some(24.));
    }
}

#[test]
fn oversized_folder_drops_reject_the_whole_selection_before_commit() {
    const LIMIT: &str = "До 5 000 файлов, не более 16 МиБ каждый и 32 МиБ вместе";
    const MAX: u64 = 16 * 1024 * 1024;
    let temp = tempfile::tempdir().unwrap();
    let store = workspace(temp.path());
    let before = fs::read(store.path()).unwrap();
    let sized = |name: &str, size| {
        let path = temp.path().join(name);
        fs::File::create(&path).unwrap().set_len(size).unwrap();
        path
    };
    let one = sized("one.bin", 1);
    let large = sized("too-big.bin", MAX + 1);
    assert_eq!(prepare(&store, &[one.clone(), large]).err(), Some(LIMIT));
    // This order exceeds 32 MiB by one byte but only the first 16 MiB
    // and one byte need to be read. No large data URLs are produced.
    let a = sized("a.bin", MAX);
    let b = sized("b.bin", MAX);
    assert_eq!(prepare(&store, &[a, one.clone(), b]).err(), Some(LIMIT));
    // A count check must precede reading and duplicate-name handling.
    let many = vec![one; 5001];
    assert_eq!(prepare(&store, &many).err(), Some(LIMIT));
    assert_eq!(
        Batch::dropped_files(
            &many[..5000],
            "port",
            p(0., 0.),
            store.import_session(),
            &|| true
        )
        .err(),
        Some("Импорт отменён")
    );
    assert_eq!(fs::read(store.path()).unwrap(), before);
    assert_eq!(
        Store::open(store.path(), None)
            .unwrap()
            .store
            .current_space()
            .notes,
        1
    );
}
