//! tools/interop.ps1 -Mode Rollback. Only reads a synthetic Go fixture from
//! stdin. All Rust writes are confined to a fresh temporary directory.
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
};
use videron_map::{
    canvas_exchange::import,
    legacy_content::{Block, Kind, Source},
    save_layout::Layout,
    storage::{LOCKED, Store},
};

const PASSWORD: &str = "workspace-fixture-only";
const PRIVATE: &str = "document-fixture-only";
fn edit(record: &Value, caption: &str, km: &str) -> Vec<Value> {
    let mut body = record["body"].as_array().unwrap().clone();
    assert_eq!(body[2]["type"], "image");
    assert_eq!(body[2]["alt"], "coast.png");
    body[2]["fileName"] = "coast.png".into();
    body[2]["alt"] = caption.into();
    body[2]["displayWidth"] = 390.into();
    let cells = &mut body[3]["board"]["elements"][0]["cells"];
    assert_eq!(cells["B3"], "14");
    assert_eq!(cells["B4"], "=SUM(B2:B3)");
    cells["B3"] = km.into();
    let scene = import(include_bytes!("../fixtures/obsidian/Flow.excalidraw.md")).unwrap();
    body.push(json!({
        "type":"drawing", "id":"rollback-excalidraw", "presentation":"drawing", "board":scene
    }));
    body
}

// Go's JSON encoder emits 96 for a coordinate written as 96.0. Only
// normalize exact small integers in this test, leaving fractions intact.
fn normalize_scene_numbers(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(normalize_scene_numbers),
        Value::Object(fields) => fields.values_mut().for_each(normalize_scene_numbers),
        Value::Number(n) if n.is_f64() => {
            let coordinate = n.as_f64().unwrap();
            if coordinate.fract() == 0. && coordinate.abs() <= f64::from(i32::MAX) {
                *value = Value::from(coordinate as i32);
            }
        }
        _ => {}
    }
}

// Compare the compressed Markdown import with the original Excalidraw scene
// after Go has opened and written the library. Recompute the chart through the
// reader to catch stale projections even if the underlying JSON is intact.
fn verify_drawings(record: &Value, km: f64) {
    let imported = record["body"].as_array().unwrap().last().unwrap();
    assert_eq!(imported["id"], "rollback-excalidraw");
    let mut expected = import(include_bytes!("../fixtures/obsidian/Flow.excalidraw")).unwrap();
    let mut actual = imported["board"].clone();
    normalize_scene_numbers(&mut expected);
    normalize_scene_numbers(&mut actual);
    assert_eq!(actual, expected);
    let document = Source::from_record(record).unwrap().open();
    let Block::Drawing(drawing) = &document.blocks[3] else {
        panic!("missing drawing containing the table")
    };
    let Kind::Table(table) = &drawing.items[0].kind else {
        panic!("missing source table")
    };
    assert_eq!(table.cell(3, 1).number, Some(4. + km));
    let chart = drawing
        .items
        .iter()
        .find_map(|item| match &item.kind {
            Kind::Chart(chart) => Some(chart),
            _ => None,
        })
        .expect("missing chart");
    assert!(chart.bars);
    assert_eq!(chart.message, None);
    assert_eq!(chart.labels, ["Маяк", "Бухта"]);
    assert_eq!(chart.series.len(), 1);
    assert_eq!(chart.series[0].1, [Some(4.), Some(km)]);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let verified = match std::env::args().nth(1).as_deref() {
        Some("edit") => false,
        Some("reopen") => true,
        _ => return Err("Use tools/interop.ps1 -Mode Rollback".into()),
    };
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("library.json");
    let mut raw = Vec::new();
    std::io::stdin()
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut raw)?;
    assert!(!raw.is_empty() && raw.len() <= 2 * 1024 * 1024);
    fs::write(&path, raw)?;
    assert!(matches!(Store::open(&path, None), Err(LOCKED)));
    let mut opened = Store::open(&path, Some(PASSWORD))?;
    assert_eq!(opened.store.active(), Some("personal"));
    assert!(opened.store.public_title("log").is_none());
    let mut private = opened.store.unlock("log", PRIVATE)?;
    let normal = opened.store.editor_note("visible").unwrap();
    if verified {
        assert_eq!(normal["title"], "Go after rollback");
        assert_eq!(private.title(), "Rust private");
        let record = private.editor_note().unwrap();
        assert_eq!(record["legacyMapLabel"], "Старая подпись карты");
        assert_eq!(record["mapLabel"], "Private extension field");
        for (n, caption, km) in [
            (normal, "Побережье", "22"),
            (private.editor_note().unwrap(), "Закрытая бухта", "31"),
        ] {
            verify_drawings(n, km.parse()?);
            let body = &n["body"];
            assert_eq!(body[2]["alt"], caption);
            assert_eq!(body[2]["displayWidth"], 390);
            let cells = &body[3]["board"]["elements"][0]["cells"];
            assert_eq!(cells["B3"], km);
            assert_eq!(cells["B4"], "=SUM(B2:B3)");
        }
        return Ok(());
    }
    let body = edit(normal, "Побережье", "22");
    let secret = edit(private.editor_note().unwrap(), "Закрытая бухта", "31");
    opened.store.edit_note("visible", "Rust public", &body)?;
    opened
        .store
        .edit_private_note(&mut private, "Rust private", &secret)?;
    let layout = Layout::capture(&opened.file.maps);
    opened.store.checkpoint(&layout)?;
    drop(private);
    drop(opened);
    let mut recovered = Store::open(&path, Some(PASSWORD))?;
    assert!(recovered.store.recovered());
    assert_eq!(
        recovered.store.editor_note("visible").unwrap()["body"],
        Value::Array(body)
    );
    assert_eq!(
        recovered
            .store
            .unlock("log", PRIVATE)?
            .editor_note()
            .unwrap()["body"],
        Value::Array(secret)
    );
    recovered
        .store
        .flush(&Layout::capture(&recovered.file.maps))?;
    drop(recovered);
    std::io::stdout().write_all(&fs::read(&path)?)?;
    Ok(())
}
