//! cargo run --locked --release --no-default-features --features server --example measure_creation
//! Each run owns a new temporary profile and working folder. No network or user data.
use serde_json::json;
use std::{fs, path::Path, time::Instant};
use videron_map::{
    p,
    profile::Profile,
    save_layout::Layout,
    storage::{CellKind, FolderPlan, OpenFile, Store},
    sync_server::project::{Link, remove_local},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SAMPLES: usize = 3;
const FOLDER: &str = "nested";
const SLOT: usize = 3;

fn fixture(path: &Path, count: usize) -> Result<Box<OpenFile>> {
    let mut notes: Vec<_> = (0..count)
        .map(|i| {
            let text = format!("{i:04} {}", "x".repeat(1019));
            json!({
                "id":format!("n{i}"), "type":"text", "title":format!("Note {i}"),
                "bodyVersion":1, "body":[{"type":"paragraph","runs":[{"text":text}]}],
                "plain":text, "weight":text.len(), "tags":[], "links":[],
                "areaId":FOLDER, "x":(i%64)*100, "y":450+(i/64)*100
            })
        })
        .collect();
    notes[0]["areaId"] = "grid".into();
    notes[0]["slot"] = 0.into();
    let doc = json!({"name":"Fixture","notes":notes,"areas":[
        {"id":"parent","name":"Parent"},
        {"id":FOLDER,"parentId":"parent","name":"Nested","folderLayoutVersion":1},
        {"id":"grid","parentId":FOLDER,"name":"Seats",
            "grid":{"cols":2,"rows":2,"spacing":96,"rowSpacing":72,"x":17,"y":31}}
    ]});
    fs::write(path, serde_json::to_vec(&doc)?)?;
    let file = Store::open(path, None)?;
    let layout = Layout::capture(&file.file.maps);
    let FolderPlan::Ready(plan) = file.store.start_history(&layout)? else {
        return Err("missing initial revision".into());
    };
    Ok(plan.commit()?)
}

fn verify(file: &OpenFile, count: usize) -> Result<()> {
    let map = file
        .file
        .maps
        .iter()
        .find(|m| m.id == FOLDER)
        .ok_or("lost folder")?;
    assert_eq!(map.scene.nodes.len(), count + 2);
    let grid = &map.grids[0];
    let loose = map
        .scene
        .nodes
        .iter()
        .find(|n| n.title == "Loose")
        .ok_or("lost free note")?;
    let seated = map
        .scene
        .nodes
        .iter()
        .find(|n| n.title == "Seated")
        .ok_or("lost seated note")?;
    assert_eq!(loose.pos, p(-180., -120.));
    assert_eq!(seated.pos, grid.position(SLOT));
    assert_eq!(grid.slots[0].as_deref(), Some("n0"));
    assert_eq!(grid.slots[SLOT].as_deref(), Some(seated.id.as_str()));
    assert_eq!(grid.slots.iter().flatten().count(), 2);
    let history = file
        .history
        .as_ref()
        .ok_or("missing history")?
        .as_ref()
        .map_err(|e| *e)?;
    let list = history.list()?;
    assert_eq!(list.warning, None);
    assert_eq!(list.revisions.len(), 3);
    Ok(())
}

fn run(count: usize) -> Result<()> {
    for i in 0..=SAMPLES {
        let dir = tempfile::tempdir()?;
        let copy = tempfile::tempdir()?;
        let mut profile = Profile::load_in(dir.path())?;
        let path = profile.checked_destination(&copy.path().join("Videron.space"))?;
        let file = fixture(&path, count)?;
        profile.activate(&path, false)?;
        let registry = json!([{
            "path":path, "origin":"https://example.invalid", "pin":"a".repeat(64),
            "project":"c".repeat(64), "lineage":file.store.server_files()?.lineage(), "encrypted":false
        }]);
        fs::write(
            dir.path().join("server-projects.json"),
            serde_json::to_vec(&registry)?,
        )?;
        let sibling = copy.path().join("readme.txt");
        fs::write(&sibling, b"keep")?;

        let start = Instant::now();
        let loose = file
            .store
            .create_note("Loose", "", Some(FOLDER), -180., -120.)?;
        let free_ms = start.elapsed().as_secs_f64() * 1000.;
        drop(file);
        let map = loose
            .file
            .maps
            .iter()
            .find(|m| m.id == FOLDER)
            .ok_or("missing folder")?;
        let grid = map.grids[0].id;
        let start = Instant::now();
        let seated =
            loose
                .store
                .create_in_cell("Seated", CellKind::Text(""), Some(FOLDER), grid, SLOT)?;
        let cell_ms = start.elapsed().as_secs_f64() * 1000.;
        drop(loose);

        let files = seated.store.server_files()?;
        let names = files.list()?;
        let bytes = files.main()?.len();
        let link = Link::local_for(dir.path(), &seated.store)
            .map_err(|e| e.message())?
            .ok_or("missing binding")?;
        let start = Instant::now();
        link.detach(dir.path()).map_err(|e| e.message())?;
        let detach_ms = start.elapsed().as_secs_f64() * 1000.;
        drop((profile, seated));
        files.current()?;
        assert_eq!(files.list()?, names);

        let mut profile = Profile::load_in(dir.path())?;
        assert_eq!(profile.startup(), path);
        let reopened = Store::open(&path, None)?;
        verify(&reopened, count)?;
        assert!(
            Link::local_for(dir.path(), &reopened.store)
                .map_err(|e| e.message())?
                .is_none()
        );
        let personal = profile.personal().to_owned();
        Store::create_personal(&personal)?;
        profile.activate(&personal, false)?;
        let start = Instant::now();
        remove_local(&mut profile, &reopened.store, None).map_err(|e| e.message())?;
        let remove_ms = start.elapsed().as_secs_f64() * 1000.;
        assert!(!path.try_exists()?);
        for name in &names {
            assert!(!copy.path().join(name).try_exists()?);
        }
        assert_eq!(fs::read(&sibling)?, b"keep");
        let restart = Profile::load_in(dir.path())?;
        assert!(restart.external().is_empty());
        assert_eq!(restart.startup(), personal);
        if i > 0 {
            println!(
                "{count},{i},{bytes},{},3,{free_ms:.3},{cell_ms:.3},{detach_ms:.3},{remove_ms:.3}",
                names.len()
            );
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    println!(
        "initial_notes,run,final_bytes,history_files,revisions,create_folder_ms,create_cell_ms,detach_ms,remove_local_ms"
    );
    run(10)?;
    run(5000)
}

#[test]
fn temporary_folder_and_grid() -> Result<()> {
    run(10)
}
