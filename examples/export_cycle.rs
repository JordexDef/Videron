//! cargo run --locked --release --example export_cycle -- [50|5000|ai]
//! One JSON line per measurement. With no arguments, run all three spaces.
//! Fixtures, opening the space and checking both copies are outside the timers.
//! Each AI time is the median of seven preparations after a warm-up, without
//! accessing the system clipboard.
use base64::prelude::*;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Cursor, Read},
    path::Path,
    time::Instant,
};
use videron_map::{
    ai_copy,
    note_export::{Format, Summary},
    save_layout::Layout,
    storage::Store,
};

fn image(i: usize) -> Value {
    let pixels = RgbImage::from_fn(64, 64, |x, y| Rgb([x as u8, y as u8, i as u8 * 17]));
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(pixels)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    json!({"type":"image","alt":format!("Site {i}.png"),
        "src":format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png.into_inner()))})
}

fn collection(count: usize) -> (Value, Summary) {
    let branches = if count == 50 { 5 } else { 50 };
    let mut areas = Vec::new();
    for i in 0..branches {
        let parent = format!("Area{i}");
        areas.push(json!({"id":parent,"name":parent}));
        for j in 0..2 {
            areas.push(
                json!({"id":format!("c{}",2*i+j),"parentId":parent,"name":format!("Chapter{j}")}),
            );
        }
    }
    let pictures: Vec<_> = (0..5).map(image).collect();
    let paragraph = "An example paragraph. ".repeat(12);
    let mut notes = Vec::with_capacity(count);
    for i in 0..count {
        // Pairs share a title and parent. Every other link crosses folders.
        let pair = i / 2;
        let mut note = json!({
            "id":format!("n{i}"),"areaId":format!("c{}",pair % (2 * branches)),
            "title":format!("Plan {pair}"),"links":[format!("n{}",(i + 1) % count)],
            "body":[
                {"type":"heading","runs":[{"text":format!("Section {i}")}]},
                {"type":"paragraph","runs":[{"text":paragraph},{"text":"Reference","href":"https://example.test/guide"}]},
                {"type":"paragraph","listStyle":"task","taskState":"done","runs":[{"text":"Review"}]}
            ]
        });
        if i % 2 == 0 {
            note["body"]
                .as_array_mut()
                .unwrap()
                .push(pictures[pair % pictures.len()].clone());
        }
        notes.push(note);
    }
    let mut space = json!({"name":"Collection","areas":areas});
    space["notes"] = Value::Array(notes);
    (
        space,
        Summary {
            notes: count,
            folders: 3 * branches,
            links: count,
            images: pictures.len(),
            ..Default::default()
        },
    )
}

fn samples() -> (Value, Summary) {
    let sheet = |name: &str, first: &str| {
        let mut cells = json!({"A1":first});
        for row in 2..=200 {
            let raw = if name == "Totals" {
                format!("=Prices!A{row}*2")
            } else {
                row.to_string()
            };
            cells[format!("A{row}")] = raw.into();
        }
        json!({"type":"drawing","presentation":"table","board":{"version":2,"elements":[
            {"id":name,"type":"table","name":name,"rows":200,"cols":20,"headerRows":[0],"cells":cells}
        ]}})
    };
    let objects: Vec<_> = (0..64)
        .map(|i| {
            json!({
                "id":format!("s{i}"),"type":"rect","x":(i%8)*120,"y":(i/8)*80,"w":108,"h":60,
                "label":format!("Stop {}",i+1),"stroke":"#244588","fill":"#eef4ff","lineWidth":2
            })
        })
        .collect();
    let space = json!({"name":"Samples","areas":[],"notes":[
        {"id":"data","type":"data","title":"Rows","dataLanguage":"csv","dataHasHeader":false,
            "dataText":"123,456,789\n".repeat(999_999) + "987,654,321"},
        {"id":"mixed","title":"Budget","plain":"private-cache","body":[
            {"type":"paragraph","runs":[{"text":"Planning notes","bold":true}]},
            sheet("Totals","Total"),sheet("Prices","Price"),image(0),
            {"type":"credentials","entries":[{"login":"private-login","password":"private-password"}]}
        ]},
        {"id":"drawing","type":"canvas","title":"Route","board":{"version":2,"elements":objects}}
    ]});
    (
        space,
        Summary {
            notes: 3,
            images: 1,
            redacted_credentials: 1,
            omitted_drawings: 1,
            ..Default::default()
        },
    )
}

fn verify(folder: &Path, zip: &Path, expected: Summary) -> usize {
    let mut archive = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
    let mut bytes = 0;
    let mut files = 0;
    let mut references = 0;
    let mut pictures = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let path = folder.join(entry.enclosed_name().unwrap());
        if entry.is_dir() {
            assert!(path.is_dir());
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        assert!(
            fs::read(path).unwrap() == data,
            "mismatch: {}",
            entry.name()
        );
        if expected.links > 0 && entry.name().ends_with(".md") {
            let text = std::str::from_utf8(&data).unwrap();
            assert!(text.contains("[Reference](<https://example.test/guide>)"));
            references += text.matches("- [Plan ").count();
            pictures += text.matches("![Site ").count();
        }
        bytes += data.len();
        files += 1;
    }
    assert_eq!(files, expected.notes + expected.images);
    let read = |file: &str| fs::read_to_string(folder.join(file)).unwrap();
    if expected.links > 0 {
        assert_eq!((references, pictures), (expected.links, expected.notes / 2));
        let first = read("Area0/Chapter0/Plan 0.md");
        assert!(first.contains("[Plan 0](./Plan%200%20%282%29.md)"));
        assert!(first.contains("![Site 0.png](../../_attachments/Site%200.png)"));
        assert!(read("Area0/Chapter0/Plan 0 (2).md").contains("[Plan 1](../Chapter1/Plan%201.md)"));
    } else {
        let mixed = read("Budget.md");
        assert!(mixed.contains("| 400 |") && mixed.contains("Учётные данные исключены"));
        assert!(!mixed.contains("private-"));
        assert!(read("Route.md").contains("Stop 64"));
        assert!(read("Rows.md").ends_with("987,654,321\n```\n"));
    }
    bytes
}

fn measure<T>(op: impl FnOnce() -> T) -> (T, f64) {
    let start = Instant::now();
    let value = op();
    (value, start.elapsed().as_secs_f64() * 1000.)
}

fn copy(id: &str, note: &Value) {
    // Validate a warm-up pair, then alternate which mode runs first.
    let prepare = |rich| ai_copy::prepare(note, rich, &|| false).unwrap();
    let plain = prepare(false);
    let rich = prepare(true);
    assert!(plain.html.is_none() && plain.text == rich.text);
    let text = &plain.text;
    let html = rich.html.as_deref().unwrap_or_default();
    assert!(!text.contains("private-") && !html.contains("private-"));
    assert!(!text.contains("base64,"));
    match id {
        "data" => {
            assert!(rich.html.is_none() && text.contains("No header row."));
            assert!(text.contains(note["dataText"].as_str().unwrap()));
        }
        "mixed" => {
            assert!(
                text.contains("Image 1 — Site 0.png") && text.contains("[Credentials omitted]")
            );
            let scene = text
                .split_once("```json\n")
                .unwrap()
                .1
                .split_once("\n```")
                .unwrap()
                .0;
            let table: Value = serde_json::from_str(scene).unwrap();
            let cells = &table["objects"][0]["cells"];
            for row in 2..=200 {
                let cell = &cells[format!("A{row}")];
                assert_eq!(cell["formula"], format!("=Prices!A{row}*2"));
                assert_eq!(cell["value"].as_f64(), Some(f64::from(row * 2)));
            }
        }
        "drawing" => assert!(text.contains("Drawing 1") && text.contains("Stop 64")),
        _ => unreachable!(),
    }
    if id != "data" {
        assert!(html.contains("<img ") && html.contains("data:image/png;base64,iVBORw0KGgo"));
    }
    let (text_bytes, html_bytes) = (text.len(), html.len());
    const N: usize = 7;
    #[cfg(windows)]
    let native_ms = {
        let mut native = [0.; N];
        for t in &mut native {
            let (encoded, elapsed) = measure(|| ai_copy::windows::encode(text));
            std::hint::black_box(encoded);
            *t = elapsed;
        }
        native.sort_unstable_by(f64::total_cmp);
        Some(native[N / 2])
    };
    #[cfg(not(windows))]
    let native_ms: Option<f64> = None;
    drop((plain, rich));
    let mut times = [[0.; N]; 2];
    for i in 0..N {
        for rich in [i % 2 == 1, i % 2 == 0] {
            let (output, ms) = measure(|| prepare(rich));
            assert_eq!(output.text.len(), text_bytes);
            assert_eq!(
                output.html.as_deref().map_or(0, str::len),
                if rich { html_bytes } else { 0 }
            );
            times[usize::from(rich)][i] = ms;
        }
    }
    for values in &mut times {
        values.sort_unstable_by(f64::total_cmp);
    }
    println!(
        "{}",
        json!({"operation":"ai","note":id,"samples":N,"native_ms":native_ms,
        "text_bytes":text_bytes,"html_bytes":html_bytes,"plain_ms":times[0][N/2],"rich_ms":times[1][N/2]})
    );
}

fn run(count: Option<usize>) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let (space, expected) = count.map_or_else(samples, collection);
    let mut file = json!({"format":"videron.space","version":1});
    file["space"] = space;
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    drop(file);
    let opened = Store::open(&path, None).unwrap();
    let ((source, preview), preview_ms) = measure(|| {
        let source = opened
            .store
            .export_source(&Layout::capture(&opened.file.maps))
            .unwrap();
        let preview = source.preview("").unwrap();
        (source, preview)
    });
    assert_eq!(
        (preview.notes, preview.folders, preview.redacted_credentials),
        (
            expected.notes,
            expected.folders,
            expected.redacted_credentials
        )
    );
    let (batch, build_ms) = measure(|| source.build("", false, &|| false).unwrap());
    assert_eq!(*batch.summary(), expected);
    let target = tmp.path().join("Export.zip");
    let (folder, folder_ms) =
        measure(|| batch.write(Format::Folder, tmp.path(), &|| false).unwrap());
    let (zip, zip_ms) = measure(|| batch.write(Format::Zip, &target, &|| false).unwrap());
    drop(batch);
    let output_bytes = verify(&folder, &zip, expected);
    println!(
        "{}",
        json!({"operation":"export","notes":expected.notes,"folders":expected.folders,
        "links":expected.links,"images":expected.images,"input_bytes":fs::metadata(path).unwrap().len(),
        "output_bytes":output_bytes,"zip_bytes":fs::metadata(zip).unwrap().len(),
        "preview_ms":preview_ms,"build_ms":build_ms,"folder_ms":folder_ms,"zip_ms":zip_ms})
    );
    if count.is_none() {
        let records = opened.store.search_source();
        for id in ["data", "mixed", "drawing"] {
            copy(id, records.public_note(id).unwrap());
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("50"), None) => run(Some(50)),
        (Some("5000"), None) => run(Some(5000)),
        (Some("ai"), None) => run(None),
        (None, None) => {
            run(Some(50));
            run(Some(5000));
            run(None);
        }
        _ => panic!("usage: export_cycle [50|5000|ai]"),
    }
}
