#[test]
fn closing_layers_cancels_pending_work_across_windows_and_session_lock_in_both_themes() {
    use serde_json::json;
    for theme in ["light", "dark"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let data = json!({"version":3,"active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[],"notes":[
                {"id":"plan","x":0,"y":0,"title":"План","body":[]}
            ]}
        }});
        for file in ["library.json", "other.json"] {
            fs::write(root.path().join(file), data.to_string()).unwrap();
        }
        fs::write(
            root.path().join("Отложено.md"),
            "Эту заметку не импортируем",
        )
        .unwrap();
        let after = launch(root.path(), &format!("workspace-actions-async-{theme}"));
        assert_eq!(after["spaces"], data["spaces"]);
        assert_eq!(
            fs::read_to_string(root.path().join("other.json")).unwrap(),
            data.to_string()
        );
    }
}

#[test]
fn empty_map_offers_import_first_note_and_only_available_demo_in_both_themes() {
    use serde_json::json;
    for theme in ["light", "dark"] {
        for hidden in [false, true] {
            let dir = tempfile::Builder::new()
                .prefix("vd-library-test-")
                .tempdir()
                .unwrap();
            let data = json!({"version":3,"active":"personal","demoHidden":hidden,
                "spaces":{"personal":{"name":"Личное","areas":[],"notes":[]}}});
            fs::write(dir.path().join("library.json"), data.to_string()).unwrap();
            fs::write(dir.path().join("Запись.md"), "Первая запись с карты").unwrap();
            let mode = if hidden { "hidden" } else { "empty" };
            let saved = launch(dir.path(), &format!("workspace-actions-{mode}-{theme}"));
            assert_eq!(saved["active"], "personal");
            assert_eq!(
                saved["spaces"]["personal"]["notes"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(saved["spaces"].get("demo").is_some(), !hidden);
            if hidden {
                assert_eq!(saved["demoHidden"], true);
                assert!(
                    saved["spaces"]["personal"]["notes"][0]
                        .to_string()
                        .contains("Первая запись с карты")
                );
            }
        }
    }
}

#[test]
fn folder_watch_stops_on_switch_and_lock_and_wakes_on_focus_and_reconnect_in_both_themes() {
    use videron_map::{profile::Profile, storage::Store};
    for theme in ["light", "dark"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let dir = root.path();
        let mut profile = Profile::load_in(dir).unwrap();
        let home = profile.personal().to_owned();
        drop(Store::create_personal(&home).unwrap());
        let folder = dir.join("Общая");
        fs::create_dir(&folder).unwrap();
        let external = folder.join("Videron.space");
        let studio = Store::create_workspace(&external, "Студия", None)
            .unwrap()
            .store
            .create_note("Планы", "Офлайн", None, 0., 0.)
            .unwrap()
            .store;
        profile.activate(studio.path(), false).unwrap();
        profile.activate(&home, false).unwrap();
        drop(studio);
        let before = fs::read(&home).unwrap();
        launch(dir, &format!("workspace-actions-poll-{theme}"));
        assert_eq!(fs::read(&home).unwrap(), before);
        let after = Store::open(&external, None).unwrap();
        let note = &after.file.maps[0].scene.nodes[0];
        assert_eq!(
            after.store.public_title(&note.id),
            Some("Сеть восстановлена")
        );
    }
}

#[test]
fn map_commands_respect_note_protection_and_workspace_capabilities_in_both_themes() {
    use serde_json::json;
    use videron_map::{profile::Profile, storage::Store};
    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let root = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let dir = root.path();
        let go: Value =
            serde_json::from_str(include_str!("../../fixtures/protected/open/Videron.space"))
                .unwrap();
        let data = json!({"version":3,"active":"personal","spaces":{
            "personal":{"name":"Личное","areas":[],"notes":go["space"]["notes"]}
        }});
        let file = dir.join("library.json");
        fs::write(&file, data.to_string()).unwrap();
        let mut profile = Profile::load_in(dir).unwrap();
        let mut workspace = |name: &str| {
            let folder = dir.join(name);
            fs::create_dir(&folder).unwrap();
            let store = Store::create_workspace(&folder.join("Videron.space"), name, None)
                .unwrap()
                .store
                .create_note("Планы", "Офлайн", None, 0., 0.)
                .unwrap()
                .store;
            profile.activate(store.path(), false).unwrap();
            store
        };
        let studio = workspace("Студия");
        let project = workspace("Проект");
        let binding = json!([{
            "path":profile.active(), "origin":"https://example.invalid", "pin":"a".repeat(64),
            "project":"c".repeat(64), "lineage":project.server_files().unwrap().lineage(),
            "encrypted":false, "paused":false
        }]);
        fs::write(dir.join("server-projects.json"), binding.to_string()).unwrap();
        profile.activate(&file, false).unwrap();
        let paths = [studio.path().to_owned(), project.path().to_owned()];
        drop((studio, project));
        let before = paths.each_ref().map(|p| fs::read(p).unwrap());
        let after = launch(dir, &format!("workspace-actions-notes-{theme}"));
        assert_eq!(after["spaces"], data["spaces"]);
        assert_eq!(paths.each_ref().map(|p| fs::read(p).unwrap()), before);
        assert_eq!(Profile::load_in(dir).unwrap().active(), file);
    }
}
