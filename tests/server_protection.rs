#![cfg(feature = "server")]
//! Run against a fresh tools/server-test.ps1 -ManagedBackups fixture only.
//! The client password below is synthetic, fixed for the Go restoration check.
use serde_json::json;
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
    storage::{LOCKED, OpenFile, SharedUpdate, Store},
    sync_server::{
        self, Error,
        project::{Cache, Cancel, Link, Project},
        remote::Remote,
    },
};
use zeroize::Zeroizing;

const PASSWORD: &str = "studio protected fixture";

fn command(control: &Path, mode: &str) {
    fs::write(control, mode).unwrap();
    let start = Instant::now();
    while fs::read_to_string(control.with_extension("state"))
        .as_deref()
        .ok()
        != Some(mode)
    {
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "fixture did not enter {mode}"
        );
        thread::sleep(Duration::from_millis(25));
    }
}

fn edit(file: &mut OpenFile, id: &str, text: &str, attachment: Option<&str>) {
    let mut body = vec![json!({"type":"paragraph","runs":[{"text":text}]})];
    if let Some(data) = attachment {
        body.push(json!({"type":"attachment","data":data,"name":"old-attachment.txt"}));
    }
    file.store.edit_note(id, text, &body).unwrap();
    file.history = file.store.save(&Layout::capture(&file.file.maps)).unwrap();
}

fn sync(project: &Project, link: &Link, file: &mut OpenFile, cache: &mut Cache) {
    for _ in 0..8 {
        project.exchange(link, &file.store, cache).unwrap();
        let layout = Layout::capture(&file.file.maps);
        match file.store.sync_folder(&layout, None).unwrap() {
            SharedUpdate::Applied(f) => *file = *f,
            SharedUpdate::Current => return,
            SharedUpdate::Conflict(_) => {
                panic!("different notes conflicted after password migration")
            }
        }
    }
    panic!("working copy did not converge")
}

fn locked(link: &Link) -> OpenFile {
    assert!(matches!(Store::open(link.path(), None), Err(LOCKED)));
    assert!(Store::open(link.path(), Some("wrong password")).is_err());
    let file = Store::open(link.path(), Some(PASSWORD)).unwrap();
    assert!(file.store.encrypted());
    file
}

#[test]
#[ignore = "requires a fresh tools/server-test.ps1 -ManagedBackups fixture"]
fn migrate_existing_project_history_backups_and_offline_edits() {
    assert_eq!(
        env::var("VIDERON_SERVER_MANAGED_BACKUPS").as_deref(),
        Ok("1")
    );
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
    let server_password = Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let login = |profile: &Path| {
        let c = sync_server::login(profile, &url, &server_password, false, None).unwrap();
        assert_eq!(c.tls.pin, env::var("VIDERON_SERVER_PIN").unwrap());
        c.access
    };
    let (a, b) = (a.path(), b.path());
    let (alice, bob) = (login(a), login(b));
    let left = Project::new(a, &alice, "", Cancel::default());
    let right = Project::new(b, &bob, "", Cancel::default());
    let remote = Remote::new(a, &alice, "").unwrap();

    let (la, _) = left.publish_empty("Workspace", None, None).unwrap();
    let mut fa = Store::open(la.path(), None).unwrap();
    let (mut ca, mut cb) = (Cache::default(), Cache::default());
    fa = fa.store.create_note("A", "initial", None, 0., 0.).unwrap();
    fa = fa
        .store
        .create_note("B", "initial", None, 100., 0.)
        .unwrap();
    let note = |title: &str| {
        fa.file.maps[0]
            .scene
            .nodes
            .iter()
            .find(|n| n.title == title)
            .unwrap()
            .id
            .clone()
    };
    let one = note("A");
    let two = note("B");

    // Only the old note revision and old backup will contain this chunk.
    let attachment = "YWFh".repeat(12_000);
    edit(&mut fa, &one, "historical text", Some(&attachment));
    sync(&left, &la, &mut fa, &mut ca);
    command(&control, "backup");
    edit(&mut fa, &one, "before split", None);
    sync(&left, &la, &mut fa, &mut ca);
    let lb = right.open().unwrap().unwrap();
    let mut fb = Store::open(lb.path(), None).unwrap();
    sync(&right, &lb, &mut fb, &mut cb);
    assert_eq!(fb.store.public_title(&one), Some("before split"));
    command(&control, "off");
    edit(&mut fb, &two, "B offline", None);
    assert!(matches!(
        right.exchange(&lb, &fb.store, &mut cb),
        Err(Error::Offline)
    ));
    let saved_b = fs::read(lb.path()).unwrap();
    drop(fb);

    command(&control, "on");
    edit(&mut fa, &one, "A online", None);
    sync(&left, &la, &mut fa, &mut ca);
    let previous = remote.manifest(None).unwrap();
    // A final local edit should only reach the server inside the encrypted graph.
    edit(&mut fa, &one, "A at encryption", None);
    let old_a = fs::read(la.path()).unwrap();
    let stale = left.protection_policy(&la, &fa.store).unwrap();
    assert!(stale.managed && !stale.adopt && stale.count == 1);
    command(&control, "maintenance");
    assert!(matches!(
        left.protect(&la, &fa.store, PASSWORD, stale, |_| {}),
        Err(Error::BackupPolicy)
    ));
    let policy = left.protection_policy(&la, &fa.store).unwrap();
    assert!(policy.managed && !policy.adopt && policy.count == 2);

    // Interrupted upload has no visible effect on either copy.
    command(&control, "cut-upload");
    let failure = left.protect(&la, &fa.store, PASSWORD, policy, |_| {}).err();
    assert!(failure.is_some());
    let unchanged = remote.manifest(None).unwrap();
    assert_eq!(previous.lineage, unchanged.lineage);
    assert_eq!(previous.main, unchanged.main);
    assert_eq!(previous.files, unchanged.files);
    assert_eq!(old_a, fs::read(la.path()).unwrap());

    // Retry, lose the receipt *after* publication, then restart the client.
    command(&control, "lose-receipt");
    let failure = left.protect(&la, &fa.store, PASSWORD, policy, |_| {}).err();
    assert_eq!(failure, Some(Error::ProtectionPending));
    drop(fa);
    command(&control, "on");
    let committed = remote.manifest(None).unwrap();
    assert_eq!(committed.previous_lineage, previous.lineage);
    assert_ne!(committed.lineage, previous.lineage);
    assert!(committed.files.len() > previous.files.len());
    let left = Project::new(a, &alice, "", Cancel::default());
    let fa = Store::open(la.path(), None).unwrap();
    let repair = left.protection_policy(&la, &fa.store).unwrap();
    assert!(repair.adopt);
    let (new_a, _, cleanup) = left
        .protect(&la, &fa.store, PASSWORD, repair, |_| {})
        .unwrap();
    assert!(!cleanup);
    assert_eq!(new_a.path(), la.path());
    let mut fa = locked(&new_a);
    assert_eq!(fa.store.public_title(&one), Some("A at encryption"));
    assert_eq!(left.open().unwrap(), Some(new_a.clone()));
    assert_eq!(remote.manifest(None).unwrap().lineage, committed.lineage);

    // No stale write is accepted. Incorrect credentials leave B's files intact.
    let fb = Store::open(lb.path(), None).unwrap();
    assert!(matches!(
        right.exchange(&lb, &fb.store, &mut cb),
        Err(Error::Protected)
    ));
    assert!(!cb.confirmed(&fb.store));
    assert_eq!(
        remote.upload_main(&previous.lineage, &saved_b),
        Err(Error::Space)
    );
    let files = fb.store.server_files().unwrap();
    let path = files
        .list()
        .unwrap()
        .into_iter()
        .find(|p| p.contains("/revisions/") && !previous.files.contains_key(p))
        .unwrap();
    assert_eq!(
        remote.upload(&path, &files.read(&path).unwrap()),
        Err(Error::Space)
    );
    let adopt = right.protection_policy(&lb, &fb.store).unwrap();
    assert!(adopt.adopt);
    assert!(matches!(
        right.protect(&lb, &fb.store, "incorrect password", adopt, |_| {}),
        Err(Error::ProtectionPassword)
    ));
    assert_eq!(fs::read(lb.path()).unwrap(), saved_b);
    assert_eq!(remote.manifest(None).unwrap().files, committed.files);
    let (new_b, mut fb, cleanup) = right
        .protect(&lb, &fb.store, PASSWORD, adopt, |_| {})
        .unwrap();
    assert!(!cleanup);
    assert_eq!(new_b.path(), lb.path());
    assert_eq!(fb.store.public_title(&two), Some("B offline"));

    // Both branches, their common ancestors and the removed attachment survive.
    sync(&right, &new_b, &mut fb, &mut cb);
    sync(&left, &new_a, &mut fa, &mut ca);
    sync(&right, &new_b, &mut fb, &mut cb);
    for link in [&new_a, &new_b] {
        let f = locked(link);
        assert_eq!(f.store.public_title(&one), Some("A at encryption"));
        assert_eq!(f.store.public_title(&two), Some("B offline"));
        assert!(
            !link
                .path()
                .parent()
                .unwrap()
                .join(".videron-sync")
                .join(&previous.lineage)
                .exists()
        );
        let history = f.history.unwrap().unwrap();
        let versions = history.list().unwrap();
        assert!(versions.warning.is_none());
        assert!(versions.revisions.iter().any(|r| r.parents.len() == 2));
        assert!(
            versions
                .revisions
                .iter()
                .any(|r| history.read(r).unwrap().contains("A online"))
        );
        assert!(versions.revisions.iter().any(|r| {
            let text = history.read(r).unwrap();
            text.contains("historical text") && text.contains(&attachment)
        }));
    }
    command(&control, "verify-sealed"); // Go restores and byte-compares both snapshots.
    println!(
        "Protected live data, {} previous records and both backups, resumed after a lost receipt and merged offline edits",
        previous.files.len()
    );

    // Also cover the normal receipt path for an independent named project.
    let id = "a".repeat(64);
    let other = Project::new(a, &alice, &id, Cancel::default());
    let (old, _) = other.publish_empty("Studio", None, None).unwrap();
    let file = Store::open(old.path(), None)
        .unwrap()
        .store
        .create_note("Named", "No backups", None, 0., 0.)
        .unwrap();
    other
        .exchange(&old, &file.store, &mut Cache::default())
        .unwrap();
    let policy = other.protection_policy(&old, &file.store).unwrap();
    assert!(policy.managed && policy.count == 0 && !policy.adopt);
    let (new, _, cleanup) = other
        .protect(&old, &file.store, PASSWORD, policy, |_| {})
        .unwrap();
    assert!(!cleanup);
    assert_eq!(locked(&new).store.current_space().notes, 1);
    assert_eq!(remote.manifest(None).unwrap().lineage, committed.lineage);
}
