#[test]
fn sealed_conflict_previews_are_ephemeral_in_both_themes() {
    use serde_json::json;
    use videron_map::{save_layout::Layout, storage::Store};

    fn check_profile(dir: &Path) {
        for item in fs::read_dir(dir).unwrap() {
            let item = item.unwrap();
            let kind = item.file_type().unwrap();
            if kind.is_dir() {
                check_profile(&item.path());
            } else if kind.is_file() {
                let bytes = fs::read(item.path()).unwrap();
                let content = String::from_utf8_lossy(&bytes);
                for marker in [
                    "Договор №",
                    "Дата поставки",
                    "sealed-pass-",
                    "entry-private-",
                ] {
                    assert!(
                        !content.contains(marker),
                        "private content in {:?}",
                        item.path()
                    );
                }
            }
        }
    }

    let base = json!({"format":"videron.space","version":1,"space":{
        "name":"Студия","areas":[],"_videronSync":{"lineage":"a".repeat(64)},
        "notes":[{"id":"contract","title":"","type":"text","tags":[],"links":[],
            "bodyVersion":1,"body":[],"plain":"","x":0,"y":0}]
    }});
    for theme in ["light", "dark"] {
        let profile = tempfile::Builder::new()
            .prefix("vd-library-test-")
            .tempdir()
            .unwrap();
        let folder = profile.path().join("Студия");
        fs::create_dir(&folder).unwrap();
        // Two pointers start at the same root. The immutable records land in
        // the same history, as if a provider delivered the peer's branch.
        for (file, side, number, date) in [
            ("Videron.space", "local", 12, "15 мая"),
            ("Peer.space", "remote", 34, "17 июня"),
        ] {
            let path = folder.join(file);
            fs::write(&path, base.to_string()).unwrap();
            let initial = Store::open(&path, None).unwrap();
            let layout = Layout::capture(&initial.file.maps);
            let password = format!("sealed-pass-{side}");
            let mut opened = initial
                .store
                .protect_note("contract", &password, &layout)
                .unwrap();
            let mut note = opened.store.unlock("contract", &password).unwrap();
            opened.store.edit_private_note(
                &mut note,
                &format!("Договор №{number}"),
                &[
                    json!({"type":"paragraph","runs":[{"text":format!("Дата поставки — {date}")}]}),
                    json!({"type":"credentials","entries":[{"resource":"entry-private-site",
                        "login":"entry-private-login","password":"entry-private-password"}]}),
                ],
            ).unwrap();
            opened
                .store
                .save(&Layout::capture(&opened.file.maps))
                .unwrap();
        }

        let main = folder.join("Videron.space");
        let before = fs::read(&main).unwrap();
        launch(profile.path(), &format!("sealed-conflict-{theme}"));
        assert!(
            fs::read(main).unwrap() == before,
            "preview changed the working file"
        );
        check_profile(profile.path());
    }
}
