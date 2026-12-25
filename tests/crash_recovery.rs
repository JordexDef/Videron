//! Kill a writer after its recovery record is durable, before the normal
//! document commit. All passwords and all input files are synthetic.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use videron_map::{
    save_layout::Layout,
    storage::{LOCKED, OpenFile, Store},
    vault::PASSWORD,
};

const FILE_PW: &str = "workspace-fixture-only";
const NOTE_PW: &str = "document-fixture-only";
const PRIVATE: &str = "private-edit-7b35";
const PUBLIC: &str = "workspace-edit-e178";
const CHILD: &str = "VIDERON_TEST_INTERRUPTED_CHECKPOINT";
const CASES: [&str; 6] = [
    "journal/Videron.space",
    "protected/open/Videron.space",
    "protected/encrypted/Videron.space",
    "protected/library.json",
    "protected/v047/Videron.space",
    "protected/v047/library.json",
];

fn fixture(case: &str) -> PathBuf {
    assert!(CASES.contains(&case));
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(case)
}

fn password(case: &str) -> Option<&'static str> {
    (!case.starts_with("journal/") && !case.contains("/open/")).then_some(FILE_PW)
}

fn note_id(case: &str) -> &'static str {
    if case.contains("/v047/") {
        "compat-note"
    } else {
        "log"
    }
}

fn visit(dir: &Path, f: &mut impl FnMut(&Path)) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            visit(&entry.path(), f);
        } else {
            assert!(kind.is_file());
            f(&entry.path());
        }
    }
}

fn write_then_wait(case: &str) {
    let source = fixture(case);
    let root = env::current_dir().unwrap();
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("vd-crash-")
    );
    let path = root.join(source.file_name().unwrap());
    assert!(fs::read(path.as_path()).unwrap() == fs::read(source).unwrap());

    let mut edit = Store::open(&path, password(case)).unwrap();
    let id = note_id(case);
    if id == "log" {
        edit.store.rename("scheme", None, PUBLIC).unwrap();
    }
    if case.starts_with("protected/") {
        let mut note = edit.store.unlock(id, NOTE_PW).unwrap();
        edit.store.rename(id, Some(&mut note), PRIVATE).unwrap();
    }
    let node = edit
        .file
        .maps
        .iter_mut()
        .flat_map(|m| &mut m.scene.nodes)
        .find(|n| n.id == id)
        .unwrap();
    node.pos.x = 211.;
    let pending = edit
        .store
        .checkpoint(&Layout::capture(&edit.file.maps))
        .unwrap();
    fs::write(root.join("ready"), []).unwrap();
    // Never use normal process exit or a destructor to flush pending changes.
    thread::sleep(Duration::from_secs(60));
    assert_eq!(pending, videron_map::storage::Checkpoint::Staged);
    panic!("worker was not terminated by parent");
}

fn interrupted(case: &str) -> (TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("vd-crash-")
        .tempdir()
        .unwrap();
    let source = fixture(case);
    let path = dir.path().join(source.file_name().unwrap());
    fs::copy(&source, &path).unwrap();
    let parent = source.parent().unwrap();
    let sync = parent.join(".videron-sync");
    if sync.is_dir() {
        visit(&sync, &mut |p| {
            let copy = dir.path().join(p.strip_prefix(parent).unwrap());
            fs::create_dir_all(copy.parent().unwrap()).unwrap();
            fs::copy(p, copy).unwrap();
        });
    }
    let mut command = Command::new(env::current_exe().unwrap());
    command.current_dir(dir.path()).env(CHILD, case).args([
        "--exact",
        "restart_after_interrupted_checkpoint",
        "--nocapture",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !dir.path().join("ready").exists() {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("worker exited before checkpoint for {case}: {status}");
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("checkpoint timed out for {case}");
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    assert!(
        fs::read(&path).unwrap() == fs::read(source).unwrap(),
        "{case}"
    );
    (dir, path)
}

fn check_secrets(dir: &Path, case: &str) {
    visit(dir, &mut |path| {
        let bytes = fs::read(path).unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        for value in [FILE_PW, NOTE_PW, PRIVATE] {
            assert!(!raw.contains(value), "exposed in {}", path.display());
        }
        if password(case).is_some() {
            assert!(!raw.contains(PUBLIC) && !raw.contains("Северный берег"));
        }
        if case.starts_with("protected/") {
            assert!(!raw.contains("Полевой журнал") && !raw.contains("Release 0.47"));
        }
    });
}

fn check_edits(case: &str, file: &OpenFile) {
    let id = note_id(case);
    assert_eq!(file.store.encrypted(), password(case).is_some());
    let node = file
        .file
        .maps
        .iter()
        .flat_map(|m| &m.scene.nodes)
        .find(|n| n.id == id)
        .unwrap();
    assert_eq!(node.pos.x, 211., "{case}");
    if id == "log" {
        assert_eq!(file.store.public_title("scheme"), Some(PUBLIC));
    }
    if case.starts_with("protected/") {
        assert!(file.store.protected(id));
        assert!(!node.title.contains(PRIVATE) && !file.file.documents.contains_key(id));
        assert!(matches!(file.store.unlock(id, "wrong"), Err(PASSWORD)));
        let note = file.store.unlock(id, NOTE_PW).unwrap();
        assert_eq!(note.title(), PRIVATE);
        if id == "log" {
            assert_eq!(note.source().unwrap().open().files.len(), 2);
        }
    }
}

#[test]
fn restart_after_interrupted_checkpoint() {
    if let Ok(case) = env::var(CHILD) {
        return write_then_wait(&case);
    }
    for case in CASES {
        let before = Store::open(&fixture(case), password(case))
            .unwrap()
            .history
            .map(|h| h.unwrap().list().unwrap().revisions.len());
        let (dir, path) = interrupted(case);
        check_secrets(dir.path(), case);
        let pass = password(case);
        if pass.is_some() {
            assert!(matches!(Store::open(&path, None), Err(LOCKED)));
            assert!(matches!(Store::open(&path, Some("wrong")), Err(PASSWORD)));
        }
        let mut recovered = Store::open(&path, pass).unwrap();
        assert!(recovered.store.recovered(), "{case}");
        check_edits(case, &recovered);
        let layout = Layout::capture(&recovered.file.maps);
        assert!(recovered.store.changed(&layout), "{case}");
        recovered.store.save(&layout).unwrap();
        drop(recovered);

        let committed = Store::open(&path, pass).unwrap();
        assert!(!committed.store.recovered(), "{case}");
        assert!(
            !committed
                .store
                .changed(&Layout::capture(&committed.file.maps))
        );
        check_edits(case, &committed);
        check_secrets(dir.path(), case);
        if let Some(before) = before {
            let list = committed.history.unwrap().unwrap().list().unwrap();
            assert!(list.warning.is_none());
            let expected = before + 1;
            assert_eq!(list.revisions.len(), expected, "one new version for {case}");
        }
    }
}

#[test]
fn newer_file_with_same_password_and_note_ids_wins_over_stale_checkpoint() {
    let case = "protected/library.json";
    let (_dir, path) = interrupted(case);
    let other = path.with_file_name("other.json");
    fs::copy(&path, &other).unwrap();
    let mut fresh = Store::open(&other, password(case)).unwrap();
    fresh
        .store
        .rename("scheme", None, "From another computer")
        .unwrap();
    fresh
        .store
        .save(&Layout::capture(&fresh.file.maps))
        .unwrap();
    let external = fs::read(&other).unwrap();
    fs::write(&path, &external).unwrap();

    let opened = Store::open(&path, password(case)).unwrap();
    assert!(!opened.store.recovered());
    assert_eq!(
        opened.store.public_title("scheme"),
        Some("From another computer")
    );
    assert_eq!(
        opened.store.unlock("log", NOTE_PW).unwrap().title(),
        "Полевой журнал"
    );
    assert!(fs::read(&path).unwrap() == external);
}
#[test]
fn edits_arriving_in_flight_survive_acknowledgement_and_empty_flush() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("library.json");
    fs::copy(fixture("protected/library.json"), &path).unwrap();
    let mut file = Store::open(&path, Some(FILE_PW)).unwrap();
    let layout = Layout::capture(&file.file.maps);
    let mut note = file.store.unlock("log", NOTE_PW).unwrap();
    file.store.rename("log", Some(&mut note), "First").unwrap();
    file.store.checkpoint(&layout).unwrap();
    let mut background = file.store.clone();
    file.store.rename("log", Some(&mut note), "Second").unwrap();
    background.save(&layout).unwrap();
    file.store.acknowledge(background).unwrap();
    assert!(file.store.changed(&layout));
    assert_eq!(file.store.unlock("log", NOTE_PW).unwrap().title(), "Second");
    file.store.flush(&layout).unwrap();
    let raw = fs::read(&path).unwrap();
    file.store.flush(&layout).unwrap();
    assert!(raw == fs::read(&path).unwrap());
    assert_eq!(
        Store::open(&path, Some(FILE_PW))
            .unwrap()
            .store
            .unlock("log", NOTE_PW)
            .unwrap()
            .title(),
        "Second"
    );
}

#[test]
fn live_writer_is_not_a_crash_and_a_small_rename_does_not_duplicate_attachments() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Videron.space");
    fs::copy(fixture("protected/open/Videron.space"), &path).unwrap();
    let mut edit = Store::open(&path, None).unwrap();
    let layout = Layout::capture(&edit.file.maps);
    edit.store.rename("scheme", None, "plan").unwrap();
    edit.store.checkpoint(&layout).unwrap();
    let pending = fs::read_dir(root.path())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "pending"))
        .unwrap();
    assert!(pending.metadata().unwrap().len() < 512);
    let mut second = Store::open(&path, None).unwrap();
    assert!(!second.store.recovered() && second.store.recovery_warning().is_some());
    assert_ne!(second.store.public_title("scheme"), Some("plan"));
    second.store.rename("scheme", None, "overlap").unwrap();
    assert!(second.store.flush(&layout).is_err());
    drop(edit);
    assert!(second.store.flush(&layout).is_err());
    let mut recovered = Store::open(&path, None).unwrap();
    assert!(recovered.store.recovered());
    assert_eq!(recovered.store.public_title("scheme"), Some("plan"));
    recovered.store.flush(&layout).unwrap();
    assert!(!pending.exists());
}

#[test]
fn external_changes_are_preserved_when_the_new_version_is_edited() {
    let case = "protected/library.json";
    let (dir, path) = interrupted(case);
    let other = dir.path().join("other.json");
    fs::copy(&path, &other).unwrap();
    let mut fresh = Store::open(&other, Some(FILE_PW)).unwrap();
    fresh.store.rename("scheme", None, "Other client").unwrap();
    fresh
        .store
        .save(&Layout::capture(&fresh.file.maps))
        .unwrap();
    fs::copy(&other, &path).unwrap();
    let mut file = Store::open(&path, Some(FILE_PW)).unwrap();
    assert!(file.store.recovery_warning().is_some());
    let mut note = file.store.unlock("log", NOTE_PW).unwrap();
    file.store
        .rename("log", Some(&mut note), "After conflict")
        .unwrap();
    file.store.flush(&Layout::capture(&file.file.maps)).unwrap();
    assert!(
        fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".conflict-"))
    );
    let final_file = Store::open(&path, Some(FILE_PW)).unwrap();
    assert_eq!(
        final_file.store.public_title("scheme"),
        Some("Other client")
    );
    assert_eq!(
        final_file.store.unlock("log", NOTE_PW).unwrap().title(),
        "After conflict"
    );
}
#[test]
fn damaged_checkpoint_is_preserved_on_next_save_but_a_replaced_one_is_untouched() {
    let (dir, path) = interrupted("protected/library.json");
    let pending = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "pending"))
        .unwrap();
    let original = fs::read(&path).unwrap();
    let valid = fs::read(&pending).unwrap();
    let corrupt = &valid[..valid.len() - 1];
    fs::write(&pending, corrupt).unwrap();

    let mut file = Store::open(&path, Some(FILE_PW)).unwrap();
    assert!(file.store.recovery_warning().is_some());
    assert!(!file.store.recovered());
    assert!(fs::read(&pending).unwrap() == corrupt);
    let layout = Layout::capture(&file.file.maps);
    file.store.rename("scheme", None, "After damage").unwrap();

    // A recovered copy appeared between opening the file and saving.
    fs::write(&pending, &valid).unwrap();
    assert!(file.store.flush(&layout).is_err());
    assert!(fs::read(&pending).unwrap() == valid);
    assert!(fs::read(&path).unwrap() == original);

    fs::write(&pending, corrupt).unwrap();
    file.store.flush(&layout).unwrap();
    assert!(!pending.exists());
    assert!(
        fs::read_dir(dir.path()).unwrap().flatten().any(|e| e
            .file_name()
            .to_string_lossy()
            .contains(".conflict-")
            && fs::read(e.path()).unwrap() == corrupt)
    );
    let next = Store::open(&path, Some(FILE_PW)).unwrap();
    assert_eq!(next.store.public_title("scheme"), Some("After damage"));
    assert_eq!(
        next.store.unlock("log", NOTE_PW).unwrap().title(),
        "Полевой журнал"
    );
}
