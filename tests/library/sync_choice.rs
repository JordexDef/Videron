#[test]
fn shared_deferred_choices_across_projects_and_restart(){
    let root=tempfile::Builder::new().prefix("vd-library-test-").tempdir().unwrap();
    launch(root.path(), "shared-deferred-seed");
    launch(root.path(), "shared-deferred-resume");
}

#[test]
fn shared_details_compare_data_and_canvas_in_both_themes(){
    use videron_map::{save_layout::Layout, storage::Store};
    fs::create_dir_all("output").unwrap();
    for theme in ["dark","light"]{
        let root=tempfile::Builder::new().prefix("vd-library-test-").tempdir().unwrap();
        let folder=root.path().join("Студия");
        fs::create_dir(&folder).unwrap();
        let path=folder.join("Videron.space");
        let text=serde_json::json!({"format":"videron.space","version":1,"space":{
            "name":"Команда","areas":[],"_videronSync":{"lineage":"a".repeat(64)},"notes":[
                {"id":"p","title":"Смета","type":"data","dataLanguage":"csv","dataText":"n,cost\n0,0","bodyVersion":1,"body":[],"plain":"n,cost\n0,0","tags":[],"links":["q"],"x":90,"y":0},
                {"id":"q","title":"Доставка","bodyVersion":1,"body":[],"plain":"","tags":[],"links":[],"x":-90,"y":0}
            ]
        }});
        fs::write(&path,text.to_string()).unwrap();
        let mut f=Store::open(&path,None).unwrap();
        f.store.save(&Layout::capture(&f.file.maps)).unwrap();
        launch(root.path(), &format!("shared-details-{theme}"));
        let reopened=Store::open(&path,None).unwrap();
        assert!(reopened.store.shared_folder());
        let published:serde_json::Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let data=published["space"]["notes"].as_array().unwrap().iter().find(|n| n["id"]=="p").unwrap();
        assert!(data["dataText"].as_str().unwrap().starts_with("name,cost\nПечать 1,840\n"));
    }
}

#[test]
fn forget_workspace_discards_only_its_choices_after_catalog_commit() {
    let root = tempfile::Builder::new().prefix("vd-library-test-").tempdir().unwrap();
    launch(root.path(), "shared-deferred-forget");
}
