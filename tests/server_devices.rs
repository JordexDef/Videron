#![cfg(feature = "server")]
//! Isolated server-wide grants, with two profiles sharing a computer name.
//! Run only on a fresh tools/server-test.ps1 fixture. This test revokes both
//! the legacy pairing grant and two successive grants of the second client.
use std::{
    env, fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;
use videron_map::{
    save_layout::Layout,
    storage::{OpenFile, SharedUpdate, Store},
    sync_server::{
        self, Access, Error,
        project::{Cache, Cancel, EventCancel, Link, Project},
        remote::Remote,
    },
};
use zeroize::Zeroizing;

fn listener(control: &Path, mode: &str) {
    fs::write(control, mode).unwrap();
    let start = Instant::now();
    while fs::read_to_string(control.with_extension("state"))
        .ok()
        .as_deref()
        != Some(mode)
    {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "listener did not enter {mode}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn open(link: &Link) -> OpenFile {
    Store::open(link.path(), Some("devices-workspace-test")).unwrap()
}

fn sync(project: &Project, link: &Link, file: &mut OpenFile) {
    let mut cache = Cache::default();
    for _ in 0..8 {
        project.exchange(link, &file.store, &mut cache).unwrap();
        let layout = Layout::capture(&file.file.maps);
        match file.store.sync_folder(&layout, None).unwrap() {
            SharedUpdate::Applied(f) => *file = *f,
            SharedUpdate::Current => return,
            SharedUpdate::Conflict(_) => panic!("independent notes conflicted"),
        }
    }
    panic!("working copy did not converge")
}

fn assert_pair(a: &Path, alice: &Access, b: &Path, bob: &Access) {
    assert_ne!(alice.device_id(), bob.device_id());
    for (profile, this, other) in [(a, alice, bob), (b, bob, alice)] {
        let list = this.list_devices(profile).unwrap();
        assert_eq!(list.len(), 2);
        let current = list.iter().find(|d| d.current).unwrap();
        let peer = list.iter().find(|d| !d.current).unwrap();
        assert_eq!(current.id, this.device_id());
        assert_eq!(peer.id, other.device_id());
        assert_eq!(current.name, peer.name);
        assert!(current.last_seen > 0 && peer.last_seen > 0);
        assert!(!current.legacy && !peer.legacy);
    }
}

#[test]
#[ignore = "destructive, requires a fresh loopback tools/server-test.ps1 fixture"]
fn revoke_online_and_offline() {
    let control = PathBuf::from(env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    assert_eq!(control.file_name().unwrap(), "command");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/server-test");
    assert_eq!(
        control
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap(),
        fixtures.canonicalize().unwrap()
    );
    let url = env::var("VIDERON_SERVER_URL").unwrap();
    let socket: SocketAddr = url.strip_prefix("https://").unwrap().parse().unwrap();
    assert!(socket.ip().is_loopback() && socket.port() != 0);
    let password = Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    let (a, b) = (first.path(), second.path());
    let login = |dir: &Path, previous: Option<&Access>| {
        let conn = sync_server::login(dir, &url, &password, false, previous).unwrap();
        assert_eq!(conn.tls.pin, env::var("VIDERON_SERVER_PIN").unwrap());
        assert_eq!(conn.projects.len(), 2);
        conn.access
    };
    let alice = login(a, None);
    assert_eq!(
        alice.revoke_device(a, alice.device_id()),
        Err(Error::DeviceCurrent)
    );

    // A pairing link is a shared grant. It cannot manage devices. Register
    // this computer with the password before retiring the shared grant.
    let code = Zeroizing::new(env::var("VIDERON_SERVER_PAIR").unwrap());
    assert!(code.starts_with(&format!("videron-sync://{socket}#")));
    let shared = sync_server::pair(b, &code, false).unwrap().access;
    assert!(matches!(shared.list_devices(b), Err(Error::DeviceRelogin)));
    assert_eq!(
        shared.revoke_device(b, alice.device_id()),
        Err(Error::DeviceRelogin)
    );
    let bob = shared.verify_device(b, &password).unwrap().access;
    let old = alice
        .list_devices(a)
        .unwrap()
        .into_iter()
        .find(|d| d.legacy)
        .unwrap();
    assert!(!old.current && old.last_seen > 0);
    alice.revoke_device(a, &old.id).unwrap();
    assert!(matches!(shared.check(b), Err(Error::Auth)));
    assert!(matches!(
        sync_server::pair(b, &code, false),
        Err(Error::Auth)
    ));
    assert_eq!(login(b, Some(&bob)).device_id(), bob.device_id());
    assert_pair(a, &alice, b, &bob);

    let id = "a".repeat(64);
    let left = Project::new(a, &alice, &id, Cancel::default());
    let (la, _) = left
        .publish_empty("Studio", Some("devices-workspace-test"), None)
        .unwrap();
    let mut fa = open(&la);
    let checkout = |access: &Access| Project::new(b, access, &id, Cancel::default());
    let right = checkout(&bob);
    let lb = right.open().unwrap().unwrap();
    let mut fb = open(&lb);
    let mut cache = Cache::default();
    right.exchange(&lb, &fb.store, &mut cache).unwrap();
    let cursor = cache.cursor(&lb).unwrap().to_owned();

    // Wait until the server has actually admitted B's long poll. Its
    // last-seen timestamp advances on authentication, in milliseconds.
    let last_seen = || {
        alice
            .list_devices(a)
            .unwrap()
            .into_iter()
            .find(|d| d.id == bob.device_id())
            .unwrap()
            .last_seen
    };
    let previous = last_seen();
    thread::sleep(Duration::from_millis(25));
    thread::scope(|s| {
        let event = s.spawn(|| right.wait_change(&cursor, &EventCancel::default()));
        let start = Instant::now();
        while last_seen() <= previous {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "poll not admitted"
            );
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!event.is_finished());
        alice.revoke_device(a, bob.device_id()).unwrap();
        // An already admitted /events can still finish with a cursor hint.
        // Neither the updated index nor its contents may now be fetched.
        fa = fa
            .store
            .create_note("A online", "one", None, 1., 1.)
            .unwrap();
        sync(&left, &la, &mut fa);
        assert!(matches!(event.join().unwrap(), Ok(true) | Err(Error::Auth)));
    });
    assert_eq!(
        right.wait_change(&cursor, &EventCancel::default()),
        Err(Error::Auth)
    );
    assert!(matches!(
        right.exchange(&lb, &fb.store, &mut cache),
        Err(Error::Auth)
    ));
    assert!(cache.cursor(&lb).is_none() && !cache.confirmed(&fb.store));
    assert_eq!(open(&lb).store.current_space().notes, 0);
    assert!(matches!(bob.list_devices(b), Err(Error::Auth)));
    assert_eq!(bob.revoke_device(b, alice.device_id()), Err(Error::Auth));
    assert!(matches!(
        Remote::new(b, &bob, "").unwrap().manifest(None),
        Err(Error::Auth)
    ));

    let again = login(b, Some(&bob));
    assert_ne!(again.device_id(), bob.device_id());
    alice.revoke_device(a, bob.device_id()).unwrap(); // stale retry must not affect the new grant
    assert_pair(a, &alice, b, &again);
    let right = checkout(&again);
    assert_eq!(right.open().unwrap().unwrap(), lb);
    sync(&right, &lb, &mut fb);
    assert_eq!(fb.store.current_space().notes, 1);

    // Take the listener down and commit a real edit on B. Keep B closed
    // while A comes back, revokes B and publishes a different note.
    listener(&control, "off");
    fb = fb
        .store
        .create_note("B offline", "two", None, 2., 2.)
        .unwrap();
    assert!(matches!(
        right.exchange(&lb, &fb.store, &mut cache),
        Err(Error::Offline)
    ));
    let saved = fs::read(lb.path()).unwrap();
    drop(fb);
    listener(&control, "on");
    alice.revoke_device(a, again.device_id()).unwrap();
    fa = fa
        .store
        .create_note("A after revoke", "three", None, 3., 3.)
        .unwrap();
    sync(&left, &la, &mut fa);
    let owner = Remote::new(a, &alice, &id).unwrap();
    let before = owner.manifest(None).unwrap();

    let mut fb = open(&lb);
    assert!(matches!(again.check(b), Err(Error::Auth)));
    assert!(matches!(
        right.exchange(&lb, &fb.store, &mut cache),
        Err(Error::Auth)
    ));
    let denied = Remote::new(b, &again, &id).unwrap();
    assert!(matches!(
        denied.download("", &before.main),
        Err(Error::Auth)
    ));
    let files = fb.store.server_files().unwrap();
    let path = files
        .list()
        .unwrap()
        .into_iter()
        .find(|p| p.contains("/revisions/") && !before.files.contains_key(p))
        .unwrap();
    assert_eq!(
        denied.upload(&path, &files.read(&path).unwrap()),
        Err(Error::Auth)
    );
    assert_eq!(owner.manifest(None).unwrap().files, before.files);
    assert_eq!(saved, fs::read(lb.path()).unwrap());
    assert_eq!(fb.store.current_space().notes, 2);
    assert_eq!(alice.list_devices(a).unwrap().len(), 1);

    // The password owner can explicitly register again. The old working
    // copy is reused and its pending changes must merge, never be replaced.
    let fresh = login(b, None);
    assert_ne!(fresh.device_id(), again.device_id());
    assert_pair(a, &alice, b, &fresh);
    let right = checkout(&fresh);
    assert_eq!(right.open().unwrap().unwrap(), lb);
    sync(&right, &lb, &mut fb);
    sync(&left, &la, &mut fa);
    for link in [&la, &lb] {
        let file = open(link);
        assert_eq!(file.store.current_space().notes, 3);
        for title in ["A online", "B offline", "A after revoke"] {
            assert!(
                file.file.maps[0]
                    .scene
                    .nodes
                    .iter()
                    .any(|n| n.title == title)
            );
        }
    }
}
