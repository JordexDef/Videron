fn startup_fixture() -> Value {
    serde_json::json!({"version":3,"active":"personal","spaces":{"personal":{"name":"Личное","areas":[],"notes":[
        {"id":"shared","title":"Мой блокнот","bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Черновик"}]}],"x":26,"y":10},
        {"id":"other","title":"Календарь","bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"Планы"}]}],"x":178,"y":56}
    ]}}})
}

#[test]
fn startup_retry_keyboard_focus_and_same_profile_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    let data = startup_fixture();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let profile = temp.path();
        fs::write(profile.join("workspaces.json"), b"{").unwrap();
        fs::write(profile.join("library.json"), b"{").unwrap();
        fs::write(profile.join("restored.json"), data.to_string()).unwrap();
        let saved = launch(profile, &format!("startup-retry-{theme}"));
        assert_eq!(saved["spaces"], data["spaces"]);
    }
}

#[test]
fn startup_resume_rechecks_note_identity_protection_and_deletion_in_both_themes() {
    fs::create_dir_all("output").unwrap();
    let data = startup_fixture();
    for theme in ["light", "dark"] {
        let temp = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let profile = temp.path();
        fs::write(profile.join("library.json"), data.to_string()).unwrap();
        let saved = launch(profile, &format!("startup-resume-{theme}"));
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0]["id"], "other");
        assert_eq!(notes[0]["title"], "Календарь");
    }
}
