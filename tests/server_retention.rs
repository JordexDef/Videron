#![cfg(feature = "server")]
//! Run alone against a fresh tools/server-test.ps1 loopback fixture.
//! The default and Studio slots must both be empty.
use std::{
    env,
    net::SocketAddr,
    path::{Path, PathBuf},
};
use tempfile::tempdir;
use videron_map::{
    save_layout::Layout,
    storage::{OpenFile, SharedUpdate, Store},
    sync_server::{
        self, Error,
        project::{Cache, Cancel, Link, Project},
    },
};

fn fixture() -> String {
    let control = PathBuf::from(env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    assert_eq!(control.file_name().unwrap(), "command");
    assert_eq!(
        control
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(".local/server-test")
            .canonicalize()
            .unwrap(),
    );
    let url = env::var("VIDERON_SERVER_URL").unwrap();
    let socket: SocketAddr = url.strip_prefix("https://").unwrap().parse().unwrap();
    assert!(socket.ip().is_loopback() && socket.port() != 0);
    url
}

fn records(store: &Store) -> Vec<(String, Vec<u8>)> {
    let files = store.server_files().unwrap();
    let mut snapshot = vec![("Videron.space".into(), files.main().unwrap().to_vec())];
    for path in files.list().unwrap() {
        let bytes = files.read(&path).unwrap().to_vec();
        snapshot.push((path, bytes));
    }
    snapshot.sort();
    snapshot
}

fn change(file: &mut OpenFile, id: &str, title: &str) {
    file.store.rename(id, None, title).unwrap();
    file.store.save(&Layout::capture(&file.file.maps)).unwrap();
}

fn apply(file: &mut OpenFile) {
    let layout = Layout::capture(&file.file.maps);
    match file.store.sync_folder(&layout, None).unwrap() {
        SharedUpdate::Applied(f) => *file = *f,
        _ => panic!("expected a fast-forward to the other client's edit"),
    }
}

fn recent(link: &Link, id: &str, newest: usize) -> OpenFile {
    let file = Store::open(link.path(), None).unwrap();
    assert_eq!(file.store.verify_history().unwrap(), Store::HISTORY_DEPTH);
    assert_eq!(file.store.current_space().notes, 1);
    let history = file.history.as_ref().unwrap().as_ref().unwrap();
    let list = history.list().unwrap();
    assert!(list.warning.is_none());
    assert_eq!(list.revisions.len(), Store::HISTORY_DEPTH);
    assert!(list.revisions.last().unwrap().parents.is_empty());
    for (offset, revision) in list.revisions.iter().enumerate() {
        let doc: serde_json::Value =
            serde_json::from_str(&history.read(revision).unwrap()).unwrap();
        assert_eq!(doc["notes"][0]["id"], id);
        assert_eq!(doc["notes"][0]["title"], format!("v{}", newest - offset));
    }
    file
}

#[test]
#[ignore = "requires a fresh disposable tools/server-test.ps1 loopback fixture"]
fn two_clients_keep_recent_history() {
    let url = fixture();
    let password = zeroize::Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let (a, b, local) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let first = sync_server::login(a.path(), &url, &password, false, None).unwrap();
    let second = sync_server::login(b.path(), &url, &password, false, None).unwrap();
    let studio = "a".repeat(64);
    for client in [&first, &second] {
        assert_eq!(client.tls.pin, env::var("VIDERON_SERVER_PIN").unwrap());
        assert!(client.access.can_edit_catalog());
        assert_eq!(client.projects.len(), 2);
        assert!(client.projects[0].id.is_empty());
        assert_eq!(client.projects[1].id, studio);
    }
    let old_a = Project::new(a.path(), &first.access, "", Cancel::default());
    let old_b = Project::new(b.path(), &second.access, "", Cancel::default());
    let new_a = Project::new(a.path(), &first.access, &studio, Cancel::default());
    let new_b = Project::new(b.path(), &second.access, &studio, Cancel::default());
    assert!(old_a.open().unwrap().is_none());
    assert!(new_a.open().unwrap().is_none());

    // First publish of a long, unbound folder never rebinds or trims the original.
    let path = local.path().join("Videron.space");
    let empty = Store::create_workspace(&path, "Long", None).unwrap();
    let mut source = empty
        .store
        .create_note("v0", "small", None, 0., 0.)
        .unwrap();
    let id = source.file.maps[0].scene.nodes[0].id.clone();
    let last = Store::HISTORY_DEPTH + 3;
    for n in 1..=last {
        change(&mut source, &id, &format!("v{n}"));
    }
    assert!(source.store.verify_history().unwrap() > Store::HISTORY_DEPTH);
    let original = records(&source.store);
    let (la, stats) = old_a
        .publish(&source.store, &Layout::capture(&source.file.maps))
        .unwrap();
    assert_ne!(la.path(), path);
    assert!(Link::local_for(a.path(), &source.store).unwrap().is_none());
    let mut alice = recent(&la, &id, last);
    assert_ne!(
        source.store.server_files().unwrap().lineage(),
        alice.store.server_files().unwrap().lineage()
    );
    assert_eq!(stats.uploaded, records(&alice.store).len());
    assert_eq!(records(&source.store), original);
    let mut ca = Cache::default();
    old_a.exchange(&la, &alice.store, &mut ca).unwrap();
    assert!(ca.confirmed(&alice.store));
    assert_eq!(ca.versions(&la), Some(Store::HISTORY_DEPTH));

    let lb = old_b.open().unwrap().unwrap();
    let mut bob = recent(&lb, &id, last);
    let mut cb = Cache::default();
    old_b.exchange(&lb, &bob.store, &mut cb).unwrap();
    assert!(cb.confirmed(&bob.store));
    assert_eq!(cb.versions(&lb), Some(Store::HISTORY_DEPTH));

    // Neither unpublished work nor a stale peer may seed the other project.
    let title = format!("v{}", last + 1);
    change(&mut alice, &id, &title);
    let layout = Layout::capture(&alice.file.maps);
    assert!(!ca.confirmed(&alice.store));
    assert!(matches!(
        new_a.publish_recent(&la, &alice.store, &layout, None),
        Err(Error::Changed)
    ));
    old_a.exchange(&la, &alice.store, &mut ca).unwrap();
    assert!(ca.confirmed(&alice.store));
    assert_eq!(ca.versions(&la), Some(Store::HISTORY_DEPTH));
    assert!(matches!(
        new_b.publish_recent(&lb, &bob.store, &Layout::capture(&bob.file.maps), None),
        Err(Error::Changed)
    ));
    assert!(new_b.open().unwrap().is_none());
    assert!(matches!(
        old_a.publish_recent(&la, &alice.store, &layout, None),
        Err(Error::Space)
    ));

    // Start the next generation only in the empty slot. The old project
    // remains live, including an offline peer which has not caught up yet.
    let before = records(&alice.store);
    let (next, _) = new_a
        .publish_recent(&la, &alice.store, &layout, None)
        .unwrap();
    let fork = recent(&next, &id, last + 1);
    assert_ne!(
        alice.store.server_files().unwrap().lineage(),
        fork.store.server_files().unwrap().lineage()
    );
    assert_eq!(records(&alice.store), before);
    let mut cc = Cache::default();
    new_a.exchange(&next, &fork.store, &mut cc).unwrap();
    assert!(cc.confirmed(&fork.store));
    assert_eq!(cc.versions(&next), Some(Store::HISTORY_DEPTH));
    assert_eq!(cc.versions(&la), None);
    let peer = new_b.open().unwrap().unwrap();
    recent(&peer, &id, last + 1);

    old_b.exchange(&lb, &bob.store, &mut cb).unwrap();
    apply(&mut bob);
    assert_eq!(bob.store.public_title(&id), Some(title.as_str()));
    change(&mut bob, &id, "only on the old branch");
    old_b.exchange(&lb, &bob.store, &mut cb).unwrap();
    old_a.exchange(&la, &alice.store, &mut ca).unwrap();
    apply(&mut alice);
    assert_eq!(
        alice.store.public_title(&id),
        Some("only on the old branch")
    );
    old_a.exchange(&la, &alice.store, &mut ca).unwrap();
    assert_eq!(alice.store.verify_history().unwrap(), Store::HISTORY_DEPTH);
    let idle = new_a.exchange(&next, &fork.store, &mut cc).unwrap();
    assert_eq!(idle.sent + idle.received, 0);
    assert_eq!(fork.store.public_title(&id), Some(title.as_str()));
    assert_eq!(records(&source.store), original);
}

fn rolling(password: Option<&str>, conflict: bool) {
    let url = fixture();
    let secret = zeroize::Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let (a, b, local, c) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let first = sync_server::login(a.path(), &url, &secret, false, None).unwrap();
    let second = sync_server::login(b.path(), &url, &secret, false, None).unwrap();
    let pa = Project::new(a.path(), &first.access, "", Cancel::default());
    let pb = Project::new(b.path(), &second.access, "", Cancel::default());
    let pc = Project::new(c.path(), &second.access, "", Cancel::default());
    let mut origin =
        Store::create_workspace(&local.path().join("Videron.space"), "Demo", password).unwrap();
    for (n, title) in ["First", "Second"].iter().enumerate() {
        origin = origin
            .store
            .create_note(title, "small", None, n as f32 * 100., 0.)
            .unwrap();
    }
    let ids: Vec<_> = origin.file.maps[0]
        .scene
        .nodes
        .iter()
        .map(|n| n.id.clone())
        .collect();
    let (la, _) = pa
        .publish(&origin.store, &Layout::capture(&origin.file.maps))
        .unwrap();
    let lb = pb.open().unwrap().unwrap();
    let mut alice = Store::open(la.path(), password).unwrap();
    let mut bob = Store::open(lb.path(), password).unwrap();
    let (mut ca, mut cb) = (Cache::default(), Cache::default());
    pa.exchange(&la, &alice.store, &mut ca).unwrap();
    pb.exchange(&lb, &bob.store, &mut cb).unwrap();
    let offline = &ids[usize::from(!conflict)];
    change(&mut bob, offline, "offline");
    let before = records(&bob.store);
    // A long offline gap in both directions. Exercise cold discovery, a
    // many-record cut, and a second cut in an incremental exchange.
    for i in 0..68 {
        change(&mut alice, &ids[0], &format!("v{i}"));
    }
    pa.exchange(&la, &alice.store, &mut ca).unwrap();
    assert_eq!(alice.store.verify_history().unwrap(), 64);
    change(&mut alice, &ids[0], "last");
    pa.exchange(&la, &alice.store, &mut ca).unwrap();
    assert_eq!(ca.versions(&la), Some(64));
    assert_eq!(alice.store.verify_history().unwrap(), 64);
    // Re-open to invalidate the selection token of the old working file.
    let checked = Store::open(la.path(), password).unwrap();
    let list = checked
        .history
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .list()
        .unwrap();
    assert_eq!(list.revisions.len(), 64);
    assert!(list.warning.is_none());
    assert_eq!(list.revisions.last().unwrap().parents.len(), 0);
    let pulled = pb.exchange(&lb, &bob.store, &mut cb).unwrap();
    assert_eq!(pulled.uploaded, 0);
    assert!(!cb.confirmed(&bob.store));
    assert!(before.iter().all(|pair| records(&bob.store).contains(pair)));
    // A restart while a merge is pending must preserve the shared base.
    bob = Store::open(lb.path(), password).unwrap();
    if conflict {
        let layout = Layout::capture(&bob.file.maps);
        let SharedUpdate::Conflict(case) = bob.store.sync_folder(&layout, None).unwrap() else {
            panic!("expected conflict")
        };
        assert!(case.local.contains("offline") && case.remote.contains("last"));
        let SharedUpdate::Applied(result) = bob
            .store
            .sync_folder(&layout, Some(&case.choose(false)))
            .unwrap()
        else {
            panic!("choice")
        };
        bob = *result;
    } else {
        apply(&mut bob);
        assert_eq!(bob.store.public_title(&ids[0]), Some("last"));
    }
    assert_eq!(bob.store.public_title(offline), Some("offline"));
    cb = Cache::default();
    let pushed = pb.exchange(&lb, &bob.store, &mut cb).unwrap();
    assert!(cb.confirmed(&bob.store));
    assert!(pushed.uploaded > 0 && pushed.uploaded < 8);
    assert_eq!(bob.store.verify_history().unwrap(), 64);
    pa.exchange(&la, &alice.store, &mut ca).unwrap();
    apply(&mut alice);
    assert_eq!(alice.store.public_title(offline), Some("offline"));
    pa.exchange(&la, &alice.store, &mut ca).unwrap();
    assert_eq!(alice.store.verify_history().unwrap(), 64);
    assert_eq!(ca.versions(&la), Some(64));
    let lc = pc.open().unwrap().unwrap();
    let mut third = Store::open(lc.path(), password).unwrap();
    if password.is_some() {
        apply(&mut third);
    }
    assert_eq!(third.store.public_title(offline), Some("offline"));
    assert_eq!(third.store.verify_history().unwrap(), 64);
    let t = pc
        .exchange(&lc, &third.store, &mut Cache::default())
        .unwrap();
    assert_eq!(t.uploaded + t.downloaded, 0);
}

#[test]
#[ignore = "fresh loopback fixture only"]
fn rolling_merge_after_offline_gap() {
    rolling(None, false)
}

#[test]
#[ignore = "fresh loopback fixture only"]
fn rolling_conflict_encrypted() {
    rolling(Some("disposable-test-103"), true)
}
