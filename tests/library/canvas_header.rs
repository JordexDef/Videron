#[test]
fn canvas_header_title_save_history_and_protection_in_both_themes() {
    use videron_map::storage::Store;

    fs::create_dir_all("output").unwrap();
    for theme in ["light", "dark"] {
        let profile = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        // Only a folder workspace has a revision list. Create a real lineage
        // and a first revision before launching the desktop application.
        let folder = profile.path().join("Студия");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("Videron.space");
        let file = Store::create_workspace(&path, "Студия", None)
            .unwrap()
            .store
            .create_canvas("Маршрут", "Мост через реку", None, 0., 0.)
            .unwrap();
        let id = file.file.maps[0].scene.nodes[0].id.clone();
        let board = file.store.editor_note(&id).unwrap()["board"].clone();
        drop(file);

        launch(profile.path(), &format!("canvas-header-{theme}"));

        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("Закрытый маршрут") && !raw.contains("Мост через реку"));
        let reopened = Store::open(&path, None).unwrap().store;
        assert!(reopened.protected(&id) && reopened.editor_note(&id).is_none());
        let note = reopened.unlock(&id, "library-fixture-only").unwrap();
        assert_eq!(note.title(), "Закрытый маршрут вдоль реки");
        assert_eq!(note.editor_note().unwrap()["board"], board);
    }
}
