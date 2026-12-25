//! Called by tools/sync-interop.ps1 inside the original Go store's temporary
//! directory. Each invocation opens a fresh Rust workspace without a profile.
use std::{env, path::PathBuf};
use videron_map::{
    save_layout::Layout,
    storage::{OpenFile, SharedUpdate, Store},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn check(file: &OpenFile, a: &str, b: &str) {
    assert_eq!(file.file.maps[0].title, "Go Rust sync fixture");
    assert_eq!(file.file.maps[0].scene.nodes.len(), 2);
    for (id, title) in [("first", a), ("second", b)] {
        let row = file.store.editor_note(id).unwrap();
        assert_eq!(row["title"], title);
        assert_eq!(row["body"][0]["runs"][0]["text"], id);
        assert_eq!(row["plain"], id);
    }
    assert_eq!(
        file.store.editor_note("first").unwrap()["links"][0],
        "second"
    );
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let stage = args.next().ok_or("run tools/sync-interop.ps1")?;
    let path = PathBuf::from(args.next().ok_or("missing fixture")?).join("Videron.space");
    let password = env::var("VIDERON_RUST_SYNC_FIXTURE")
        .ok()
        .filter(|s| !s.is_empty());
    let open = || Store::open(&path, password.as_deref());
    let mut file = open()?;
    let layout = Layout::capture(&file.file.maps);
    match stage.to_str() {
        Some("edit") => {
            check(&file, "Initial A", "Initial B");
            file.store.rename("second", None, "Rust offline")?;
            file.store.save(&layout)?;
        }
        Some("merge") => {
            check(&file, "Initial A", "Rust offline");
            match file.store.sync_folder(&layout, None)? {
                SharedUpdate::Applied(result) => check(&result, "Go offline", "Rust offline"),
                SharedUpdate::Conflict(_) => {
                    return Err("unexpected conflict with Go branch".into());
                }
                SharedUpdate::Current => return Err("Go branch not detected".into()),
            }
        }
        Some("verify") => {
            check(&file, "Go offline", "Rust offline");
            assert!(matches!(
                file.store.sync_folder(&layout, None)?,
                SharedUpdate::Current
            ));
        }
        _ => return Err("invalid stage".into()),
    }
    let reopened = open()?;
    assert_eq!(reopened.store.encrypted(), password.is_some());
    let edited = stage == "edit";
    check(
        &reopened,
        if edited { "Initial A" } else { "Go offline" },
        "Rust offline",
    );
    let graph = reopened.history.ok_or("no history after reopen")??.list()?;
    assert!(graph.warning.is_none());
    assert_eq!(graph.revisions.len(), if edited { 2 } else { 4 });
    println!("{}", graph.revisions[0].id);
    Ok(())
}
