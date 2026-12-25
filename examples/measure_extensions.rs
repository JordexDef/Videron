//! Extension host and language pack timings on disposable files. No GPUI,
//! WebView, executable extension content or personal profile is involved.
use serde_json::{Value, json};
use std::{fs, hint::black_box, path::Path, time::Instant};
use videron_map::{
    extensions::{
        ENGLISH_TEMPLATE, Grant, LanguagePack, Manifest, Request, save_language_template,
    },
    i18n::Translator,
    save_layout::Layout,
    storage::Store,
};

const WARMUPS: usize = 2;
const SAMPLES: usize = 31;

// Keep fixture creation, checks and destruction of the result outside each sample.
fn measure<T>(name: &str, run: impl Fn(usize) -> T, check: impl Fn(&T)) {
    let mut samples = [0.; SAMPLES];
    for pass in 0..WARMUPS + SAMPLES {
        let start = Instant::now();
        let result = black_box(run(pass));
        let elapsed = start.elapsed();
        check(&result);
        if pass >= WARMUPS {
            samples[pass - WARMUPS] = elapsed.as_secs_f64() * 1000.;
        }
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name} ms p50 {:.5} p95 {:.5} max {:.5}",
        samples[SAMPLES / 2],
        samples[SAMPLES * 95 / 100],
        samples[SAMPLES - 1]
    );
}

fn extensions(dir: &Path, count: usize, commands: usize, kib: usize) {
    let path = dir.join("extension.json");
    let actions: Vec<_> = (0..commands)
        .map(|i| {
            json!({"id":format!("read-{i}"), "scope":"note", "noteTypes":["text"],
            "title":format!("Read {i}")})
        })
        .collect();
    let manifest = json!({"apiVersion":1, "id":"bench.notes", "name":"Read",
        "commands":actions, "permissions":["notes.read"], "html":"<p>Ready</p>"});
    fs::write(&path, manifest.to_string()).unwrap();
    measure(
        &format!("manifest file {commands} commands"),
        |_| Manifest::from_path(&path).unwrap(),
        |view| {
            assert_eq!(view.commands.len(), commands);
            assert!(view.commands.last().unwrap().supports("text"));
        },
    );
    let view = Manifest::from_path(&path).unwrap();
    let text = "Я".repeat(512 * kib);
    let path = dir.join("library.json");
    {
        let mut notes: Vec<_> = (0..count)
            .map(|i| {
                json!({
                    "id":format!("n{i}"), "title":format!("Note {i}"), "tags":["#Work"],
                    "links":[format!("n{}", (i+1)%count), "private"],
                    "x":i%100, "y":i/100, "plain":"body-only",
                    "body":[{"type":"paragraph","runs":[{"text":"body-only"}]}]
                })
            })
            .collect();
        notes[0]["body"][0]["runs"][0]["text"] = text.clone().into();
        notes.push(json!({"id":"private", "title":"private", "sealed":true}));
        notes.push(json!({"id":"restricted","body":[{"type":"credentials"}]}));
        let fixture = json!({"areas":[], "notes":notes});
        fs::write(&path, serde_json::to_vec(&fixture).unwrap()).unwrap();
    }
    let mut opened = Store::open(&path, None).unwrap();
    let store = &opened.store;
    let maps = &mut opened.file.maps;
    let request = json!({"type":"videron:request", "method":"notes.read", "requestId":"1"});
    let grant = || Grant::new(&view, Some(commands - 1), Some(("n0".into(), "text"))).unwrap();
    measure(
        &format!("grant and read {kib} KiB"),
        |_| {
            let mut scope = grant();
            let kind = store.extension_note_type(scope.target().unwrap());
            let Request::Read(id) = scope.authorize(&request, kind).unwrap() else {
                panic!("unexpected grant")
            };
            store.extension_read(id).unwrap()
        },
        |note| {
            assert_eq!(note["id"], "n0");
            assert_eq!(note["text"], text);
        },
    );
    let mut scope = grant();
    assert_eq!(
        scope.authorize(&request, Some("text")),
        Ok(Request::Read("n0"))
    );
    assert!(scope.authorize(&request, Some("text")).is_err());
    assert!(store.extension_read("private").is_err());
    assert!(store.extension_read("restricted").is_err());

    measure(
        &format!("foreground capture {count} notes"),
        |_| (store.clone(), Layout::capture(maps)),
        |(copy, layout)| {
            assert!(copy.same_snapshot(&store));
            assert!(layout == &Layout::capture(maps));
        },
    );
    for (state, x) in [("saved", 0.), ("after move", -42.)] {
        if x != 0. {
            let node = maps[0]
                .scene
                .nodes
                .iter_mut()
                .find(|n| n.id == "n0")
                .unwrap();
            node.pos.x = x;
        }
        measure(
            &format!("metadata {count} notes {state}"),
            |_| store.extension_snapshot(maps).unwrap(),
            |data| {
                assert_eq!(data["notes"].as_array().unwrap().len(), count);
                let first = &data["notes"][0];
                assert_eq!(first["x"].as_f64(), Some(f64::from(x)));
                assert_eq!(first["links"], json!(["n1"]));
                assert_eq!(first["tags"], json!(["work"]));
                assert_eq!(data["notes"][count - 1]["links"], json!(["n0"]));
            },
        );
    }
    let mut data = store.extension_snapshot(maps).unwrap();
    data["type"] = "videron:data".into();
    data["apiVersion"] = 1.into();
    data["language"] = "ru".into();
    let bytes = data.to_string().len();
    println!("{count} public notes, {bytes} metadata bytes");
    measure(
        &format!("metadata JSON {count} notes"),
        |_| data.to_string(),
        |raw| {
            assert_eq!(raw.len(), bytes);
            for excluded in [
                "private",
                "restricted",
                "body-only",
                "\"body\"",
                "\"plain\"",
            ] {
                assert!(!raw.contains(excluded));
            }
        },
    );
}

// Map controls and editor actions. A partial pack exercises both translations
// and fallback to English in the same pass.
const LABELS: [&str; 8] = [
    "Карта",
    "Настройки",
    "Поиск по заметкам",
    "Закрыть",
    "Сохранить",
    "Отменить",
    "Копировать",
    "Вставить",
];

fn labels(name: &str, tr: &Translator, expected: [&str; 8], counter: &str) {
    assert_eq!(LABELS.map(|key| tr.text(key)), expected);
    let bytes = expected.iter().map(|s| s.len()).sum::<usize>() * 125;
    measure(
        &format!("1000 map and editor labels {name}"),
        |_| {
            let mut size = 0;
            for _ in 0..125 {
                for key in LABELS {
                    size += black_box(tr.text(black_box(key))).len();
                }
            }
            size
        },
        |size| assert_eq!(*size, bytes),
    );
    let params = [("count", "27"), ("total", "10000")];
    let format = || tr.format("{count} из {total}", &params);
    assert_eq!(format(), counter);
    measure(
        &format!("100 formatted counters {name}"),
        |_| (0..100).map(|_| black_box(format()).len()).sum::<usize>(),
        |size| assert_eq!(*size, counter.len() * 100),
    );
}

fn languages(dir: &Path) {
    let ru = Translator::new("ru", None);
    let en = Translator::new("en", None);
    let english = LABELS.map(|key| en.text(key));
    assert_eq!(english[0], "Map");
    assert_eq!(english[4], "Save");
    assert!(english.iter().zip(LABELS).all(|(&en, ru)| en != ru));
    labels("ru", &ru, LABELS, "27 из 10000");
    labels("en", &en, english, "27 of 10000");
    let mut french = english;
    french[0] = "Carte";
    french[4] = "Enregistrer";
    for count in [8, 8192] {
        let mut messages = json!({"Map":"Carte", "Save":"Enregistrer",
            "{count} of {total}":"{count} sur {total}"});
        for i in 3..count {
            let suffix = if i % 4 == 0 { " {name}" } else { "" };
            messages[format!("Note {i}{suffix}")] = format!("Fiche {i}{suffix}").into();
        }
        let source = json!({"apiVersion":1, "type":"language", "locale":"fr",
            "id":"bench.fr", "name":"Français", "messages":messages});
        let path = dir.join("pack.json");
        fs::write(&path, source.to_string()).unwrap();
        let check = |pack: &LanguagePack| {
            assert_eq!(pack.messages.len(), count);
            assert_eq!(pack.messages["Note 4 {name}"], "Fiche 4 {name}");
            let tr = Translator::new("fr", Some(pack));
            assert_eq!(tr.text("Карта"), "Carte");
            assert_eq!(tr.text("Сохранить"), "Enregistrer");
        };
        measure(
            &format!("pack validation {count} messages"),
            |_| LanguagePack::parse(&source).unwrap(),
            check,
        );
        measure(
            &format!("pack file {count} messages"),
            |_| LanguagePack::from_path(&path).unwrap(),
            check,
        );
        let pack = LanguagePack::from_path(&path).unwrap();
        measure(
            &format!("translator setup {count} messages"),
            |_| Translator::new("fr", Some(&pack)),
            |tr| assert_eq!(tr.text("Карта"), "Carte"),
        );
        let tr = Translator::new("fr", Some(&pack));
        labels(&format!("fr {count} messages"), &tr, french, "27 sur 10000");
    }

    let paths: Vec<_> = (0..WARMUPS + SAMPLES)
        .map(|i| dir.join(format!("template-{i}.json")))
        .collect();
    let template = ENGLISH_TEMPLATE.as_bytes();
    let source: Value = serde_json::from_slice(template).unwrap();
    let entries = source["messages"].as_object().unwrap();
    assert!(english.iter().all(|key| entries.contains_key(*key)));
    println!(
        "template {} entries, {} bytes",
        entries.len(),
        template.len()
    );
    measure(
        "template validation",
        |_| LanguagePack::parse(&source).unwrap(),
        |pack| {
            assert_eq!(pack.messages.len(), entries.len());
            assert!(pack.messages.iter().all(|(key, text)| key == text));
        },
    );
    measure(
        "template export to new file",
        |pass| {
            save_language_template(&paths[pass]).unwrap();
            &paths[pass]
        },
        |path| assert!(fs::read(path).unwrap() == template),
    );
    LanguagePack::from_path(&paths[0]).unwrap();
}

fn main() {
    let dir = tempfile::tempdir().unwrap();
    extensions(dir.path(), 27, 1, 1);
    extensions(dir.path(), 10_000, 32, 1024);
    languages(dir.path());
}
