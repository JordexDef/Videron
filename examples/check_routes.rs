//! Fixture bridge for tools/check_map_routes.mjs. Only uses a disposable file.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, io};
use videron_map::{
    routes::Route,
    save_layout::Layout,
    storage::{OpenFile, Store},
};

#[derive(Deserialize)]
struct Input {
    space: Value,
    drafts: Vec<Route>,
}

fn snapshot(file: &OpenFile, saved: Option<bool>) -> Value {
    let routes = file.store.routes();
    let available: Vec<_> = routes
        .iter()
        .map(|route| {
            route
                .stops
                .iter()
                .enumerate()
                .filter(|(_, s)| file.store.public_note(&s.note_id).is_some())
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        })
        .collect();
    json!({"saved":saved,"routes":routes,"available":available})
}

fn delete(file: &mut OpenFile) {
    file.file
        .board
        .delete_notes(&mut file.file.maps, 0, &["c".into()], &mut file.store)
        .unwrap();
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Input { space, drafts } = serde_json::from_reader(io::stdin().lock())?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("routes.json");
    fs::write(&path, serde_json::to_vec(&space)?)?;
    let mut file = Store::open(&path, None)?;
    let layout = Layout::capture(&file.file.maps);
    let mut results = Vec::new();
    for route in drafts {
        let saved = file.store.save_route(&route).is_ok();
        file.store.save(&layout)?;
        file = Store::open(&path, None)?;
        results.push(snapshot(&file, Some(saved)));
    }
    delete(&mut file);
    results.push(snapshot(&file, None));
    file.file
        .board
        .history_with_store(&mut file.file.maps, false, &mut file.store)?;
    results.push(snapshot(&file, None));
    file = file
        .store
        .protect_note("b", "disposable-route-check", &layout)?;
    results.push(snapshot(&file, None));
    delete(&mut file);
    results.push(snapshot(&file, None));
    serde_json::to_writer(io::stdout().lock(), &results)?;
    Ok(())
}
