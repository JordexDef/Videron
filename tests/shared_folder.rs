//! Two independent desktops, simulated directory delivery. A provider may
//! replace the main pointer before or after it copies immutable records.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;
use videron_map::{
    save_layout::Layout,
    storage::{FolderPlan, OpenFile, SharedChoices, SharedConflict, SharedUpdate, Store},
    vault::{Envelope, Key, SPACE, SYNC},
};

const SPACE_PASSWORD: &str = "workspace-fixture-only";
const NOTE_PASSWORD: &str = "note-fixture-only";

struct Client(TempDir);

impl Client {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn main(&self) -> PathBuf {
        self.0.path().join("Videron.space")
    }
    fn archive(&self) -> PathBuf {
        self.0.path().join(".videron-sync")
    }
    fn records(&self, kind: &str) -> PathBuf {
        self.archive().join("a".repeat(64)).join(kind)
    }
    fn receive(&self, other: &Client) {
        deliver(&other.archive(), &self.archive());
    }
    fn replace_pointer(&self, other: &Client) {
        fs::copy(other.main(), self.main()).unwrap();
    }
    fn fork(&self) -> Self {
        let c = Self::new();
        c.receive(self);
        c.replace_pointer(self);
        c
    }
    fn open(&self) -> OpenFile {
        Store::open(&self.main(), None).unwrap()
    }
    fn bytes(&self) -> Vec<u8> {
        fs::read(self.main()).unwrap()
    }
    fn value(&self) -> Value {
        serde_json::from_slice(&self.bytes()).unwrap()
    }
    fn initial(encrypted: bool) -> Self {
        let client = Self::new();
        let data = json!({
            "name":"Test","areas":[],"_videronSync":{"lineage":"a".repeat(64)},
            "notes":[
                {"id":"a","title":"A","bodyVersion":1,"body":[],"tags":[],"links":["b"],"x":10,"y":20},
                {"id":"b","title":"B","bodyVersion":1,"body":[],"tags":[],"links":[],"x":90,"y":20}
            ],
            "extension":{"deep":null}
        });
        let bytes = if encrypted {
            Key::new(SPACE_PASSWORD)
                .unwrap()
                .seal(SPACE, "", &serde_json::to_vec(&data).unwrap())
                .unwrap()
        } else {
            json!({"format":"videron.space","version":1,"space":data,"vendor":"keep"}).to_string()
        };
        fs::write(client.main(), bytes).unwrap();
        let mut file = Store::open(&client.main(), encrypted.then_some(SPACE_PASSWORD)).unwrap();
        persist(&mut file);
        client
    }
}

fn deliver(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let out = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            deliver(&entry.path(), &out);
        } else if !out.exists() {
            fs::copy(entry.path(), out).unwrap();
        }
    }
}

fn layout(file: &OpenFile) -> Layout {
    Layout::capture(&file.file.maps)
}
fn change(file: &mut OpenFile, id: &str, text: &str) {
    file.store
        .edit_note(
            id,
            text,
            &[json!({"type":"paragraph","runs":[{"text":text}]})],
        )
        .unwrap();
}
fn persist(file: &mut OpenFile) {
    file.store.save(&layout(file)).unwrap();
}
fn check(file: &OpenFile, id: &str, text: &str) {
    let note = file.store.editor_note(id).unwrap();
    assert_eq!(note["title"], text);
    assert_eq!(note["plain"], text);
    assert_eq!(note["body"][0]["runs"][0]["text"], text);
}
#[test]
fn reading_a_shared_note_preserves_legacy_visits_and_does_not_publish_history() {
    let client = Client::new();
    let data = json!({
        "name":"Test","areas":[],"_videronSync":{"lineage":"a".repeat(64)},
        "notes":[{"id":"a","title":"A","opens":7,"bodyVersion":1,"body":[],"tags":[],"links":[],"x":10,"y":20}]
    });
    fs::write(client.main(), data.to_string()).unwrap();
    persist(&mut client.open());
    let initial = client.bytes();
    let count = |kind| fs::read_dir(client.records(kind)).unwrap().count();
    let (objects, versions) = (count("objects"), count("revisions"));
    for _ in 0..3 {
        let mut file = client.open();
        assert_eq!(file.store.editor_note("a").unwrap()["opens"], 7);
        assert!(!file.store.changed(&layout(&file)));
        assert!(file.store.flush(&layout(&file)).unwrap().is_none());
        assert!(matches!(
            file.store.sync_folder(&layout(&file), None),
            Ok(SharedUpdate::Current)
        ));
        assert_eq!(client.bytes(), initial);
        assert_eq!((count("objects"), count("revisions")), (objects, versions));
    }
    let mut file = client.open();
    change(&mut file, "a", "Edited");
    persist(&mut file);
    assert_eq!(client.open().store.editor_note("a").unwrap()["opens"], 7);
    assert_eq!(count("revisions"), versions + 1);
}

#[test]
fn burst_checkpoints_recover_only_the_latest_draft_and_publish_one_revision() {
    for encrypted in [false, true] {
        let client = Client::initial(encrypted);
        let open = || Store::open(&client.main(), encrypted.then_some(SPACE_PASSWORD)).unwrap();
        let count = |kind| fs::read_dir(client.records(kind)).unwrap().count();
        let counts = || (count("objects"), count("revisions"));
        let (objects, versions) = counts();
        {
            let mut file = open();
            for text in ["A1", "A12", "A123", "A1234", "A12345"] {
                change(&mut file, "a", text);
                file.store.checkpoint(&layout(&file)).unwrap();
                assert_eq!(counts(), (objects, versions));
            }
        }
        // Simulate interruption before the quiet period. Only the local
        // recovery journal has changed. A subsequent flush publishes once.
        let mut recovered = open();
        assert!(recovered.store.recovered());
        check(&recovered, "a", "A12345");
        recovered.store.flush(&layout(&recovered)).unwrap();
        assert_eq!(counts(), (objects + 1, versions + 1));
        let mut clean = open();
        check(&clean, "a", "A12345");
        clean.store.flush(&layout(&clean)).unwrap();
        assert_eq!(counts(), (objects + 1, versions + 1));
    }
}

fn apply(file: &OpenFile, choices: Option<&SharedChoices>) -> OpenFile {
    match file.store.sync_folder(&layout(file), choices).unwrap() {
        SharedUpdate::Applied(f) => *f,
        SharedUpdate::Current => panic!("missed peer revision"),
        SharedUpdate::Conflict(c) => panic!("unexpected conflict on {}", c.key),
    }
}
fn conflict(file: &OpenFile) -> SharedConflict {
    match file.store.sync_folder(&layout(file), None).unwrap() {
        SharedUpdate::Conflict(c) => c,
        _ => panic!("expected a choice before writing"),
    }
}

#[test]
fn offline_history_survives_provider_overwriting_main_and_restart() {
    let a = Client::initial(false);
    let b = a.fork();
    let mut left = a.open();
    let mut right = b.open();
    change(&mut left, "a", "Первый компьютер");
    persist(&mut left);
    change(&mut right, "b", "Second computer");
    persist(&mut right);
    let head_a = a.value()["space"]["_videronSync"]["head"].clone();
    let head_b = b.value()["space"]["_videronSync"]["head"].clone();
    drop((left, right));
    // The provider won the race to replace A's pointer. Its unsent edit
    // remains discoverable in the local archive even across a restart.
    a.receive(&b);
    a.replace_pointer(&b);
    let merged = apply(&a.open(), None);
    let doc = a.value();
    let parents = doc["space"]["_videronSync"]["parents"].as_array().unwrap();
    assert!(parents.contains(&head_a) && parents.contains(&head_b) && parents.len() == 2);
    assert_eq!(doc["vendor"], "keep");
    assert_eq!(doc["space"]["extension"], json!({"deep":null}));
    check(&merged, "a", "Первый компьютер");
    check(&merged, "b", "Second computer");
    b.receive(&a);
    let synced = apply(&b.open(), None);
    assert_eq!(a.value(), b.value());
    let bytes = b.bytes();
    assert!(matches!(
        synced.store.sync_folder(&layout(&synced), None),
        Ok(SharedUpdate::Current)
    ));
    assert_eq!(bytes, b.bytes());
    for path in [a, b] {
        let f = path.open();
        check(&f, "a", "Первый компьютер");
        check(&f, "b", "Second computer");
        assert_eq!(f.store.editor_note("a").unwrap()["links"], json!(["b"]));
    }
}

#[test]
fn same_file_two_editors_and_stale_commit_preserve_both_drafts() {
    let c = Client::initial(false);
    let mut a = c.open();
    let mut b = c.open();
    change(&mut a, "a", "from A");
    persist(&mut a);
    change(&mut b, "b", "from B");
    let FolderPlan::Ready(plan) = b.store.plan_folder(&layout(&b), None).unwrap() else {
        panic!("no merge");
    };
    change(&mut a, "a", "newer from A");
    persist(&mut a);
    let bytes = c.bytes();
    assert!(plan.commit().is_err());
    assert_eq!(bytes, c.bytes());
    check(&b, "b", "from B");
    let b = apply(&b, None);
    check(&b, "a", "newer from A");
    check(&b, "b", "from B");
    let a = apply(&a, None);
    check(&a, "b", "from B");
    check(&c.open(), "a", "newer from A");
}

#[test]
fn new_checkpoint_while_sync_is_preparing_survives_stale_commit_and_restart() {
    let a = Client::initial(false);
    let b = a.fork();
    let mut left = a.open();
    let mut right = b.open();
    change(&mut right, "b", "incoming");
    persist(&mut right);
    a.receive(&b);
    change(&mut left, "a", "before");
    left.store.checkpoint(&layout(&left)).unwrap();
    let FolderPlan::Ready(plan) = left.store.plan_folder(&layout(&left), None).unwrap() else {
        panic!("no merge")
    };
    change(&mut left, "a", "typed during sync");
    left.store.checkpoint(&layout(&left)).unwrap();
    let before = a.bytes();
    assert!(plan.commit().is_err());
    assert_eq!(a.bytes(), before);
    drop(left);
    let recovered = a.open();
    check(&recovered, "a", "typed during sync");
    let merged = apply(&recovered, None);
    check(&merged, "a", "typed during sync");
    check(&merged, "b", "incoming");
    b.receive(&a);
    check(&apply(&right, None), "a", "typed during sync");
}

#[test]
fn conflict_requires_current_choices_and_keeps_nonconflicting_edits() {
    for remote in [false, true] {
        let a = Client::initial(false);
        let b = a.fork();
        let mut left = a.open();
        let mut right = b.open();
        change(&mut left, "a", "local");
        change(&mut right, "a", "peer");
        change(&mut right, "b", "unrelated");
        persist(&mut left);
        persist(&mut right);
        a.receive(&b);
        let before = a.bytes();
        let first = conflict(&left);
        assert_eq!(first.key, "note:a");
        assert_eq!(first.count, 1);
        assert!(first.local.contains("local") && first.remote.contains("peer"));
        assert_eq!(a.bytes(), before);
        // Only a new immutable revision arrives. The working file is unchanged.
        change(&mut right, "a", "peer latest");
        persist(&mut right);
        a.receive(&b);
        assert!(
            left.store
                .sync_folder(&layout(&left), Some(&first.choose(remote)))
                .is_err()
        );
        assert_eq!(before, a.bytes());
        let next = conflict(&left);
        assert!(next.remote.contains("peer latest"));
        let selected = apply(&left, Some(&next.choose(remote)));
        b.receive(&a);
        let updated = apply(&right, None);
        for f in [selected, updated, a.open(), b.open()] {
            check(&f, "a", if remote { "peer latest" } else { "local" });
            check(&f, "b", "unrelated");
        }
    }
}

#[test]
fn incomplete_delivery_and_corrupt_records_never_replace_working_copy() {
    for kind in ["objects", "revisions"] {
        let a = Client::initial(false);
        let b = a.fork();
        let mut left = a.open();
        let mut right = b.open();
        change(&mut left, "a", "offline");
        persist(&mut left);
        change(&mut right, "b", "delayed");
        persist(&mut right);
        let new_record = fs::read_dir(b.records(kind))
            .unwrap()
            .map(|r| r.unwrap().file_name())
            .find(|name| !a.records(kind).join(name).exists())
            .unwrap();
        let path = a.records(kind).join(new_record);
        a.receive(&b);
        let data = fs::read(&path).unwrap();
        let before = a.bytes();
        fs::remove_file(&path).unwrap();
        // A missing object is detectable once its revision has arrived.
        // Without any new revision the peer simply has nothing to apply.
        if kind == "objects" {
            assert!(left.store.sync_folder(&layout(&left), None).is_err());
        } else {
            assert!(matches!(
                left.store.sync_folder(&layout(&left), None),
                Ok(SharedUpdate::Current)
            ));
        }
        assert_eq!(a.bytes(), before);
        fs::write(&path, b"{}").unwrap();
        assert!(left.store.sync_folder(&layout(&left), None).is_err());
        assert_eq!(a.bytes(), before);
        check(&left, "a", "offline");
        fs::write(&path, data).unwrap();
        let fresh = apply(&left, None);
        check(&fresh, "a", "offline");
        check(&fresh, "b", "delayed");
    }
}

#[test]
fn encrypted_workspace_merges_offline_edits_without_plaintext_files_or_nonce_churn() {
    let a = Client::initial(true);
    let b = a.fork();
    let open = |c: &Client| Store::open(&c.main(), Some(SPACE_PASSWORD)).unwrap();
    let mut left = open(&a);
    let mut right = open(&b);
    change(&mut left, "a", "private-local");
    change(&mut right, "b", "private-peer");
    persist(&mut left);
    persist(&mut right);
    a.receive(&b);
    let merged = apply(&left, None);
    b.receive(&a);
    b.replace_pointer(&a);
    let bytes = b.bytes();
    let peer = apply(&right, None);
    assert_eq!(b.bytes(), bytes);
    assert!(Store::open(&a.main(), None).is_err());
    for f in [merged, peer, open(&a), open(&b)] {
        check(&f, "a", "private-local");
        check(&f, "b", "private-peer");
        assert!(f.store.encrypted());
    }
    for client in [a, b] {
        Envelope::parse(&client.bytes(), SPACE).unwrap();
        for kind in ["objects", "revisions"] {
            for file in fs::read_dir(client.records(kind)).unwrap() {
                let record = fs::read_to_string(file.unwrap().path()).unwrap();
                assert!(!record.contains("private-"));
                Envelope::parse(record.as_bytes(), SYNC).unwrap();
            }
        }
    }
}

#[test]
fn protected_note_conflict_hides_both_previews_even_when_peer_is_plaintext() {
    let a = Client::initial(false);
    let b = a.fork();
    let mut left = a.open();
    let mut right = b.open();
    change(&mut left, "a", "hidden text");
    let left = left
        .store
        .protect_note("a", NOTE_PASSWORD, &layout(&left))
        .unwrap();
    change(&mut right, "a", "old public version");
    persist(&mut right);
    a.receive(&b);
    let problem = conflict(&left);
    assert!(problem.comparison.rows.is_empty());
    for preview in [&problem.local, &problem.remote] {
        for forbidden in [
            "hidden text",
            "old public version",
            "videron.note",
            NOTE_PASSWORD,
        ] {
            assert!(!preview.contains(forbidden));
        }
    }
    let fresh = apply(&left, Some(&problem.choose(false)));
    b.receive(&a);
    let peer = apply(&right, None);
    for f in [fresh, peer, b.open()] {
        assert!(f.store.editor_note("a").is_none());
        let note = f.store.unlock("a", NOTE_PASSWORD).unwrap();
        assert_eq!(note.editor_note().unwrap()["plain"], "hidden text");
    }
}

#[test]
fn out_of_order_main_pointer_retries_delayed_objects_and_ignores_a_stale_rollback() {
    let a = Client::initial(false);
    let b = a.fork();
    let left = a.open();
    let mut right = b.open();
    let old = a.bytes();
    change(&mut right, "a", "latest revision");
    persist(&mut right);
    let latest = b.value();
    // The main file arrives before the revision. Do not repair it from
    // an older graph and thereby erase a legitimate newer pointer.
    a.replace_pointer(&b);
    assert!(left.store.sync_folder(&layout(&left), None).is_err());
    assert_eq!(a.value(), latest);
    a.receive(&b);
    let left = apply(&left, None);
    check(&left, "a", "latest revision");
    // A provider can redeliver the previous pointer even after both
    // clients have advanced. Re-publish the known tip without a new fork.
    fs::write(a.main(), old).unwrap();
    let restored = apply(&left, None);
    check(&restored, "a", "latest revision");
    assert_eq!(a.value(), latest);
    assert_eq!(fs::read_dir(a.records("revisions")).unwrap().count(), 2);
}

#[test]
fn two_offline_edits_to_a_sealed_note_remain_opaque_and_unlock_after_selection() {
    let a = Client::initial(false);
    let file = a.open();
    let mut left = file
        .store
        .protect_note("a", NOTE_PASSWORD, &layout(&file))
        .unwrap();
    let b = a.fork();
    let mut right = b.open();
    let private_edit = |f: &mut OpenFile, text: &str| {
        let mut current = f.store.unlock("a", NOTE_PASSWORD).unwrap();
        f.store
            .edit_private_note(
                &mut current,
                text,
                &[json!({"type":"paragraph","runs":[{"text":text}]})],
            )
            .unwrap();
        persist(f);
    };
    private_edit(&mut left, "secret-A");
    private_edit(&mut right, "secret-B");
    a.receive(&b);
    let choice = conflict(&left);
    assert_eq!(choice.key, "note:a");
    for label in [&choice.local, &choice.remote] {
        assert!(!label.contains("secret-") && !label.contains("videron.note"));
    }
    let _ = apply(&left, Some(&choice.choose(true)));
    b.receive(&a);
    let _ = apply(&right, None);
    for c in [a, b] {
        assert!(!String::from_utf8(c.bytes()).unwrap().contains("secret-"));
        for entry in fs::read_dir(c.records("objects")).unwrap() {
            let contents = fs::read_to_string(entry.unwrap().path()).unwrap();
            assert!(!contents.contains("secret-"));
        }
        let file = c.open();
        assert!(file.store.editor_note("a").is_none());
        let note = file.store.unlock("a", NOTE_PASSWORD).unwrap();
        assert_eq!(note.editor_note().unwrap()["title"], "secret-B");
        assert_eq!(note.editor_note().unwrap()["plain"], "secret-B");
    }
}

#[test]
fn old_portable_file_joins_only_after_explicit_initialization() {
    for password in [None, Some(SPACE_PASSWORD)] {
        let c = Client::new();
        let data = json!({"name":"Portable","notes":[],"areas":[]});
        let content = if let Some(password) = password {
            Key::new(password)
                .unwrap()
                .seal(SPACE, "", data.to_string().as_bytes())
                .unwrap()
        } else {
            json!({"format":"videron.space","version":1,"space":data}).to_string()
        };
        fs::write(c.main(), content).unwrap();
        let f = Store::open(&c.main(), password).unwrap();
        assert!(f.store.can_start_history());
        assert!(matches!(
            f.store.sync_folder(&layout(&f), None).unwrap(),
            SharedUpdate::Current
        ));
        assert!(!c.archive().exists());
        let FolderPlan::Ready(plan) = f.store.start_history(&layout(&f)).unwrap() else {
            panic!()
        };
        assert!(!c.archive().exists());
        let next = plan.commit().unwrap();
        assert!(next.store.shared_folder());
        assert!(!next.store.can_start_history());
        let copy = c.fork();
        let other = Store::open(&copy.main(), password).unwrap();
        assert!(matches!(
            other.store.sync_folder(&layout(&other), None).unwrap(),
            SharedUpdate::Current
        ));
        assert_eq!(
            other
                .history
                .unwrap()
                .unwrap()
                .list()
                .unwrap()
                .revisions
                .len(),
            1
        );
    }
}

#[test]
fn simultaneous_offline_merges_converge_without_new_revisions_on_each_restart() {
    let a = Client::initial(false);
    let b = a.fork();
    for round in 1..=5 {
        let mut left = a.open();
        let mut right = b.open();
        let title_a = format!("Client A, round {round}");
        let title_b = format!("Client B, round {round}");
        change(&mut left, "a", &title_a);
        change(&mut right, "b", &title_b);
        persist(&mut left);
        persist(&mut right);
        // Both readers receive both branches before either sees a merged head.
        a.receive(&b);
        b.receive(&a);
        let one = apply(&left, None);
        let two = apply(&right, None);
        for f in [one, two] {
            check(&f, "a", &title_a);
            check(&f, "b", &title_b);
        }
        a.receive(&b);
        b.receive(&a);
        assert_eq!(a.value(), b.value());
        for client in [&a, &b] {
            let f = client.open();
            let stable = client.bytes();
            assert!(matches!(
                f.store.sync_folder(&layout(&f), None).unwrap(),
                SharedUpdate::Current
            ));
            assert_eq!(client.bytes(), stable);
            check(&f, "a", &title_a);
            check(&f, "b", &title_b);
        }
    }
}

#[test]
fn conflicting_resolutions_made_offline_require_a_fresh_choice() {
    let a = Client::initial(false);
    let b = a.fork();
    let mut left = a.open();
    let mut right = b.open();
    change(&mut left, "a", "Alpha");
    change(&mut right, "a", "Beta");
    persist(&mut left);
    persist(&mut right);
    a.receive(&b);
    b.receive(&a);
    let one = apply(&left, Some(&conflict(&left).choose(false)));
    let two = apply(&right, Some(&conflict(&right).choose(false)));
    check(&one, "a", "Alpha");
    check(&two, "a", "Beta");
    a.receive(&b);
    b.receive(&a);
    let next = conflict(&one);
    assert!(next.local.contains("Alpha") && next.remote.contains("Beta"));
    let other = conflict(&two);
    assert!(other.local.contains("Beta") && other.remote.contains("Alpha"));
    let resolved = apply(&one, Some(&next.choose(true)));
    b.receive(&a);
    let peer = apply(&two, None);
    for f in [resolved, peer, a.open(), b.open()] {
        check(&f, "a", "Beta");
    }
    assert_eq!(a.value(), b.value());
}

#[test]
fn previous_decision_is_editable_without_publishing_or_reusing_stale_choices() {
    for encrypted in [false, true] {
        let a = Client::initial(encrypted);
        let b = a.fork();
        let open =
            |c: &Client| Store::open(&c.main(), encrypted.then_some(SPACE_PASSWORD)).unwrap();
        let (mut left, mut right) = (open(&a), open(&b));
        for id in ["a", "b"] {
            change(&mut left, id, &format!("local {id}"));
            change(&mut right, id, &format!("remote {id}"));
        }
        persist(&mut left);
        persist(&mut right);
        a.receive(&b);
        let before = a.bytes();
        let first = conflict(&left);
        assert!(first.previous().is_none());
        let next = |choices: SharedChoices| {
            let SharedUpdate::Conflict(c) = left
                .store
                .sync_folder(&layout(&left), Some(&choices))
                .unwrap()
            else {
                panic!("premature commit")
            };
            c
        };
        let mut second = next(first.choose(false));
        second.select(false);
        assert_eq!(second.position(), 1);
        let mut again = next(second.previous().unwrap());
        assert_eq!(again.selected(), Some(false));
        assert_eq!(again.key, first.key);
        again.select(true);
        let reviewed = next(again.choose(true));
        assert_eq!(reviewed.selected(), Some(false));
        assert_eq!(reviewed.key, second.key);
        assert_eq!(a.bytes(), before);
        let selected = apply(&left, Some(&reviewed.choose(false)));
        b.receive(&a);
        let peer = apply(&right, None);
        for f in [selected, peer, open(&a), open(&b)] {
            check(&f, "a", "remote a");
            check(&f, "b", "local b");
        }
    }
}

// Original Go workspacestore/testdata/v0.50.0-history.zip. Keep the
// compressed fixture exact even on checkouts with automatic CRLF conversion.
#[cfg(feature = "desktop")]
#[test]
fn go_050_history_is_a_common_parent_after_both_desktops_edit_offline() {
    use base64::prelude::*;
    let bytes = BASE64_STANDARD
        .decode(include_str!("../fixtures/history-v0500.zip.b64").trim())
        .unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(zip.len(), 7);
    let a = Client::new();
    zip.extract(a.0.path()).unwrap();
    let initial = a.value();
    let marker = &initial["space"]["_videronSync"];
    let head = &marker["head"];
    assert_eq!(marker["parents"].as_array().unwrap().len(), 1);
    let b = a.fork();
    for (client, id, text) in [(&a, "one", "Первая правка"), (&b, "two", "Second change")]
    {
        let mut opened = client.open();
        assert_eq!(
            opened.store.editor_note("one").unwrap()["title"],
            "Saved by v0.50.0"
        );
        change(&mut opened, id, text);
        persist(&mut opened);
        assert_eq!(
            client.value()["space"]["_videronSync"]["parents"],
            json!([head])
        );
    }
    let parents = [&a, &b].map(|c| c.value()["space"]["_videronSync"]["head"].clone());
    a.receive(&b);
    a.replace_pointer(&b);
    let merged = apply(&a.open(), None);
    let doc = a.value();
    let actual = doc["space"]["_videronSync"]["parents"].as_array().unwrap();
    assert_eq!(actual.len(), 2);
    assert!(parents.iter().all(|p| actual.contains(p)));
    b.receive(&a);
    let peer = apply(&b.open(), None);
    assert_eq!(doc, b.value());
    for f in [merged, peer, a.open(), b.open()] {
        check(&f, "one", "Первая правка");
        check(&f, "two", "Second change");
        assert!(matches!(
            f.store.sync_folder(&layout(&f), None),
            Ok(SharedUpdate::Current)
        ));
    }
}

#[test]
fn legacy_twins_share_the_go_lineage_and_a_standalone_copy_can_continue() {
    use sha2::{Digest, Sha256};
    let [a, b, copy] = std::array::from_fn(|_| Client::new());
    let mut doc = Client::initial(false).value();
    doc["space"].as_object_mut().unwrap().remove("_videronSync");
    let bytes = serde_json::to_vec_pretty(&doc).unwrap();
    let lineage: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    for client in [&a, &b] {
        fs::write(client.main(), &bytes).unwrap();
        let file = client.open();
        assert!(!client.archive().exists());
        let FolderPlan::Ready(plan) = file.store.start_history(&layout(&file)).unwrap() else {
            panic!()
        };
        plan.commit().unwrap();
        assert_eq!(client.value()["space"]["_videronSync"]["lineage"], lineage);
    }
    assert_eq!(a.value(), b.value());
    let mut first = a.open();
    change(&mut first, "a", "One");
    persist(&mut first);
    copy.replace_pointer(&a);
    assert!(!copy.archive().exists());
    let mut standalone = copy.open();
    check(&standalone, "a", "One");
    change(&mut standalone, "b", "Two");
    persist(&mut standalone);
    let reopened = copy.open();
    check(&reopened, "a", "One");
    check(&reopened, "b", "Two");
    assert_eq!(copy.value()["space"]["_videronSync"]["lineage"], lineage);
    assert!(copy.archive().join(&lineage).join("revisions").is_dir());
}
