//! One isolated import per dataset. Build the disposable vault and verify
//! all links and embedded images outside the measured intervals.
//! cargo run --release --example import_cycle -- 5000 [--shared] [--zip]
use base64::prelude::*;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use serde_json::json;
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
    time::Instant,
};
use videron_map::{
    note_import::{Batch, Mode},
    p,
    storage::{OpenFile, Store},
};

const IMAGES: usize = 5;

fn note_path(i: usize, branches: usize) -> String {
    format!(
        "Area{:02}/Chapter{}/Note{i:04}",
        i % branches,
        (i / branches) % 2
    )
}

fn generate(vault: &Path, count: usize, branches: usize, zipped: bool) -> (usize, Vec<String>) {
    let mut total = 0;
    let mut archive = zipped.then(|| zip::ZipWriter::new(fs::File::create(vault).unwrap()));
    let mut add = |name: &str, bytes: &[u8]| {
        if let Some(writer) = &mut archive {
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            writer.start_file(name, options).unwrap();
            writer.write_all(bytes).unwrap();
        } else {
            fs::write(vault.join(name), bytes).unwrap();
        }
    };
    if !zipped {
        fs::create_dir_all(vault.join("Assets")).unwrap();
        fs::create_dir(vault.join(".obsidian")).unwrap();
    }
    add(".obsidian/ignored.md", b"hidden");
    let mut images = Vec::new();
    for i in 0..IMAGES {
        let raster = RgbImage::from_fn(64, 64, |x, y| Rgb([x as u8, y as u8, 17 * i as u8]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(raster)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let data = bytes.into_inner();
        total += data.len();
        add(&format!("Assets/picture{i}.png"), &data);
        images.push(format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(data)
        ));
    }
    for i in 0..count {
        let path = format!("{}.md", note_path(i, branches));
        if !zipped && i < branches * 2 {
            fs::create_dir_all(vault.join(&path).parent().unwrap()).unwrap();
        }
        let next = note_path((i + 1) % count, branches);
        let link = if i % 2 == 0 {
            format!("[[{next}|Next]]")
        } else {
            format!("[Next](../../{next}.md)")
        };
        let mut text = format!(
            "# Section {i}\n\n{} {link}\n\n- [ ] Review\n",
            "An example paragraph. ".repeat(12)
        );
        if i < IMAGES {
            text.push_str(&format!("\n![[Assets/picture{i}.png]]\n"))
        }
        total += text.len();
        add(&path, text.as_bytes());
    }
    if let Some(writer) = archive {
        writer.finish().unwrap();
    }
    (total, images)
}

fn verify(opened: &OpenFile, count: usize, branches: usize, images: &[String]) {
    let summary = opened.store.current_space();
    assert_eq!(summary.notes, count + 1);
    assert_eq!(summary.folders, 3 * branches + 1);
    let mut ids = vec![""; count];
    for map in &opened.file.maps {
        for node in &map.scene.nodes {
            if node.title == "Keep" {
                continue;
            }
            let i = node
                .title
                .strip_prefix("Note")
                .unwrap()
                .parse::<usize>()
                .unwrap();
            assert!(ids[i].is_empty());
            ids[i] = &node.id;
            assert_eq!(map.title, format!("Chapter{}", (i / branches) % 2));
        }
    }
    for (i, id) in ids.iter().enumerate() {
        let note = opened.store.editor_note(id).unwrap();
        assert_eq!(note["links"], json!([ids[(i + 1) % count]]));
        let src = note["body"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["type"] == "image")
            .and_then(|b| b["src"].as_str());
        assert_eq!(src, images.get(i).map(String::as_str));
    }
}

fn measure<T>(op: impl FnOnce() -> T) -> (T, f64) {
    let start = Instant::now();
    let value = op();
    (value, start.elapsed().as_secs_f64() * 1000.)
}

fn run(count: usize, shared: bool, zipped: bool) {
    let root = tempfile::tempdir().unwrap();
    let vault = root.path().join(if zipped { "Vault.zip" } else { "Vault" });
    let branches = if count == 50 { 5 } else { 50 };
    let (total, images) = generate(&vault, count, branches, zipped);
    let zip_bytes = if zipped {
        fs::metadata(&vault).unwrap().len()
    } else {
        0
    };
    let target = root.path().join("Target");
    fs::create_dir(&target).unwrap();
    let empty = if shared {
        Store::create_workspace(&target.join("Videron.space"), "Fixture", None).unwrap()
    } else {
        let path = target.join("library.json");
        let doc = json!({"version":3,"active":"main","spaces":{"main":{"name":"Fixture","areas":[],"notes":[]}}});
        fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        Store::open(&path, None).unwrap()
    };
    let original = empty
        .store
        .create_note("Keep", "Existing", None, 0., 0.)
        .unwrap();
    let marker = original.file.maps[0].scene.nodes[0].id.clone();
    let path = original.store.path().to_owned();
    let (batch, prepare) = measure(|| {
        Batch::read(
            std::slice::from_ref(&vault),
            if zipped { Mode::Zip } else { Mode::Folder },
            p(400., 0.),
            &|| false,
        )
        .unwrap()
    });
    let summary = batch.preview();
    assert_eq!(
        (
            summary.notes,
            summary.folders,
            summary.links,
            summary.images
        ),
        (count, 3 * branches, count, IMAGES)
    );
    assert_eq!((summary.unresolved, summary.skipped), (0, 0));
    let ((file, receipt), commit) = measure(|| original.store.import_notes(batch).unwrap());
    let written = fs::metadata(&path).unwrap().len();
    // Read a fresh projection from disk, even after the vault goes away.
    fs::rename(&vault, root.path().join("Disconnected")).unwrap();
    let (reopened, reopen) = measure(|| Store::open(&path, None).unwrap());
    verify(&reopened, count, branches, &images);
    drop(reopened);
    let (restored, undo) = measure(|| file.store.undo_import(&receipt).unwrap());
    assert_eq!(restored.store.current_space().notes, 1);
    let checked = Store::open(&path, None).unwrap();
    assert_eq!(
        (
            checked.store.current_space().notes,
            checked.store.current_space().folders
        ),
        (1, 0)
    );
    assert_eq!(
        checked.store.editor_note(&marker).unwrap()["plain"],
        "Existing"
    );
    println!(
        "import mode={} source={} zip_bytes={zip_bytes} notes={count} folders={} links={count} images={IMAGES} input_bytes={total} main_bytes={written} prepare_ms={prepare:.3} commit_ms={commit:.3} reopen_ms={reopen:.3} undo_ms={undo:.3}",
        if shared { "shared" } else { "library" },
        if zipped { "zip" } else { "folder" },
        3 * branches
    );
}

fn main() {
    let mut count = None;
    let mut shared = false;
    let mut zipped = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "50" | "5000" => count = Some(arg.parse::<usize>().unwrap()),
            "--shared" => shared = true,
            "--zip" => zipped = true,
            _ => panic!("usage: import_cycle [50|5000] [--shared] [--zip]"),
        }
    }
    if let Some(n) = count {
        run(n, shared, zipped)
    } else {
        run(50, shared, zipped);
        run(5000, shared, zipped)
    }
}
