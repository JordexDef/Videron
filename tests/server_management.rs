#![cfg(feature = "server")]
//! Destructive catalogue operations run only on a fresh tools/server-test.ps1 fixture.
//! Use a separate fixture from server_projects because this test retires the default slot.
use std::{env, fs, path::Path, thread, time::Duration};
use tempfile::tempdir;
use videron_map::{
    profile::Profile,
    save_layout::Layout,
    storage::{OpenFile, SharedUpdate, Store},
    sync_server::{
        self, Access, Error, Project,
        project::{
            Cache, Cancel, Checkout as Open, Choice, Link, Project as Checkout, relocate,
            remove_local,
        },
        remote::Remote,
    },
};

fn listener(control: &Path, mode: &str) {
    fs::write(control, mode).unwrap();
    for _ in 0..250 {
        if fs::read_to_string(control.with_extension("state"))
            .as_deref()
            .ok()
            == Some(mode)
        {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("loopback listener failed to enter {mode}");
}

fn apply(file: &mut OpenFile) {
    let layout = Layout::capture(&file.file.maps);
    match file.store.sync_folder(&layout, None).unwrap() {
        SharedUpdate::Applied(result) => *file = *result,
        SharedUpdate::Current => (),
        SharedUpdate::Conflict(_) => panic!("independent additions must not conflict"),
    }
}

fn reopened(link: &Link, password: Option<&str>, notes: usize) -> OpenFile {
    if password.is_some() {
        assert!(matches!(
            Store::open(link.path(), None),
            Err(videron_map::storage::LOCKED)
        ));
    }
    let file = Store::open(link.path(), password).unwrap();
    assert_eq!(file.store.current_space().notes, notes);
    file
}

// Exercise the interactive checkout with its own profile, including a
// detached copy that has never sent its most recent revision.
fn check_working_copies(access: &Access, id: &str, password: Option<&str>) {
    let home = tempdir().unwrap();
    let dir = home.path();
    let project = Checkout::new(dir, access, id, Cancel::default());
    let mut profile = Profile::load_in(dir).unwrap();
    let (a, b, foreign) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let alien =
        Store::create_workspace(&foreign.path().join("Videron.space"), "Local", password).unwrap();
    let unrelated = fs::read(alien.store.path()).unwrap();
    profile
        .activate(alien.store.path(), password.is_some())
        .unwrap();
    let first = project.open_in(Some(a.path())).unwrap().unwrap();
    profile.activate(first.path(), password.is_some()).unwrap();
    let original = fs::read(first.path()).unwrap();
    assert!(matches!(project.checkout(Choice::Default), Ok(Open::Ready(l)) if l == first));
    let second = project.open_in(Some(b.path())).unwrap().unwrap();
    profile.activate(second.path(), password.is_some()).unwrap();
    let choices = || {
        let Open::Copies(copies) = project.checkout(Choice::Default).unwrap() else {
            panic!("expected explicit working copy selection");
        };
        assert_eq!(copies.len(), 2);
        assert!(copies.iter().any(|c| c.path() == second.path()));
        copies
            .into_iter()
            .find(|c| c.path() == first.path())
            .unwrap()
    };
    let selected = choices();
    assert!(!selected.bound());
    let Open::Copies(snapshot) = project.checkout(Choice::List).unwrap() else {
        panic!("settings must show the current copy first");
    };
    assert!(snapshot[0].bound());
    assert_eq!(snapshot[0].path(), second.path());
    let dirty = reopened(&second, password, 1)
        .store
        .create_note("Not sent", "Local edit", None, 4., 1.)
        .unwrap();
    let unsent = fs::read(second.path()).unwrap();
    assert!(matches!(
        project.checkout(Choice::Existing(&snapshot[0])),
        Err(Error::Changed)
    ));
    assert!(matches!(
        project.checkout(Choice::Existing(&selected)),
        Err(Error::Changed)
    ));
    assert_eq!(Link::approved(dir, access).unwrap(), [second.clone()]);
    assert_eq!(fs::read(first.path()).unwrap(), original);
    second.detach(dir).unwrap();
    assert!(matches!(
        project.checkout(Choice::Existing(&selected)),
        Err(Error::Changed)
    ));
    let selected = choices();
    // Swapping the file after drawing the rows must not rebind anything,
    // including an encrypted file at the path of a valid former binding.
    fs::write(first.path(), &unrelated).unwrap();
    assert!(project.checkout(Choice::Existing(&selected)).is_err());
    assert_eq!(fs::read(first.path()).unwrap(), unrelated);
    assert!(Link::approved(dir, access).unwrap().is_empty());
    fs::write(first.path(), &original).unwrap();
    let selected = choices();
    assert!(
        matches!(project.checkout(Choice::Existing(&selected)), Ok(Open::Ready(l)) if l == first)
    );
    assert_eq!(Link::approved(dir, access).unwrap(), [first]);
    assert_eq!(fs::read(second.path()).unwrap(), unsent);
    assert_eq!(fs::read(alien.store.path()).unwrap(), unrelated);
    assert!(
        Link::for_store(dir, access, &dirty.store)
            .unwrap()
            .is_none()
    );
}

fn assert_in(link: &Link, folder: &Path) {
    assert_eq!(
        fs::canonicalize(link.path()).unwrap(),
        fs::canonicalize(folder.join("Videron.space")).unwrap()
    );
}

fn readable_history(file: &OpenFile) -> Vec<String> {
    let history = file.history.as_ref().unwrap().as_ref().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.warning, None);
    list.revisions
        .into_iter()
        .map(|revision| {
            history.read(&revision).unwrap();
            revision.id
        })
        .collect()
}

fn relocate_offline(
    dir: &Path,
    access: &Access,
    old: &Link,
    file: OpenFile,
    target: &Path,
    password: Option<&str>,
) -> (Link, OpenFile) {
    let mut profile = Profile::load_in(dir).unwrap();
    profile
        .activate(old.path(), file.store.encrypted())
        .unwrap();
    let layout = Layout::capture(&file.file.maps);
    let bytes = fs::read(old.path()).unwrap();
    let history = readable_history(&file);
    assert!(history.len() >= 3);

    let cancel = Cancel::default();
    cancel.stop();
    assert!(matches!(
        relocate(&mut profile, &file.store, &layout, target, &cancel),
        Err(Error::Cancelled)
    ));
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
    assert_eq!(Profile::load_in(dir).unwrap().startup(), old.path());
    assert_eq!(
        Link::for_store(dir, access, &file.store).unwrap().as_ref(),
        Some(old)
    );

    let (active, link) = relocate(
        &mut profile,
        &file.store,
        &layout,
        target,
        &Cancel::default(),
    )
    .unwrap();
    let link = link.unwrap();
    assert_in(&link, target);
    assert_eq!(link.id(), old.id());
    assert!(link.matches(&active.store));
    assert_eq!(profile.active(), link.path());
    assert_eq!(fs::read(old.path()).unwrap(), bytes);
    assert_eq!(readable_history(&file), history);
    assert!(Link::for_store(dir, access, &file.store).unwrap().is_none());
    drop((file, active, profile));

    let restart = Profile::load_in(dir).unwrap();
    assert_eq!(restart.startup(), link.path());
    assert!(restart.resolve(old.path()).is_err());
    assert_eq!(restart.was_encrypted(link.path()), password.is_some());
    let reopened = reopened(&link, password, 2);
    assert_eq!(readable_history(&reopened), history);
    assert_eq!(
        Link::for_store(dir, access, &reopened.store)
            .unwrap()
            .as_ref(),
        Some(&link)
    );
    (link, reopened)
}

// A new encrypted project has no shared revision yet. Its first local edit
// changes the bootstrap digest, so reattachment must also work in that case.
fn first_edit_after_detach(
    dir: &Path,
    access: &Access,
    control: &Path,
    other: (&Checkout, &Link),
    local: &Link,
    password: Option<&str>,
) {
    let (left, peer) = other;
    let right = Checkout::new(dir, access, local.id(), Cancel::default());
    let remote = Remote::new(dir, access, local.id()).unwrap();
    let baseline = remote.manifest(None).unwrap();
    assert!(baseline.files.is_empty());
    let mut profile = Profile::load_in(dir).unwrap();
    let personal = profile.personal().to_owned();
    if !personal.exists() {
        Store::create_personal(&personal).unwrap();
    }
    let original = reopened(local, password, 0);
    profile.activate(local.path(), password.is_some()).unwrap();
    listener(control, "off");
    local.detach(dir).unwrap();
    let edited = original
        .store
        .create_note("Only on B", "Saved offline", None, 1., 2.)
        .unwrap();
    let history = readable_history(&edited);
    let saved = fs::read(local.path()).unwrap();
    drop((edited, original, profile));
    assert_eq!(Profile::load_in(dir).unwrap().startup(), local.path());
    let edited = reopened(local, password, 1);
    assert!(Link::local_for(dir, &edited.store).unwrap().is_none());
    assert!(!Link::bound(dir, &edited.store).unwrap());
    listener(control, "on");
    assert!(
        right
            .exchange(local, &edited.store, &mut Cache::default())
            .is_err()
    );
    assert!(remote.manifest(None).unwrap().files.is_empty());

    let folder = local.path().parent().unwrap();
    let linked = right.open_in(Some(folder)).unwrap().unwrap();
    assert_eq!(&linked, local);
    assert_eq!(fs::read(local.path()).unwrap(), saved);
    assert_eq!(readable_history(&edited), history);
    let mut cache = Cache::default();
    assert!(
        right
            .exchange(&linked, &edited.store, &mut cache)
            .unwrap()
            .uploaded
            > 0
    );
    assert!(cache.confirmed(&edited.store));
    let mut peer_file = reopened(peer, password, 0);
    left.exchange(peer, &peer_file.store, &mut Cache::default())
        .unwrap();
    apply(&mut peer_file);
    assert_eq!(peer_file.store.current_space().notes, 1);
    assert_eq!(readable_history(&peer_file), history);

    // Removing only B's files must not change the server, A, or unrelated
    // files in the chosen folder. An outdated confirmation cannot suffice.
    let before = remote.manifest(None).unwrap();
    let peer_bytes = fs::read(peer.path()).unwrap();
    let sibling = folder.join("keep.txt");
    fs::write(&sibling, "unrelated").unwrap();
    let records = folder.join(".videron-sync").join(&before.lineage);
    assert!(records.is_dir());
    let mut profile = Profile::load_in(dir).unwrap();
    listener(control, "off");
    assert!(remove_local(&mut profile, &edited.store, Some(&linked)).is_err());
    profile.activate(&personal, false).unwrap();
    assert!(remove_local(&mut profile, &edited.store, None).is_err());
    assert_eq!(fs::read(local.path()).unwrap(), saved);
    assert_eq!(readable_history(&edited), history);
    remove_local(&mut profile, &edited.store, Some(&linked)).unwrap();
    assert!(!local.path().try_exists().unwrap());
    assert!(!records.try_exists().unwrap());
    assert_eq!(fs::read_to_string(&sibling).unwrap(), "unrelated");
    assert!(Link::approved(dir, access).unwrap().is_empty());
    let restart = Profile::load_in(dir).unwrap();
    assert_eq!(restart.startup(), personal);
    assert!(!restart.external().iter().any(|path| path == local.path()));

    listener(control, "on");
    let after = remote.manifest(None).unwrap();
    assert_eq!(before.lineage, after.lineage);
    assert_eq!(before.main, after.main);
    assert_eq!(before.files, after.files);
    assert_eq!(fs::read(peer.path()).unwrap(), peer_bytes);
    assert_eq!(readable_history(&peer_file), history);
    assert!(right.open_in(Some(folder)).is_err());
    assert_eq!(fs::read_to_string(&sibling).unwrap(), "unrelated");
    let downloaded = right.open().unwrap().unwrap();
    assert_ne!(downloaded.path(), local.path());
    // The encrypted bootstrap still represents an empty space until unlock.
    let mut restored = Store::open(downloaded.path(), password).unwrap();
    apply(&mut restored);
    let restored = reopened(&downloaded, password, 1);
    assert_eq!(readable_history(&restored), history);
    assert_eq!(restored.file.maps[0].scene.nodes[0].title, "Only on B");
}

#[test]
#[ignore = "destructive, requires a fresh disposable tools/server-test.ps1 fixture"]
fn manage_two_clients() {
    let control = std::path::PathBuf::from(env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    assert_eq!(control.file_name().unwrap(), "command");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/server-test");
    assert_eq!(
        fs::canonicalize(control.parent().unwrap().parent().unwrap()).unwrap(),
        fs::canonicalize(fixtures).unwrap()
    );
    let url = env::var("VIDERON_SERVER_URL").unwrap();
    let socket = url
        .strip_prefix("https://")
        .unwrap()
        .parse::<std::net::SocketAddr>()
        .unwrap();
    assert!(socket.ip().is_loopback() && socket.port() != 0);
    let password = zeroize::Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    let (a, b) = (first.path(), second.path());
    let ca = sync_server::login(a, &url, &password, false, None).unwrap();
    let cb = sync_server::login(b, &url, &password, false, None).unwrap();
    for conn in [&ca, &cb] {
        assert_eq!(conn.tls.pin, env::var("VIDERON_SERVER_PIN").unwrap());
        assert!(conn.catalog && conn.can_manage && conn.access.can_edit_catalog());
        assert_eq!(conn.projects.len(), 2);
        assert!(conn.projects[0].id.is_empty());
        assert_eq!(conn.projects[1].id, "a".repeat(64));
        assert_eq!(conn.projects[1].name, "Studio");
    }
    let legacy = zeroize::Zeroizing::new(env::var("VIDERON_SERVER_PAIR").unwrap());
    assert!(legacy.starts_with(&format!("videron-sync://{socket}#")));
    let paired = sync_server::pair(b, &legacy, false).unwrap();
    assert!(!paired.access.can_edit_catalog());
    assert!(paired.access.create_project(b, "No permission").is_err());
    let (alice, bob) = (&ca.access, &cb.access);
    let name = "Проект «Маяк»";
    assert!(matches!(
        alice.create_project(a, &"Я".repeat(81)),
        Err(Error::Name)
    ));
    let named = alice.create_project(a, name).unwrap();
    assert_eq!(named.name, name);
    assert!(!named.id.is_empty());
    assert!(matches!(
        bob.create_project(b, &name.to_lowercase()),
        Err(Error::Exists)
    ));
    assert!(matches!(
        bob.rename_project(b, &named, "STUDIO"),
        Err(Error::Exists)
    ));
    assert_eq!(bob.check(b).unwrap().projects.len(), 3);

    // The unnamed default is displayed as a localized name. Its first
    // mutation must still send the original empty name as the precondition.
    exercise(a, alice, b, bob, &control, named, None);
    exercise(
        a,
        alice,
        b,
        bob,
        &control,
        ca.projects[0].clone(),
        Some("test-75-secret"),
    );

    // A v2 catalogue can be completely empty, without a synthetic default.
    alice.delete_project(a, &ca.projects[1]).unwrap();
    assert!(bob.check(b).unwrap().projects.is_empty());
    let new = bob.create_project(b, &"界".repeat(80)).unwrap();
    assert_eq!(new.name.chars().count(), 80);
    assert!(
        alice
            .check(a)
            .unwrap()
            .projects
            .iter()
            .any(|entry| entry.id == new.id)
    );
}

fn exercise(
    a: &Path,
    alice: &Access,
    b: &Path,
    bob: &Access,
    control: &Path,
    project: Project,
    password: Option<&str>,
) {
    let id = &project.id;
    let left = Checkout::new(a, alice, id, Cancel::default());
    let right = Checkout::new(b, bob, id, Cancel::default());
    let source = tempdir().unwrap();
    let original =
        Store::create_workspace(&source.path().join("Videron.space"), "Local", password).unwrap();
    let file = original
        .store
        .create_note("Original", "A", None, 1., 1.)
        .unwrap();
    let saved = fs::read(file.store.path()).unwrap();
    let published = tempdir().unwrap();
    let (la, _) = left
        .publish_in(
            &file.store,
            &Layout::capture(&file.file.maps),
            Some(published.path()),
        )
        .unwrap();
    assert_in(&la, published.path());
    assert_eq!(saved, fs::read(file.store.path()).unwrap());
    let mut fa = reopened(&la, password, 1);
    check_working_copies(bob, id, password);

    // Foreign user files, including unrelated Videron workspaces, are never replaced.
    let occupied = tempdir().unwrap();
    let unrelated = occupied.path().join("keep.txt");
    fs::write(&unrelated, "keep").unwrap();
    assert!(matches!(
        right.open_in(Some(occupied.path())),
        Err(Error::NotEmpty | Error::WrongFolder)
    ));
    assert_eq!(fs::read_to_string(unrelated).unwrap(), "keep");
    assert_eq!(fs::read_dir(occupied.path()).unwrap().count(), 1);
    let foreign = tempdir().unwrap();
    let alien =
        Store::create_workspace(&foreign.path().join("Videron.space"), "Local", password).unwrap();
    let bytes = fs::read(alien.store.path()).unwrap();
    assert!(matches!(
        right.open_in(Some(foreign.path())),
        Err(Error::Space | Error::WrongFolder | Error::NotEmpty)
    ));
    assert_eq!(bytes, fs::read(alien.store.path()).unwrap());
    assert!(Link::approved(b, bob).unwrap().is_empty());

    let old = tempdir().unwrap();
    let lb = right.open_in(Some(old.path())).unwrap().unwrap();
    assert_in(&lb, old.path());
    let fb = reopened(&lb, password, 1);
    assert!(right.open().unwrap().unwrap().matches(&fb.store));

    // Rename changes only the catalogue, never the note graph or history.
    let scope = Remote::new(b, bob, id).unwrap();
    let before = scope.manifest(None).unwrap();
    let renamed = alice.rename_project(a, &project, "План").unwrap();
    assert_eq!(renamed.id, *id);
    assert!(matches!(
        bob.rename_project(b, &project, "Stale"),
        Err(Error::Changed)
    ));
    assert!(matches!(
        bob.delete_project(b, &project),
        Err(Error::Changed)
    ));
    let catalog = bob.check(b).unwrap();
    assert!(
        catalog
            .projects
            .iter()
            .any(|p| p.id == *id && p.name == "План")
    );
    let after = scope.manifest(None).unwrap();
    assert_eq!(before.lineage, after.lineage);
    assert_eq!(before.main, after.main);
    assert_eq!(before.files, after.files);
    drop(scope);

    // Publishing the open project as a new project must fork its lineage.
    // Removing the fork must not retire the original binding on either client.
    let fork = alice.create_project(a, "Fork").unwrap();
    let fork_a = Checkout::new(a, alice, &fork.id, Cancel::default());
    let (copy, _) = fork_a
        .publish_in(&fa.store, &Layout::capture(&fa.file.maps), None)
        .unwrap();
    assert_ne!(copy.path(), la.path());
    let fork_b = Checkout::new(b, bob, &fork.id, Cancel::default());
    reopened(&fork_b.open().unwrap().unwrap(), password, 1);
    let branch = Remote::new(b, bob, &fork.id)
        .unwrap()
        .manifest(None)
        .unwrap();
    assert_ne!(branch.lineage, before.lineage);
    bob.delete_project(b, &fork).unwrap();
    let scope = alice.check(a).unwrap();
    assert_eq!(
        Link::prune_missing(a, alice, &scope.projects).unwrap().0,
        [la.clone()]
    );
    assert_eq!(
        Link::prune_missing(b, bob, &scope.projects).unwrap().0,
        [lb.clone()]
    );

    // A local detach leaves both sides intact. Reconnect, change the folder,
    // and verify a local edit survives moving the working copy before upload.
    lb.detach(b).unwrap();
    assert!(Link::for_store(b, bob, &fb.store).unwrap().is_none());
    assert!(
        right
            .exchange(&lb, &fb.store, &mut Cache::default())
            .is_err()
    );
    let lb = right.open_in(Some(old.path())).unwrap().unwrap();
    assert!(lb.matches(&fb.store));
    let fb = fb
        .store
        .create_note("B pending", "B", None, 3., 4.)
        .unwrap();
    let online = tempdir().unwrap();
    let online_link = right.open_in(Some(online.path())).unwrap().unwrap();
    assert_in(&online_link, online.path());
    assert!(Link::for_store(b, bob, &fb.store).unwrap().is_none());
    assert!(lb.detach(b).is_err());
    let mut fb = reopened(&online_link, password, 2);
    assert!(right.open().unwrap().unwrap().matches(&fb.store));

    // The active workspace must also move without a server connection.
    // Save another revision offline, restart there, then publish both edits.
    listener(control, "off");
    let original = fa.file.maps[0].scene.nodes[0].id.clone();
    fb.store.rename(&original, None, "Edited offline").unwrap();
    fb.history = fb.store.save(&Layout::capture(&fb.file.maps)).unwrap();
    let mut cache = Cache::default();
    assert!(matches!(
        right.exchange(&online_link, &fb.store, &mut cache),
        Err(Error::Offline)
    ));
    let moved = tempdir().unwrap();
    let (new_link, fb) = relocate_offline(b, bob, &online_link, fb, moved.path(), password);
    assert_eq!(fb.store.public_title(&original), Some("Edited offline"));
    // Even a paused project can be disconnected without the listener.
    // The unpaused confirmation is stale. Disconnecting keeps the file,
    // including the edits that have not yet reached A.
    let pending = fs::read(new_link.path()).unwrap();
    new_link.pause(b).unwrap();
    assert!(new_link.detach(b).is_err());
    let paused = Link::local_for(b, &fb.store).unwrap().unwrap();
    assert!(paused.paused());
    paused.detach(b).unwrap();
    assert!(Link::local_for(b, &fb.store).unwrap().is_none());
    listener(control, "on");
    assert!(right.exchange(&new_link, &fb.store, &mut cache).is_err());
    assert!(right.open_in(Some(foreign.path())).is_err());
    assert_eq!(fs::read(alien.store.path()).unwrap(), bytes);
    assert_eq!(
        right.open_in(Some(moved.path())).unwrap().unwrap(),
        new_link
    );
    assert_eq!(fs::read(new_link.path()).unwrap(), pending);
    assert_eq!(right.open().unwrap().unwrap(), new_link);
    let upload = right.exchange(&new_link, &fb.store, &mut cache).unwrap();
    assert!(upload.uploaded > 0);
    left.exchange(&la, &fa.store, &mut Cache::default())
        .unwrap();
    apply(&mut fa);
    assert_eq!(fa.store.public_title(&original), Some("Edited offline"));
    assert_eq!(readable_history(&fa), readable_history(&fb));
    assert!(
        fa.file.maps[0]
            .scene
            .nodes
            .iter()
            .any(|n| n.title == "B pending")
    );

    // B is offline with a third note. A deletes the project and reuses the
    // same name before B sees a new catalogue. A delayed PUT must not revive it.
    listener(control, "off");
    let fb = fb
        .store
        .create_note("B offline", "B", None, 6., 8.)
        .unwrap();
    assert!(matches!(
        right.exchange(&new_link, &fb.store, &mut cache),
        Err(Error::Offline)
    ));
    let local = fs::read(new_link.path()).unwrap();
    drop(fb);
    listener(control, "on");
    alice.delete_project(a, &renamed).unwrap();
    let replacement = alice.create_project(a, &renamed.name).unwrap();
    assert_ne!(replacement.id, *id);
    let fb = reopened(&new_link, password, 3);
    assert!(matches!(
        right.exchange(&new_link, &fb.store, &mut cache),
        Err(Error::Deleted)
    ));
    let current = bob.check(b).unwrap();
    assert!(!current.projects.iter().any(|p| p.id == *id));
    let (active, retired) = Link::prune_missing(b, bob, &current.projects).unwrap();
    assert!(active.is_empty());
    assert_eq!(retired, [new_link.clone()]);
    assert!(
        Link::prune_missing(a, alice, &current.projects)
            .unwrap()
            .0
            .is_empty()
    );
    assert!(Link::for_store(b, bob, &fb.store).unwrap().is_none());
    assert!(
        fb.file.maps[0]
            .scene
            .nodes
            .iter()
            .any(|n| n.title == "B offline")
    );
    assert_eq!(local, fs::read(new_link.path()).unwrap());
    reopened(&la, password, 2);
    let fresh = Checkout::new(b, bob, &replacement.id, Cancel::default());
    assert!(fresh.open().unwrap().is_none());
    assert!(!cache.confirmed(&fb.store));
    // A genuinely new, empty workspace has a different lineage. Reattaching the
    // old folder merely because the display name matches must be rejected.
    let replacement_a = Checkout::new(a, alice, &replacement.id, Cancel::default());
    let empty = tempdir().unwrap();
    let (new_a, _) = replacement_a
        .publish_empty(&renamed.name, password, Some(empty.path()))
        .unwrap();
    assert_in(&new_a, empty.path());
    reopened(&new_a, password, 0);
    assert!(fresh.open_in(Some(moved.path())).is_err());
    assert_eq!(local, fs::read(new_link.path()).unwrap());
    let new_b = fresh.open().unwrap().unwrap();
    assert_ne!(new_b.path(), new_link.path());
    assert!(Link::for_store(b, bob, &fb.store).unwrap().is_none());
    first_edit_after_detach(b, bob, control, (&replacement_a, &new_a), &new_b, password);
    alice.delete_project(a, &replacement).unwrap();
    let current = bob.check(b).unwrap();
    Link::prune_missing(a, alice, &current.projects).unwrap();
    Link::prune_missing(b, bob, &current.projects).unwrap();
}
