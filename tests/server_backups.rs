#![cfg(feature = "server")]
//! Run against a fresh tools/server-test.ps1 -ManagedBackups fixture only.
//! Credentials and data belong only to the loopback test service.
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
                panic!("unexpected conflict")
            }
        }
    }
    panic!("working copy did not converge")
}

#[test]
#[ignore = "requires a fresh tools/server-test.ps1 -ManagedBackups fixture"]
fn two_clients_manage_retention_and_restore_independent_snapshots() {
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
    fa = fa
        .store
        .create_note("Original", "Initial", None, 0., 0.)
        .unwrap();
    let id = fa.file.maps[0].scene.nodes[0].id.clone();
    let attachment = "YWFh".repeat(111_000);
    edit(&mut fa, &id, "Historical note", Some(&attachment));
    sync(&left, &la, &mut fa, &mut ca);
    let initial = left.backups(&la, &fa.store).unwrap();
    assert_eq!(initial.limit, 3);
    assert!(initial.items.is_empty());
    command(&control, "backup");

    let lb = right.open().unwrap().unwrap();
    let mut fb = Store::open(lb.path(), None).unwrap();
    sync(&right, &lb, &mut fb, &mut cb);
    let before = right.backups(&lb, &fb.store).unwrap();
    assert_eq!(before.items.len(), 1);
    let scheduled = &before.items[0];
    assert_eq!(scheduled.kind, "auto");
    assert!(!scheduled.encrypted);
    assert_eq!(left.backups(&la, &fa.store).unwrap(), before);
    for limit in [0, 31] {
        assert!(
            left.set_backup_limit(&la, &fa.store, &before.revision, limit)
                .is_err()
        );
    }
    let resized = right
        .set_backup_limit(&lb, &fb.store, &before.revision, 2)
        .unwrap();
    assert_eq!(resized.limit, 2);
    assert_eq!(
        left.create_backup(&la, &fa.store, &before.revision),
        Err(Error::BackupChanged)
    );
    assert_eq!(
        left.set_backup_limit(&la, &fa.store, &before.revision, 1),
        Err(Error::BackupChanged)
    );
    edit(&mut fa, &id, "After capture", None);
    assert_eq!(
        left.create_backup(&la, &fa.store, &resized.revision),
        Err(Error::BackupBusy)
    );
    sync(&left, &la, &mut fa, &mut ca);
    let manual = left
        .create_backup(&la, &fa.store, &resized.revision)
        .unwrap();
    assert_eq!(manual.rolling_count(), 2);
    assert!(manual.items.iter().any(|i| i.kind == "manual"));
    command(&control, "maintenance");
    let plain = right.backups(&lb, &fb.store).unwrap();
    assert_eq!(plain.items.len(), 3);
    assert_eq!(plain.revision, manual.revision);
    assert_eq!(plain.rolling_count(), 2);
    assert!(plain.items.iter().all(|i| !i.encrypted));
    let dest = tempfile::Builder::new()
        .prefix("recovered-")
        .tempdir_in(a)
        .unwrap();
    let restore = |list, key: &str, path: &Path| {
        left.restore_backup(&la, &fa.store, list, key, "Recovered", path)
    };
    assert_eq!(
        restore(&before, &scheduled.id, dest.path()).err(),
        Some(Error::BackupChanged)
    );
    assert_eq!(
        restore(&plain, &"f".repeat(64), dest.path()).err(),
        Some(Error::BackupChanged)
    );
    assert_eq!(
        restore(&plain, &scheduled.id, la.path().parent().unwrap()).err(),
        Some(Error::NotEmpty)
    );
    let stop = Cancel::default();
    let stopped = Project::new(a, &alice, "", stop.clone());
    stop.stop();
    assert_eq!(stopped.backups(&la, &fa.store), Err(Error::Cancelled));
    assert!(fs::read_dir(dest.path()).unwrap().next().is_none());

    // A named project on the same origin has a separate policy and no access
    // to the default project's snapshots even with a valid ID and access key.
    let other = Project::new(a, &alice, &"a".repeat(64), Cancel::default());
    let (named, _) = other.publish_empty("Studio", None, None).unwrap();
    let studio = Store::open(named.path(), None).unwrap();
    assert_eq!(other.backups(&la, &fa.store), Err(Error::Space));
    let empty = other.backups(&named, &studio.store).unwrap();
    assert_eq!(empty.limit, 3);
    assert!(empty.items.is_empty());
    assert_eq!(
        other
            .restore_backup(
                &named,
                &studio.store,
                &plain,
                &scheduled.id,
                "Other",
                dest.path()
            )
            .err(),
        Some(Error::BackupChanged)
    );
    let capture = other
        .create_backup(&named, &studio.store, &empty.revision)
        .unwrap();
    assert_eq!(capture.items.len(), 1);
    let named_copy = tempdir().unwrap();
    let empty_copy = other
        .restore_backup(
            &named,
            &studio.store,
            &capture,
            &capture.items[0].id,
            "Studio copy",
            named_copy.path(),
        )
        .unwrap();
    assert_eq!(empty_copy.store.current_space().name, "Studio copy");
    assert_eq!(empty_copy.store.current_space().notes, 0);
    assert_eq!(left.backups(&la, &fa.store).unwrap(), plain);
    let old_main = fs::read(la.path()).unwrap();
    let baseline = remote.manifest(None).unwrap();
    // An interrupted stream can leave provisional files in staging, but
    // must not publish the main or register a working copy.
    command(&control, "cut-download");
    let partial = tempdir().unwrap();
    assert!(restore(&plain, &scheduled.id, partial.path()).is_err());
    assert!(!partial.path().join("Videron.space").exists());
    drop(partial);
    let cancel = Cancel::default();
    let interrupted = Project::new(a, &alice, "", cancel.clone());
    command(&control, "pause-download");
    thread::scope(|scope| {
        let signal = scope.spawn(|| {
            let start = Instant::now();
            while !control.with_extension("download").exists() {
                assert!(start.elapsed() < Duration::from_secs(12));
                thread::sleep(Duration::from_millis(10));
            }
            cancel.stop();
            Instant::now()
        });
        let result = interrupted.restore_backup(
            &la,
            &fa.store,
            &plain,
            &scheduled.id,
            "Cancelled",
            dest.path(),
        );
        let stopped = signal.join().unwrap();
        assert_eq!(result.err(), Some(Error::Cancelled));
        assert!(stopped.elapsed() < Duration::from_secs(3));
    });
    assert!(fs::read_dir(dest.path()).unwrap().next().is_none());
    let mut saved = restore(&plain, &scheduled.id, dest.path()).unwrap();
    assert_eq!(saved.store.current_space().name, "Recovered");
    assert_eq!(saved.store.public_title(&id), Some("Historical note"));
    assert!(!saved.store.encrypted());
    assert!(!Link::bound(a, &saved.store).unwrap());
    assert!(left.backups(&la, &saved.store).is_err());
    edit(&mut saved, &id, "Restored only", None);
    let saved = Store::open(saved.store.path(), None).unwrap();
    assert_eq!(saved.store.public_title(&id), Some("Restored only"));
    assert_eq!(old_main, fs::read(la.path()).unwrap());
    assert_eq!(baseline.cursor, remote.manifest(None).unwrap().cursor);

    // Protection converts the existing snapshots to sealed .vdb archives.
    let policy = left.protection_policy(&la, &fa.store).unwrap();
    assert!(policy.managed && policy.count == 3);
    let (la, mut fa, cleanup) = left
        .protect(&la, &fa.store, PASSWORD, policy, |_| {})
        .unwrap();
    assert!(!cleanup);
    command(&control, "verify-sealed");
    assert_eq!(right.backups(&lb, &fb.store), Err(Error::BackupChanged));
    let sealed = left.backups(&la, &fa.store).unwrap();
    assert_eq!(sealed.items.len(), 3);
    assert!(sealed.items.iter().all(|i| i.encrypted));
    let verify = |path: &Path, expected: &str| {
        assert!(matches!(Store::open(path, None), Err(LOCKED)));
        assert!(Store::open(path, Some("incorrect")).is_err());
        let copy = Store::open(path, Some(PASSWORD)).unwrap();
        assert_eq!(copy.store.public_title(&id), Some(expected));
        assert_eq!(copy.store.current_space().name, "Encrypted copy");
        assert!(copy.store.encrypted());
        assert!(!Link::bound(a, &copy.store).unwrap());
        let history = copy.history.unwrap().unwrap();
        let versions = history.list().unwrap();
        assert!(versions.warning.is_none());
        assert!(versions.revisions.iter().any(|r| {
            let text = history.read(r).unwrap();
            text.contains("Historical note") && text.contains(&attachment)
        }));
    };
    command(&control, "cut-download");
    let truncated = tempdir().unwrap();
    assert!(
        left.restore_backup(
            &la,
            &fa.store,
            &sealed,
            &sealed.items[0].id,
            "Truncated",
            truncated.path()
        )
        .is_err()
    );
    assert!(!truncated.path().join("Videron.space").exists());
    for item in &sealed.items {
        let copy = tempdir().unwrap();
        let file = left
            .restore_backup(
                &la,
                &fa.store,
                &sealed,
                &item.id,
                "Encrypted copy",
                copy.path(),
            )
            .unwrap();
        verify(
            file.store.path(),
            if item.kind == "auto" {
                "Historical note"
            } else {
                "After capture"
            },
        );
    }
    // A fresh device has neither the original plaintext history nor the
    // profile that requested encryption. It must still be able to restore VDB.
    {
        let fresh = tempdir().unwrap();
        let other = Project::new(fresh.path(), &login(fresh.path()), "", Cancel::default());
        let attached = other.open().unwrap().unwrap();
        let mut current = Store::open(attached.path(), Some(PASSWORD)).unwrap();
        sync(&other, &attached, &mut current, &mut Cache::default());
        let catalog = other.backups(&attached, &current.store).unwrap();
        let old = catalog.items.iter().find(|i| i.kind == "auto").unwrap();
        let folder = tempfile::tempdir_in(fresh.path()).unwrap();
        let recovered = other
            .restore_backup(
                &attached,
                &current.store,
                &catalog,
                &old.id,
                "Encrypted copy",
                folder.path(),
            )
            .unwrap();
        verify(recovered.store.path(), "Historical note");
        assert!(!Link::bound(fresh.path(), &recovered.store).unwrap());
    }
    // A post-migration snapshot is a tar of encrypted records. Capture at
    // capacity then lower the limit. The maintenance snapshot is retained.
    edit(&mut fa, &id, "After migration", None);
    sync(&left, &la, &mut fa, &mut Cache::default());
    let latest = left
        .create_backup(&la, &fa.store, &sealed.revision)
        .unwrap();
    assert_eq!(latest.rolling_count(), 2);
    let newest = latest
        .items
        .iter()
        .find(|i| i.kind == "manual" && !sealed.items.iter().any(|prev| prev.id == i.id))
        .unwrap();
    let reduced = left
        .set_backup_limit(&la, &fa.store, &latest.revision, 1)
        .unwrap();
    assert_eq!(reduced.items.len(), 2);
    assert_eq!(reduced.rolling_count(), 1);
    assert!(reduced.items.contains(newest));
    let captured = remote.manifest(None).unwrap();
    let before = fs::read(la.path()).unwrap();
    let copy = tempdir().unwrap();
    let file = left
        .restore_backup(
            &la,
            &fa.store,
            &reduced,
            &newest.id,
            "Encrypted copy",
            copy.path(),
        )
        .unwrap();
    verify(file.store.path(), "After migration");
    assert_eq!(before, fs::read(la.path()).unwrap());
    assert_eq!(captured.cursor, remote.manifest(None).unwrap().cursor);
    assert_eq!(reduced, left.backups(&la, &fa.store).unwrap());

    // The original bootstrap is now outside the live history. The TAR
    // receipt must let a new lineage start at the oldest retained revision.
    for i in 0..=Store::HISTORY_DEPTH {
        edit(&mut fa, &id, &format!("trimmed {i}"), None);
    }
    sync(&left, &la, &mut fa, &mut Cache::default());
    assert_eq!(fa.store.verify_history().unwrap(), Store::HISTORY_DEPTH);
    let trimmed = left
        .create_backup(&la, &fa.store, &reduced.revision)
        .unwrap();
    let newest = trimmed.items.iter().find(|i| i.kind == "manual").unwrap();
    let target = tempdir().unwrap();
    let copy = left
        .restore_backup(
            &la,
            &fa.store,
            &trimmed,
            &newest.id,
            "Retained history",
            target.path(),
        )
        .unwrap();
    assert!(matches!(Store::open(copy.store.path(), None), Err(LOCKED)));
    let copy = Store::open(copy.store.path(), Some(PASSWORD)).unwrap();
    let history = copy.history.unwrap().unwrap();
    let versions = history.list().unwrap();
    assert_eq!(versions.warning, None);
    assert_eq!(versions.revisions.len(), Store::HISTORY_DEPTH + 1);
    for (n, revision) in versions.revisions.iter().skip(1).enumerate() {
        let payload = history.read(revision).unwrap();
        let data: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(
            data["notes"][0]["title"],
            format!("trimmed {}", Store::HISTORY_DEPTH - n)
        );
    }
    assert!(versions.revisions.last().unwrap().parents.is_empty());
    la.pause(a).unwrap();
    assert_eq!(left.backups(&la, &fa.store), Err(Error::Changed));
}
