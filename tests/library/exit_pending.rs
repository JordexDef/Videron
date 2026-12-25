#[cfg(windows)]
#[test]
fn exit_windows_busy_switch_password_and_lock_in_both_themes() {
    use serde_json::json;
    use videron_map::storage::Store;

    for theme in ["light", "dark"] {
        for case in ["switch", "password", "lock"] {
            let profile = tempfile::Builder::new()
                .prefix("vd-library-test-")
                .tempdir()
                .unwrap();
            let root = profile.path();
            let library = json!({"version":3,"active":"personal","spaces":{
                "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan","План")]},
                "other":{"name":"Студия","areas":[],"notes":[undo_text_note("plan","Другой проект")]}
            }});
            let path = root.join("library.json");
            fs::write(&path, library.to_string()).unwrap();
            fs::write(root.join("interface-theme.json"), json!(theme).to_string()).unwrap();
            let saved = launch(root, &format!("exit-{case}-{theme}"));
            assert!(root.join("closed.us").is_file() && root.join("window.json").is_file());
            let text = "Начало. Последняя правка. План";
            if case == "password" {
                assert!(!saved.to_string().contains("Последняя правка"));
                let opened = Store::open(&path, Some("library-change-only")).unwrap();
                assert!(opened.store.encrypted() && !opened.store.recovered());
                assert_eq!(opened.store.editor_note("plan").unwrap()["plain"], text);
            } else {
                assert_eq!(
                    saved["active"],
                    if case == "switch" {
                        "other"
                    } else {
                        "personal"
                    }
                );
                assert_eq!(saved["spaces"]["personal"]["notes"][0]["plain"], text);
                assert_eq!(saved["spaces"]["other"], library["spaces"]["other"]);
                assert!(!Store::open(&path, None).unwrap().store.recovered());
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn final_shutdown_releases_meter_and_session_listener_after_library_closed() {
    use serde_json::json;
    let profile = tempfile::Builder::new()
        .prefix("vd-library-test-")
        .tempdir()
        .unwrap();
    let root = profile.path();
    let original = json!({"version":3,"active":"personal","spaces":{
        "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan", "План")]}
    }});
    fs::write(root.join("library.json"), original.to_string()).unwrap();
    fs::write(root.join("interface-theme.json"), r#""dark""#).unwrap();
    assert_eq!(launch(root, "settings-shutdown-dark"), original);
}

#[cfg(windows)]
#[test]
fn exit_windows_waits_for_note_unlock_and_keeps_failed_password_prompt() {
    use videron_map::storage::Store;
    for theme in ["light", "dark"] {
        for case in ["unlock", "prompt"] {
            let profile = tempfile::Builder::new()
                .prefix("vd-library-test-")
                .tempdir()
                .unwrap();
            let root = profile.path();
            let path = root.join("library.json");
            let original = include_bytes!("../../fixtures/protected/library.json");
            fs::write(&path, original).unwrap();
            fs::write(
                root.join("interface-theme.json"),
                serde_json::json!(theme).to_string(),
            )
            .unwrap();
            launch(root, &format!("exit-vault-{case}-{theme}"));
            assert!(root.join("closed.us").is_file() && root.join("window.json").is_file());
            assert_eq!(fs::read(&path).unwrap().as_slice(), original);
            let opened = Store::open(&path, Some("workspace-fixture-only")).unwrap();
            assert!(!opened.store.recovered() && opened.store.protected("log"));
        }
    }
}

#[cfg(windows)]
#[test]
fn exit_windows_system_shutdown_preserves_private_drafts_and_foreign_writes() {
    use serde_json::json;
    use videron_map::storage::Store;

    for case in ["shutdown", "vault-shutdown", "shutdown-foreign"] {
        let profile = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let root = profile.path();
        let path = root.join("library.json");
        let protected = case.starts_with("vault-");
        let original = if protected {
            include_bytes!("../../fixtures/protected/library.json").to_vec()
        } else {
            json!({"version":3,"active":"personal","spaces":{
                "personal":{"name":"Личное","areas":[],"notes":[undo_text_note("plan","План")]}
            }})
            .to_string()
            .into_bytes()
        };
        fs::write(&path, &original).unwrap();
        fs::write(root.join("interface-theme.json"), r#""dark""#).unwrap();
        launch(root, &format!("exit-{case}-dark"));
        let closed = Store::open(&path, protected.then_some("workspace-fixture-only")).unwrap();
        if case == "shutdown-foreign" {
            assert!(!closed.store.recovered());
            assert_eq!(
                fs::read(&path).unwrap(),
                [original.as_slice(), b"\n"].concat()
            );
            continue;
        }
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(closed.store.recovered());
        let title = "Перед завершением сеанса";
        if protected {
            let note = closed.store.unlock("log", "document-fixture-only").unwrap();
            assert_eq!(note.title(), title);
            for entry in fs::read_dir(root).unwrap() {
                let p = entry.unwrap().path();
                if p.is_file() {
                    assert!(!String::from_utf8_lossy(&fs::read(p).unwrap()).contains(title));
                }
            }
        } else {
            assert_eq!(closed.store.public_title("plan"), Some(title));
        }
    }
}
