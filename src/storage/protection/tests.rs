use super::*;
use tempfile::TempDir;

thread_local! {
    pub(super) static BEFORE_SWITCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static AFTER_SWITCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const PASSWORD: &str = "protection-fixture-password";

fn fixture() -> (TempDir, PathBuf, OpenFile) {
    fn copy(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        for entry in fs::read_dir(src).unwrap() {
            let item = entry.unwrap();
            let out = dst.join(item.file_name());
            if item.file_type().unwrap().is_dir() {
                copy(&item.path(), &out);
            } else {
                fs::copy(item.path(), out).unwrap();
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("workspace");
    copy(Path::new("fixtures/journal"), &folder);
    let path = folder.join("Videron.space");
    let file = Store::open(&path, None).unwrap();
    (dir, path, file)
}

fn archive(file: &OpenFile) -> PathBuf {
    file.store
        .path()
        .parent()
        .unwrap()
        .join(".videron-sync")
        .join(file.store.lineage().unwrap())
}

fn contents(file: &OpenFile) -> Vec<Value> {
    let history = file.history.as_ref().unwrap().as_ref().unwrap();
    let versions = history.list().unwrap();
    assert_eq!(versions.warning, None);
    versions
        .revisions
        .iter()
        .map(|rev| {
            let mut space: Value = serde_json::from_str(&history.read(rev).unwrap()).unwrap();
            space.as_object_mut().unwrap().shift_remove(MARKER);
            space
        })
        .collect()
}

#[test]
fn go_attachments_all_snapshots_and_stale_writer() {
    let (dir, path, mut original) = fixture();
    let plain = contents(&original);
    assert_eq!(plain.len(), 3);
    let old = archive(&original);
    let stage = original.store.prepare_protection(PASSWORD).unwrap();
    let staged = Store::open(stage.staged().path(), Some(PASSWORD)).unwrap();
    assert_eq!(contents(&staged), plain);
    let (file, pending) = stage.commit(dir.path()).unwrap();
    assert!(!pending && file.store.encrypted());
    assert!(!old.exists());
    assert_eq!(contents(&file), plain);
    assert_eq!(Store::open(&path, None).err(), Some(LOCKED));
    assert_eq!(
        Store::open(&path, Some("incorrect-password")).err(),
        Some(vault::PASSWORD)
    );
    assert_eq!(
        contents(&Store::open(&path, Some(PASSWORD)).unwrap()),
        plain
    );
    for kind in ["objects", "revisions"] {
        for entry in fs::read_dir(archive(&file).join(kind)).unwrap() {
            let sealed = fs::read(entry.unwrap().path()).unwrap();
            Envelope::parse(&sealed, vault::SYNC).unwrap();
        }
    }
    original.store.rename("log", None, "stale").unwrap();
    assert!(
        original
            .store
            .save(&Layout::capture(&original.file.maps))
            .is_err()
    );
    assert!(!old.exists());
}

#[test]
fn portable_skips_plaintext_root_and_retains_unknown_inner_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let inner = json!({"name":"portable","areas":[],"notes":[],"vendor":{"id":10,"ext":null}});
    fs::write(&path, inner.to_string()).unwrap();
    let source = Store::open(&path, None).unwrap();
    let stage = source.store.prepare_protection(PASSWORD).unwrap();
    assert!(!dir.path().join(".videron-sync").exists());
    let (file, pending) = stage.commit(dir.path()).unwrap();
    assert!(!pending);
    assert_eq!(contents(&file), vec![inner]);
    assert!(file.store.prepare_protection(PASSWORD).is_err());
}

#[test]
fn changed_source_branch_and_unresolved_recovery_block_protection() {
    let (dir, path, mut source) = fixture();
    let pending = path.with_file_name(format!(
        ".videron-recovery-{}.conflict-{}",
        "a".repeat(64),
        "b".repeat(64)
    ));
    fs::write(&pending, b"offline-draft").unwrap();
    assert_eq!(
        source.store.prepare_protection(PASSWORD).err(),
        Some(PENDING)
    );
    assert_eq!(fs::read(&pending).unwrap(), b"offline-draft");
    fs::remove_file(pending).unwrap();
    let stage = source.store.prepare_protection(PASSWORD).unwrap();
    let branch = archive(&source)
        .join("revisions")
        .join(format!("{}.json", "f".repeat(64)));
    fs::write(&branch, b"new branch").unwrap();
    assert!(stage.verify_source().is_err());
    assert!(stage.commit(dir.path()).is_err());
    assert!(branch.is_file());
    fs::remove_file(branch).unwrap();
    let stage = source.store.prepare_protection(PASSWORD).unwrap();
    source.store.rename("log", None, "offline changes").unwrap();
    source
        .store
        .save(&Layout::capture(&source.file.maps))
        .unwrap();
    assert!(stage.commit(dir.path()).is_err());
    assert_eq!(
        Store::open(&path, None).unwrap().store.public_title("log"),
        Some("offline changes")
    );
}

#[test]
fn recovery_before_and_after_cas_never_retires_unverified_records() {
    let (dir, path, source) = fixture();
    let old = archive(&source);
    let clear = contents(&source);
    let stage = source.store.prepare_protection(PASSWORD).unwrap();
    assert!(stage.commit(&dir.path().join("missing-profile")).is_err());
    assert_eq!(contents(&Store::open(&path, None).unwrap()), clear);
    let stage = source.store.prepare_protection(PASSWORD).unwrap();
    let profile = dir.path();
    AFTER_SWITCH.set(true);
    let (_, pending) = stage.commit(profile).unwrap();
    AFTER_SWITCH.set(false);
    assert!(pending && old.exists());
    let file = Store::open(&path, Some(PASSWORD)).unwrap();
    assert!(file.store.protection_pending(profile));
    let sealed = fs::read_dir(archive(&file).join("objects"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let saved = fs::read(&sealed).unwrap();
    fs::write(&sealed, b"damaged").unwrap();
    assert!(file.store.finish_protection(profile).is_err());
    assert!(old.exists());
    fs::write(&sealed, saved).unwrap();
    let foreign = old.join("objects").join("important.txt");
    fs::write(&foreign, b"keep").unwrap();
    let first = fs::read_dir(old.join("revisions"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::remove_file(first).unwrap(); // interruption halfway through cleanup
    file.store.finish_protection(profile).unwrap();
    file.store.finish_protection(profile).unwrap();
    assert!(!file.store.protection_pending(profile));
    assert_eq!(fs::read(foreign).unwrap(), b"keep");
    assert_eq!(fs::read_dir(old.join("objects")).unwrap().count(), 1);
    assert_eq!(contents(&file), clear);
}

#[test]
fn merge_both_parents_detached_tip_and_repeated_chunks_survive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    let mut value =
        json!({"name":"workspace", "areas":[], "notes":[], MARKER: {"lineage":"4".repeat(64)}});
    let publish = |name: &str, data: &Value, mut parents: Vec<String>| {
        let mut v = data.clone();
        v["name"] = json!(name);
        parents.sort();
        let s = Snapshot::from_payload(&v.to_string(), None, Some(parents)).unwrap();
        s.publish(&path, None).unwrap();
        s.head
    };
    let root = publish("workspace", &value, vec![]);
    let part = "abc".repeat(16_384);
    value["large"] = json!([part, part, "part<>&"]);
    let a = publish("left", &value, vec![root.clone()]);
    let b = publish("right", &value, vec![root.clone()]);
    publish("not merged", &value, vec![root]);
    let mut parents = vec![a, b];
    parents.sort();
    let head = publish("workspace", &value, parents.clone());
    value[MARKER]["head"] = json!(head);
    value[MARKER]["parents"] = json!(parents);
    fs::write(&path, value.to_string()).unwrap();
    let source = Store::open(&path, None).unwrap();
    let (file, pending) = source
        .store
        .prepare_protection(PASSWORD)
        .unwrap()
        .commit(dir.path())
        .unwrap();
    assert!(!pending);
    let list = file
        .history
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .list()
        .unwrap();
    assert_eq!(list.revisions.len(), 4);
    assert_eq!(list.revisions[0].parents.len(), 2);
    assert_eq!(contents(&file)[0]["large"], value["large"]);
    assert_eq!(
        fs::read_dir(archive(&file).join("revisions"))
            .unwrap()
            .count(),
        5
    );
}

#[test]
fn adoption_requires_the_old_lineage_marker_and_a_common_ancestor() {
    let (_profile, _path, source) = fixture();
    let old = source.store.lineage().unwrap();
    let remote = source.store.prepare_protection(PASSWORD).unwrap();
    let client = tempfile::tempdir().unwrap();
    let path = client.path().join("Videron.space");
    for id in ["f".repeat(64), old.to_owned()] {
        let doc =
            json!({"name":"different workspace", "areas":[], "notes":[], MARKER:{"lineage":id}});
        fs::write(&path, doc.to_string()).unwrap();
        let local = Store::open(&path, None).unwrap();
        assert!(
            local
                .store
                .adopt_protection(PASSWORD, remote.staged().path())
                .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), doc.to_string());
    }
}

#[test]
fn cleanup_rejects_tampered_receipt_without_touching_either_graph() {
    let (dir, path, source) = fixture();
    let profile = dir.path();
    let old = archive(&source);
    let stage = source.store.prepare_protection(PASSWORD).unwrap();
    AFTER_SWITCH.set(true);
    let (file, pending) = stage.commit(profile).unwrap();
    AFTER_SWITCH.set(false);
    assert!(pending);
    let (receipt, _) = file.store.receipt(profile).unwrap();
    let data = fs::read(&receipt).unwrap();
    Envelope::parse(&data, vault::CLEANUP).unwrap();
    fs::write(&receipt, b"{}").unwrap();
    let reopened = Store::open(&path, Some(PASSWORD)).unwrap();
    assert!(reopened.store.finish_protection(profile).is_err());
    assert!(old.exists());
    assert_eq!(contents(&reopened).len(), 3);
    fs::write(&receipt, data).unwrap();
    reopened.store.finish_protection(profile).unwrap();
    assert!(!old.exists());
}

#[test]
fn retry_after_receipt_before_switch_uses_a_fresh_key_and_lineage() {
    let (dir, path, source) = fixture();
    let profile = dir.path();
    let old = archive(&source);
    let clear = contents(&source);
    let original = fs::read(&path).unwrap();
    let stage = source
        .store
        .prepare_protection("first-private-passphrase")
        .unwrap();
    let abandoned = stage.staged().lineage().unwrap().to_owned();
    BEFORE_SWITCH.set(true);
    let result = stage.commit(profile);
    BEFORE_SWITCH.set(false);
    assert_eq!(result.err(), Some(CHANGED));
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(old.exists());
    assert!(fs::read_dir(profile).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".pending")
    }));
    let reopened = Store::open(&path, None).unwrap();
    let (file, pending) = reopened
        .store
        .prepare_protection(PASSWORD)
        .unwrap()
        .commit(profile)
        .unwrap();
    assert!(!pending && !old.exists());
    assert_ne!(file.store.lineage().unwrap(), abandoned);
    assert!(!file.store.protection_pending(profile));
    assert_eq!(
        contents(&Store::open(&path, Some(PASSWORD)).unwrap()),
        clear
    );
}
