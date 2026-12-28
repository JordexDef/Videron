//! Exercise the real startup path across independent GPUI processes.
//! The child uses only a disposable profile and a copy of the Go map fixture.
#![cfg(feature = "screenshots")]
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn launch(profile: &Path, stage: &str) -> Value {
    // On Windows a second GPUI process can take activation during the 500 ms
    // tab hover. Losing activation legitimately cancels an in-progress drag.
    // Isolate only the checks which need uninterrupted pointer capture.
    static WINDOWS: std::sync::RwLock<()> = std::sync::RwLock::new(());
    let exclusive = stage.starts_with("password-")
        || stage.starts_with("settings-")
        || stage.starts_with("display-")
        || stage.starts_with("keyboard-")
        || stage.starts_with("creation-")
        || stage.starts_with("editor-location-")
        || stage.starts_with("editor-find-")
        || stage.starts_with("editor-links-")
        || stage.starts_with("canvas-media-")
        || stage.starts_with("canvas-header-")
        || stage.starts_with("canvas-parity-")
        || stage.starts_with("inline-sketch-")
        || stage.starts_with("editor-text-")
        || stage.starts_with("editor-tab-")
        || stage.starts_with("late-media-")
        || stage.starts_with("startup-")
        || stage.starts_with("editor-code-")
        || stage.starts_with("note-copy-")
        || stage.starts_with("editor-blocks-")
        || stage.starts_with("sheet-follow-")
        || stage.starts_with("sheet-cut-")
        || stage.starts_with("map-file-drop-")
        || stage.starts_with("credentials-ui-")
        || stage.starts_with("sealed-conflict-")
        || stage.starts_with("shared-deferred-")
        || stage.starts_with("shared-details-")
        || stage.starts_with("shared-search-")
        || stage.starts_with("shared-routes-")
        || stage.starts_with("grid-form-")
        || stage.starts_with("tiles-")
        || stage.starts_with("workspace-actions-")
        || stage.starts_with("sheet-formula-")
        || stage.starts_with("folder-keys-")
        || stage.starts_with("appearance-")
        || stage.starts_with("tree-drag-")
        || stage.starts_with("sheet-mixed-")
        || stage.starts_with("sheet-transfer-")
        || stage.starts_with("find-")
        || stage.starts_with("collections-")
        || stage.starts_with("wayfinding-")
        || stage.starts_with("project-view-")
        || stage.starts_with("relocation-")
        || stage.starts_with("task-map-")
        || stage.starts_with("focus-mode-")
        || stage.starts_with("power-")
        || stage.starts_with("exit-")
        || stage.starts_with("placement-")
        || stage.starts_with("server-")
        || stage.starts_with("map-box-")
        || stage.starts_with("map-picker-")
        || stage.starts_with("map-reading-")
        || stage.starts_with("look-")
        || stage.starts_with("map-routes-")
        || stage.starts_with("map-metrics-")
        || stage.starts_with("map-transition-")
        || stage.starts_with("full-text-search-")
        || stage.starts_with("search-filters-")
        || stage.starts_with("search-occurrences-")
        || stage.starts_with("map-search-")
        || stage.starts_with("search-grid-")
        || stage.starts_with("quick-capture-")
        || stage.starts_with("speech-")
        || stage.starts_with("data-editor-")
        || stage.starts_with("voice-")
        || stage.starts_with("quick-editor-")
        || matches!(
            stage,
            "editor-return"
                | "legacy-excalidraw"
                | "legacy-excalidraw-reopen"
                | "tabs-light"
                | "tabs-dark"
                | "block-transfer-light"
                | "block-transfer-dark"
        );
    if exclusive {
        let _guard = WINDOWS.write().unwrap_or_else(|e| e.into_inner());
        run_window(profile, stage)
    } else {
        let _guard = WINDOWS.read().unwrap_or_else(|e| e.into_inner());
        run_window(profile, stage)
    }
}

fn run_window(profile: &Path, stage: &str) -> Value {
    let exe = env!("CARGO_BIN_EXE_videron-map");
    #[cfg(target_os = "linux")]
    let exe = std::env::var_os("VD_TEST_WEBKIT_BIN").unwrap_or_else(|| exe.into());
    let mut cmd = Command::new(exe);
    if stage.starts_with("server-device-") {
        cmd.env("COMPUTERNAME", "Videron Studio");
    }
    if stage.starts_with("data-editor-python-missing-") {
        cmd.env("PATH", profile);
    }
    cmd.arg("--smoke")
        .arg(format!("--library-check={stage}"))
        .env("VIDERON_LIBRARY_FIXTURE", profile);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn().unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "{stage} exited with {status}");
            break;
        }
        let long_idle =
            stage == "server-project-publish" && std::env::var_os("VD_PROJECT_IDLE_LONG").is_some();
        if start.elapsed() > Duration::from_secs(if long_idle { 165 } else { 60 }) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("library check timed out at {stage}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    serde_json::from_slice(&fs::read(profile.join("library.json")).unwrap()).unwrap()
}

#[test]
fn creation_targets_in_both_themes_and_after_restart() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное",
            "areas":[
                {"id":"studio","name":"Студия"},
                {"id":"archive","name":"Архив","parentId":"studio"},
                {"id":"seats","name":"Проекты","grid":{"cols":3,"rows":2,"spacing":127,"rowSpacing":116,"x":0,"y":0}}
            ],
            "notes":[{"id":"keep","title":"План","body":[],"areaId":"seats","slot":0,"pinned":true}]
        }}});
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let result = launch(dir.path(), &format!("creation-grid-{theme}"));
        let notes = result["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 6);
        for (i, n) in notes.iter().enumerate() {
            assert_eq!(n["areaId"], "seats");
            assert_eq!(n["slot"], i);
        }
        assert_eq!(notes[0]["id"], "keep");
        let blank_id = notes[1]["id"].as_str().unwrap().to_owned();
        assert!(!blank_id.is_empty());
        let blank = notes[1].clone();
        assert!(blank["plain"].as_str().unwrap_or_default().is_empty());
        assert_eq!(notes[4]["dataLanguage"], "python");
        assert_eq!(notes[5]["plain"], "Проверить макет");
        let result = launch(dir.path(), &format!("creation-place-{theme}"));
        let notes = result["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 12);
        assert!(notes[6]["areaId"].is_null());
        assert_eq!(notes[7]["areaId"], "studio");
        for note in &notes[8..] {
            assert_eq!(note["areaId"], "archive");
        }
        assert_eq!(notes[11]["plain"], "Проверить макет");
        let reopened = launch(dir.path(), &format!("creation-reopen-{theme}"));
        let same = reopened["spaces"]["personal"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == blank_id)
            .unwrap();
        assert_eq!(same["body"], blank["body"]);
        assert_eq!(same["plain"], blank["plain"]);
        assert_eq!(same["slot"], 1);
    }
}

#[test]
fn search_grid_creation_in_both_themes_and_after_restart() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное",
            "areas":[
                {"id":"studio","name":"Студия"},
                {"id":"plan","name":"Проекты","parentId":"studio",
                    "grid":{"cols":3,"rows":2,"stages":["Идеи","В работе","Готово"]}},
                {"id":"large","name":"Архив","grid":{"cols":100,"rows":100}}
            ],
            "notes":[
                {"id":"keep","title":"План съёмки","body":[],"areaId":"plan","slot":0,"pinned":true},
                {"id":"proof","title":"Пробы","body":[],"areaId":"plan","slot":2},
                {"id":"start","title":"Начало","body":[],"areaId":"large","slot":0}
            ]
        }}});
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        for step in ["create", "reopen"] {
            let result = launch(dir.path(), &format!("search-grid-{step}-{theme}"));
            let notes = result["spaces"]["personal"]["notes"].as_array().unwrap();
            assert_eq!(notes.len(), 8);
            for (area, slot, title) in [
                ("plan", 0, "План съёмки"),
                ("plan", 1, "Эскиз"),
                ("plan", 2, "Пробы"),
                ("plan", 3, "Смета"),
                ("plan", 4, "Макет обложки"),
                ("plan", 5, "На встрече"),
                ("large", 0, "Начало"),
                ("large", 9999, "Финальная запись"),
            ] {
                let note = notes.iter().find(|n| n["title"] == title).unwrap();
                assert_eq!(note["areaId"], area, "{title}");
                assert_eq!(note["slot"], slot, "{title}");
                match title {
                    "План съёмки" => {
                        assert_eq!(note["id"], "keep");
                        assert_eq!(note["pinned"], true);
                    }
                    "Макет обложки" => {
                        assert_eq!(note["plain"], "Запись. Макет обложки")
                    }
                    "На встрече" => assert_eq!(note["plain"], "Проверить макет"),
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn editor_find_in_both_themes_and_after_restart() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let mut body = vec![
            json!({"type":"heading","runs":[{"text":"На побережье"}]}),
            json!({"type":"paragraph","runs":[
                {"text":"В альбом войдут "},
                {"text":"кадр 01","bold":true},
                {"text":" и "},
                {"text":"Кадр 02","italic":true,"href":"https://example.org/album"},
                {"text":"."}
            ]}),
            json!({"type":"quote","runs":[{"text":"В раскадровке проставлены метки вида кадр_03."}]}),
            json!({"type":"paragraph","listStyle":"task","taskState":"done","runs":[
                {"text":"Проверить "},{"text":"кадр ","color":"#458dd8"},
                {"text":"03","italic":true},{"text":" перед печатью"}
            ]}),
            json!({"type":"code","language":"python","text":"print(\"Кадр 04\")"}),
        ];
        let fixture = json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное","areas":[],"notes":[{
                "id":"album","title":"Фотодневник","bodyVersion":1,"body":body,
                "plain":videron_map::storage::editor_plain(&body)
            }]
        }}});
        fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();

        body[1]["runs"][1]["text"] = "Снимок 01".into();
        body[1]["runs"][3]["text"] = "Снимок 02".into();
        body[3]["runs"][1]["text"] = "Снимок ".into();
        body[4]["text"] = "print(\"Снимок 04\")".into();
        for action in ["edit", "reopen"] {
            let stage = format!("editor-find-{action}-{theme}");
            let saved = launch(dir.path(), &stage);
            let note = &saved["spaces"]["personal"]["notes"][0];
            assert_eq!(note["body"].as_array().unwrap(), &body, "{stage}");
            assert_eq!(note["plain"], videron_map::storage::editor_plain(&body));
        }
    }
}

include!("library/editor_grip.rs");

#[test]
fn editor_block_menu_and_picture_metadata_in_both_themes() {
    use base64::prelude::*;
    use serde_json::json;

    let image = image::RgbImage::from_fn(272, 152, |x, y| {
        let line = (x as i32 - 124).unsigned_abs() / 2 + 23;
        image::Rgb(if y >= 94 {
            [56, 121, 164]
        } else if y > line {
            [44, 75, 92]
        } else {
            [148, 201, 230]
        })
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let src = format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(png.get_ref())
    );
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let mut body = vec![
            json!({"type":"paragraph","runs":[{"text":"На берегу","bold":true}]}),
            json!({"type":"image","src":src,"alt":"lake.png"}),
            json!({"type":"paragraph","runs":[{"text":"После прогулки","italic":true}]}),
        ];
        let fixture = json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное","areas":[],"notes":[{
                "id":"album","title":"Фотодневник","bodyVersion":1,"body":body,
                "plain":videron_map::storage::editor_plain(&body)
            }]
        }}});
        fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();

        body[1]["alt"] = "Озеро в горах".into();
        body[1]["fileName"] = "lake.png".into();
        body[1]["displayWidth"] = 124.into();
        for action in ["edit", "reopen"] {
            let stage = format!("editor-blocks-{action}-{theme}");
            let saved = launch(dir.path(), &stage);
            let note = &saved["spaces"]["personal"]["notes"][0];
            assert_eq!(note["body"].as_array().unwrap(), &body, "{stage}");
            assert_eq!(note["plain"], videron_map::storage::editor_plain(&body));
        }
    }
}

#[test]
fn editor_location_move_undo_and_restart_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное",
            "areas":[
                {"id":"studio","name":"Студия"},
                {"id":"portfolio","name":"Портфолио","parentId":"studio"},
                {"id":"seats","name":"Проекты","parentId":"portfolio",
                    "grid":{"cols":3,"rows":2,"spacing":127,"rowSpacing":116,"x":12,"y":44}}
            ],
            "notes":[
                {"id":"draft","title":"Макет обложки","bodyVersion":1,"plain":"Черновик",
                    "body":[{"type":"paragraph","runs":[{"text":"Черновик"}]}],
                    "links":["keep"],"x":45,"y":35},
                {"id":"keep","title":"План съёмки","body":[],"areaId":"seats","slot":0,
                    "pinned":true,"links":["draft"]}
            ]
        }}});
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        for stage in ["move", "reopen"] {
            let result = launch(dir.path(), &format!("editor-location-{stage}-{theme}"));
            let notes = result["spaces"]["personal"]["notes"].as_array().unwrap();
            assert_eq!(notes.len(), 2);
            let note = |id: &str| notes.iter().find(|n| n["id"] == id).unwrap();
            let moved = note("draft");
            assert_eq!(moved["areaId"], "seats");
            assert_eq!(moved["slot"], 4);
            assert_eq!(moved["plain"], "Проверить поля перед печатью.");
            assert_eq!(
                videron_map::storage::editor_plain(moved["body"].as_array().unwrap()),
                moved["plain"].as_str().unwrap()
            );
            assert_eq!(moved["links"], json!(["keep"]));
            let other = note("keep");
            assert_eq!(other["areaId"], "seats");
            assert_eq!(other["slot"], 0);
            assert_eq!(other["links"], json!(["draft"]));
            assert_eq!(other["pinned"], true);
        }
    }
}

fn location_profile(notes: Value) -> tempfile::TempDir {
    use serde_json::json;
    let dir = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное",
        "areas":[
            {"id":"shelf","name":"Работа"},
            {"id":"slots","name":"План","parentId":"shelf",
                "grid":{"cols":10,"rows":1,"spacing":100,"rowSpacing":94,"x":10,"y":0}}
        ],
        "notes": notes
    }}});
    fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
    dir
}

#[test]
fn editor_location_private_move_lock_and_restart_in_both_themes() {
    let source: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    for theme in ["light", "dark"] {
        let dir = location_profile(source["space"]["notes"].clone());
        for stage in ["lock", "reopen"] {
            let saved = launch(
                dir.path(),
                &format!("editor-location-private-{stage}-{theme}"),
            );
            let payload = saved.to_string();
            for secret in [
                "Полевой журнал",
                "Маршрут на выходные",
                "Секрет переноса",
                "document-fixture-only",
            ] {
                assert!(!payload.contains(secret));
            }
            let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
            let moved = notes.iter().find(|n| n["id"] == "log").unwrap();
            assert!(moved["sealed"].is_string());
            assert_eq!(moved["areaId"], "slots");
            assert_eq!(moved["slot"], 1);
        }
    }
}

#[test]
fn editor_location_canvas_quick_data_keep_open_in_both_themes() {
    use serde_json::json;
    for theme in ["light", "dark"] {
        let dir = location_profile(json!([
            {"id":"board","title":"Схема","type":"canvas","board":{"elements":[]},"x":-110,"y":0},
            {"id":"quick","title":"Дневник","type":"quick","bodyVersion":1,"body":[],"x":0,"y":0},
            {"id":"data","title":"Адреса","type":"data","dataText":"1","dataLanguage":"text",
                "bodyVersion":1,"body":[],"x":110,"y":0}
        ]));
        let saved = launch(dir.path(), &format!("editor-location-kinds-{theme}"));
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 3);
        let note = |id: &str| notes.iter().find(|n| n["id"] == id).unwrap();
        for (id, slot) in [("board", 0), ("quick", 1), ("data", 9)] {
            assert_eq!(note(id)["areaId"], "slots");
            assert_eq!(note(id)["slot"], slot);
        }
        assert_eq!(note("board")["board"]["elements"][0]["type"], "rect");
        assert_eq!(note("quick")["body"][0]["runs"][0]["text"], "Первая запись");
        assert_eq!(note("data")["dataText"], "Новый адрес");
    }
}

#[test]
fn working_copy_offline_confirmation_unlink_and_disk_removal_both_themes() {
    use videron_map::{profile::Profile, storage::Store};
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let dir = root.path();
        let folder = dir.join("Дизайн");
        fs::create_dir(&folder).unwrap();
        let keep = folder.join("keep.txt");
        let main = folder.join("Videron.space");
        let password = (theme == "dark").then_some("library-fixture-only");
        let store = Store::create_workspace(&main, "Студия", password)
            .unwrap()
            .store
            .create_note("Планы", "Офлайн", None, 0., 0.)
            .unwrap()
            .store;
        fs::write(&keep, "foreign").unwrap();
        let mut pr = Profile::load_in(dir).unwrap();
        if theme == "dark" {
            let home = Store::create_personal(pr.personal()).unwrap();
            let layout = videron_map::save_layout::Layout::capture(&home.file.maps);
            home.store
                .change_profile_password(None, Some("library-change-only"), &layout, &mut pr)
                .unwrap();
        }
        pr.activate(store.path(), password.is_some()).unwrap();
        let binding = serde_json::json!([{
            "path":pr.active(), "origin":"https://example.invalid", "pin":"a".repeat(64),
            "project":"c".repeat(64), "lineage":store.server_files().unwrap().lineage(),
            "encrypted":password.is_some(), "paused":true
        }]);
        let links = dir.join("server-projects.json");
        fs::write(&links, serde_json::to_vec(&binding).unwrap()).unwrap();
        drop(store);
        launch(dir, &format!("working-copy-{theme}"));
        let after = Profile::load_in(dir).unwrap();
        assert_eq!(after.startup(), after.personal());
        assert!(after.external().is_empty());
        assert!(!main.exists());
        assert_eq!(fs::read(&keep).unwrap(), b"foreign");
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&links).unwrap()).unwrap(),
            serde_json::json!([])
        );
    }
}

#[test]
fn relocation_windows_flushes_pending_csv_cell_before_snapshot() {
    use videron_map::{profile::Profile, storage::Store};
    let root = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let dir = root.path();
    let source = dir.join("Новая папка");
    let target = dir.join("Рабочая");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&target).unwrap();
    let original = Store::create_workspace(&source.join("Videron.space"), "Расчёты", None).unwrap();
    let data = original
        .store
        .create_data_note(
            "CSV",
            "id,a,b,c\n1,2,3,4\n2,4,5,6\n3,6,7,8\n4,8,9,10\n",
            "csv",
            None,
            0.,
            0.,
        )
        .unwrap();
    let id = data.file.maps[0].scene.nodes[0].id.clone();
    Profile::load_in(dir)
        .unwrap()
        .activate(data.store.path(), false)
        .unwrap();
    launch(dir, "relocation-editor-light");
    let next = Store::open(&target.join("Videron.space"), None).unwrap();
    assert!(
        next.store.data_note(&id).unwrap()["dataText"]
            .as_str()
            .unwrap()
            .contains("Неотправленная правка")
    );
}

#[test]
fn relocation_windows_reject_occupied_keep_history_and_reopen_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let dir = root.path();
        for folder in ["Рабочая", "Новая папка", "Занятая"] {
            fs::create_dir(dir.join(folder)).unwrap();
        }
        let other = dir.join("Занятая").join("keep.txt");
        fs::write(&other, "keep me").unwrap();
        let library = launch(dir, &format!("relocation-{theme}"));
        let original = dir.join("Рабочая").join("Videron.space");
        let target = dir.join("Новая папка").join("Videron.space");
        let data = fs::read(&target).unwrap();
        assert_eq!(data, fs::read(original).unwrap());
        assert_eq!(fs::read(other).unwrap(), b"keep me");
        assert!(!dir.join("Нет диска").exists());
        assert_eq!(dir.join("Занятая").read_dir().unwrap().count(), 1);
        assert!(dir.join("Новая папка").join(".videron-sync").is_dir());
        if theme == "dark" {
            assert!(!String::from_utf8_lossy(&data).contains("Недавняя правка"));
        }
        assert_eq!(launch(dir, &format!("relocation-reopen-{theme}")), library);
        assert_eq!(data, fs::read(target).unwrap());
        if theme == "dark" {
            assert_eq!(launch(dir, "relocation-locked-dark"), library);
        }
    }
}

#[test]
fn personal_projects_survive_switch_delete_and_external_file_restart() {
    fs::create_dir_all("output").unwrap();
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let profile = temp.path();
    let created = launch(profile, "create");
    let active = created["active"].as_str().unwrap();
    assert_eq!(created["spaces"][active]["name"], "Работа");
    assert_eq!(
        created["spaces"]["demo"]["notes"].as_array().unwrap().len(),
        10
    );
    assert_eq!(created["spaces"].as_object().unwrap().len(), 3);

    // Check the entire contents of all retained projects, including their map
    // coordinates and the note changed immediately before switching.
    let deleted = launch(profile, "delete");
    assert_eq!(deleted["active"], "personal");
    assert_eq!(deleted["spaces"], created["spaces"]);

    let folder = profile.join("Студия");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("Videron.space");
    let example = include_bytes!("../fixtures/legacy.space");
    fs::write(&file, example).unwrap();
    let away = launch(profile, "external");
    assert_eq!(away["spaces"], deleted["spaces"]);
    let edited = fs::read(&file).unwrap();
    assert!(edited.as_slice() != example.as_slice());

    // Simulate an unplugged drive. The temporary fallback must not reset
    // startup to the library or create a blank project at the missing path.
    let detached = profile.join("offline");
    fs::rename(&folder, &detached).unwrap();
    let missing = launch(profile, "missing");
    assert_eq!(missing, away);
    assert!(!folder.exists());
    fs::rename(&detached, &folder).unwrap();

    let returned = launch(profile, "return");
    assert_eq!(returned["active"], active);
    assert_eq!(returned["spaces"], created["spaces"]);
    assert!(fs::read(&file).unwrap() == edited);

    // The catalog form creates a new password-protected standalone folder.
    // It must be the next process's startup target, without auto-unlocking.
    let vault = profile.join("Vault");
    fs::create_dir(&vault).unwrap();
    assert_eq!(launch(profile, "protect"), returned);
    let sealed_file = vault.join("Videron.space");
    let bytes = fs::read_to_string(&sealed_file).unwrap();
    let wire: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(wire["vault"], "videron.space");
    assert!(wire.get("space").is_none());
    for text in [
        "Защищённое",
        "Отдельные черновики",
        "Скрытый набросок",
        "До блокировки",
        "library-fixture-only",
    ] {
        assert!(!bytes.contains(text));
    }
    assert_eq!(launch(profile, "unlock"), returned);
    assert!(fs::read_to_string(&sealed_file).unwrap() == bytes);
}
#[test]
fn note_tabs_restore_focus_undo_reorder_and_autosave_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    for stage in ["tabs-light", "tabs-dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let saved = launch(temp.path(), stage);
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2);
        let note = |name: &str| notes.iter().find(|n| n["title"] == name).unwrap();
        let first = note("Сборы");
        let second = note("Маршрут");
        assert_ne!(first["id"], second["id"]);
        assert_eq!(first["plain"], "Забронировать билеты на поезд");
        assert_ne!(first["body"][0]["runs"][0]["bold"], true);
        assert_eq!(
            second["plain"],
            "Встреча на вокзале\nВ пятницу в 08:40 у главного входа. Поезд в 09:00.\nОтправить адрес встречи\nСкачать карту района"
        );
        assert_eq!(second["body"][0]["runs"][0]["italic"], true);
        assert_eq!(second["body"][2]["taskState"], "done");
        assert_eq!(second["body"][3]["listStyle"], "task");
    }
}

#[test]
fn editor_autosave_and_restart_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    for (i, stage) in ["editor-light", "editor-dark"].into_iter().enumerate() {
        let saved = launch(temp.path(), stage);
        let note = &saved["spaces"]["personal"]["notes"][i];
        assert_eq!(note["title"], "Встреча в студии");
        assert!(note["plain"].as_str().unwrap().contains("Карта проекта"));
        assert_eq!(note["body"][0]["runs"][0]["bold"], true);
        assert!(
            note["body"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["type"] == "drawing")
        );
    }
    let saved = launch(temp.path(), "editor-return");
    assert!(!saved.to_string().contains("editor-private-title-fixture"));
    assert!(!saved.to_string().contains("secret-fixture"));
    assert!(!saved.to_string().contains("editor-credential-fixture"));
    assert_eq!(
        saved["spaces"]["personal"]["notes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn inline_drawing_edits_survive_undo_and_restart_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let body = json!([
        {"type":"heading","runs":[{"text":"Этапы проекта","bold":true}]},
        {"type":"drawing","id":"sketch-1","presentation":"drawing","extension":{"source":"legacy"},
          "board":{"version":2,"custom":{"scale":1.25},"elements":[
            {"id":"start","type":"rect","x":260,"y":76,"w":140,"h":72,
             "label":"Идея","lineWidth":2,"custom":42}
        ]}},
        {"type":"paragraph","runs":[{"text":"Обсудить на встрече","italic":true}]}
    ]);
    let fixture = json!({
        "version":3,"active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[],"notes":[{
                "id":"plan","title":"План проекта","x":10,"y":20,"bodyVersion":1,"body":body
            }]}
        }
    });
    fs::write(temp.path().join("library.json"), fixture.to_string()).unwrap();

    let mut previous = body;
    for (stage, shape, object) in [
        ("inline-light", "diamond", "text"),
        ("inline-dark", "ellipse", "table"),
    ] {
        let saved = launch(temp.path(), stage);
        let note = &saved["spaces"]["personal"]["notes"][0];
        assert_eq!(note["id"], "plan");
        assert!(note.get("board").is_none());
        let mut current = note["body"].clone();
        let elements = current[1]["board"]["elements"].as_array_mut().unwrap();
        let old_count = previous[1]["board"]["elements"].as_array().unwrap().len();
        assert_eq!(elements.len(), old_count + 2);
        assert_eq!(elements[old_count]["type"], shape);
        assert_eq!(elements[old_count + 1]["type"], object);
        assert!(
            note["plain"]
                .as_str()
                .unwrap()
                .contains("Подготовить макет")
        );
        // Removing the two new objects should reproduce the entire previous
        // note body, including extension keys and the neighbouring paragraphs.
        elements.truncate(old_count);
        assert_eq!(current, previous);
        previous = note["body"].clone();
    }
    let reviewed = launch(temp.path(), "inline-reopen");
    let note = &reviewed["spaces"]["personal"]["notes"][0];
    assert_eq!(note["body"], previous);
    assert_eq!(note["body"][1]["board"]["elements"][4]["cells"]["A1"], "12");

    // Open a pre-board record. Both levels of undo must preserve the old
    // stroke encoding, not just the positions of the reconstructed objects.
    let old = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let mut legacy = fixture;
    let original = json!({"type":"drawing","width":400,"extension":"preserve",
        "strokes":[{"tool":"pen","color":"#b24179","width":2,"points":[[12,5],[90,25],[8,60]]}]});
    legacy["spaces"]["personal"]["notes"][0]["body"][1] = original.clone();
    fs::write(old.path().join("library.json"), legacy.to_string()).unwrap();
    let restored = launch(old.path(), "inline-legacy");
    assert_eq!(
        restored["spaces"]["personal"]["notes"][0]["body"][1],
        original
    );
}

#[test]
fn long_editor_limits_layout_and_saves_edits_across_restart() {
    use serde_json::json;
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let mut body: Vec<_> = (0..2000)
        .map(|row| {
            let runs = match row {
                1000 => json!([
                    {"text":"Вдоль реки ".repeat(600)},
                    {"text":"Ориентир","bold":true}
                ]),
                1999 => json!([{"text":"Финиш"}]),
                _ if row % 17 == 0 => json!([{"text":format!("Участок {row}. ").repeat(32)}]),
                _ => json!([{"text":format!("Участок {row}")}]),
            };
            json!({"type":"paragraph","runs":runs})
        })
        .collect();
    let fixture = json!({
        "version":3,"active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[],"notes":[{
                "id":"route","title":"Маршрут","x":10,"y":20,"bodyVersion":1,"body":body
            }]}
        }
    });
    fs::write(temp.path().join("library.json"), fixture.to_string()).unwrap();

    for (stage, finish) in [
        ("editor-long-light", "Финиш!"),
        ("editor-long-dark", "Финиш!!"),
    ] {
        let saved = launch(temp.path(), stage);
        let note = &saved["spaces"]["personal"]["notes"][0];
        body[1999]["runs"][0]["text"] = finish.into();
        let actual = note["body"].as_array().unwrap();
        assert_eq!(actual.len(), body.len());
        for (row, (value, expected)) in actual.iter().zip(&body).enumerate() {
            assert_eq!(value, expected, "{stage} paragraph {row}");
        }
        assert_eq!(note["plain"].as_str().unwrap().lines().last(), Some(finish));
    }
}

#[test]
fn links_tags_and_task_inbox_across_notes_and_restart() {
    fs::create_dir_all("output").unwrap();
    for stage in ["links-dark", "links-light"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = launch(temp.path(), stage);
        let notes = data["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 4);
        assert_eq!(notes[0]["body"][1]["taskState"], "done");
        assert_eq!(notes[3]["body"][0]["listStyle"], "task");
        assert_eq!(notes[2]["links"], serde_json::json!([notes[0]["id"]]));
        assert_eq!(notes[0]["links"], serde_json::json!([notes[1]["id"]]));
        assert_eq!(notes[1]["tags"], serde_json::json!(["поездка", "маршрут"]));
        assert_eq!(
            launch(temp.path(), "links-return")["spaces"],
            data["spaces"]
        );
    }
}

#[test]
fn canvas_tasks_jump_to_drawing_and_board() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let path = temp.path().join("library.json");
    let board = json!({"elements":[
       {"type":"rect","id":"far","x":1600,"y":400,"w":240,"h":80},
       {"type":"text","id":"frame","x":10,"y":15,"w":340,"h":200,"body":[
       {"type":"paragraph","runs":[{"text":"На месте"}]},
       {"type":"paragraph","listStyle":"task","runs":[{"text":"Уточнить время встречи"}]},
       {"type":"paragraph","runs":[{"text":"После обеда"}]}]}]});
    let mut long = board.clone();
    long["elements"][1]["body"][0]["runs"][0]["text"] = "План на день\n".repeat(300).into();
    let notes = json!([
      {"id":"canvas","title":"План поездки","type":"canvas","board":board,"x":10,"y":15},
      {"id":"inline","title":"Подготовка","bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Программа поездки"}]},
      {"type":"drawing","board":board}],"x":90,"y":30},
      {"id":"long","title":"Большой план","type":"canvas","board":long,"x":180,"y":30}]);
    fs::write(&path,json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":notes}}}).to_string()).unwrap();
    let data = launch(temp.path(), "tasks-canvas");
    assert_eq!(data["spaces"]["personal"]["notes"], notes);
}

#[test]
fn canvas_native_gestures_restart_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    for stage in ["board-light", "board-dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"),json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[]}}}).to_string()).unwrap();
        let data = launch(temp.path(), stage);
        let note = &data["spaces"]["personal"]["notes"][0];
        assert_eq!(note["type"], "canvas");
        assert_eq!(note["board"]["elements"][0]["cells"]["C1"], "=SUM(A1,B1)");
        assert_eq!(note["board"]["elements"][1]["body"][0]["taskState"], "done");
        let reopened = launch(temp.path(), "board-reopen");
        assert_eq!(
            reopened["spaces"]["personal"]["notes"][0]["board"],
            note["board"]
        );
    }
}

#[test]
fn canvas_rotation_survives_gestures_and_restart_in_both_themes() {
    use base64::prelude::*;
    use serde_json::json;
    fs::create_dir_all("output").unwrap();

    // An asymmetric landscape with a blue sky. The native interaction test
    // samples this image in a corner that moves beyond its original bounds.
    let image = image::RgbImage::from_fn(164, 96, |x, y| {
        let color = if y > 51 + x.abs_diff(117) / 3 {
            [24, 97, 95]
        } else if y > 29 + x.abs_diff(64) {
            [61, 138, 125]
        } else if x.abs_diff(29).pow(2) + y.abs_diff(19).pow(2) < 121 {
            [255, 222, 113]
        } else {
            [65, 158, 234]
        };
        image::Rgb(color)
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let src = format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(png.into_inner())
    );
    let board = json!({"version":2,"elements":[
        {"id":"cover","type":"image","x":-347,"y":-189,"w":246,"h":144,"angle":0,"src":src},
        {"id":"plan","type":"text","x":59,"y":-191,"w":286,"h":138,"fontSize":16,"angle":0,"body":[
            {"type":"paragraph","listStyle":"task","runs":[{"text":"Подобрать обложку"}]},
            {"type":"paragraph","runs":[{"text":"Подготовить макет"}]}
        ]},
        {"id":"budget","type":"table","name":"Смета","x":-186,"y":24,"w":372,"h":185,"angle":0,
            "cols":3,"rows":4,"cells":{"A1":"Печать","B1":"12","C1":"36","A2":"Доставка","B2":"6"}},
        {"id":"cost","type":"chart","chartType":"bar","tableId":"budget","range":"A1:C2",
         "x":240,"y":22,"w":218,"h":176,"angle":0}
    ]});
    let notes =
        json!([{"id":"canvas","title":"План выпуска","type":"canvas","board":board,"x":10,"y":15}]);
    for stage in ["rotation-light", "rotation-dark"] {
        // Also open an existing V2 scene with nonzero angles before editing.
        let mut notes = notes.clone();
        if stage == "rotation-dark" {
            for (i, angle) in [-8., 22., -9., 7.].into_iter().enumerate() {
                notes[0]["board"]["elements"][i]["angle"] = angle.into();
            }
        }
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"),json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":notes}}}).to_string()).unwrap();
        let data = launch(temp.path(), stage);
        let saved = &data["spaces"]["personal"]["notes"][0]["board"];
        let el = &saved["elements"];
        assert_eq!(el.as_array().unwrap().len(), 4);
        assert_eq!(el[3]["tableId"], "budget");
        assert!(el[0]["src"] == src, "embedded PNG changed during rotation");
        assert_eq!(el[1]["body"][0]["taskState"], "done");
        assert!(
            el[1]["body"]
                .to_string()
                .contains("Подготовить макет к пятнице")
        );
        assert_eq!(el[2]["cells"]["C1"], "36");
        assert_eq!(el[2]["cells"]["C2"], "18");
        let reopened = launch(temp.path(), "rotation-reopen");
        assert_eq!(reopened["spaces"]["personal"]["notes"][0]["board"], *saved);
    }
}

#[test]
fn canvas_find_replace_and_restart_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    // Two distant groups make it impossible to see both at reading scale.
    // The rich match crosses styles and must not also match the text mirror.
    let board = json!({"version":2,"elements":[
        {"id":"brief","type":"text","x":-205,"y":-80,"w":410,"h":163,"angle":-8,"fontSize":18,
            "text":"План выпуска\nПроверить «Маяк»\nСогласовать обложку",
            "body":[
                {"type":"heading","runs":[{"text":"План выпуска"}]},
                {"type":"paragraph","listStyle":"task","runs":[
                    {"text":"Проверить «"},{"text":"Ма","bold":true},
                    {"text":"як","italic":true},{"text":"»"}]},
                {"type":"paragraph","listStyle":"task","taskState":"done",
                    "runs":[{"text":"Согласовать обложку"}]}
            ]},
        {"id":"caption","type":"rect","x":-114,"y":146,"w":228,"h":86,"angle":6,
            "rounded":true,"label":"Маяк · редакция","fontSize":18},
        {"id":"print","type":"table","name":"Тираж","x":2200,"y":-110,"w":450,"h":201,
            "angle":-9,"rows":4,"cols":3,
            "cells":{"A1":"Маяк","A2":"Контур","A3":"Итого","B1":"120","B2":"240","B3":"=SUM(B1,B2)"}},
        {"id":"archive","type":"text","x":2230,"y":152,"w":265,"h":68,
            "locked":true,"text":"Маяк · архив"},
        {"id":"legacy","type":"text","x":2200,"y":-248,"w":294,"h":67,
            "angle":3,"text":"Издание «МАЯК»"}
    ]});
    // The same layout in two independent notes exercises both histories.
    let poster = json!({"version":2,"elements":[
        {"id":"title","type":"text","x":-193,"y":-122,"w":380,"h":176,"fontSize":18,
            "text":"План съёмки\nКадр 03\nПроверить свет",
            "body":[
                {"type":"heading","runs":[{"text":"План съёмки"}]},
                {"type":"paragraph","runs":[
                    {"text":"Кадр","bold":true,"href":"https://example.org/photos"},
                    {"text":" "},{"text":"03","italic":true,"color":"#458dd8"}]},
                {"type":"paragraph","listStyle":"task","taskState":"done",
                    "runs":[{"text":"Проверить свет"}]}
            ]},
        {"id":"cover","type":"rect","x":-192,"y":87,"w":172,"h":60,
            "rounded":true,"label":"кадр 04","fontSize":18},
        {"id":"print","type":"table","name":"Печать","x":225,"y":-122,"w":342,"h":201,
            "rows":4,"cols":2,
            "cells":{"A1":"КАДР 06","A2":"Кадровка","A3":"кадр_03","B1":"120","B2":"240","B3":"=SUM(B1,B2)"}},
        {"id":"private","type":"text","x":14,"y":87,"w":172,"h":60,
            "locked":true,"text":"Кадр 05"}
    ]});
    let article = json!([
        {"type":"heading","runs":[{"text":"Альбом на печать"}]},
        {"type":"drawing","id":"cover","presentation":"drawing","board":poster},
        {"type":"paragraph","runs":[{"text":"Кадр 07","underline":true}]}
    ]);
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[
            {"id":"canvas","title":"Подготовка номера","type":"canvas","board":board,"x":10,"y":15},
            {"id":"prepress","title":"План фотосъёмки","type":"canvas","board":poster,"x":165,"y":15},
            {"id":"photo-story","title":"Фотодневник","bodyVersion":1,"body":article,"x":325,"y":15}
        ]
    }}});
    for stage in ["find-light", "find-dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(temp.path(), stage);
        let saved = &data["spaces"]["personal"]["notes"][0]["board"];
        let elements = &saved["elements"];
        assert_eq!(
            elements[0]["text"],
            "План выпуска\nПроверить «Орион»\nСогласовать обложку"
        );
        assert_eq!(elements[0]["body"][2], board["elements"][0]["body"][2]);
        assert_eq!(elements[1]["label"], "Орион · редакция");
        assert_eq!(elements[2]["cells"]["A1"], "Орион");
        assert_eq!(elements[2]["cells"]["B3"], "=SUM(B1,B2)");
        assert_eq!(elements[3], board["elements"][3]);
        assert_eq!(elements[4]["text"], "Издание «Орион»");
        for i in 0..5 {
            assert_eq!(elements[i]["angle"], board["elements"][i]["angle"]);
        }
        let notes = &data["spaces"]["personal"]["notes"];
        let edited = &notes[1]["board"];
        let body = &notes[2]["body"];
        assert_eq!(&body[1]["board"], edited);
        assert_eq!(body[0], article[0]);
        assert_eq!(body[2], article[2], "drawing search cannot touch prose");
        let el = &edited["elements"];
        assert_eq!(el[0]["text"], "План съёмки\n03 · Кадр\nПроверить свет");
        assert_eq!(el[0]["body"][2], poster["elements"][0]["body"][2]);
        assert_eq!(el[1]["label"], "04 · кадр");
        let mut table = poster["elements"][2].clone();
        table["cells"]["A1"] = "06 · КАДР".into();
        assert_eq!(
            el[2], table,
            "formulas, numbers and partial words unchanged"
        );
        assert_eq!(el[3], poster["elements"][3], "locked object unchanged");
        let reopened = launch(temp.path(), "find-reopen");
        let after = &reopened["spaces"]["personal"]["notes"];
        assert_eq!(after[0]["board"], *saved);
        assert_eq!(after[1]["board"], *edited);
        assert_eq!(after[2]["body"], *body);
    }
}

#[test]
fn legacy_excalidraw_opens_as_a_drawing_and_keeps_its_text_source() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    let dir = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let scene = include_str!("../fixtures/obsidian/Flow.excalidraw.md")
        .split_once("```compressed-json")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0
        .trim();
    // Older Obsidian imports stripped the code-fence language and omitted
    // the note type. Do not copy the original drawing into the test profile.
    let note = json!({
        "id":"old-scene","title":"Flow.excalidraw","x":0,"y":0,"bodyVersion":1,
        "body":[
            {"type":"code","language":"yaml","text":"excalidraw-plugin: parsed"},
            {"type":"paragraph","runs":[{"text":"Excalidraw Data"}]},
            {"type":"heading","level":2,"runs":[{"text":"Drawing"}]},
            {"type":"code","language":"auto","text":scene}
        ]
    });
    let fixture = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[note]
    }}});
    fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();
    let original = note["body"].as_array().unwrap();
    let initial = videron_map::canvas_exchange::import(include_bytes!(
        "../fixtures/obsidian/Flow.excalidraw"
    ))
    .unwrap();
    let mut previous = initial["elements"].as_array().unwrap().clone();
    for stage in ["legacy-excalidraw", "legacy-excalidraw-reopen"] {
        let saved = launch(dir.path(), stage);
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert!(notes.len() == 1 && notes[0]["id"] == note["id"]);
        assert!(notes[0]["title"] == note["title"] && notes[0].get("board").is_none());
        assert!(notes[0].get("type").is_none_or(|t| t == "text"));
        let body = notes[0]["body"].as_array().unwrap();
        assert!(body.len() == original.len() + 1 && body.starts_with(original));
        let drawing = body.last().unwrap();
        assert!(drawing["type"] == "drawing" && drawing["presentation"] == "drawing");
        assert!(drawing["sourceFormat"] == "excalidraw");
        let elements = drawing["board"]["elements"].as_array().unwrap();
        assert!(elements.len() == previous.len() + 2 && elements.starts_with(&previous));
        assert!(elements[previous.len()]["type"] == "diamond");
        assert!(elements[previous.len() + 1]["type"] == "ellipse");
        previous.clone_from(elements);
    }
}

#[test]
fn obsidian_drawing_drop_undo_and_restart() {
    let dir = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    fs::create_dir_all("output").unwrap();
    let fixture = serde_json::json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],"notes":[{"id":"flow","title":"Публикация журнала","type":"canvas","x":10,"y":12,"board":{"version":1,"elements":[]}}]
    }}});
    fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();
    let path = dir.path().join("Flow.excalidraw.md");
    let source = include_bytes!("../fixtures/obsidian/Flow.excalidraw.md");
    fs::write(&path, source).unwrap();
    let saved = launch(dir.path(), "obsidian");
    assert_eq!(fs::read(&path).unwrap(), source);
    let drawing = &saved["spaces"]["personal"]["notes"][0]["board"];
    assert_eq!(drawing["elements"].as_array().unwrap().len(), 5);
    // Reopen in an independent process with no source file next to the library.
    fs::remove_file(&path).unwrap();
    let reopened = launch(dir.path(), "obsidian-reopen");
    assert_eq!(
        &reopened["spaces"]["personal"]["notes"][0]["board"],
        drawing
    );
}

#[test]
fn prose_sheet_blocks_preserve_peer_formulas_undo_and_save_in_both_themes() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    let body = json!([
        {"type":"heading","runs":[{"text":"Бюджет"}]},
        {"type":"drawing","id":"a","extension":{"source":"legacy"},
         "board":{"version":2,"elements":[
            {"id":"legacy-a","type":"table","name":"Costs","x":34,"y":56,"angle":17,
             "w":345,"h":205,"rows":5,"cols":3,"cells":{"A1":"0","B1":"4"},"custom":99}
         ]}},
        {"type":"paragraph","runs":[{"text":"Итого","bold":true}]},
        {"type":"drawing","presentation":"table","board":{"version":2,"elements":[
            {"type":"table","name":"Total","x":-81,"y":2,"w":345,"h":205,
             "rows":5,"cols":3,"cells":{"A1":"=Costs::B1*2"}}
        ]}}
    ]);
    let fixture = json!({
        "version":3,"active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[],"notes":[{
                "id":"plan","title":"Бюджет","x":10,"y":20,"bodyVersion":1,"body":body
            }]}
        }
    });
    for stage in ["prose-sheets-light", "prose-sheets-dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), fixture.to_string()).unwrap();
        let saved = launch(temp.path(), stage);
        let note = &saved["spaces"]["personal"]["notes"][0];
        assert!(note.get("board").is_none());
        let current = &note["body"];
        assert_eq!(
            current[1]["board"]["elements"][0]["cells"],
            json!({"A1":"25"})
        );
        assert_eq!(
            current[3]["board"]["elements"][0]["cells"]["A1"],
            "=Costs::A1*2"
        );
        assert_eq!(
            current[3]["board"]["elements"][0]["cells"]["B1"],
            "=SUM('Costs'::A1)"
        );
        let mut original = current.clone();
        let first = &mut original[1]["board"]["elements"][0];
        for key in ["rows", "cols", "w", "h", "headerCols", "cells"] {
            if let Some(value) = body[1]["board"]["elements"][0].get(key) {
                first[key] = value.clone();
            } else {
                first.as_object_mut().unwrap().remove(key);
            }
        }
        original[3]["board"]["elements"][0]["cells"] =
            body[3]["board"]["elements"][0]["cells"].clone();
        assert_eq!(
            original, body,
            "source geometry, prose and extension fields survived"
        );
        let reloaded = launch(temp.path(), "prose-sheets-reopen");
        assert_eq!(reloaded["spaces"]["personal"]["notes"][0]["body"], *current);
    }
}

include!("library/sheet_cut.rs");
include!("library/map_file_drop.rs");
include!("library/folder_keys.rs");
include!("library/credential_privacy.rs");
include!("library/credentials_ui.rs");
include!("library/editor_links.rs");
include!("library/startup.rs");
include!("library/canvas_media.rs");
include!("library/canvas_header.rs");
include!("library/canvas_parity.rs");
include!("library/inline_sketch.rs");
include!("library/editor_text.rs");
include!("library/editor_tab.rs");
include!("library/late_media.rs");
include!("library/editor_code.rs");
include!("library/note_copy.rs");
include!("library/sealed_conflict.rs");
include!("library/sync_choice.rs");
include!("library/sheet_formula.rs");
include!("library/grid_form_restart.rs");
include!("library/sheet_transfer.rs");
include!("library/sheet_mixed.rs");
include!("library/tree_drag.rs");
include!("library/map_box.rs");
include!("library/map_picker.rs");

#[test]
fn sheet_follow_cursor_fixed_arguments_and_chart_hints_in_both_themes() {
    use serde_json::json;
    let board = json!({"version":2,"elements":[
        {"id":"source","type":"table","name":"Данные","x":0,"y":0,"w":3630,"h":2745,"rows":96,"cols":40,
            "cells":{"A1":"-2","B1":"0","C1":"2"}},
        {"id":"line","type":"chart","tableId":"source","range":"A1:C1","chartType":"line",
            "x":0,"y":-340,"w":372,"h":269,"angle":12},
        {"id":"bars","type":"chart","tableId":"source","range":"A1:C1","chartType":"bar",
            "x":440,"y":-340,"w":372,"h":269}
    ]});
    let fixture = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
        {"id":"album","title":"Наблюдения","type":"canvas","board":board,"x":10,"y":12}
    ]}}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), fixture.to_string()).unwrap();
        let data = launch(dir.path(), &format!("sheet-follow-{theme}"));
        assert_eq!(data["spaces"]["personal"]["notes"][0]["board"], board);
    }
}

#[test]
fn sheet_gestures_across_rotated_tables_in_both_themes() {
    use serde_json::json;
    let board = json!({"version":2,"elements":[
        {"id":"left","type":"table","name":"План","x":0,"y":0,"w":300,"h":225,"rows":6,"cols":3,
            "cells":{"A1":"Сб","A2":"Вс","B1":"2","B2":"4","B3":"8"}},
        {"id":"right","type":"table","name":"Таблица 2","x":370,"y":0,"w":300,"h":225,"rows":6,"cols":3,"angle":-10,
            "cells":{"A1":"1","A2":"2","B1":"3","B2":"4","C3":"5"}}
    ]});
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
        {"id":"sheets","title":"План на неделю","type":"canvas","board":board,"x":10,"y":12}
    ]}}});
    fs::create_dir_all("output").unwrap();
    for stage in ["sheets-light", "sheets-dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(dir.path(), stage);
        let saved = &data["spaces"]["personal"]["notes"][0]["board"];
        let el = &saved["elements"];
        assert_eq!(el[0]["cells"]["A4"], "Вт");
        assert_eq!(el[1]["rows"], 9);
        assert_eq!(el[1]["cols"], 4);
        assert_eq!(el[1]["cells"], board["elements"][1]["cells"]);
        let next = launch(dir.path(), "sheets-reopen");
        assert_eq!(next["spaces"]["personal"]["notes"][0]["board"], *saved);
    }
}

#[test]
fn pen_touch_and_pinch_in_both_themes_survive_restart() {
    use serde_json::json;
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
        {"id":"brush","title":"Линия и нажим","type":"canvas","board":{"version":2,"elements":[]},"x":10,"y":12}
    ]}}});
    fs::create_dir_all("output").unwrap();
    for stage in ["contact-light", "contact-dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(dir.path(), stage);
        let saved = &data["spaces"]["personal"]["notes"][0]["board"];
        assert_eq!(
            saved["elements"][0]["pressures"].as_array().unwrap().len(),
            61
        );
        assert!(saved["elements"][1]["pressures"].is_null());
        let next = launch(dir.path(), "contact-reopen");
        assert_eq!(next["spaces"]["personal"]["notes"][0]["board"], *saved);
    }
}

#[test]
fn bulk_delete_restores_links_grid_and_attachment_in_both_themes_and_after_restart() {
    use serde_json::json;
    // Interleave surviving and deleted records to catch stale array indices.
    let space = json!({
        "name":"Личное",
        "areas":[
            {"id":"desk","name":"Рабочий стол","grid":{"cols":2,"rows":2,
              "spacing":112,"x":-56,"y":-56}},
            {"id":"archive","name":"Архив","anchor":{"x":-238,"y":82}}
        ],
        "notes":[
            {"id":"brief","title":"План поездки","x":-238,"y":-56,"links":["ticket"],
             "bodyVersion":1,"body":[
                {"type":"paragraph","runs":[{"text":"Встреча на вокзале"}]},
                {"type":"attachment","name":"platform.txt","data":"SGk="}]},
            {"id":"guide","title":"Путеводитель","x":238,"y":-56,"links":["brief","hotel"]},
            {"id":"ticket","title":"Билеты","areaId":"desk","slot":0,
             "x":-56,"y":-56,"pinned":true,"type":"canvas",
             "board":{"version":2,"elements":[
                {"id":"train","type":"rect","x":14,"y":26,"w":84,"h":63}]}},
            {"id":"hotel","title":"Отель","areaId":"archive","x":46,"y":89,"links":["ticket"]}
        ]
    });
    let library = json!({"version":3,"active":"personal","spaces":{"personal":space}});
    fs::create_dir_all("output").unwrap();
    for (stage, reopen) in [
        ("batch-light", "batch-removed"),
        ("batch-dark", "batch-restored"),
    ] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(dir.path(), stage);
        let after = &saved["spaces"]["personal"];
        assert_eq!(after["areas"], space["areas"]);
        if reopen == "batch-removed" {
            let notes = after["notes"].as_array().unwrap();
            assert_eq!(notes.len(), 2);
            assert_eq!(notes[0]["id"], "guide");
            assert_eq!(notes[0]["links"], json!(["hotel"]));
            assert_eq!(notes[1]["id"], "hotel");
            assert_eq!(notes[1]["areaId"], "archive");
            assert!(notes[1]["links"].as_array().is_none_or(Vec::is_empty));
        } else {
            // Text, attachment payload, drawing, original seat and both
            // directions of references must survive a completed autosave.
            assert_eq!(after["notes"], space["notes"]);
        }
        assert_eq!(launch(dir.path(), reopen)["spaces"], saved["spaces"]);
    }
}

#[test]
fn bulk_delete_locked_note_requires_password_after_restore_and_restart() {
    locked_batch(false);
}

#[test]
#[ignore = "uses the OS credential service with a disposable profile"]
fn bulk_delete_locked_device_revokes_saved_key_only_after_confirmation() {
    locked_batch(true);
}

fn locked_batch(device_check: bool) {
    use videron_map::{
        device::{Device, Target},
        storage::Store,
    };
    struct Cleanup(Device, Target);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let result = self.0.forget(&self.1);
            if !std::thread::panicking() {
                result.unwrap();
            }
        }
    }

    fs::create_dir_all("output").unwrap();
    let dir = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let file = dir.path().join("library.json");
    let mut go: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let notes = go["space"]["notes"].take();
    let data = serde_json::json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":notes}
    }});
    fs::write(&file, data.to_string()).unwrap();

    // Install a cleanup guard in the parent before the GUI process can enroll
    // anything. A failed assertion in the child must not strand a credential.
    let cleanup = device_check.then(|| {
        let target = Store::open(&file, None)
            .unwrap()
            .store
            .note_target("log")
            .unwrap();
        Cleanup(Device::in_profile(dir.path()), target)
    });
    let stage = if device_check {
        "locked-batch-device"
    } else {
        "locked-batch"
    };
    let restored = launch(dir.path(), stage);
    if let Some(cleanup) = &cleanup {
        assert!(!cleanup.0.enabled(&cleanup.1).unwrap());
    }
    assert!(restored["spaces"]["personal"]["notes"] == notes);
    let reopened = launch(dir.path(), "locked-batch-reopen");
    assert!(reopened["spaces"] == restored["spaces"]);
    assert!(!reopened.to_string().contains("Полевой журнал"));
}

fn undo_text_note(id: &str, text: &str) -> Value {
    serde_json::json!({
        "id": id, "title": id, "bodyVersion": 1, "plain": text,
        "body": [{"type":"paragraph","runs":[{"text": text}]}]
    })
}

fn check_navigation(stages: &[&str]) {
    use serde_json::json;
    let mut notes = vec![
        json!({"id":"board","title":"Схема","type":"canvas","board":{"version":2,
            "elements":[{"id":"frame","type":"rect","x":100,"y":50,"w":300,"h":200}]}}),
    ];
    let journal: Value =
        serde_json::from_str(include_str!("../fixtures/journal/Videron.space")).unwrap();
    for (id, count) in [("mixed", 64), ("long", 1200)] {
        let mut note = undo_text_note(id, "");
        let mut body = if id == "mixed" {
            journal["space"]["notes"][0]["body"]
                .as_array()
                .unwrap()
                .clone()
        } else {
            vec![]
        };
        body.extend((0..count).map(|i|json!({
            "type":"paragraph","runs":[{"text":format!("Заметка {i} · 🐾 Позиция чтения в документе")}]
        })));
        note["plain"] = json!(videron_map::storage::editor_plain(&body));
        note["body"] = Value::Array(body);
        notes.push(note);
    }
    for i in 0..13 {
        notes.push(undo_text_note(&format!("extra-{i}"), "Проверка вкладок"));
    }
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":notes},
        "office":{"name":"Работа","areas":[],"notes":notes}
    }});
    for stage in stages {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(temp.path(), stage);
        assert_eq!(data["active"], "personal");
        assert_eq!(
            data["spaces"], library["spaces"],
            "navigation must not edit any note"
        );
    }
}

#[test]
fn reading_navigation_restores_selection_and_scroll_without_edits() {
    check_navigation(&["reading-light", "reading-dark"]);
}

#[test]
fn canvas_navigation_restores_pan_and_zoom_in_both_themes() {
    check_navigation(&["undo-canvas-nav-light", "undo-canvas-nav-dark"]);
}

#[test]
fn undo_session_isolates_workspace_and_note_ids_in_both_themes_until_restart() {
    use serde_json::json;
    // The title, ID and current body will be identical in both projects.
    // Only the history knows which original paragraph to restore.
    let mut notes = vec![
        undo_text_note("shared", "Дом"),
        undo_text_note("second", "Билеты"),
        json!({"id":"board","title":"Схема","type":"canvas","board":{"version":2,"elements":[]}}),
    ];
    for i in 0..13 {
        notes.push(undo_text_note(&format!("extra-{i}"), "Проверка вкладок"));
    }
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":notes},
        "office":{"name":"Работа","areas":[],"notes":[undo_text_note("shared", "Офис")]}
    }});
    for stage in ["undo-light", "undo-dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(temp.path(), stage);
        assert_eq!(data["active"], "personal");
        let spaces = &data["spaces"];
        let personal = &spaces["personal"]["notes"];
        assert_eq!(personal[0]["plain"], "Итог");
        assert_eq!(personal[1]["plain"], "Маршрут");
        assert_eq!(personal[1]["title"], "Поездка");
        assert_eq!(personal[2]["board"]["elements"][0]["type"], "rect");
        assert_eq!(spaces["office"]["notes"][0]["plain"], "Офис");
        let reopened = launch(temp.path(), "undo-reopen");
        assert_eq!(reopened["spaces"], data["spaces"]);
    }
}

#[test]
fn undo_session_respects_peer_edits_on_reopening_a_folder_workspace() {
    use serde_json::json;
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let folder = temp.path().join("Студия");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("Videron.space");
    let mut paragraphs = undo_text_note("paragraphs", "Встреча");
    paragraphs["body"].as_array_mut().unwrap().push(json!({
        "type":"paragraph","runs":[{"text":"Черновик"}]
    }));
    paragraphs["plain"] = json!("Встреча\nЧерновик");
    let space = json!({"format":"videron.space","version":1,"space":{
        "name":"Студия","areas":[],"notes":[
            undo_text_note("shared", "Вчера"),
            undo_text_note("neighbor", "Назад"),
            paragraphs
        ]
    }});
    fs::write(&file, space.to_string()).unwrap();
    launch(temp.path(), "undo-peer");
    let saved = videron_map::storage::Store::open(&file, None).unwrap();
    let plain = |id: &str| {
        saved.store.editor_note(id).unwrap()["plain"]
            .as_str()
            .unwrap()
    };
    assert_eq!(plain("shared"), "Чужая версия");
    assert_eq!(plain("neighbor"), "Назад");
    assert_eq!(plain("paragraphs"), "Встреча в пятницу\nУтверждено");
}

#[test]
fn undo_session_survives_in_place_folder_protection_with_independent_note_password() {
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let folder = temp.path().join("Студия");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("Videron.space");
        let mut fixture: Value =
            serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
        let notes = fixture["space"]["notes"].as_array_mut().unwrap();
        notes.push(undo_text_note("shared", "Дом"));
        notes.push(undo_text_note("second", "Билеты"));
        let space = serde_json::json!({"format":"videron.space","version":1,"space":{
            "name":"Студия","areas":[],"notes":notes
        }});
        fs::write(&path, space.to_string()).unwrap();
        launch(temp.path(), &format!("undo-protect-folder-{theme}"));
        let disk = fs::read_to_string(&path).unwrap();
        assert!(!disk.contains("Итог") && !disk.contains("Секрет сеанса"));
        let store = videron_map::storage::Store::open(&path, Some("test-space-78"))
            .unwrap()
            .store;
        assert_eq!(store.editor_note("shared").unwrap()["plain"], "Итог");
        assert_eq!(store.editor_note("second").unwrap()["plain"], "Маршрут");
        assert!(store.editor_note("log").is_none());
        let note = store.unlock("log", "document-fixture-only").unwrap();
        assert!(note.plain().contains("Секрет сеанса"));
    }
}

#[test]
fn undo_session_private_note_requires_password_again_after_closing_and_locking() {
    let dir = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let library = serde_json::json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":fixture["space"]["notes"]}
    }});
    fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
    let saved = launch(dir.path(), "undo-private");
    let payload = saved.to_string();
    for secret in [
        "Полевой журнал",
        "Маршрут на выходные",
        "Секрет сеанса",
        "document-fixture-only",
    ] {
        assert!(!payload.contains(secret));
    }
    assert!(saved["spaces"]["personal"]["notes"][0]["sealed"].is_string());
    let reopened = launch(dir.path(), "undo-private-reopen");
    assert!(saved["spaces"] == reopened["spaces"]);
}

#[test]
fn map_navigation_survives_workspace_switch_and_restart_without_editing_notes() {
    use serde_json::json;
    let areas = json!([
        {"id":"private-folder-1","name":"Рабочая папка","anchor":{"x":58,"y":0}},
        {"id":"private-folder-2","name":"Вложенная папка","parentId":"private-folder-1",
         "anchor":{"x":116,"y":0}}
    ]);
    let notes = json!([
        {"id":"root","x":-58,"y":0,"title":"На главной"},
        {"id":"child","areaId":"private-folder-1","x":0,"y":0,"title":"Внутри папки"},
        {"id":"nested","areaId":"private-folder-2","x":116,"y":0,"title":"Во вложенной папке"}
    ]);
    let data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":areas,"notes":notes},
        "office":{"name":"Работа","areas":areas,"notes":notes}
    }});
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), data.to_string()).unwrap();
        for stage in [
            format!("map-nav-{theme}"),
            format!("map-nav-reopen-{theme}"),
        ] {
            let saved = launch(temp.path(), &stage);
            assert_eq!(saved["active"], "personal");
            assert_eq!(saved["spaces"], data["spaces"]);
            let local = fs::read_to_string(temp.path().join("map-views.json")).unwrap();
            for private in ["private-folder-", "Личное", "Работа", "Вложенная папка"]
            {
                assert!(!local.contains(private));
            }
        }
    }
}

#[test]
fn project_view_survives_switch_restart_lock_dpi_and_missing_folder_in_both_themes() {
    use serde_json::json;
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/journal/Videron.space")).unwrap();
    let journal = &fixture["space"]["notes"][0]["body"];
    // Both spaces have the same folder and note IDs. Their projections must
    // still be independent, even when both were looking at the same folder.
    let areas = json!([
        {"id":"trips","name":"Поездки","anchor":{"x":-145,"y":0}},
        {"id":"coast","name":"Северный берег","parentId":"trips",
         "anchor":{"x":0,"y":0},"folderLayoutVersion":1}
    ]);
    let notes = json!([
        {"id":"plan","title":"Планы на лето","x":100,"y":0,"pinned":true},
        {"id":"photo","title":"Берег бухты","areaId":"coast","x":-180,"y":-80,
         "bodyVersion":1,"body":[journal[2]],"appearance":{"icon":"lucide/camera","color":"#84b394"}},
        {"id":"day","title":"Первый день","areaId":"coast","x":0,"y":-80,
         "bodyVersion":1,"body":[journal[0],journal[1]]},
        {"id":"sketch","title":"Зарисовка","areaId":"coast","x":180,"y":-80,
         "bodyVersion":1,"body":[journal[4]],"appearance":{"icon":"lucide/flag","color":"#d6a367"}},
        {"id":"route","title":"Маршрут","areaId":"coast","x":-180,"y":80,
         "plain":"Пройти по тропе от пристани до старого маяка. На обратном пути спуститься к воде."},
        {"id":"kit","title":"Снаряжение","areaId":"coast","x":0,"y":80,
         "plain":"Взять бинокль, штатив и запасной аккумулятор для камеры."},
        {"id":"tide","title":"Приливы","areaId":"coast","x":180,"y":80,
         "plain":"Выйти на берег в 08:30. До полудня можно пройти вдоль скал."}
    ]);
    let data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":areas,"notes":notes},
        "office":{"name":"Работа","areas":areas,"notes":notes}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let path = dir.path().join("library.json");
        fs::write(&path, data.to_string()).unwrap();
        let away = launch(dir.path(), &format!("project-view-{theme}"));
        assert_eq!(away["active"], "office");
        assert_eq!(away["spaces"], data["spaces"]);
        let mut back = launch(dir.path(), &format!("project-view-reopen-{theme}"));
        assert_eq!(back, data);

        // Simulate another client replacing the folder at the same index.
        // An old numeric page address must never select this new folder.
        let space = &mut back["spaces"]["personal"];
        space["areas"][1] = json!({"id":"new","name":"Архив","parentId":"trips"});
        space["notes"]
            .as_array_mut()
            .unwrap()
            .retain(|n| n["areaId"] != "coast");
        fs::write(&path, back.to_string()).unwrap();
        let missing = launch(dir.path(), &format!("project-view-missing-{theme}"));
        assert_eq!(missing["active"], "office");
        assert_eq!(missing["spaces"], back["spaces"]);
    }
}

#[test]
fn tree_batch_selection_move_delete_undo_and_restart_in_both_themes() {
    use serde_json::json;
    let space = json!({
        "name":"Личное",
        "areas":[
            {"id":"atlas","name":"Атлас","anchor":{"x":-175,"y":-80}},
            {"id":"photos","name":"Снимки","parentId":"atlas","anchor":{"x":-150,"y":-35}},
            {"id":"shelf","name":"Библиотека","anchor":{"x":0,"y":-80}},
            {"id":"today","name":"Сегодня","anchor":{"x":175,"y":-80}}
        ],
        "notes":[
            {"id":"leaf","title":"Панорама","areaId":"photos","x":25,"y":15},
            {"id":"a1","title":"Дневник","areaId":"atlas","x":-15,"y":-35},
            {"id":"a2","title":"Маршрут","areaId":"atlas","x":90,"y":-35},
            {"id":"b1","title":"Билеты","areaId":"shelf","x":-45,"y":10},
            {"id":"b2","title":"Справочник","areaId":"shelf","x":70,"y":10},
            {"id":"one","title":"Идеи","x":-175,"y":80,"links":["a1","b1","leaf"]},
            {"id":"two","title":"Планы","x":0,"y":80},
            {"id":"three","title":"Список дел","x":175,"y":80}
        ]
    });
    let library = json!({"version":3,"active":"personal","spaces":{"personal":space}});
    fs::create_dir_all("output").unwrap();
    // End one run on a mixed move and the other on a mixed delete. A new
    // process must agree with the in-memory hierarchy after autosave.
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(dir.path(), &format!("tree-batch-{theme}"));
        let saved = &data["spaces"]["personal"];
        let notes = saved["notes"].as_array().unwrap();
        let areas = saved["areas"].as_array().unwrap();
        let links = &notes.iter().find(|n| n["id"] == "one").unwrap()["links"];
        if theme == "light" {
            assert_eq!(notes.len(), 8);
            assert_eq!(areas.len(), 4);
            assert_eq!(links, &json!(["a1", "b1", "leaf"]));
            assert_eq!(
                areas.iter().find(|a| a["id"] == "atlas").unwrap()["parentId"],
                "today"
            );
            assert_eq!(
                notes.iter().find(|n| n["id"] == "b1").unwrap()["areaId"],
                "today"
            );
        } else {
            assert_eq!(notes.len(), 6);
            assert_eq!(areas.len(), 3);
            assert_eq!(links, &json!(["leaf"]));
            assert!(areas.iter().all(|a| a["id"] != "atlas"));
        }
        let reopened = launch(dir.path(), &format!("tree-batch-reopen-{theme}"));
        assert_eq!(reopened["spaces"], data["spaces"]);
    }
}

#[test]
fn block_transfer_between_tabs_undo_redo_and_restart_in_both_themes() {
    use base64::prelude::*;
    use serde_json::json;
    use videron_map::legacy_content::Source;

    // Real inline PNG, an independent attachment, an editable sheet and an
    // opaque drawing extension must all survive the same cross-tab route.
    let image = image::RgbImage::from_fn(218, 74, |x, y| {
        let color = if y > 45 + x.abs_diff(161) / 4 {
            [31, 92, 96]
        } else if y > 16 + x.abs_diff(80) / 2 {
            [77, 146, 134]
        } else if x.abs_diff(163).pow(2) + y.abs_diff(21).pow(2) < 121 {
            [254, 228, 149]
        } else {
            [124, 191, 226]
        };
        image::Rgb(color)
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let src = format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(png.get_ref())
    );
    let body = json!([
        {"type":"paragraph","runs":[{"text":"Встреча ","bold":true},
            {"text":"на причале","italic":true,"color":"#568DD5"}]},
        {"type":"attachment","name":"route.txt","data":"SGk="},
        {"type":"image","alt":"Горный перевал","src":src},
        {"type":"drawing","presentation":"table","board":{"version":2,"elements":[
            {"id":"budget","type":"table","name":"Расходы","x":0,"y":0,"w":360,"h":110,
             "rows":2,"cols":3,"cells":{"A1":"45","B1":"18","C1":"=A1+B1"}}]}},
        {"type":"drawing","presentation":"drawing","extension":{"source":"legacy"},
         "board":{"version":2,"elements":[
            {"id":"pier","type":"rect","x":22,"y":36,"w":167,"h":52,
             "label":"Причал","lineWidth":2,"custom":42}]}},
        {"type":"paragraph","runs":[{"text":"Уточнить время"}]}
    ]);
    let target = json!([
        {"type":"paragraph","runs":[{"text":"План поездки","bold":true}]},
        {"type":"paragraph","runs":[{"text":"Воскресенье, 10:30"}]}
    ]);
    let mut fixture: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let mut notes = fixture["space"]["notes"].take();
    notes.as_array_mut().unwrap().extend([
        json!({"id":"plan","title":"Поездка","x":10,"y":-120,"bodyVersion":1,"body":target}),
        json!({"id":"draft","title":"Материалы","x":180,"y":-120,"bodyVersion":1,
            "body":body,"links":["plan"]}),
    ]);
    let data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":notes},
        "office":{"name":"Работа","areas":[],"notes":[undo_text_note("draft", "Офис")]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("block-transfer-{theme}"));
        let records = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        let note = |id: &str| records.iter().find(|r| r["id"] == id).unwrap();
        assert_eq!(note("log")["sealed"], notes[0]["sealed"]);
        assert_eq!(note("draft")["links"], json!(["plan"]));
        assert_eq!(note("draft")["body"], json!([body[5]]));
        assert_eq!(
            note("plan")["body"],
            json!([
                target[0], body[1], body[2], body[3], body[4], target[1], body[0]
            ])
        );
        let content = Source::from_record(note("plan")).unwrap().open();
        assert!(
            content
                .files
                .iter()
                .any(|f| f.image && f.data.as_ref() == png.get_ref().as_slice())
        );
        assert!(
            content
                .files
                .iter()
                .any(|f| f.name == "route.txt" && f.data.as_ref() == b"Hi")
        );
        assert!(Source::from_record(note("draft")).is_none());
        let again = launch(dir.path(), &format!("block-transfer-reopen-{theme}"));
        assert_eq!(again["spaces"], saved["spaces"]);
    }
}

#[test]
fn appearance_changes_in_both_themes_undo_and_reopen() {
    use serde_json::json;
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let mut locked = fixture["space"]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "log")
        .unwrap()
        .clone();
    locked["x"] = 120.into();
    locked["y"] = 0.into();
    let sheet = json!({"id":"style","title":"Поездка","x":-120,"y":0,
        "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Билеты"}]}],
        "plain":"Билеты","appearance":{"shape":"circle","color":"#da998f","icon":"lucide/flag"}});
    let data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[locked, sheet]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(
            dir.path().join("library.json"),
            serde_json::to_vec(&data).unwrap(),
        )
        .unwrap();
        let saved = launch(dir.path(), &format!("appearance-{theme}"));
        let notes = &saved["spaces"]["personal"]["notes"];
        assert_eq!(notes[0]["sealed"], locked["sealed"]);
        assert_eq!(notes[1]["body"], sheet["body"]);
        assert_eq!(notes[1]["appearance"]["shape"], "hexagon");
        let again = launch(dir.path(), &format!("appearance-reopen-{theme}"));
        assert_eq!(again["spaces"], saved["spaces"]);
    }
}

#[test]
fn tiles_views_selection_move_undo_and_restart_in_both_themes() {
    use serde_json::json;
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/journal/Videron.space")).unwrap();
    let journal = &fixture["space"]["notes"][0]["body"];
    let mut table = journal[3].clone();
    table["presentation"] = "table".into();
    let mut scheme = fixture["space"]["notes"][1].clone();
    scheme["areaId"] = "coast".into();
    scheme["x"] = 170.into();
    scheme["y"] = 80.into();
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное",
        "areas":[
            {"id":"coast","name":"Северный берег","anchor":{"x":35,"y":100},"folderLayoutVersion":1},
            {"id":"field","parentId":"coast","name":"Полевые записи","anchor":{"x":0,"y":-80}},
            {"id":"drafts","parentId":"coast","name":"Заготовки","anchor":{"x":-170,"y":-80}}
        ],
        "notes":[
            scheme,
            {"id":"legs","title":"Маршрут","areaId":"coast","x":0,"y":80,"modified":1769950000000_u64,
             "bodyVersion":1,"body":[table],"appearance":{"icon":"lucide/compass","color":"#629db1"}},
            {"id":"drawing","title":"Зарисовка","areaId":"coast","x":-170,"y":80,"modified":1770000000000_u64,
             "bodyVersion":1,"body":[journal[4]],"appearance":{"icon":"lucide/flag","color":"#d6a367"}},
            {"id":"photo","title":"Берег бухты","areaId":"coast","x":170,"y":-80,"created":1769940000000_u64,
             "bodyVersion":1,"body":[journal[2]],"appearance":{"icon":"lucide/camera","color":"#84b394"}},
            {"id":"day","title":"Первый день","areaId":"field","x":0,"y":0,"modified":1769960000000_u64,
             "bodyVersion":1,"body":[journal[0],journal[1]]}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(
            dir.path().join("library.json"),
            serde_json::to_vec(&data).unwrap(),
        )
        .unwrap();
        for stage in [format!("tiles-{theme}"), format!("tiles-reopen-{theme}")] {
            let saved = launch(dir.path(), &stage);
            // Neither local preferences nor an undone drag may change the document.
            assert!(
                saved["spaces"] == data["spaces"],
                "{stage} changed the workspace"
            );
            let local = fs::read_to_string(dir.path().join("folder-views.json")).unwrap();
            for private in ["coast", "Северный берег", "Схема пути"] {
                assert!(!local.contains(private));
            }
        }
    }
}

#[test]
fn arrange_legacy_folder_once_undo_and_reopen_in_both_themes() {
    use serde_json::json;
    let mut notes = Vec::new();
    for (i, (title, x, y, icon, color)) in [
        ("Интервью 10", 0, 0, "lucide/mic", "#dc9ab5"),
        ("Интервью 2", 0, 0, "lucide/camera", "#84b394"),
        ("Камера", 0, 0, "lucide/camera", "#a7b9cf"),
        ("Титры", -380, 25, "lucide/flag", "#bd9ecb"),
        ("Музыка", 420, 125, "phosphor/heart", "#daa583"),
        ("Отбор", 340, -260, "lucide/lightbulb", "#6a97c4"),
    ]
    .into_iter()
    .enumerate()
    {
        notes.push(
            json!({"id":format!("n{i}"),"areaId":"shoot","title":title,"x":x,"y":y,
            "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":title}]}],
            "appearance":{"shape":"circle","radius":28,"icon":icon,"color":color}}),
        );
    }
    notes.push(json!({"id":"inner","areaId":"take2","title":"Сценарий","x":170,"y":-60}));
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное",
        "areas":[
            {"id":"shoot","name":"Съёмки","anchor":{"x":35,"y":100}},
            {"id":"take10","parentId":"shoot","name":"День 10","anchor":{"x":-220,"y":200}},
            {"id":"take2","parentId":"shoot","name":"День 2","anchor":{"x":440,"y":-85,"custom":37}}
        ],"notes":notes}}});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(
            dir.path().join("library.json"),
            serde_json::to_vec(&data).unwrap(),
        )
        .unwrap();
        let saved = launch(dir.path(), &format!("arrange-{theme}"));
        let personal = &saved["spaces"]["personal"];
        assert_eq!(personal["areas"][0]["folderLayoutVersion"], 1);
        assert_eq!(
            personal["areas"][0]["anchor"],
            data["spaces"]["personal"]["areas"][0]["anchor"]
        );
        assert_eq!(personal["areas"][2]["anchor"]["custom"], 37);
        assert_eq!(personal["notes"][6], notes[6]);
        for (i, n) in notes.iter().enumerate() {
            assert_eq!(personal["notes"][i]["body"], n["body"]);
        }
        let again = launch(dir.path(), &format!("arrange-reopen-{theme}"));
        assert_eq!(again["spaces"], saved["spaces"]);
    }
}

#[test]
fn quick_look_preserves_notes_selection_camera_and_access_in_both_themes() {
    use serde_json::json;
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let mut locked = fixture["space"]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "log")
        .unwrap()
        .clone();
    locked["x"] = 120.into();
    locked["y"] = 0.into();
    let journal: Value =
        serde_json::from_str(include_str!("../fixtures/journal/Videron.space")).unwrap();
    let body = &journal["space"]["notes"][0]["body"];
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[{"id":"exp","name":"Экспедиция","anchor":{"x":225,"y":170}}],
        "notes":[
            {"id":"trip","title":"Побережье","x":-120,"y":0,"pinned":true,
             "appearance":{"icon":"lucide/compass","color":"#629db1","radius":28},
             "bodyVersion":1,"body":[{"type":"heading","runs":[{"text":"День у маяка"}]},
                {"type":"paragraph","runs":[{"text":"Встречаемся у причала на рассвете. До маяка идём пешком, затем спускаемся к воде и возвращаемся по берегу."}]},
                body[1],body[3],body[4]]},
            {"id":"csv","type":"data","dataLanguage":"csv","dataHasHeader":true,"title":"Ветер","x":0,"y":0,
             "dataText":"Час,Ветер,Направление,Высота волн\n07:00,4 м/с,Север,0.5 м\n09:00,5 м/с,Запад,0.8 м\n11:00,5 м/с,Запад,0.9 м"},
            locked,
            {"id":"one","title":"Привал","areaId":"exp","x":0,"y":0,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Встреча на причале"}]}]}
        ]},
        "office":{"name":"Работа","areas":[],"notes":[{"id":"trip","title":"Рабочая поездка","x":0,"y":0}]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("look-{theme}"));
        assert_eq!(
            saved["spaces"], library["spaces"],
            "preview changed the library"
        );
    }
}

#[test]
fn map_reading_hover_choose_pin_jump_close_and_restart_in_both_themes() {
    use serde_json::json;
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/journal/Videron.space")).unwrap();
    let journal = &fixture["space"]["notes"][0]["body"];
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное",
        "areas":[],
        "notes":[
            {"id":"coast","title":"Северный берег","x":-72,"y":0,
             "appearance":{"icon":"lucide/compass","color":"#629db1","radius":28},
             "bodyVersion":1,"modified":1769950000000_u64,
             "body":[
                journal[1],
                {"type":"paragraph","runs":[]},
                {"type":"paragraph","runs":[{"text":"На рассвете выйдем к маяку. Оттуда тропа идёт вдоль воды до самой бухты. На обратном пути заглянем в старую лодочную станцию."}]},
                journal[3],journal[2]
             ]},
            {"id":"tide","type":"quick","title":"Прилив","x":-151,"y":-92,
             "appearance":{"icon":"lucide/waves","color":"#84b394","radius":20},
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Вода поднимется к полудню."}]}]},
            {"id":"light","title":"Маяк","x":-135,"y":97,
             "appearance":{"icon":"lucide/sun","color":"#d6a367","radius":22},
             "bodyVersion":1,"body":[journal[0]]}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(
            dir.path().join("library.json"),
            serde_json::to_vec(&data).unwrap(),
        )
        .unwrap();
        let mut saved = launch(dir.path(), &format!("map-reading-{theme}"));
        let note = &mut saved["spaces"]["personal"]["notes"][0];
        let pin = note
            .as_object_mut()
            .unwrap()
            .remove("mapExcerpt")
            .expect("pinned fragment");
        assert_eq!(pin["path"], "body/2");
        assert_eq!(pin["kind"], "text");
        assert!(pin["key"].is_string() && pin.as_object().unwrap().len() == 3);
        assert!(
            saved["spaces"] == data["spaces"],
            "reading changed document content"
        );
        let cleared = launch(dir.path(), &format!("map-reading-reopen-{theme}"));
        assert!(
            cleared["spaces"] == data["spaces"],
            "unpin did not restore original data"
        );
    }
}

#[test]
fn map_reading_folder_stops_repainting_and_clears_on_switch_and_lock() {
    use serde_json::json;
    let data = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[{"id":"inside","name":"Рабочая папка","anchor":{"x":58,"y":0}}],
          "notes":[{"id":"same","areaId":"inside","title":"План","x":0,"y":0,"bodyVersion":1,
            "body":[{"type":"paragraph","runs":[{"text":"Черновой вариант."}]}]}]},
        "office":{"name":"Работа","areas":[],"notes":[{"id":"same","title":"Сроки","x":0,"y":0,"bodyVersion":1,
            "body":[{"type":"paragraph","runs":[{"text":"Договорились на 15 мая."}]}]}]}
    }});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("map-reading-folder-{theme}"));
        assert_eq!(saved["spaces"], data["spaces"]);
    }
}

#[test]
fn map_routes_visit_repeated_fragments_and_restore_camera_in_both_themes() {
    use serde_json::json;
    use videron_map::reading_fragments::fragments;

    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let mut locked = fixture["space"]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "log")
        .unwrap()
        .clone();
    locked["x"] = (-283).into();
    locked["y"] = 147.into();
    let mut harbor = json!({
        "id":"harbor","title":"Старая гавань","x":-65,"y":38,
        "appearance":{"icon":"lucide/compass","color":"#629db1","radius":36},
        "bodyVersion":1,"body":[
            {"type":"paragraph","runs":[{"text":"Встречаемся у причала в восемь утра. Пока город спит, вдоль берега можно дойти до маяка."}]},
            {"type":"paragraph","runs":[{"text":"Вернёмся в гавань к закату. С деревянного пирса виден весь пройденный путь."}]},
            {"type":"paragraph","runs":[{"text":"От остановки до причала десять минут пешком."}]}
        ]
    });
    let passages = fragments(&harbor);
    harbor["mapExcerpt"] = passages[2].preference();
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное",
        "areas":[
            {"id":"atlas","name":"Путеводитель","anchor":{"x":225,"y":-122}},
            {"id":"shores","name":"Побережье","parentId":"atlas","anchor":{"x":83,"y":0}}
        ],
        "notes":[
            harbor,
            {"id":"beacon","title":"Маяк","x":-180,"y":-149,
             "appearance":{"icon":"lucide/sun","color":"#d6a367","radius":29},
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Здесь начинается тропа над обрывом."}]}]},
            {"id":"ridge","title":"Смотровая площадка","x":-323,"y":-9,
             "appearance":{"icon":"lucide/mountain","color":"#76ae92","radius":32},
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"С площадки видно острова и паромы из соседнего порта."}]}]},
            {"id":"birds","title":"Наблюдения","x":106,"y":155,
             "appearance":{"icon":"lucide/bird","color":"#ac91cb","radius":23},
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Чайки облетают скалы."}]}]},
            {"id":"side","title":"Тихая бухта","areaId":"shores","x":0,"y":0,
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Путь через сосновую рощу."}]}]},
            locked
        ],
        "routes":[
            {"id":"legacy","name":"Прогулка по бухте","stops":[
                {"noteId":"gone"},{"noteId":"log"},{"noteId":"side"},{"noteId":"missing"},{"noteId":"harbor"}
            ]},
            {"id":"hidden","name":"Архив","stops":[{"noteId":"log"},{"noteId":"gone"}]}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("map-routes-{theme}"));
        // The first save makes the implicit fragment explicit on old route stops.
        let mut expected = data["spaces"].clone();
        for route in expected["personal"]["routes"].as_array_mut().unwrap() {
            for stop in route["stops"].as_array_mut().unwrap() {
                assert!(stop.get("fragment").is_none());
                stop["fragment"] = Value::Null;
            }
        }
        let original = &expected["personal"];
        let space = &saved["spaces"]["personal"];
        assert_eq!(space["notes"], original["notes"]);
        assert_eq!(space["areas"], original["areas"]);
        let routes = space["routes"].as_array().unwrap();
        assert_eq!(routes.len(), 3);
        assert_eq!(
            &routes[..2],
            original["routes"].as_array().unwrap().as_slice()
        );
        assert_eq!(routes[2]["name"], "Один день у моря");
        let stops = routes[2]["stops"].as_array().unwrap();
        assert_eq!(
            stops
                .iter()
                .map(|s| s["noteId"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["harbor", "ridge", "beacon", "harbor"]
        );
        assert_eq!(stops[0]["fragment"], passages[0].key);
        assert_eq!(stops[3]["fragment"], passages[1].key);
        assert!(stops[1]["fragment"].is_null() && stops[2]["fragment"].is_null());
        let again = launch(dir.path(), &format!("map-routes-reopen-{theme}"));
        assert_eq!(
            again["spaces"], expected,
            "deleting a route changed the workspace"
        );
    }
}

#[test]
fn map_routes_refresh_while_playing_and_drop_the_card_on_session_lock() {
    use serde_json::json;
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[],
        "notes":[
            {"id":"start","title":"Старт","x":-125,"y":0,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Начало прогулки"}]}]},
            {"id":"middle","title":"Перевал","x":0,"y":-80,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Смотровая площадка"}]}]},
            {"id":"end","title":"Укрытие","x":125,"y":0,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Конец тропы"}]}]}
        ],
        "routes":[{"id":"path","name":"Дорога к укрытию","stops":[
            {"noteId":"start"},{"noteId":"gone"},{"noteId":"middle"},{"noteId":"missing"},{"noteId":"end"}
        ]}]
    }}});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("map-routes-refresh-{theme}"));
        let original = &data["spaces"]["personal"];
        let space = &saved["spaces"]["personal"];
        assert_eq!(space["notes"], original["notes"]);
        assert_eq!(space["areas"], original["areas"]);
        let stops = space["routes"][0]["stops"].as_array().unwrap();
        assert_eq!(
            stops
                .iter()
                .map(|s| s["noteId"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["start", "middle", "gone", "end", "missing"]
        );
    }
}

#[test]
fn map_metrics_select_preview_save_reopen_and_detach_in_both_themes() {
    use serde_json::json;
    let data = serde_json::from_str::<Value>(r#"{"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное",
        "areas":[
            {"id":"materials","name":"Материалы","x":160,"y":-80},
            {"id":"grid","name":"Этапы съёмки","grid":{"cols":4,"rows":2,"spacing":86,"x":55,"y":100}}
        ],
        "notes":[
            {"id":"target","title":"Съёмки фильма","x":-145,"y":-65,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"На этой неделе снимаем финальную сцену у маяка."}]}]},
            {"id":"source","title":"Дневник съёмок","x":-140,"y":120,"bodyVersion":1,"body":[{"type":"drawing","board":{"elements":[
                {"type":"table","name":"Снятые сцены","id":"scenes","rows":500,"cols":52,"cells":{
                 "A1":"День","B1":"Сцены","C1":"Дубли","D1":"Минуты","E1":"Место",
                 "A2":"Пн","A3":"Вт","A4":"Ср","A5":"Чт","A6":"Пт",
                 "B2":"2","B3":"4","B4":"0","B5":"3","B6":"=B5+2",
                 "C2":"5","C3":"6","C4":"0","C5":"7","C6":"12",
                 "D2":"15","D3":"28","D4":"0","D5":"32","D6":"18",
                 "E2":"Пляж","E3":"Маяк","E5":"Порт","E6":"Маяк","AZ500":"=SUM(B2:B6)"
                },"headerRows":[0],"headerCols":[0]},
                {"type":"table","name":"Монтаж","id":"cut","rows":2,"cols":2,"cells":{"A1":"14"}}
            ]}}]},
            {"id":"other","title":"Раскадровка","areaId":"materials","x":0,"y":0}
        ]
    }}}"#).unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("map-metrics-{theme}"));
        let space = &saved["spaces"]["personal"];
        let key = &space["notes"][1]["body"][0]["mapMetricSource"];
        assert!(key.as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(
            space["notes"][0]["mapMetric"],
            json!({"sourceId":"source","tableId":"scenes","range":"B2:B6","blockId":key})
        );
        assert_eq!(space["areas"][0]["mapMetric"]["goal"].as_f64(), Some(8.));
        assert_eq!(space["areas"][1]["mapMetric"]["range"], "AZ500");
        let again = launch(dir.path(), &format!("map-metrics-reopen-{theme}"));
        let after = &again["spaces"]["personal"];
        assert!(after["notes"][0].get("mapMetric").is_none());
        assert_eq!(after["notes"][1], space["notes"][1]);
        assert_eq!(after["areas"], space["areas"]);
    }
}

#[test]
fn map_transition_from_map_and_folder_in_both_themes() {
    use serde_json::json;
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное",
        "areas":[
            {"id":"atlas","name":"Путеводитель","anchor":{"x":248,"y":-135}},
            {"id":"shores","name":"Побережье","parentId":"atlas","anchor":{"x":10,"y":0}}
        ],
        "notes":[
            {"id":"harbor","title":"Старая гавань","x":-85,"y":-92,
             "appearance":{"icon":"lucide/compass","color":"#629db1","radius":38},
             "bodyVersion":1,"body":[
                {"type":"heading","level":2,"runs":[{"text":"День у моря"}]},
                {"type":"paragraph","runs":[{"text":"От остановки до причала десять минут пешком. На набережной у старой верфи продают свежий хлеб."}]},
                {"type":"paragraph","runs":[{"text":"После обеда пройдём вдоль каменного мола и поднимемся к маяку. Вечером успеем на последний паром."}]}
             ]},
            {"id":"beacon","title":"Маяк","x":-183,"y":102,
             "appearance":{"icon":"lucide/sun","color":"#d6a367","radius":30},
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"С площадки видно острова."}]}]},
            {"id":"birds","title":"Наблюдения","x":136,"y":82,
             "appearance":{"icon":"lucide/bird","color":"#ac91cb","radius":28},
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Чайки облетают скалы."}]}]},
            {"id":"side","title":"Тихая бухта","areaId":"shores","x":0,"y":0,
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Путь через сосновую рощу."}]}]}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("map-transition-{theme}"));
        assert_eq!(saved["spaces"], data["spaces"], "navigation changed notes");
    }
}

#[test]
fn full_text_search_in_both_themes() {
    use serde_json::json;
    let protected: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let mut locked = protected["space"]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "log")
        .unwrap()
        .clone();
    locked["x"] = (-283).into();
    locked["y"] = 147.into();
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное",
        "areas":[
            {"id":"atlas","name":"Путеводитель","anchor":{"x":225,"y":-122}},
            {"id":"shores","name":"Побережье","parentId":"atlas","anchor":{"x":83,"y":0}}
        ],
        "notes":[
            {"id":"diary","title":"Судовой журнал","areaId":"shores","x":0,"y":0,
             "plain":"Выходим в море.","bodyVersion":1,"body":[
                {"type":"paragraph","runs":[{"text":"На рассвете вышли в море. ".repeat(1100)}]},
                {"type":"paragraph","runs":[{"text":"Вечером шкипер заметил маяк. Через час маяк скрылся в тумане."}]}
             ]},
            {"id":"script","title":"Сигналы порта","areaId":"atlas","x":-120,"y":0,
             "bodyVersion":1,"body":[{"type":"code","language":"python","text":"port_name = 'Северный маяк'"}]},
            {"id":"data","type":"data","title":"Рейсы.csv","x":-180,"y":-149,
             "dataText":"Судно,Пункт назначения\nПарусник,Маяк на острове"},
            {"id":"sheet","title":"Береговые службы","x":-323,"y":-9,
             "bodyVersion":1,"body":[{"type":"drawing","board":{"elements":[
                {"id":"posts","type":"table","name":"Посты","rows":3,"cols":2,
                 "cells":{"A1":"Точка","A2":"Метеостанция","A3":"Маяк у причала"}}
             ]}}]},
            {"id":"beacon","title":"Маяк","x":-65,"y":38,"tags":["экспедиция"],
             "appearance":{"icon":"lucide/sun","color":"#d6a367","radius":30},
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Здесь начинается тропа над обрывом."}]}]},
            {"id":"accounts","title":"Служебная связь","x":106,"y":155,
             "plain":"private-fixture-stale","bodyVersion":1,"body":[
                {"type":"paragraph","runs":[{"text":"Позвонить в порт."}]},
                {"type":"credentials","entries":[{"resource":"private-fixture-site",
                 "login":"private-fixture-user","password":"private-fixture-key"}]}
             ]},
            locked
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    let dir = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
    // Reopen the same profile after a search interrupted by session lock.
    for theme in ["light", "dark"] {
        let saved = launch(dir.path(), &format!("full-text-search-{theme}"));
        assert_eq!(
            saved["spaces"], data["spaces"],
            "search modified the workspace"
        );
    }
}

#[test]
fn search_filters_in_both_themes() {
    use serde_json::json;
    // A seat in a grid is pinned by position, even without the pinned flag.
    // Unique timestamps make ranking assertions independent of folder order.
    let data = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное",
        "areas":[
            {"id":"atlas","name":"Экспедиция","anchor":{"x":225,"y":-122}},
            {"id":"shores","name":"Побережье","parentId":"atlas","anchor":{"x":83,"y":0}},
            {"id":"dock","name":"Причал","grid":{"cols":2,"rows":2,"x":55,"y":100,"spacing":96}}
        ],
        "notes":[
            {"id":"beacon","title":"Маяк на мысе","x":-185,"y":-100,"pinned":true,
             "modified":60,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Встреча на рассвете."}]}]},
            {"id":"quick","title":"Перед выходом","type":"quick","x":-37,"y":-121,
             "modified":50,"tags":["маяк"],"bodyVersion":1,
             "body":[{"type":"paragraph","runs":[{"text":"Проверить [порт] по расписанию."}]}]},
            {"id":"data","type":"data","title":"Маршруты.csv","areaId":"atlas",
             "modified":40,"x":-95,"y":53,"dataText":"Пункт,Время\nМаяк 42,15:30"},
            {"id":"diary","title":"Судовой журнал","areaId":"shores","modified":30,"x":-85,"y":-65,
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Обошли маяк 09 с востока."}]}]},
            {"id":"chart","title":"Схема бухты","type":"canvas","areaId":"shores",
             "modified":20,"x":77,"y":31,"board":{"version":2,"elements":[
                {"id":"p","type":"rect","x":3,"y":5,"w":150,"h":66,"label":"Маяк 17"}]}},
            {"id":"seat","title":"Швартовка","areaId":"dock","slot":0,"modified":10,"x":55,"y":100,
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Слева маяк у причала."}]}]},
            {"id":"contact","title":"Доступ к радиосвязи","modified":1,"x":-202,"y":75,
             "bodyVersion":1,"body":[{"type":"credentials","entries":[
                {"resource":"Маяк 88","login":"маяк","password":"Маяк"}]}]}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    let dir = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
    for theme in ["light", "dark"] {
        let saved = launch(dir.path(), &format!("search-filters-{theme}"));
        assert_eq!(
            saved["spaces"], data["spaces"],
            "filtering changed the workspace"
        );
    }
}

include!("library/search_reveal.rs");
include!("library/map_motion.rs");
include!("library/workspace_actions.rs");
include!("library_restart/demo_language.rs");
include!("library_restart/system_theme.rs");

#[test]
fn search_occurrences_in_both_themes() {
    use serde_json::json;
    let journal = [
        "Проверили глубину и сверили курс с картой.",
        "Ветер стихает, на западе прояснилось.",
        "Записали показания барометра в журнал.",
        "Впереди виден дальний берег.",
        "Прошли на малом ходу вдоль волнореза.",
        "По радио передали прогноз на вечер.",
    ];
    let mut body: Vec<_> = (0..180)
        .map(|i| {
            let time = (3 * 60 + 30 + 6 * i) % (24 * 60);
            let line = format!(
                "{:02}:{:02} · {}",
                time / 60,
                time % 60,
                journal[i % journal.len()]
            );
            json!({"type":"paragraph","runs":[{"text":line}]})
        })
        .collect();
    body[0] = json!({"type":"paragraph","runs":[{"text":"На рассвете прошли старый маяк."}]});
    // The second match is far outside the viewport and crosses a formatting boundary.
    body[150] = json!({"type":"paragraph","runs":[
        {"text":"В 18:30 замечен ма"},{"text":"як","bold":true},{"text":" над проливом."}
    ]});
    body[177] = json!({"type":"code","language":"python","text":"station = 'Маяк на острове'"});
    search_reveal_body(&mut body);
    let csv = format!(
        "Пункт,Время\n{}Маяк,19:15\nБухта,20:30",
        "Причал,07:30\n".repeat(10_001)
    );
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[
            {"id":"journal","title":"Вахтенный журнал","x":-115,"y":0,"modified":90,
             "bodyVersion":1,"body":body},
            search_reveal_drawing(),
            {"id":"route","type":"data","title":"Расписание.csv","x":106,"y":-34,
             "modified":40,"dataText":csv}
        ]},
        "office":{"name":"Работа","areas":[],"notes":[
            {"id":"route","title":"Задачи","type":"data","dataText":"Отчёт,15:30","x":0,"y":0}
        ]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("search-occurrences-{theme}"));
        assert_eq!(
            saved["spaces"], library["spaces"],
            "search navigation edited a note"
        );
    }
}

#[test]
fn map_search_in_both_themes() {
    use serde_json::json;
    // Keep one non-match between the matches. Search may frame the hits,
    // but must leave their surroundings on the same live map.
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[
            {"id":"atlas","name":"Экспедиция","anchor":{"x":225,"y":-122}},
            {"id":"shores","name":"Побережье","parentId":"atlas","anchor":{"x":83,"y":0}}
        ],"notes":[
            {"id":"beacon","title":"Маяк на мысе","x":-232,"y":-107,"modified":70,
             "appearance":{"icon":"lucide/sun","color":"#d6a367","radius":30}},
            {"id":"weather","title":"Прогноз ветра","x":-79,"y":39,"modified":60},
            {"id":"route","title":"Курс на север","x":112,"y":149,"modified":50,
             "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Ориентир — старый маяк."}]}]},
            {"id":"supplies","title":"Снаряжение","areaId":"atlas","x":-120,"y":-10,"modified":40},
            {"id":"journal","title":"Вахтенный журнал","areaId":"shores","x":-46,"y":-27,"modified":30,
             "bodyVersion":1,"body":[
                {"type":"paragraph","runs":[{"text":"Впереди остров, за ним маяк."}]},
                {"type":"paragraph","runs":[{"text":"На закате обогнули остров с юга."}]}
             ]},
            {"id":"coast","title":"Рельеф дна","areaId":"shores","x":78,"y":38,"modified":20}
        ]},
        "office":{"name":"Работа","areas":[],"notes":[
            {"id":"journal","title":"План встреч","x":0,"y":0}
        ]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("map-search-{theme}"));
        assert_eq!(
            saved["spaces"], library["spaces"],
            "map search edited notes"
        );
    }
}

#[test]
fn map_search_tracks_edits_undo_and_restores_editor() {
    let dir = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let mut library = serde_json::json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[
            {"id":"original","title":"План","x":-110,"y":0,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Старт"}]}]},
            {"id":"target","title":"Проезд","x":0,"y":0,"modified":50,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Здесь ворота"}]}]},
            {"id":"second","title":"Путь","x":120,"y":0,"modified":30,"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Ещё ворота"}]}]}
        ]}
    }});
    let rows = library["spaces"]["personal"]["notes"]
        .as_array_mut()
        .unwrap();
    rows.extend((1..=55).map(|i| serde_json::json!({"id":format!("n{i}"),"title":format!("Заметка {i}"),"x":20*i,"y":400})));
    fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
    let saved = launch(dir.path(), "map-search-edits");
    let rows = saved["spaces"]["personal"]["notes"].as_array().unwrap();
    for (id, text) in [
        ("target", "Здесь ворота"),
        ("original", "Старт через ворота"),
    ] {
        let note = rows.iter().find(|n| n["id"] == id).unwrap();
        assert_eq!(note["body"][0]["runs"][0]["text"], text);
    }
    launch(dir.path(), "map-search-reopen");
}

#[test]
fn quick_capture_in_both_themes() {
    use serde_json::json;
    // A Go quick note may have no entry id or timestamp. Appending must
    // preserve that older paragraph, including its rich text.
    let old = json!({"type":"paragraph","runs":[{"text":"Место встречи","bold":true}]});
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[
            {"id":"port","title":"У причала","type":"quick","x":211,"y":110,
             "bodyVersion":1,"body":[old],"plain":"Место встречи"},
            {"id":"route","title":"Маршрут","x":-162,"y":-93},
            {"id":"coast","title":"Побережье","x":-227,"y":137}
        ]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("quick-capture-{theme}"));
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 4);
        let port = notes.iter().find(|n| n["id"] == "port").unwrap();
        assert_eq!(port["body"].as_array().unwrap().len(), 2);
        assert_eq!(port["body"][1], old);
        assert_eq!(port["body"][0]["runs"][0]["text"], "Встречаемся в 08:15.");
        let new = notes
            .iter()
            .find(|n| n["type"] == "quick" && n["id"] != "port")
            .unwrap();
        let entries = new["body"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["runs"][0]["text"], "Взять бинокль.");
        assert_eq!(
            entries[1]["runs"][0]["text"],
            "Проверить рацию. #экипаж\nЗарядить фонарь."
        );
        let mut ids = std::collections::HashSet::new();
        for entry in entries.iter().chain([&port["body"][0]]) {
            assert_eq!(entry["type"], "paragraph");
            let id = entry["id"].as_str().unwrap();
            assert!(!id.is_empty() && ids.insert(id));
            assert!(entry["created"].as_u64().unwrap() > 0);
        }
        let plain = new["plain"].as_str().unwrap();
        assert!(plain.starts_with("Взять бинокль.") && plain.ends_with("Зарядить фонарь."));
        assert_eq!(new["weight"], plain.encode_utf16().count());
        assert_eq!(new["tags"], json!(["экипаж"]));
        assert!(!saved.to_string().contains("Не сохранять"));
        let reopened = launch(dir.path(), &format!("quick-capture-reopen-{theme}"));
        assert_eq!(reopened["spaces"], saved["spaces"]);
    }
}

#[test]
fn quick_editor_history_drafts_and_private_input_in_both_themes() {
    use serde_json::json;
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[
            {"id":"q","type":"quick","title":"Путевой журнал","x":0,"y":0,"bodyVersion":1,"links":[],"body":[
                {"type":"paragraph","id":"a","created":1781473200000_u64,"runs":[{"text":"У маяка","bold":true},{"text":" сверить время прибытия. #маршрут"}]},
                {"type":"paragraph","id":"a","created":1781432400000_u64,"runs":[{"text":"У южного маяка оставить запас воды."}]},
                {"type":"paragraph","runs":[{"text":"Забрать ключи у смотрителя."}]}
            ]},
            {"id":"empty","type":"quick","title":"Личные записи","tags":[],"x":-172,"y":125,"bodyVersion":1,"links":[],"body":[]}
        ]},
        "other":{"name":"Работа","areas":[],"notes":[]}
    }});
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::create_dir_all("output").unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("quick-editor-{theme}"));
        let list = &saved["spaces"]["personal"]["notes"];
        let entries = list[0]["body"].as_array().unwrap();
        assert_eq!(entries.len(), 5);
        assert!(entries[0]["runs"][0]["text"] == "Добавили с карты");
        assert!(entries[1]["runs"][0]["text"] == "Проверить связь у маяка.\nПосле обеда.");
        let ids = entries
            .iter()
            .map(|b| b["id"].as_str().unwrap())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(ids.len(), 5);
        assert!(list[1]["sealed"].is_string());
        assert!(!saved.to_string().contains("Закрытая запись"));
        assert!(!saved.to_string().contains("Убрать черновик"));
        let checkpoint = fs::read_to_string(temp.path().join("quick-drafts-v1.json")).unwrap();
        assert!(checkpoint.contains("videron.quick-draft"));
        assert!(!checkpoint.contains("Черновик после прерывания"));
        assert!(!saved.to_string().contains("Черновик после прерывания"));
        let reopened = launch(temp.path(), &format!("quick-editor-reopen-{theme}"));
        assert_eq!(reopened["spaces"], saved["spaces"]);
    }
}

#[test]
fn settings_windows_navigation_and_theme_restart() {
    use serde_json::json;
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan", "Черновик")]},
        "office":{"name":"Работа","areas":[],"notes":[undo_text_note("plan", "Проект")]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("settings-{theme}"));
        assert_eq!(saved["active"], "personal");
        assert_eq!(saved["spaces"]["office"], library["spaces"]["office"]);
        assert_eq!(
            saved["spaces"]["personal"]["notes"][0]["plain"],
            "План поездки"
        );
        let reopened = launch(temp.path(), &format!("settings-reopen-{theme}"));
        assert_eq!(reopened["spaces"], saved["spaces"]);
    }
}

#[test]
fn voice_settings_are_local_and_monitor_lifetime_is_explicit_in_both_themes() {
    use serde_json::json;
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[{"id":"q","type":"quick","title":"Путевой журнал","x":0,"y":0,"bodyVersion":1,"links":[],"body":[]}]},
        "other":{"name":"Работа","areas":[],"notes":[]}
    }});
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::create_dir_all("output").unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        for suffix in ["", "reopen-"] {
            let saved = launch(temp.path(), &format!("voice-{suffix}{theme}"));
            assert_eq!(saved["spaces"], library["spaces"]);
            let prefs: Value = serde_json::from_slice(
                &fs::read(temp.path().join("voice-preferences.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(prefs, json!({"device":"2","language":"en"}));
        }
    }
}

#[test]
fn speech_capture_and_setup_in_both_themes() {
    use serde_json::json;
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[{"id":"q","type":"quick","title":"Путевой журнал","x":0,"y":0,"bodyVersion":1,"links":[],"body":[]}]},
        "other":{"name":"Работа","areas":[],"notes":[]}
    }});
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::create_dir_all("output").unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(temp.path(), &format!("speech-{theme}"));
        let entries = saved["spaces"]["personal"]["notes"][0]["body"]
            .as_array()
            .unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0]["runs"][0]["text"],
            "План. Утром встретиться у маяка"
        );
        assert_eq!(entries[1]["runs"][0]["text"], "Утром встретиться у маяка");
        let prefs: Value =
            serde_json::from_slice(&fs::read(temp.path().join("voice-preferences.json")).unwrap())
                .unwrap();
        assert_eq!(
            prefs,
            json!({"device":null,"language":"ru","mode":"fast","preview":true})
        );
    }
}

fn data_profile(text: &str) -> tempfile::TempDir {
    use serde_json::json;
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[{"id":"d","type":"data","title":"Список","dataText":text,"dataLanguage":"text","x":0,"y":0,"bodyVersion":1,"links":[],"body":[]}]},
        "other":{"name":"Работа","areas":[],"notes":[]}
    }});
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    fs::create_dir_all("output").unwrap();
    fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
    temp
}

#[test]
fn data_editor_in_both_themes() {
    for theme in ["light", "dark"] {
        let temp = data_profile("item10\r\nitem2\r\nitem2\r\n");
        fs::write(
            temp.path().join("geo.csv"),
            "\u{feff}имя,код\r\nмаяк,4"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let saved = launch(temp.path(), &format!("data-editor-{theme}"));
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2);
        let d = notes.iter().find(|n| n["id"] == "d").unwrap();
        assert_eq!(d["dataLanguage"], "json");
        assert!(d["dataText"].as_str().unwrap().contains("остров"));
        let inserted = notes.iter().find(|n| n["id"] != "d").unwrap();
        assert_eq!(inserted["title"], "geo.csv");
        assert_eq!(inserted["dataLanguage"], "csv");
        assert_eq!(inserted["dataText"], "имя,код\r\nмаяк,4");
        launch(temp.path(), &format!("data-editor-reopen-{theme}"));
    }
}

#[test]
fn data_editor_mixed_endings_after_typing_undo_and_save() {
    for theme in ["light", "dark"] {
        let temp = data_profile("Z\rB\r\nC\nD");
        let saved = launch(temp.path(), &format!("data-editor-mixed-{theme}"));
        let text = saved["spaces"]["personal"]["notes"][0]["dataText"]
            .as_str()
            .unwrap();
        assert_eq!(text.as_bytes(), "Z\rB\r\nC\nDЖя".as_bytes());
    }
}

#[test]
fn data_editor_million_rows() {
    let temp = data_profile(&("id12345678\n".repeat(999_999) + "финал"));
    let saved = launch(temp.path(), "data-editor-million");
    assert!(
        saved["spaces"]["personal"]["notes"][0]["dataText"]
            .as_str()
            .unwrap()
            .ends_with("финал!")
    );
}

#[test]
fn delimited_grid_both_themes() {
    const CSV: &str = "Код,Проект,Город,Примечание,Статус\r\n10,Атлас,Омск,\"Рейс, утро\",Готово\r\n2,Маяк,Пермь,\"этаж 1\r\nэтаж 2\",В пути\r\n3,Атлас,Омск,Без груза,В пути\r\n4,Маяк,Омск,Доставка,Готово\r\n5,Атлас,Пермь,\"Код \"\"Север\"\"\",Отложено\r\n6,Карта,Уфа,Вечер,В пути\r\n7,Маяк,Пермь,Звонок,Готово\r\n";
    for theme in ["light", "dark"] {
        let temp = data_profile(CSV);
        let saved = launch(temp.path(), &format!("data-editor-grid-{theme}"));
        let note = &saved["spaces"]["personal"]["notes"][0];
        assert_eq!(note["dataText"], CSV);
        assert_eq!(note["dataLanguage"], "csv");
        assert_eq!(note["dataHasHeader"], false);
        launch(temp.path(), &format!("data-editor-grid-reopen-{theme}"));
    }
}
#[test]
fn delimited_grid_million_rows() {
    use std::fmt::Write;
    for (theme, sep, lang) in [
        ("dark", ',', "csv"),
        ("light", '\t', "tsv"),
        ("light", ',', "csv"),
        ("dark", '\t', "tsv"),
    ] {
        let mut text = format!("ID{sep}Склад{sep}Зона\n");
        for i in (1..=1_000_000).rev() {
            writeln!(text, "{i:012}{sep}{}{sep}{}", i % 10, i % 11).unwrap();
        }
        let temp = data_profile(&text);
        let saved = launch(
            temp.path(),
            &format!("data-editor-grid-million-{lang}-{theme}"),
        );
        let note = &saved["spaces"]["personal"]["notes"][0];
        assert_eq!(note["dataLanguage"], if sep == ',' { "csv" } else { "tsv" });
        assert!(
            note["dataText"].as_str() == Some(text.as_str()),
            "the complete original file must be restored"
        );
    }
}

#[test]
fn python_terminal_in_both_themes() {
    for theme in ["light", "dark"] {
        let temp = data_profile("");
        let saved = launch(temp.path(), &format!("data-editor-python-{theme}"));
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2);
        let script = notes
            .iter()
            .find(|n| n["dataLanguage"] == "python")
            .unwrap();
        assert!(
            script["dataText"]
                .as_str()
                .unwrap()
                .contains("from statistics import mean")
        );
        assert!(!saved.to_string().contains("Север"));
        let reopened = launch(temp.path(), &format!("data-editor-python-reopen-{theme}"));
        assert_eq!(reopened["spaces"], saved["spaces"]);
        #[cfg(windows)]
        launch(
            data_profile("").path(),
            &format!("data-editor-python-missing-{theme}"),
        );
    }
}

#[test]
fn password_forms_credentials_and_restart_in_both_themes() {
    use videron_map::storage::Store;
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let path = root.path().join("library.json");
        let data = serde_json::json!({"version":3,"active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[],"notes":[
                {"id":"account","title":"Доступы","body":[{"type":"paragraph","text":"Сервисы проекта"}],"tags":[],"links":[],"x":90,"y":0},
                {"id":"plain","title":"План","body":[{"type":"paragraph","text":"Список дел"}],"tags":[],"links":[],"x":-90,"y":0}
            ]}
        }});
        fs::write(&path, data.to_string()).unwrap();
        launch(root.path(), &format!("password-set-{theme}"));
        assert!(Store::open(&path, Some("library-fixture-only")).is_err());
        assert!(
            Store::open(&path, Some("library-change-only"))
                .unwrap()
                .store
                .encrypted()
        );
        let before = launch(root.path(), &format!("password-open-{theme}"));
        assert!(!before.to_string().contains("private-account-fixture"));
        assert_eq!(launch(root.path(), "password-plain"), before);
    }
}

#[test]
#[ignore = "uses the system credential store with a disposable profile"]
fn password_device_remembered_keys_revoked_on_rotation() {
    use videron_map::{
        device::{Device, Target},
        storage::Store,
    };
    let root = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let path = root.path().join("library.json");
    fs::write(&path, include_bytes!("../fixtures/protected/library.json")).unwrap();
    let store = Store::open(&path, Some("workspace-fixture-only"))
        .unwrap()
        .store;
    let device = Device::in_profile(root.path());
    struct Cleanup(Device, Target, Target);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self.0.forget(&self.1);
            let _ = self.0.forget(&self.2);
        }
    }
    let cleanup = Cleanup(
        device.clone(),
        store.current_file_target().unwrap(),
        store.note_target("log").unwrap(),
    );
    store.remember_file(&device).unwrap();
    store
        .remember_note(
            &store.unlock("log", "document-fixture-only").unwrap(),
            &device,
        )
        .unwrap();
    launch(root.path(), "password-device");
    assert!(!device.enabled(&cleanup.1).unwrap() && !device.enabled(&cleanup.2).unwrap());
    assert!(Store::open_auto(&path, &device).is_err());
    let fresh = Store::open(&path, Some("library-change-only"))
        .unwrap()
        .store;
    assert!(fresh.unlock_saved("log", &device).is_err());
    assert!(fresh.unlock("log", "note-change-only").is_ok());
}

#[test]
fn server_login_projects_and_disconnect_in_both_themes() {
    if std::env::var_os("VIDERON_SERVER_URL").is_none()
        || std::env::var_os("VIDERON_SERVER_PASSWORD").is_none()
    {
        eprintln!("Skipping loopback server checks. Run with tools/server-test.ps1.");
        return;
    }
    fs::create_dir_all("output").unwrap();
    for theme in ["dark", "light"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let library = launch(root.path(), &format!("server-{theme}"));
        if cfg!(windows) && theme == "dark" {
            let origin = std::env::var("VIDERON_SERVER_URL").unwrap();
            let cleanup = std::panic::catch_unwind(|| {
                assert!(videron_map::sync_server::remembered(root.path(), &origin).unwrap());
                launch(root.path(), "server-restored");
                assert!(!videron_map::sync_server::remembered(root.path(), &origin).unwrap());
                launch(root.path(), "server-disabled");
            });
            videron_map::sync_server::forget(root.path(), &origin).unwrap();
            if let Err(e) = cleanup {
                std::panic::resume_unwind(e)
            }
        }
        assert_eq!(library["active"], "personal");
        let password = std::env::var("VIDERON_SERVER_PASSWORD").unwrap();
        assert!(!library.to_string().contains(password.as_str()));
    }
}

#[test]
fn server_project_roundtrip_both_themes() {
    use videron_map::{profile::Profile, storage::Store};
    if std::env::var_os("VIDERON_SERVER_URL").is_none()
        || std::env::var_os("VIDERON_SERVER_PASSWORD").is_none()
    {
        eprintln!("Run against a fresh loopback server with tools/server-test.ps1.");
        return;
    }
    fs::create_dir_all("output").unwrap();
    let profile = || {
        tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap()
    };
    let a = profile();
    let b = profile();
    let personal = launch(a.path(), "server-project-publish");
    let notes = personal["spaces"]["personal"]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 1);
    let id = notes[0]["id"].as_str().unwrap();
    let note_on_disk = |dir: &Path, expected: &str| {
        let profile = Profile::load_in(dir).unwrap();
        assert_eq!(profile.external().len(), 1);
        assert_eq!(profile.active(), profile.external()[0]);
        let path = profile.active().canonicalize().unwrap();
        assert!(path.starts_with(dir.canonicalize().unwrap()));
        let store = Store::open(&path, None).unwrap().store;
        assert!(store.shared_folder());
        assert_eq!(store.current_space().notes, 1);
        assert_eq!(store.editor_note(id).unwrap()["plain"], expected);
        path
    };
    let original = "Собрать команду";
    let updated = "Собрать команду в пятницу";
    let a_file = note_on_disk(a.path(), original);
    let reopened = launch(a.path(), "server-project-manual");
    assert_eq!(
        reopened["spaces"]["personal"]["notes"],
        personal["spaces"]["personal"]["notes"]
    );
    assert_eq!(note_on_disk(a.path(), original), a_file);
    let peer = launch(b.path(), "server-project-open");
    assert_eq!(
        peer["spaces"]["personal"]["notes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let b_file = note_on_disk(b.path(), updated);
    assert_ne!(a_file, b_file);
    // Client A was offline during the change. Verify local bytes before
    // reopening so reading a shared file cannot masquerade as delivery.
    assert_eq!(note_on_disk(a.path(), original), a_file);
    let after = launch(a.path(), "server-project-return");
    assert_eq!(
        after["spaces"]["personal"]["notes"],
        personal["spaces"]["personal"]["notes"]
    );
    assert_eq!(note_on_disk(a.path(), updated), a_file);
}

fn shared_projection_fixture(stage: &str) -> tempfile::TempDir {
    use serde_json::json;
    use videron_map::{save_layout::Layout, storage::Store};
    fs::create_dir_all("output").unwrap();
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let folder = profile.path().join("Студия");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("Videron.space");
    let note = |id: &str, title: &str, body: &str, x: i32| {
        json!({
            "id":id, "title":title, "bodyVersion":1, "x":x, "y":0,
            "body":[{"type":"paragraph","runs":[{"text":body}]}],
            "plain":body, "tags":[], "links":[]
        })
    };
    let data = json!({"format":"videron.space","version":1,"space":{
        "name":"Прогулка","areas":[],"_videronSync":{"lineage":"a".repeat(64)},
        "notes":[
            note("start","Маяк","У пристани",-180),
            note("middle","Маяк на мысе","По тропе вдоль берега",-60),
            note("end","Путевые заметки","Маяк у моря",60),
            note("other","Альбом","Фотографии",180)
        ],
        "routes":[
            {"id":"short","name":"Короткий путь","stops":[{"noteId":"other"}]},
            {"id":"walk","name":"Вдоль моря","stops":[
                {"noteId":"start"},{"noteId":"middle"},{"noteId":"gone"},{"noteId":"end"}
            ]}
        ]
    }});
    fs::write(&path, data.to_string()).unwrap();
    let mut f = Store::open(&path, None).unwrap();
    f.store.save(&Layout::capture(&f.file.maps)).unwrap();
    launch(profile.path(), stage);
    profile
}

#[test]
fn shared_search_refresh_and_conflict_in_both_themes() {
    for theme in ["light", "dark"] {
        let profile = shared_projection_fixture(&format!("shared-search-{theme}"));
        let path = profile.path().join("Студия/Videron.space");
        let store = videron_map::storage::Store::open(&path, None)
            .unwrap()
            .store;
        assert!(store.public_note("start").is_none());
        assert_eq!(store.public_title("end"), Some("Мой дневник"));
        assert_eq!(store.editor_note("end").unwrap()["plain"], "Маяк у моря");
        assert_eq!(store.public_title("other"), Some("Фотографии"));
    }
}

#[test]
fn shared_routes_refresh_during_playback_in_both_themes() {
    for theme in ["light", "dark"] {
        let profile = shared_projection_fixture(&format!("shared-routes-{theme}"));
        let path = profile.path().join("Студия/Videron.space");
        let store = videron_map::storage::Store::open(&path, None)
            .unwrap()
            .store;
        assert_eq!(store.current_space().notes, 1);
        let routes = store.routes();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].id, "walk");
        assert_eq!(routes[0].name, "Вдоль моря");
        assert_eq!(routes[0].stops.len(), 4);
    }
}

#[test]
fn shared_folder_auto_merge_conflict_and_undo_both_themes() {
    use videron_map::{save_layout::Layout, storage::Store};
    fs::create_dir_all("output").unwrap();
    for theme in ["dark", "light"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let folder = root.path().join("Студия");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("Videron.space");
        let text = serde_json::json!({"format":"videron.space","version":1,"space":{
            "name":"Команда","areas":[],"_videronSync":{"lineage":"a".repeat(64)},"notes":[
                {"id":"temp","title":"Черновик","body":[],"plain":"","tags":[],"links":[],"x":0,"y":0},
                {"id":"p","title":"План","body":[{"type":"paragraph","runs":[{"text":"Разработка"}]}],"plain":"Разработка","tags":[],"links":[],"x":90,"y":0},
                {"id":"q","title":"Встреча","body":[{"type":"paragraph","runs":[{"text":"В понедельник"}]}],"plain":"В понедельник","tags":[],"links":[],"x":-90,"y":0}
            ]
        }});
        fs::write(&path, text.to_string()).unwrap();
        let mut f = Store::open(&path, None).unwrap();
        f.store.save(&Layout::capture(&f.file.maps)).unwrap();
        launch(root.path(), &format!("shared-{theme}"));
        let reopened = Store::open(&path, None).unwrap();
        assert_eq!(
            reopened.store.editor_note("q").unwrap()["title"],
            "Встреча в пятницу"
        );
        assert_eq!(
            reopened.store.editor_note("p").unwrap()["title"],
            if theme == "dark" {
                "План на март"
            } else {
                "План на апрель"
            }
        );
    }
}

#[test]
fn server_management_both_themes() {
    use videron_map::storage::Store;
    let Some(control) = std::env::var_os("VIDERON_SERVER_CONTROL") else {
        eprintln!("Run against a fresh loopback server with tools/server-test.ps1.");
        return;
    };
    let folder = Path::new(&control).parent().unwrap().parent().unwrap();
    assert_eq!(
        folder.canonicalize().unwrap(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(".local/server-test")
            .canonicalize()
            .unwrap()
    );
    fs::create_dir_all("output").unwrap();
    let profile = || {
        tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap()
    };
    let (a, b) = (profile(), profile());
    let local_note = |profile: &Path| {
        let path = profile.join("Рабочие файлы").join("Videron.space");
        let copy = Store::open(&path, None).unwrap();
        assert_eq!(copy.store.current_space().notes, 1);
        let id = &copy.file.maps[0].scene.nodes[0].id;
        assert_eq!(
            copy.store.editor_note(id).unwrap()["plain"],
            "Собрать команду"
        );
        id.clone()
    };
    let local = launch(a.path(), "server-management-dark");
    let id = local_note(a.path());
    assert_eq!(local["spaces"]["personal"]["notes"][0]["id"], id);
    let peer = launch(b.path(), "server-management-light");
    assert!(
        peer["spaces"]["personal"]["notes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(local_note(b.path()), id);
    // Client A reopens after deletion on B. Both the local library and its
    // detached working copy must still be readable after the catalog refresh.
    let after = launch(a.path(), "server-management-return");
    assert_eq!(
        local["spaces"]["personal"]["notes"],
        after["spaces"]["personal"]["notes"]
    );
    assert_eq!(local_note(a.path()), id);
}

#[test]
#[ignore = "requires a dedicated tools/server-test.ps1 fixture"]
fn server_live_windows() {
    let control = std::path::PathBuf::from(std::env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    let profile = || {
        tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap()
    };
    let a = profile();
    let b = profile();
    std::thread::scope(|s| {
        let process = s.spawn(|| run_window(a.path(), "server-live-a"));
        let start = Instant::now();
        while !control.with_extension("live-a").exists() {
            assert!(!process.is_finished() && start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(25));
        }
        run_window(b.path(), "server-live-b");
        process.join().unwrap();
    });
    println!(
        "{}",
        fs::read_to_string(control.with_extension("delivery")).unwrap()
    );
    let fallback = std::env::var("VIDERON_SERVER_NO_EVENTS").as_deref() == Ok("1");
    for dir in [a.path(), b.path()] {
        let p = videron_map::profile::Profile::load_in(dir).unwrap();
        assert_eq!(p.external().len(), if fallback { 1 } else { 2 });
        let mut contents = vec![];
        for path in p.external() {
            let f = videron_map::storage::Store::open(path, None).unwrap();
            assert_eq!(f.store.current_space().notes, 1);
            let id = &f.file.maps[0].scene.nodes[0].id;
            contents.push(
                f.store.editor_note(id).unwrap()["plain"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
        }
        contents.sort();
        if fallback {
            assert_eq!(contents, ["live-1"]);
        } else {
            assert_eq!(contents, ["main-3", "studio-1"]);
        }
    }
}

#[test]
#[ignore = "requires a dedicated tools/server-test.ps1 fixture and the OS credential store"]
fn server_device_windows() {
    let control = std::path::PathBuf::from(std::env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    assert_eq!(
        control
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap(),
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".local/server-test")
            .canonicalize()
            .unwrap()
    );
    let profile = || {
        tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap()
    };
    let a = profile();
    let b = profile();
    std::thread::scope(|s| {
        let process = s.spawn(|| run_window(a.path(), "server-device-a"));
        let start = Instant::now();
        while !control.with_extension("device-a").exists() {
            assert!(!process.is_finished() && start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(25));
        }
        run_window(b.path(), "server-device-b");
        fs::write(control.with_extension("device-closed"), b"ok").unwrap();
        process.join().unwrap();
    });
    run_window(b.path(), "server-device-return");
}

#[test]
#[ignore = "requires a dedicated tools/server-test.ps1 fixture with -ManagedBackups"]
fn server_protection_windows() {
    let control = std::path::PathBuf::from(std::env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    assert_eq!(
        control
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap(),
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".local/server-test")
            .canonicalize()
            .unwrap()
    );
    let profile = || {
        tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap()
    };
    let a = profile();
    let b = profile();
    std::thread::scope(|s| {
        let process = s.spawn(|| run_window(a.path(), "server-shield-a"));
        let start = Instant::now();
        while !control.with_extension("shield-a").exists() {
            assert!(!process.is_finished() && start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(25));
        }
        run_window(b.path(), "server-shield-b");
        process.join().unwrap();
    });
    let local = profile();
    run_window(local.path(), "server-inline-protection");
}

#[test]
#[ignore = "requires a dedicated tools/server-test.ps1 fixture with -ManagedBackups"]
fn server_audit_windows() {
    let control = std::env::var_os("VIDERON_SERVER_CONTROL").expect("disposable fixture");
    assert!(Path::new(&control).is_file());
    assert_eq!(std::env::var("VIDERON_SERVER_MANAGED_BACKUPS").as_deref(), Ok("1"));
    fs::create_dir_all("output").unwrap();
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    run_window(profile.path(), "server-audit-a");
}

#[test]
#[ignore = "requires a dedicated tools/server-test.ps1 fixture with -ManagedBackups"]
fn server_backup_windows() {
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    run_window(profile.path(), "server-backups-a");
}

#[test]
fn import_windows() {
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    run_window(profile.path(), "import-windows");
}

#[test]
fn export_windows() {
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    run_window(profile.path(), "export-windows");
}

#[test]
fn ai_windows() {
    use serde_json::json;
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let note = json!({
        "id":"plan","title":"План поездки","type":"text","bodyVersion":1,
        "plain":"День у моря", "links":[],"tags":[],
        "body":[
            {"type":"heading","runs":[{"text":"День у моря"}]},
            {"type":"paragraph","runs":[{"text":"Поезд в 10:00. "},{"text":"Два билета","bold":true}]},
            {"type":"drawing","board":{"version":2,"elements":[
                {"type":"table","name":"Билеты","id":"tickets","x":10,"y":12,"w":300,"h":160,"rows":3,"cols":2,
                "cells":{"A1":"Пассажиры","B1":"Цена","A2":"2","B2":"750","A3":"Итого","B3":"=A2*B2"}},
                {"type":"rect","id":"start","label":"Вокзал","x":365,"y":62,"w":128,"h":56,"color":"#3d90ce"},
                {"type":"arrow","id":"arrow","x":500,"y":90,"w":85,"h":1,"points":[[0,0],[1,0]]},
                {"type":"ellipse","id":"end","label":"Море","x":595,"y":54,"w":115,"h":72,"color":"#258f78"}
            ]}}
        ]
    });
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let locked = &fixture["space"]["notes"][0];
    let path = profile.path().join("library.json");
    let mut notes = vec![note, locked.clone()];
    if cfg!(target_os = "linux") && std::env::var("VD_TEST_XCLIP").as_deref() == Ok("isolated") {
        use videron_map::{save_layout::Layout, storage::Store};
        // Credentials are editable only under a note password. Exercise the
        // editor on an actual sealed document, never publish it to X11.
        let credentials = json!({
            "type":"credentials","entries":[{"resource":"secret-resource",
                "login":"secret-login","password":"secret-password"}]
        });
        let scratch = tempfile::tempdir().unwrap();
        let seed = scratch.path().join("library.json");
        let source = json!({"version":3,"active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[],"notes":notes}
        }});
        fs::write(&seed, source.to_string()).unwrap();
        let mut opened = Store::open(&seed, None).unwrap();
        let mut private = opened.store.unlock("log", "document-fixture-only").unwrap();
        let mut body = notes[0]["body"].as_array().unwrap().clone();
        body.push(credentials);
        let title = private.title().to_owned();
        opened
            .store
            .edit_private_note(&mut private, &title, &body)
            .unwrap();
        opened
            .store
            .save(&Layout::capture(&opened.file.maps))
            .unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&seed).unwrap()).unwrap();
        assert!(!saved.to_string().contains("secret-"));
        notes[1] = saved["spaces"]["personal"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == "log")
            .unwrap()
            .clone();

        // Keep the historical unprotected block as a separate read-only
        // source. Its stripped projection must reach both real X11 targets.
        let mut legacy = notes[0].clone();
        legacy["id"] = json!("legacy-plan");
        legacy["x"] = json!(220);
        legacy["body"] = Value::Array(body);
        notes.push(legacy);
    }
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":notes}
    }});
    fs::write(path, library.to_string()).unwrap();
    let after = run_window(profile.path(), "ai-windows");
    assert_eq!(after["spaces"], library["spaces"]);
}

#[test]
fn extension_windows() {
    check_extension_container("extension-windows", cfg!(windows));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
#[ignore = "requires a desktop session and sandboxed WebKit"]
fn extension_webkit_access_undo_and_session_lock() {
    check_extension_container("extension-webkit", true);
}

fn check_extension_container(stage: &str, with_engine: bool) {
    use serde_json::json;
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let locked = &fixture["space"]["notes"][0];
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[
            {"id":"plan","title":"План поездки","type":"text","tags":["поездка","лето"],"links":[],"bodyVersion":1,"plain":"Маршрут","body":[{"type":"paragraph","runs":[{"text":"Маршрут"}]}]},
            {"id":"list","title":"Список вещей","type":"text","tags":["поездка"],"plain":"Билеты","links":[]},
            locked
        ]}
    }});
    let view = json!({"apiVersion":1,"id":"local.journal","name":"Дневник поездки",
        "description":"Добавляет итог поездки и создаёт заметку с маршрутом.",
        "permissions":["notes.read","notes.append","notes.create"],
        "commands":[{"scope":"note","noteTypes":["text"],"id":"log","title":"Добавить итог"},
                    {"scope":"workspace","id":"draft","title":"Создать черновик"}],
        "html":r#"<script>
let data;
videron.start({
  onData(d){data=d},
  async onCommand(c){
    try{
      if(!data || data.apiVersion!==1 || data.notes.some(n=>n.id!=='plan' && n.id!=='list' && n.title!=='Черновик')) throw Error();
      if(c.id==='draft'){
        let refused=false;
        try{await videron.notes.read()}catch(e){refused=true}
        if(!refused) throw Error();
        const n=await videron.notes.create('Черновик','Путь');
        if(!n.id) throw Error();
        videron.openNote(n.id);
      }else{
        const n=await videron.notes.read();
        if(n.id!=='plan'||n.text!=='Маршрут'||c.noteId!==n.id)throw Error();
        const a=await videron.notes.append('Итог #финиш');
        if(a.id!==n.id)throw Error();
        videron.openNote(n.id);
      }
    }catch(e){parent.postMessage({type:'videron:error'},'*')}
  }
});</script>"#
    });
    fs::write(profile.path().join("library.json"), library.to_string()).unwrap();
    fs::write(profile.path().join("view.json"), view.to_string()).unwrap();
    let after = run_window(profile.path(), stage);
    assert_eq!(after["plugins"], json!([]));
    let notes = after["spaces"]["personal"]["notes"].as_array().unwrap();
    assert!(notes.iter().any(|n| n == locked));
    if with_engine {
        assert!(
            notes
                .iter()
                .any(|n| n["title"] == "Черновик" && n["plain"] == "Путь")
        );
    }
}

#[test]
fn language_windows() {
    use serde_json::json;
    use videron_map::{
        extensions::{LanguageEdit, LanguagePack},
        profile::Profile,
        save_layout::Layout,
        storage::Store,
    };
    let temp = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let dir = temp.path();
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Карта","areas":[],"notes":[{"id":"plan","title":"Карта","type":"text","tags":[],"links":[],"plain":"Private marker"}]}
    }});
    let file = dir.join("library.json");
    fs::write(&file, library.to_string()).unwrap();
    for (name, locale, map) in [
        ("translated", "fr", "Carte"),
        ("update", "fr", "Ma carte"),
        ("other", "de", "Karte"),
    ] {
        let pack = json!({"apiVersion":1,"id":"local.fr","name":"Français","type":"language","locale":locale,
            "messages":{"Map":map,"Languages":"Langues","Settings":"Paramètres","Extensions":"Extensions","Current language":"Langue actuelle"}});
        fs::write(dir.join(format!("{name}.json")), pack.to_string()).unwrap();
    }
    let after = run_window(dir, "language-windows");
    assert_eq!(after["spaces"], library["spaces"]);
    run_window(dir, "language-return");
    let profile = Profile::load_in(dir).unwrap();
    let pack = LanguagePack::from_path(&dir.join("translated.json")).unwrap();
    run_window(dir, "language-removal");
    assert_eq!(profile.preferred_language(), "en");
    run_window(dir, "language-english");
    fs::write(&file, include_bytes!("../fixtures/protected/library.json")).unwrap();
    let mut opened = Store::open(&file, Some("workspace-fixture-only")).unwrap();
    let layout = Layout::capture(&opened.file.maps);
    opened
        .store
        .edit_languages(LanguageEdit::Install(pack), &layout)
        .unwrap();
    profile.set_preferred_language("fr").unwrap();
    let sealed = run_window(dir, "language-vault");
    assert!(!sealed.to_string().contains("Carte"));
    assert_eq!(profile.preferred_language(), "fr");
}

#[test]
fn mcp_windows() {
    use serde_json::json;
    fs::create_dir_all("output").unwrap();
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let mut notes = vec![
        json!({"id":"plan","title":"План поездки","type":"text","tags":[],"links":["other"],"plain":"Маршрут по островам","bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":format!("Маршрут по островам {} остров 🌊","a".repeat(30000))}]}]}),
        json!({"id":"other","title":"Другой документ","type":"text","tags":[],"links":["plan"],"plain":"PRIVATE_SENTINEL"}),
    ];
    for i in 1..=7 {
        notes.push(json!({"id":format!("task{i}"),"title":format!("Пункт {i}"),"plain":"Описание","links":["plan"],"agentTask":{"rootId":"plan","key":format!("step{i}"),"status":"pending","weight":1,"result":""}}));
    }
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":notes},
        "office":{"name":"Работа","areas":[],"notes":[{"id":"plan","title":"Private","type":"text","tags":[],"links":[],"plain":"PRIVATE_SENTINEL"}]}
    }});
    fs::write(profile.path().join("library.json"), library.to_string()).unwrap();
    let after = run_window(profile.path(), "mcp-windows");
    assert_eq!(
        after["spaces"]["personal"]["notes"][0]["body"],
        library["spaces"]["personal"]["notes"][0]["body"]
    );
    let notes = after["spaces"]["personal"]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 11);
    for note in &notes[9..] {
        assert_eq!(note["agentTask"]["status"], "done");
        assert_eq!(note["agentTask"]["rootId"], "plan");
    }
    assert_eq!(notes[2]["agentTask"]["status"], "pending");
    assert_eq!(after["spaces"]["office"], library["spaces"]["office"]);
    run_window(profile.path(), "mcp-exit");
    assert!(
        !profile.path().join("mcp/active.json").exists(),
        "grant must be withdrawn on exit"
    );
    run_window(profile.path(), "mcp-return");
    assert!(!profile.path().join("mcp/active.json").exists());
}

#[test]
fn mcp_windows_sealed_library() {
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let file = profile.path().join("library.json");
    fs::write(&file, include_bytes!("../fixtures/protected/library.json")).unwrap();
    videron_map::storage::Store::open(&file, Some("workspace-fixture-only"))
        .unwrap()
        .store
        .create_note("Shared vault idea", "vault-read-sentinel", None, 0., 0.)
        .unwrap();
    let after = run_window(profile.path(), "mcp-vault");
    assert!(!after.to_string().contains("vault-read-sentinel"));
    assert!(!after.to_string().contains("Выбрать отель"));
    let opened = videron_map::storage::Store::open(&file, Some("workspace-fixture-only")).unwrap();
    let root = opened
        .file
        .maps
        .iter()
        .flat_map(|m| &m.scene.nodes)
        .find(|n| n.title == "Shared vault idea")
        .unwrap();
    let tasks = opened.store.mcp_tasks(&root.id).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["status"], "done");
    assert!(!profile.path().join("mcp/active.json").exists());
}

#[test]
fn acp_windows_themes_and_lock() {
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let profile = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let file = profile.path().join("library.json");
        fs::write(&file, include_bytes!("../fixtures/protected/library.json")).unwrap();
        let unlocked =
            || videron_map::storage::Store::open(&file, Some("workspace-fixture-only")).unwrap();
        unlocked()
            .store
            .create_note("План поездки", "Составить маршрут", None, 650., 300.)
            .unwrap();
        let disk = run_window(profile.path(), &format!("acp-vault-{theme}")).to_string();
        for marker in [
            "Проверить маршрут",
            "На пересадку остаётся",
            "Выбран отель",
            "fixture-session",
        ] {
            assert!(!disk.contains(marker));
        }
        let saved = unlocked();
        let root = saved
            .file
            .maps
            .iter()
            .flat_map(|m| &m.scene.nodes)
            .find(|n| n.title == "План поездки")
            .unwrap();
        let tasks = saved.store.mcp_tasks(&root.id).unwrap();
        assert_eq!(tasks.len(), 2);
        let route = tasks.iter().find(|t| t["key"] == "route").unwrap();
        let hotel = tasks.iter().find(|t| t["key"] == "hotel").unwrap();
        assert_eq!(route["status"], "done");
        assert_eq!(route["result"], "На пересадку остаётся 45 минут.");
        assert_eq!(hotel["status"], "working");
        assert_eq!(hotel["weight"], 3);
        assert_eq!(hotel["result"], "Выбран отель в пяти минутах от вокзала.");
        assert!(!profile.path().join("mcp/active.json").exists());
    }
}

#[test]
fn english_ui_in_both_themes_preserves_user_strings_on_restart() {
    use serde_json::json;
    let mut plan = undo_text_note("plan", "Настройки {title} · Карта");
    plan["title"] = "Карта".into();
    let mut literal = undo_text_note("literal", "Settings");
    literal["title"] = "Без названия".into();
    let mut empty = undo_text_note("empty", "");
    empty["title"] = "".into();
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Atlas","areas":[],"notes":[plan,literal,empty,
            {"id":"board","title":"Flow","type":"canvas","board":{"version":2,
                "elements":[{"id":"frame","type":"rect","x":100,"y":50,"w":300,"h":200,"label":"Flow"}]}},
            {"id":"quick","title":"Field notes","type":"quick","bodyVersion":1,
                "body":[{"type":"paragraph","runs":[{"text":"Visit the lighthouse"}]}]},
            {"id":"d","title":"Logbook","type":"data","dataLanguage":"csv","dataText":"Name,City\nКарта,Лондон\nTitle,Boston"}
        ]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["dark", "light"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), library.to_string()).unwrap();
        for kind in ["en", "en-return"] {
            let saved = launch(temp.path(), &format!("settings-{kind}-{theme}"));
            let notes = &saved["spaces"]["personal"]["notes"];
            for i in 0..6 {
                let original = &library["spaces"]["personal"]["notes"][i];
                assert_eq!(notes[i]["title"], original["title"]);
                assert_eq!(notes[i]["body"], original["body"]);
                assert_eq!(notes[i]["dataText"], original["dataText"]);
            }
        }
    }
}

#[test]
fn display_windows_live_theme_scale_and_reduced_motion_in_both_themes() {
    let library = serde_json::json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan","Черновик")]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        fs::write(root.join("library.json"), library.to_string()).unwrap();
        let saved = launch(root, &format!("display-{theme}"));
        assert_eq!(
            saved["spaces"]["personal"]["notes"][0]["plain"],
            "План поездки"
        );
        let before = fs::read(root.join("interface-display.json")).unwrap();
        let restored = launch(root, &format!("display-reopen-{theme}"));
        assert_eq!(restored["spaces"], saved["spaces"]);
        assert_ne!(
            before,
            fs::read(root.join("interface-display.json")).unwrap()
        );
    }
}

#[cfg(windows)]
#[test]
fn placement_windows_restores_native_bounds_after_restart_in_both_themes() {
    let library = serde_json::json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan","Черновик")]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        fs::write(root.join("library.json"), library.to_string()).unwrap();
        fs::write(root.join("interface-theme.json"), format!(r#""{theme}""#)).unwrap();
        fs::write(
            root.join("interface-display.json"),
            r#"{"percent":120,"reduceMotion":false}"#,
        )
        .unwrap();
        let first = launch(root, &format!("placement-{theme}"));
        let read = || {
            serde_json::from_slice::<Value>(&fs::read(root.join("window.json")).unwrap()).unwrap()
        };
        let saved = read();
        assert!(saved["display"].is_string());
        assert_eq!(saved["maximized"], false);
        fs::write(
            root.join("interface-display.json"),
            r#"{"percent":100,"reduceMotion":true}"#,
        )
        .unwrap();
        let next = launch(root, &format!("placement-reopen-{theme}"));
        assert_eq!(first["spaces"], next["spaces"]);
        assert_eq!(read(), saved);
    }
}

#[test]
fn focus_mode_preserves_editor_context_in_both_themes() {
    use serde_json::json;
    let mut body: Vec<_> = (0..1200).map(|i|json!({
        "type":"paragraph","runs":[{"text":format!("Заметка {i} · 🐾 Позиция чтения в документе")}]
    })).collect();
    body[850] = json!({"type":"heading","runs":[{"text":"На краю леса"}]});
    body[851] = json!({"type":"paragraph","runs":[{"text":"Вышли на рассвете. Над рекой стелился туман."}]});
    let journal: Value =
        serde_json::from_str(include_str!("../fixtures/journal/Videron.space")).unwrap();
    let library = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[
            {"id":"long","title":"Путевой дневник","bodyVersion":1,"plain":videron_map::storage::editor_plain(&body),"body":body},
            {"id":"code","title":"Пример","bodyVersion":1,"body":[{"type":"code","text":"print(42)","language":"python"}]},
            {"id":"board","title":"Эскизы","type":"canvas","board":{"version":2,"elements":[{"id":"frame","type":"rect","x":100,"y":50,"w":300,"h":200}]}},
            {"id":"csv","title":"Ветер","type":"data","dataText":"Час,Ветер\n07:00,4 м/с\n08:00,5 м/с","dataLanguage":"csv","dataHasHeader":true},
            {"id":"quick","title":"Идеи","type":"quick","bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Купить билеты"}]}]},
            {"id":"coast","title":"Побережье","bodyVersion":1,"body":journal["space"]["notes"][0]["body"]},
            undo_text_note("plain","День первый")
        ]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        fs::write(root.join("library.json"), library.to_string()).unwrap();
        fs::write(root.join("interface-theme.json"), format!(r#""{theme}""#)).unwrap();
        let saved = launch(root, &format!("focus-mode-{theme}"));
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        for n in &library["spaces"]["personal"]["notes"].as_array().unwrap()[..6] {
            let item = notes.iter().find(|item| item["id"] == n["id"]).unwrap();
            assert!(item == n, "unexpected edits to {}", n["id"]);
        }
        assert_eq!(
            notes.iter().find(|n| n["id"] == "plain").unwrap()["plain"],
            "День первый. Готово"
        );
    }
}

#[cfg(windows)]
#[test]
fn windows_uia_tree_on_hidden_window_in_both_themes() {
    let source: Value =
        serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
    let mut locked = source["space"]["notes"][0].clone();
    assert!(locked["sealed"].is_string());
    locked["links"] = serde_json::json!([]);
    let draft = serde_json::json!({
        "id":"uia-blocks", "title":"Test", "x":240, "y":20, "bodyVersion":1,
        "body":[
            {"type":"paragraph","runs":[{"text":"First"}]},
            {"type":"paragraph","runs":[{"text":"Second"}]},
            {"type":"paragraph","runs":[{"text":"Third"}]}
        ]
    });
    let library = serde_json::json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[locked, draft]}
    }});
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        fs::write(root.join("library.json"), library.to_string()).unwrap();
        fs::write(root.join("interface-theme.json"), format!(r#""{theme}""#)).unwrap();
        let saved = launch(root, &format!("keyboard-uia-{theme}"));
        let notes = &saved["spaces"]["personal"]["notes"];
        assert_eq!(notes.as_array().unwrap().len(), 2);
        assert_eq!(notes[0], locked);
        // Moving the paragraph back may update the public note's timestamp.
        assert_eq!(notes[1]["id"], draft["id"]);
        assert_eq!(notes[1]["body"], draft["body"]);
    }
}

#[test]
fn keyboard_windows_shortcuts_focus_and_help_in_both_themes() {
    let library = serde_json::json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan","Черновик"),undo_text_note("read","Список"),undo_text_note("trip","Маршрут")]}
    }});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        fs::write(root.join("library.json"), library.to_string()).unwrap();
        fs::write(root.join("interface-theme.json"), format!(r#""{theme}""#)).unwrap();
        let saved = launch(root, &format!("keyboard-{theme}"));
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 5);
        assert!(notes.iter().any(|n| n["type"] == "canvas"));
        assert!(
            notes
                .iter()
                .any(|n| n["id"] == "plan" && n["plain"] == "План поездки?")
        );
    }
}

#[cfg(windows)]
#[test]
fn power_windows_lock_sleep_wake_focus_and_external_changes_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        let path = root.join("library.json");
        let library = serde_json::json!({"version":3,"active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan","План"),undo_text_note("read","Список")]},
            "other":{"name":"Студия","areas":[],"notes":[undo_text_note("plan","Другой проект")]}
        }});
        fs::write(&path, library.to_string()).unwrap();
        fs::write(root.join("interface-theme.json"), format!(r#""{theme}""#)).unwrap();
        let saved = launch(root, &format!("power-{theme}"));
        assert_eq!(saved["spaces"]["other"], library["spaces"]["other"]);
        assert_eq!(
            saved["spaces"]["personal"]["notes"][0]["plain"],
            "План поездки"
        );
    }
}

#[cfg(windows)]
#[test]
fn power_windows_sleep_private_note_in_encrypted_library_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        let path = root.join("library.json");
        fs::write(&path, include_bytes!("../fixtures/protected/library.json")).unwrap();
        fs::write(root.join("interface-theme.json"), format!(r#""{theme}""#)).unwrap();
        let saved = launch(root, &format!("power-vault-{theme}"));
        assert!(!saved.to_string().contains("Перед сном"));
        let file =
            videron_map::storage::Store::open(&path, Some("workspace-fixture-only")).unwrap();
        let note = file.store.unlock("log", "document-fixture-only").unwrap();
        assert!(
            note.editor_note().unwrap()["body"][0]
                .to_string()
                .contains("Перед сном")
        );
    }
}

#[test]
fn collections_across_folders_context_actions_and_restart_in_both_themes() {
    use serde_json::json;
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное",
        "areas":[
            {"id":"atlas","name":"Работа","anchor":{"x":-110,"y":0}},
            {"id":"design","name":"Дизайн","parentId":"atlas","anchor":{"x":-110,"y":100}},
            {"id":"travel","name":"Поездки","anchor":{"x":140,"y":0}},
            {"id":"grid","name":"План","parentId":"atlas","grid":{"cols":2,"rows":2,"spacing":64,"x":150,"y":120}}
        ],
        "notes":[
            {"id":"home","title":"Покупки","modified":100,"plain":"Забрать заказ по дороге домой","x":0,"y":0},
            {"id":"map","title":"Маршрут на выходные","areaId":"travel","modified":400,"plain":"Начать с набережной, потом дойти до маяка","x":50,"y":25},
            {"id":"a","title":"Обложка альбома","areaId":"design","modified":500,"plain":"Проверить цвета на бумаге","x":0,"y":0},
            {"id":"brief","title":"Заметки к встрече","areaId":"atlas","modified":300,"plain":"Согласовать сроки с командой","x":-15,"y":0,"pinned":true},
            {"id":"seat","title":"Сценарий презентации","areaId":"grid","slot":2,"modified":200,"plain":"Короткий обзор новой версии"}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(dir.path(), &format!("collections-{theme}"));
        let notes = data["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 5);
        for id in ["a", "map", "brief"] {
            assert_eq!(
                notes.iter().find(|n| n["id"] == id).unwrap()["pinned"],
                true
            );
        }
        let seat = notes.iter().find(|n| n["id"] == "seat").unwrap();
        assert_eq!(seat["slot"], 2);
        launch(dir.path(), &format!("collections-reopen-{theme}"));
    }
}

#[test]
fn wayfinding_deep_path_resize_and_paired_hover_in_both_themes() {
    use serde_json::json;
    let names = [
        "Работа",
        "Проекты",
        "Архив",
        "Исследования",
        "Дизайн",
        "Иллюстрации",
        "Эскизы",
    ];
    let mut areas = Vec::new();
    for (i, name) in names.into_iter().enumerate() {
        let mut folder = json!({"id":format!("f{i}"), "name":name, "anchor":{"x":-180,"y":0}});
        if i > 0 {
            folder["parentId"] = json!(format!("f{}", i - 1));
        }
        areas.push(folder);
    }
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное", "areas":areas,
        "notes":[
            {"id":"plan","title":"План поездки","plain":"Проверить маршрут","x":40,"y":40},
            {"id":"other","title":"Книги","plain":"Новый список","x":245,"y":-54},
            {"id":"deep","title":"Варианты обложки","areaId":"f6","x":0,"y":0},
            {"id":"nested","title":"Договор","areaId":"f0","x":100,"y":0}
        ]
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let data = launch(dir.path(), &format!("wayfinding-{theme}"));
        let saved = &data["spaces"]["personal"];
        assert_eq!(saved["notes"].as_array().unwrap().len(), 4);
        assert_eq!(saved["areas"].as_array().unwrap().len(), 7);
    }
}

#[test]
fn task_map_returns_to_filtered_inbox_in_both_themes() {
    use serde_json::json;
    let tasks = |labels: &[&str]| {
        labels
            .iter()
            .map(|text| json!({"type":"paragraph","listStyle":"task","runs":[{"text":text}]}))
            .collect::<Vec<_>>()
    };
    let plan = tasks(&[
        "Согласовать маршрут",
        "Назначить время сбора",
        "Проверить расписание паромов",
        "Уточнить прогноз на выходные",
        "Распечатать карту острова",
        "Отметить места стоянок",
        "Запросить разрешение на съёмку",
        "Подтвердить бронь лодки",
        "Распределить дежурства",
        "Передать координаты группе",
        "Записать время прилива",
        "Выбрать запасной причал",
        "Сверить список участников",
        "Обменяться контактами",
        "Скачать карту глубин",
        "Проверить связь с берегом",
        "Обсудить запасной маршрут",
        "Уточнить время заката",
        "Согласовать место ночёвки",
        "Назначить дату возвращения",
    ]);
    let board = tasks(&[
        "Отметить источник воды",
        "Нарисовать тропу к причалу",
        "Добавить масштаб",
    ]);
    let supplies = tasks(&[
        "Собрать аптечку",
        "Проверить компас",
        "Зарядить рации",
        "Упаковать палатки",
        "Наполнить фляги",
        "Взять карты памяти",
        "Проверить тент",
        "Приготовить запасную обувь",
        "Взвесить рюкзаки",
        "Взять дождевики",
        "Зарядить фотоаппарат",
        "Упаковать бинокль",
        "Подготовить верёвки",
        "Проверить спасательные жилеты",
        "Собрать набор инструментов",
        "Просушить спальники",
        "Взять запасные батарейки",
        "Раздать фонарики",
        "Уложить вещи в гермомешки",
    ]);
    // Interleave the board to exercise filtered row addresses. The last row
    // is the only task in its branch, so completing it also clears two markers.
    let notes = json!([
        {"id":"plan","title":"План экспедиции","x":-205,"y":-99,"bodyVersion":1,"body":plan,
         "appearance":{"icon":"lucide/compass","color":"#6299bd","radius":30}},
        {"id":"weather","title":"Прогноз ветра","x":-50,"y":12,"plain":"Ветер северный, 4 м/с"},
        {"id":"board","title":"Схема лагеря","x":160,"y":102,"type":"canvas","board":{"elements":[
            {"id":"frame","type":"text","x":0,"y":0,"w":360,"h":180,"body":board}
        ]}},
        {"id":"supplies","title":"Снаряжение","x":-153,"y":113,"bodyVersion":1,"body":supplies},
        {"id":"coast","title":"Глубины бухты","areaId":"shores","x":90,"y":15,"plain":"У причала до трёх метров."},
        {"id":"beacon","title":"Вахта на маяке","areaId":"shores","x":-80,"y":-25,
         "bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"До смены вахты"}]},{"type":"paragraph","listStyle":"task","runs":[{"text":"Проверить огни маяка"}]}]}
    ]);
    let library = json!({"version":3,"active":"personal","spaces":{"personal":{
        "name":"Личное","areas":[
            {"id":"atlas","name":"Экспедиция","anchor":{"x":195,"y":-108}},
            {"id":"shores","name":"Побережье","parentId":"atlas","anchor":{"x":65,"y":15}}
        ],"notes":notes
    }}});
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(dir.path().join("library.json"), library.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("task-map-{theme}"));
        let rows = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(&rows[..5], &notes.as_array().unwrap()[..5]);
        assert_eq!(rows[5]["id"], "beacon");
        assert_eq!(rows[5]["areaId"], "shores");
        assert_eq!(rows[5]["body"][0], notes[5]["body"][0]);
        assert_eq!(rows[5]["body"][1]["listStyle"], "task");
        assert_eq!(rows[5]["body"][1]["taskState"], "done");
    }
}

#[cfg(windows)]
#[test]
fn exit_windows_save_retry_discard_and_vault_in_both_themes() {
    use videron_map::storage::Store;
    fn copy_space(source: &Path, out: &Path) {
        fs::create_dir_all(out).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let item = entry.unwrap();
            let dest = out.join(item.file_name());
            if item.file_type().unwrap().is_dir() {
                copy_space(&item.path(), &dest);
            } else {
                fs::copy(item.path(), dest).unwrap();
            }
        }
    }
    fs::create_dir_all("output").unwrap();
    let library = serde_json::json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan","План")]},
        "other":{"name":"Студия","areas":[],"notes":[undo_text_note("plan","Другой проект")]}
    }});
    for theme in ["light", "dark"] {
        for case in [
            "auto", "queued", "manual", "retry", "cancel", "discard", "folder", "caption", "track",
            "vault", "space",
        ] {
            let dir = tempfile::Builder::new()
                .prefix("vd-library-test-")
                .tempdir()
                .unwrap();
            let root = dir.path();
            let path = root.join("library.json");
            let vault = case == "vault";
            let original = if vault {
                include_bytes!("../fixtures/protected/library.json").to_vec()
            } else {
                library.to_string().into_bytes()
            };
            fs::write(&path, &original).unwrap();
            fs::write(root.join("interface-theme.json"), format!(r#""{theme}""#)).unwrap();
            if case == "space" {
                copy_space(
                    Path::new("fixtures/protected/encrypted"),
                    &root.join("Vault"),
                );
            }
            let saved = launch(root, &format!("exit-{case}-{theme}"));
            let micros: u64 = fs::read_to_string(root.join("closed.us"))
                .unwrap()
                .parse()
                .unwrap();
            println!("native exit {case} {theme} us {micros}");
            assert!(root.join("window.json").is_file());
            let protected = vault || case == "space";
            let path = if case == "space" {
                root.join("Vault/Videron.space")
            } else {
                path
            };
            let file = Store::open(&path, protected.then_some("workspace-fixture-only")).unwrap();
            assert!(!file.store.recovered() && file.store.recovery_warning().is_none());
            if case == "space" {
                assert_eq!(saved, library);
                let revisions = file
                    .history
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .list()
                    .unwrap();
                assert!(revisions.warning.is_none());
                assert_eq!(revisions.revisions.len(), 3);
            }
            if protected {
                let note = file.store.unlock("log", "document-fixture-only").unwrap();
                assert!(
                    note.editor_note().unwrap()["body"][0]
                        .to_string()
                        .contains("Начало. Последняя правка.")
                );
                for entry in fs::read_dir(root).unwrap() {
                    let p = entry.unwrap().path();
                    if p.is_file() {
                        assert!(
                            !String::from_utf8_lossy(&fs::read(p).unwrap())
                                .contains("Последняя правка")
                        );
                    }
                }
            } else {
                assert_eq!(saved["spaces"]["other"], library["spaces"]["other"]);
                let space = &saved["spaces"]["personal"];
                let plain = space["notes"][0]["plain"].as_str().unwrap();
                match case {
                    "discard" => assert_eq!(
                        fs::read(&path).unwrap(),
                        [original.as_slice(), b"\n"].concat()
                    ),
                    "folder" => assert_eq!(space["areas"][0]["name"], "Материалы"),
                    "caption" => assert!(space.to_string().contains("Встреча в пятницу")),
                    "track" => assert!(space.to_string().contains("Рабочий план")),
                    "manual" => assert_eq!(plain, "Начало. План"),
                    "cancel" => assert_eq!(plain, "Начало. Последняя правка. После ошибки. План"),
                    _ => assert_eq!(plain, "Начало. Последняя правка. План"),
                }
            }
            if matches!(case, "auto" | "vault") {
                assert_eq!(launch(root, &format!("exit-{case}-reopen-{theme}")), saved);
            }
        }
    }
}

#[test]
fn editor_find_dense_code_jumps_and_replaces_in_both_themes() {
    use serde_json::json;
    let mut body = vec![json!({"type":"paragraph","runs":[{"text":"Listing"}]})];
    for start in (0..10000).step_by(250) {
        let text = (start..start + 250)
            .map(|i| format!("Item {i:04} | review before export\n"))
            .collect::<String>();
        body.push(json!({"type":"code","language":"text","text":text}));
    }
    for theme in ["light", "dark"] {
        let dir = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
            {"id":"album","title":"Listing","bodyVersion":1,"body":body,"x":10,"y":20}
        ]}}});
        fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(dir.path(), &format!("editor-find-dense-{theme}"));
        assert_eq!(
            saved["spaces"]["personal"]["notes"][0]["body"]
                .as_array()
                .unwrap(),
            &body
        );
    }
}

#[test]
fn free_layout_drag_folder_grid_and_restart_in_both_themes() {
    use serde_json::json;
    let data = json!({"version":3,"active":"personal","spaces":{
        "office":{"name":"Работа","areas":[],"notes":[]},
        "personal":{"name":"Личное",
            "areas":[
                {"id":"folder","name":"Работы","anchor":{"x":200,"y":-120}},
                {"id":"desk","name":"Сетка","grid":{"cols":2,"rows":2,"spacing":112,"rowSpacing":110,"x":165,"y":90}}
            ],
            "notes":[
                {"id":"a","x":-240,"y":20,"title":"Описание","links":["b"],"pinned":true,"body":[]},
                {"id":"b","x":-50,"y":120,"title":"Чертёж","body":[]},
                {"id":"c","x":2,"y":30,"title":"Архив","areaId":"folder","body":[]}
            ]
        }
    }});
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        fs::write(temp.path().join("library.json"), data.to_string()).unwrap();
        for action in ["drag", "reopen"] {
            let saved = launch(temp.path(), &format!("free-layout-{action}-{theme}"));
            let note = &saved["spaces"]["personal"]["notes"][0];
            assert_eq!(note["id"], "a");
            assert_eq!(note["links"], json!(["b"]));
            assert_eq!(note["pinned"], true);
        }
    }
}

#[test]
fn shared_compare_revisit_complex_blocks_and_apply_in_both_themes() {
    use videron_map::{save_layout::Layout, storage::Store};
    fs::create_dir_all("output").unwrap();
    for theme in ["dark", "light"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let folder = root.path().join("Студия");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("Videron.space");
        let text = serde_json::json!({"format":"videron.space","version":1,"space":{
            "name":"Команда","areas":[],"_videronSync":{"lineage":"a".repeat(64)},"notes":[
                {"id":"p","title":"Смета","bodyVersion":1,"body":[],"plain":"","tags":[],"links":["q"],"x":90,"y":0},
                {"id":"q","title":"Доставка","bodyVersion":1,"body":[],"plain":"","tags":[],"links":[],"x":-90,"y":0}
            ]
        }});
        fs::write(&path, text.to_string()).unwrap();
        let mut f = Store::open(&path, None).unwrap();
        f.store.save(&Layout::capture(&f.file.maps)).unwrap();
        launch(root.path(), &format!("shared-compare-{theme}"));
        let reopened = Store::open(&path, None).unwrap();
        let item = reopened.store.editor_note("p").unwrap();
        assert_eq!(item["body"][0]["runs"][0]["text"], "Печать в пятницу");
        assert_eq!(
            item["body"][1]["board"]["elements"][0]["cells"]["B1"],
            "=A1*3"
        );
        assert_eq!(item["links"][0], "q");
        assert_eq!(
            reopened.store.editor_note("q").unwrap()["plain"],
            "Доставка 14 мая"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires VD_TEST_XCLIP=isolated, xclip and an isolated Xvfb display"]
fn clipboard_html_in_existing_note_in_both_themes() {
    assert_eq!(std::env::var("VD_TEST_XCLIP").as_deref(), Ok("isolated"));
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = serde_json::json!({"version":3,"active":"personal","spaces":{"personal":{
            "name":"Личное","areas":[],"notes":[{
                "id":"prose","title":"Clipboard","type":"text","tags":[],"links":[],
                "bodyVersion":1,"plain":"Existing note",
                "body":[{"type":"paragraph","runs":[{"text":"Existing note"}]}]
            }]
        }}});
        fs::write(root.path().join("library.json"), data.to_string()).unwrap();
        let saved = launch(root.path(), &format!("clipboard-html-{theme}"));
        let note = &saved["spaces"]["personal"]["notes"][0];
        assert_eq!(note["plain"], "Альфа Beta");
        assert_eq!(note["body"][0]["runs"][0]["bold"], true);
    }
}

include!("library/exit_pending.rs");

#[test]
fn relocation_inline_workspace_moves_to_folder_in_both_themes_and_restarts() {
    use serde_json::json;
    use videron_map::{save_layout::Layout, storage::Store};
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let home = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let dir = home.path();
        let path = dir.join("library.json");
        let project = json!({
            "version":3,"active":"my-project","spaces":{
                "second":{"name":"Другой","notes":[],"areas":[]},
                "my-project":{"name":"Идеи","areas":[],"notes":[
                    {"id":"brief","title":"Эскиз","body":[],"x":55,"y":79}
                ]}
            }
        });
        fs::write(&path, project.to_string()).unwrap();
        let password = (theme == "dark").then_some("library-fixture-only");
        if password.is_some() {
            let opened = Store::open(&path, None).unwrap();
            opened
                .store
                .change_library_password(None, password, &Layout::capture(&opened.file.maps))
                .unwrap();
        }
        let folder = dir.join("Новая папка");
        fs::create_dir(&folder).unwrap();
        let result = launch(dir, &format!("relocation-inline-{theme}"));
        let target = folder.join("Videron.space");
        let before = fs::read(&target).unwrap();
        if password.is_some() {
            assert_eq!(result["vault"], "videron.project");
            assert!(!String::from_utf8_lossy(&before).contains("Эскиз"));
        } else {
            assert_eq!(result["spaces"]["my-project"]["name"], "Идеи");
            assert_eq!(result["active"], "second");
            assert!(result["spaces"]["my-project"].get("notes").is_none());
        }
        assert_eq!(
            launch(dir, &format!("relocation-reopen-inline-{theme}")),
            result
        );
        assert_eq!(fs::read(&target).unwrap(), before);
        let source = Store::open(&path, password).unwrap();
        assert_eq!(source.store.active(), Some("second"));
        assert_eq!(source.store.catalog().len(), 1);
    }
}
