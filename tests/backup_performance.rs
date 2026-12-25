#![cfg(all(feature = "server", windows))]
//! Opt-in Windows benchmark for tools/measure-backup.ps1 only. Fixtures are
//! disposable, the credentials are synthetic and the address must be loopback.

use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use videron_map::{
    save_layout::Layout,
    storage::{OpenFile, Store},
    sync_server::{
        self,
        project::{Cache, Cancel, Link, Project},
        remote::Remote,
    },
};
use zeroize::Zeroizing;

const PASSWORD: &str = "temporary measurement only";

// PROCESS_MEMORY_COUNTERS from psapi.h. Keep the extra Windows binding
// confined to this ignored test and the desktop dependency set unchanged.
#[repr(C)]
#[derive(Default)]
struct ProcessCounters {
    cb: u32,
    faults: u32,
    peak: usize,
    working_set: usize,
    remaining: [usize; 6],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn K32GetProcessMemoryInfo(
        process: windows_sys::Win32::Foundation::HANDLE,
        counters: *mut ProcessCounters,
        size: u32,
    ) -> i32;
}

fn working_set() -> usize {
    let size = size_of::<ProcessCounters>() as u32;
    let mut counters = ProcessCounters {
        cb: size,
        ..Default::default()
    };
    // SAFETY: the current-process pseudo handle is valid for this query
    // and counters is writable for exactly size bytes.
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            windows_sys::Win32::System::Threading::GetCurrentProcess(),
            &mut counters,
            size,
        )
    };
    assert_ne!(ok, 0);
    counters.working_set
}

fn measure(run: impl FnOnce() -> OpenFile) -> (OpenFile, f64, usize, usize, usize) {
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        let start = working_set();
        let done = &done;
        let sampler = scope.spawn(move || {
            let mut peak = start;
            let mut samples = 0;
            while !done.load(Ordering::Acquire) {
                peak = peak.max(working_set());
                samples += 1;
                thread::park_timeout(Duration::from_millis(2));
            }
            (peak, samples)
        });
        let clock = Instant::now();
        // Always stop the sampler before propagating a failed restore.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
        let ms = clock.elapsed().as_secs_f64() * 1000.;
        let end = working_set();
        done.store(true, Ordering::Release);
        sampler.thread().unpark();
        let (peak, samples) = sampler.join().unwrap();
        let restored = result.unwrap_or_else(|e| std::panic::resume_unwind(e));
        (restored, ms, start, peak.max(end), samples)
    })
}

fn edit(file: &mut OpenFile, id: &str, title: &str, data: Option<String>) {
    let mut body = vec![json!({"type":"paragraph","runs":[{"text":title}]})];
    if let Some(data) = data {
        body.push(json!({"type":"attachment","data":data,"name":"payload.bin"}));
    }
    file.store.edit_note(id, title, &body).unwrap();
    file.history = file.store.save(&Layout::capture(&file.file.maps)).unwrap();
}

fn payload(i: usize) -> String {
    let ch = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef"[i];
    String::from_utf8(vec![ch; 1 << 20]).unwrap()
}

#[test]
#[ignore = "uses the disposable loopback fixture from tools/measure-backup.ps1"]
fn measure_restore() {
    assert!(!cfg!(debug_assertions), "use cargo test --release");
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

    let mode = env::var("VD_RESTORE_MODE").unwrap();
    let revisions: usize = env::var("VD_RESTORE_VERSIONS").unwrap().parse().unwrap();
    assert!(matches!(mode.as_str(), "plain" | "sealed" | "encrypted"));
    assert!(matches!(revisions, 2 | 32));
    let profile = tempfile::tempdir().unwrap();
    let dir = profile.path();
    let secret = Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let conn = sync_server::login(dir, &url, &secret, false, None).unwrap();
    assert_eq!(conn.tls.pin, env::var("VIDERON_SERVER_PIN").unwrap());
    let project = Project::new(dir, &conn.access, "", Cancel::default());
    let remote = Remote::new(dir, &conn.access, "").unwrap();

    let init_password = (mode == "encrypted").then_some(PASSWORD);
    let (link, _) = project
        .publish_empty("Source", init_password, None)
        .unwrap();
    let mut file = Store::open(link.path(), init_password)
        .unwrap()
        .store
        .create_note("Original", "Initial", None, 0., 0.)
        .unwrap();
    let id = file.file.maps[0].scene.nodes[0].id.clone();
    for index in 0..revisions {
        edit(
            &mut file,
            &id,
            &format!("Version {index}"),
            Some(payload(index)),
        );
    }
    // The head is small and invariant. Increasing the number of revisions
    // isolates the effect of archive size from the size of an open note.
    edit(&mut file, &id, "At capture", None);
    project
        .exchange(&link, &file.store, &mut Cache::default())
        .unwrap();
    let empty = project.backups(&link, &file.store).unwrap();
    assert!(empty.items.is_empty());
    let first = project
        .create_backup(&link, &file.store, &empty.revision)
        .unwrap();
    assert_eq!(first.items.len(), 1);
    let (link, mut file) = if mode == "sealed" {
        let policy = project.protection_policy(&link, &file.store).unwrap();
        assert_eq!(policy.count, 1);
        let (protected, opened, cleanup) = project
            .protect(&link, &file.store, PASSWORD, policy, |_| {})
            .unwrap();
        assert!(!cleanup);
        (protected, opened)
    } else {
        (link, file)
    };
    edit(&mut file, &id, "After capture", None);
    project
        .exchange(&link, &file.store, &mut Cache::default())
        .unwrap();
    let password = (mode != "plain").then_some(PASSWORD);
    let backups = project.backups(&link, &file.store).unwrap();
    assert_eq!(backups.items.len(), 1);
    let item = &backups.items[0];
    assert_eq!(item.encrypted, password.is_some());
    assert!(item.size >= (revisions as u64) << 20);
    let source = || Sha256::digest(fs::read(link.path()).unwrap());
    let before = source();
    let cursor = remote.manifest(None).unwrap().cursor;
    for run in 0..=3 {
        let dest = tempfile::tempdir_in(dir).unwrap();
        let (copy, ms, baseline, peak, samples) = measure(|| {
            project
                .restore_backup(
                    &link,
                    &file.store,
                    &backups,
                    &item.id,
                    "Independent",
                    dest.path(),
                )
                .unwrap()
        });
        assert_ne!(copy.store.path(), link.path());
        assert_ne!(
            copy.store.server_files().unwrap().lineage(),
            file.store.server_files().unwrap().lineage()
        );
        assert!(!Link::bound(dir, &copy.store).unwrap());
        assert_eq!(copy.store.encrypted(), password.is_some());
        if password.is_some() {
            assert!(Store::open(copy.store.path(), None).is_err());
        }
        let mut opened = Store::open(copy.store.path(), password).unwrap();
        assert_eq!(opened.store.current_space().name, "Independent");
        assert_eq!(opened.store.public_title(&id), Some("At capture"));
        let history = opened.history.as_ref().unwrap().as_ref().unwrap();
        let list = history.list().unwrap();
        assert!(list.warning.is_none());
        let mut found = vec![false; revisions];
        for revision in &list.revisions {
            let raw = history.read(revision).unwrap();
            let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
            let note = &doc["notes"][0];
            if let Some(index) = note["title"]
                .as_str()
                .and_then(|s| s.strip_prefix("Version "))
            {
                let index: usize = index.parse().unwrap();
                assert!(
                    raw.contains(&payload(index)),
                    "missing attachment in revision {index}"
                );
                found[index] = true;
            }
        }
        assert!(found.into_iter().all(|ok| ok));
        edit(&mut opened, &id, "Local only", None);
        assert_eq!(before, source());
        assert_eq!(cursor, remote.manifest(None).unwrap().cursor);
        assert_eq!(backups, project.backups(&link, &file.store).unwrap());
        println!(
            "restore,{mode},{revisions},{run},{},{ms:.3},{baseline},{peak},{samples}",
            item.size
        );
    }
}
