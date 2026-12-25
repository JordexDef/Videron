// Both forks are fully saved. Only the working pointer moves back to the
// common ancestor, as if the folder provider had delivered the other branch.
fn deferred_fixture(path: &std::path::Path) -> Vec<u8> {
    use serde_json::json;
    use std::fs;

    fs::create_dir_all(path.parent().unwrap()).unwrap();
    assert!(!path.exists());
    let notes: Vec<_> = (0..3)
        .map(|n| {
            json!({
                "id":format!("item-{n}"),"title":format!("Shared {n}"),"bodyVersion":1,
                "body":[],"tags":[],"links":[],"x":90*n,"y":0
            })
        })
        .collect();
    fs::write(
        path,
        json!({
            "name":"Deferred fixture","areas":[],"notes":notes,
            "_videronSync":{"lineage":"a".repeat(64)}
        })
        .to_string(),
    )
    .unwrap();
    let save = |label: Option<&str>| {
        let mut file = Store::open(path, None).unwrap();
        if let Some(label) = label {
            for n in 0..3 {
                file.store
                    .rename(&format!("item-{n}"), None, &format!("{label} {n}"))
                    .unwrap();
            }
        }
        file.store.save(&Layout::capture(&file.file.maps)).unwrap();
        fs::read(path).unwrap()
    };
    let root = save(None);
    let remote = save(Some("Incoming"));
    fs::write(path, root).unwrap();
    save(Some("Local"));
    remote
}
