//! cargo run --locked --release --no-default-features --features server --example measure_relocate
//! Offline working copies in temporary directories. No user profile or network.
use serde_json::json;
use std::{fs, path::Path, time::Instant};
use videron_map::{
    profile::Profile,
    save_layout::Layout,
    storage::{FolderPlan, Navigation, NavigationMode, OpenFile, Store},
    sync_server::project::{Cancel, Link, relocate},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SAMPLES: usize = 3;
const VIEW: Navigation = Navigation {
    width: 325.5,
    tree: false,
    page: 0,
    mode: NavigationMode::Pinned,
    floating: false,
    free_layout: false,
    hide_links: false,
};

fn fixture(path: &Path, count: usize) -> Result<OpenFile> {
    let notes: Vec<_> = (0..count)
        .map(|i| {
            let text = format!("{i:04} {}", "x".repeat(1019));
            json!({
                "id":format!("n{i}"), "type":"text", "title":format!("Note {i}"),
                "bodyVersion":1, "body":[{"type":"paragraph","runs":[{"text":text}]}],
                "plain":text, "weight":text.len(), "tags":[], "links":[],
                "x":(i%32)*100, "y":(i/32)*100
            })
        })
        .collect();
    let doc = json!({"name":"Fixture","areas":[],"notes":notes});
    fs::write(path, serde_json::to_vec(&doc)?)?;
    let file = Store::open(path, None)?;
    let layout = Layout::capture(&file.file.maps);
    let FolderPlan::Ready(plan) = file.store.start_history(&layout)? else {
        return Err("missing initial revision".into());
    };
    let mut tracked = plan.commit()?;
    let layout = Layout::capture(&tracked.file.maps);
    for title in ["Offline edit 1", "Offline edit 2"] {
        tracked.store.rename("n0", None, title)?;
        tracked.store.save(&layout)?;
    }
    Ok(Store::open(path, None)?)
}

fn run(count: usize) -> Result<()> {
    let origin = tempfile::tempdir()?;
    let path = origin.path().join("Videron.space");
    let mut file = fixture(&path, count)?;
    let source = file.store.server_files()?;
    let records = source.list()?;
    let bytes = source.main()?;
    let project = "c".repeat(64);
    let registry = json!([{
        "path": file.store.path(), "origin":"https://example.invalid", "pin":"a".repeat(64),
        "project":project, "lineage":source.lineage(), "encrypted":false
    }]);
    let maps = &mut file.file.maps;
    maps[0].scene.camera.zoom = 1.75;
    let layout = Layout::capture(maps);
    for i in 0..=SAMPLES {
        let dir = tempfile::tempdir()?;
        let target = tempfile::tempdir()?;
        let mut profile = Profile::load_in(dir.path())?;
        profile.activate(&path, false)?;
        let links = dir.path().join("server-projects.json");
        fs::write(&links, serde_json::to_vec(&registry)?)?;
        let cancel = Cancel::default();
        let start = Instant::now();
        let (moved, link) = relocate(&mut profile, &file.store, &layout, target.path(), &cancel)
            .map_err(|e| e.message())?;
        let elapsed = start.elapsed();

        // Same destination writes as the desktop copy_views_to, timed separately.
        let start = Instant::now();
        moved
            .store
            .prepare_navigation(&profile, maps, VIEW)?
            .finish()?;
        moved
            .store
            .prepare_cameras(&profile, maps, &[true])?
            .finish()?;
        let views = start.elapsed();

        let link = link.ok_or("lost server binding")?;
        assert!(link.matches(&moved.store));
        assert_eq!(link.id(), project);
        assert_eq!(
            fs::canonicalize(link.path())?,
            target.path().join("Videron.space").canonicalize()?
        );
        drop((moved, profile));
        let restart = Profile::load_in(dir.path())?;
        assert_eq!(restart.startup(), link.path());
        assert!(restart.resolve(&path).is_err());
        let stored: Vec<Link> = serde_json::from_slice(&fs::read(&links)?)?;
        assert_eq!(stored, [link]);
        let mut reopened = Store::open(restart.active(), None)?;
        assert_eq!(
            reopened.store.editor_note("n0").unwrap()["title"],
            "Offline edit 2"
        );
        let dest = reopened.store.server_files()?;
        assert_eq!(dest.main()?, bytes);
        assert_eq!(dest.list()?, records);
        source.current()?;
        let history = reopened.history.as_ref().unwrap().as_ref().unwrap();
        let list = history.list()?;
        assert_eq!(list.warning, None);
        assert_eq!(list.revisions.len(), 3);
        assert!(list.revisions.iter().all(|r| r.notes == count));
        history.read(&list.revisions[2])?;
        let mut seen = [false];
        let restored = &mut reopened.file.maps;
        let start = Instant::now();
        reopened
            .store
            .restore_cameras(&restart, restored, &mut seen);
        let view = reopened.store.restore_navigation(&restart, restored);
        let restore = start.elapsed();
        assert!(seen[0]);
        assert_eq!(restored[0].scene.camera.zoom, 1.75);
        assert_eq!(view, Some(VIEW));
        if i > 0 {
            println!(
                "{count},{i},{},{},3,{:.3},{:.3},{:.3}",
                bytes.len(),
                records.len(),
                elapsed.as_secs_f64() * 1000.,
                views.as_secs_f64() * 1000.,
                restore.as_secs_f64() * 1000.
            );
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    println!(
        "notes,run,main_bytes,history_files,revisions,relocate_ms,write_views_ms,restore_views_ms"
    );
    run(10)?;
    run(5000)
}

#[test]
fn relocate_small_fixture() -> Result<()> {
    run(10)
}
