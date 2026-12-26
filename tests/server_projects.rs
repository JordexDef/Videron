#![cfg(feature = "server")]
//! Isolated Go server. All files, grants and certificates are disposable.
use serde_json::json;
use std::{
    env, fs, thread,
    time::{Duration, Instant},
};
use videron_map::{
    save_layout::Layout,
    storage::{OpenFile, SharedUpdate, Store},
    sync_server::{
        self, Error,
        project::{Cache, Cancel, Link, Project},
    },
};
fn state(mode: &str) {
    let ctrl = env::var("VIDERON_SERVER_CONTROL").unwrap();
    fs::write(&ctrl, mode).unwrap();
    for _ in 0..250 {
        if fs::read_to_string(format!("{ctrl}.state")).as_deref().ok() == Some(mode) {
            return;
        }
        thread::sleep(Duration::from_millis(20))
    }
    panic!("failed to switch fixture")
}
fn edit(file: &mut OpenFile, id: &str, text: &str) {
    file.store
        .edit_note(
            id,
            text,
            &[json!({"type":"paragraph","runs":[{"text":text}]})],
        )
        .unwrap();
    file.store.save(&Layout::capture(&file.file.maps)).unwrap();
}
fn reconcile(file: &mut OpenFile) {
    for _ in 0..12 {
        match file
            .store
            .sync_folder(&Layout::capture(&file.file.maps), None)
            .unwrap()
        {
            SharedUpdate::Applied(f) => *file = *f,
            SharedUpdate::Conflict(_) => panic!("unexpected conflict"),
            SharedUpdate::Current => return,
        }
    }
    panic!("no convergence")
}

#[test]
#[ignore = "run with tools/server-test.ps1"]
fn two_clients() {
    let url = env::var("VIDERON_SERVER_URL").unwrap();
    assert!(url.starts_with("https://127.0.0.1:"));
    let password = zeroize::Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let a = first.path();
    let b = second.path();
    let start = Instant::now();
    let ca = sync_server::login(a, &url, &password, false, None).unwrap();
    let login = start.elapsed();
    let cb = sync_server::login(b, &url, &password, false, None).unwrap();
    let start = Instant::now();
    assert_eq!(cb.access.check(b).unwrap().projects.len(), 2);
    println!("Login {login:?}, reuse {:?}", start.elapsed());
    for project in &ca.projects {
        let id = &project.id;
        let encrypted = !id.is_empty();
        let pass = encrypted.then_some("test-space-74");
        let project_a = Project::new(a, &ca.access, id, Cancel::default());
        let project_b = Project::new(b, &cb.access, id, Cancel::default());
        let empty = project_b.audit().unwrap();
        assert_eq!(empty.count(), 0);
        assert_eq!(empty.bytes, Some(0));
        let stopped = Cancel::default();
        stopped.stop();
        assert_eq!(
            Project::new(b, &cb.access, id, stopped).audit(),
            Err(Error::Cancelled)
        );
        assert_eq!(project_a.open().unwrap(), None);
        let source = tempfile::tempdir().unwrap();
        let mut space = if encrypted {
            Store::create_workspace(&source.path().join("Videron.space"), "Studio", pass).unwrap()
        } else {
            let library = Store::create_personal(&a.join("library.json")).unwrap();
            let other = library.store.create_space("Not for sharing").unwrap();
            other.store.switch("personal").unwrap()
        };
        let count = if encrypted {
            4
        } else {
            env::var("VD_PROJECT_SIZE")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(8)
        };
        // Prepare the large set in one write for the performance run.
        if count > 16 {
            let mut doc: serde_json::Value =
                serde_json::from_slice(&fs::read(space.store.path()).unwrap()).unwrap();
            let rows = doc["spaces"]["personal"]["notes"].as_array_mut().unwrap();
            for i in 2..count {
                rows.push(json!({"id":format!("n-{i}"),"title":format!("Title {i}"),"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"x".repeat(1024)}]}],"tags":[],"links":[],"x":i*96,"y":50}));
            }
            fs::write(space.store.path(), serde_json::to_vec(&doc).unwrap()).unwrap();
            space = Store::open(space.store.path(), None).unwrap();
        }
        let mut ids = Vec::new();
        for i in 0..if count > 16 { 2 } else { count } {
            space = space
                .store
                .create_note(&format!("Note {i}"), "initial", None, i as f32 * 100., 0.)
                .unwrap();
            if i < 2 {
                ids.push(
                    space.file.maps[0]
                        .scene
                        .nodes
                        .iter()
                        .find(|n| n.title == format!("Note {i}"))
                        .unwrap()
                        .id
                        .clone(),
                )
            }
        }
        let one = ids[0].as_str();
        let two = ids[1].as_str();
        let original = fs::read(space.store.path()).unwrap();
        let start = Instant::now();
        let (la, stats) = project_a
            .publish(&space.store, &Layout::capture(&space.file.maps))
            .unwrap();
        println!(
            "Publish {count} encrypted={encrypted} {:?} {stats:?}",
            start.elapsed()
        );
        assert_eq!(original, fs::read(space.store.path()).unwrap());
        if !encrypted {
            assert_ne!(space.store.path(), la.path());
            assert!(
                !fs::read_to_string(la.path())
                    .unwrap()
                    .contains("Not for sharing")
            );
        }
        assert!(matches!(
            project_b.publish(&space.store, &Layout::capture(&space.file.maps)),
            Err(Error::Space)
        ));
        // B can inspect the published records before attaching a working
        // copy, including when it has never unlocked an encrypted project.
        let links = Link::approved(b, &cb.access).unwrap();
        let audit = project_b.audit().unwrap();
        assert_eq!(Link::approved(b, &cb.access).unwrap(), links);
        assert_eq!(audit.count(), stats.uploaded);
        let main = audit.main.as_ref().unwrap();
        assert_eq!(main.id, "Videron.space");
        if let Some(total) = audit.bytes {
            assert_eq!(total, stats.sent);
            assert_eq!(main.bytes, Some(fs::metadata(la.path()).unwrap().len()));
        }
        let graph = la
            .path()
            .parent()
            .unwrap()
            .join(".videron-sync")
            .join(&audit.lineage);
        for (kind, rows) in [("objects", &audit.objects), ("revisions", &audit.revisions)] {
            for item in rows {
                let path = graph.join(kind).join(format!("{}.json", item.id));
                let len = fs::metadata(path).unwrap().len();
                assert_eq!(item.bytes, audit.bytes.map(|_| len));
            }
        }
        println!(
            "Inventory {} records, {:?} bytes",
            audit.count(),
            audit.bytes
        );
        let start = Instant::now();
        let lb = project_b.open().unwrap().unwrap();
        println!("Download {count} {:?}", start.elapsed());
        assert_ne!(la.path(), lb.path());
        if encrypted {
            assert!(matches!(
                Store::open(lb.path(), None),
                Err(videron_map::storage::LOCKED)
            ))
        }
        let mut fa = Store::open(la.path(), pass).unwrap();
        let mut fb = Store::open(lb.path(), pass).unwrap();
        assert_eq!(fb.store.current_space().notes, count);
        assert_eq!(
            Link::for_store(b, &cb.access, &fb.store).unwrap().as_ref(),
            Some(&lb)
        );
        let (mut xa, mut xb) = (Cache::default(), Cache::default());
        project_a.exchange(&la, &fa.store, &mut xa).unwrap();
        project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
        let start = Instant::now();
        for _ in 0..5 {
            let s = project_a.exchange(&la, &fa.store, &mut xa).unwrap();
            assert_eq!(s.sent + s.received, 0);
        }
        println!("Idle poll {:?} mean", start.elapsed() / 5);

        // A one-letter title change must not re-upload the project's other
        // records, even with encryption. Count object payload, not TLS bytes.
        let prior = fa.store.public_title(one).unwrap().to_owned();
        let title = format!("{prior}x");
        let before = fs::metadata(la.path()).unwrap().len();
        let stale = fa.store.clone();
        fa.store.rename(one, None, &title).unwrap();
        assert_eq!(fa.store.public_title(two), Some("Note 1"));
        fa.store.save(&Layout::capture(&fa.file.maps)).unwrap();
        // A worker started before the save sees a new snapshot on disk.
        // Reject it without reporting a folder permission failure.
        assert!(matches!(
            project_a.exchange(&la, &stale, &mut Cache::default()),
            Err(Error::Changed)
        ));
        let after = fs::metadata(la.path()).unwrap().len();
        let delta = project_a.exchange(&la, &fa.store, &mut xa).unwrap();
        assert!(delta.uploaded > 0 && delta.uploaded < stats.uploaded);
        assert!(delta.sent > 0 && delta.sent < stats.sent);
        let incoming = project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
        assert!(incoming.downloaded > 0 && incoming.downloaded < stats.uploaded);
        reconcile(&mut fb);
        assert_eq!(fb.store.public_title(one), Some(title.as_str()));
        assert_eq!(fb.store.public_title(two), Some("Note 1"));
        println!(
            "Title +1 encrypted={encrypted} local {before}->{after} upload {delta:?} download {incoming:?}"
        );
        project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
        let idle = project_a.exchange(&la, &fa.store, &mut xa).unwrap();
        assert_eq!(idle.sent + idle.received, 0);
        if count >= 128 && !encrypted && env::var("VD_PROJECT_WINDOW").as_deref() == Ok("1") {
            assert!(delta.sent < 4096 && incoming.received < 4096);
            let start = Instant::now();
            let mut sent = 0;
            for step in 0..66 {
                edit(&mut fa, one, &format!("edit-{step}"));
                let update = project_a.exchange(&la, &fa.store, &mut xa).unwrap();
                assert!(update.sent < 4096, "{step} {update:?}");
                sent += update.sent;
                assert!(xa.versions(&la).unwrap() <= 64);
            }
            println!("66 uploads with cuts {sent} bytes in {:?}", start.elapsed());
            project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
            reconcile(&mut fb);
            project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
            assert_eq!(fb.store.public_title(one), Some("edit-65"));
            assert_eq!(fb.store.verify_history().unwrap(), 64);
            edit(&mut fa, one, "after-cut");
            let start = Instant::now();
            let d = project_a.exchange(&la, &fa.store, &mut xa).unwrap();
            let r = project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
            println!(
                "After cut upload {d:?} download {r:?} time {:?}",
                start.elapsed()
            );
            assert!(d.sent < 4096 && r.received < 4096);
            reconcile(&mut fb);
            project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
            assert_eq!(fb.store.public_title(one), Some("after-cut"));
            assert_eq!(fb.store.verify_history().unwrap(), 64);
        }
        state("off");
        edit(&mut fa, one, "only A");
        edit(&mut fb, two, "only B");
        assert!(!xa.confirmed(&fa.store));
        assert!(matches!(
            project_a.exchange(&la, &fa.store, &mut xa),
            Err(Error::Offline)
        ));
        assert!(matches!(
            project_b.exchange(&lb, &fb.store, &mut xb),
            Err(Error::Offline)
        ));
        drop(fb);
        let mut fb = Store::open(lb.path(), pass).unwrap();
        state("on");
        let start = Instant::now();
        let s = project_a.exchange(&la, &fa.store, &mut xa).unwrap();
        println!("Reconnect delta {:?} {s:?}", start.elapsed());
        assert!(s.uploaded > 0 && s.uploaded < stats.uploaded);
        project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
        reconcile(&mut fb);
        project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
        project_a.exchange(&la, &fa.store, &mut xa).unwrap();
        reconcile(&mut fa);
        println!("Two clients converged {:?}", start.elapsed());
        for f in [&fa, &fb] {
            assert_eq!(f.store.public_title(one), Some("only A"));
            assert_eq!(f.store.public_title(two), Some("only B"));
        }
        assert_eq!(project_b.open().unwrap().unwrap(), lb);
        edit(&mut fa, one, "left");
        edit(&mut fb, one, "right");
        project_a.exchange(&la, &fa.store, &mut xa).unwrap();
        project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
        let l = Layout::capture(&fb.file.maps);
        let SharedUpdate::Conflict(c) = fb.store.sync_folder(&l, None).unwrap() else {
            panic!("missing conflict")
        };
        assert!(c.local.contains("right") && c.remote.contains("left"));
        let SharedUpdate::Applied(f) = fb.store.sync_folder(&l, Some(&c.choose(true))).unwrap()
        else {
            panic!("choice")
        };
        fb = *f;
        project_b.exchange(&lb, &fb.store, &mut xb).unwrap();
        project_a.exchange(&la, &fa.store, &mut xa).unwrap();
        reconcile(&mut fa);
        assert_eq!(fa.store.public_title(one), Some("left"));
        assert_eq!(fb.store.public_title(one), Some("left"));
        lb.pause(b).unwrap();
        assert!(Link::for_store(b, &cb.access, &fb.store).unwrap().is_none());
        assert!(project_b.exchange(&lb, &fb.store, &mut xb).is_err());
        assert_eq!(project_b.open().unwrap().unwrap(), lb);
        // A new installation must follow the merged head, not the bootstrap.
        let third = tempfile::tempdir().unwrap();
        let pc = Project::new(third.path(), &cb.access, id, Cancel::default());
        let late = pc.open().unwrap().unwrap();
        let mut fc = Store::open(late.path(), pass).unwrap();
        reconcile(&mut fc);
        assert_eq!(fc.store.public_title(one), Some("left"));
        assert_eq!(fc.store.public_title(two), Some("only B"));
        assert!(matches!(
            project_b.exchange(&la, &fa.store, &mut xb),
            Err(Error::Changed)
        ));
        let cancel = Cancel::default();
        let cancelled = Project::new(a, &ca.access, id, cancel.clone());
        cancel.stop();
        assert_eq!(cancelled.open().unwrap_err(), Error::Cancelled);
    }
}

#[test]
#[ignore = "requires a fresh layout-aware tools/server-test.ps1 fixture"]
fn layout_batch_moves_preserve_bodies() {
    let url = env::var("VIDERON_SERVER_URL").unwrap();
    assert!(url.starts_with("https://127.0.0.1:"));
    let pass = zeroize::Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let ca = sync_server::login(a.path(), &url, &pass, false, None).unwrap();
    let cb = sync_server::login(b.path(), &url, &pass, false, None).unwrap();
    let pa = Project::new(a.path(), &ca.access, "", Cancel::default());
    let pb = Project::new(b.path(), &cb.access, "", Cancel::default());
    let mut origin = Store::create_personal(&a.path().join("library.json")).unwrap();
    for i in 0..8 {
        origin = origin
            .store
            .create_note(
                &format!("Note {i}"),
                &"abcdef".repeat(2200),
                None,
                i as f32 * 100.,
                0.,
            )
            .unwrap();
    }
    let (la, _) = pa
        .publish(&origin.store, &Layout::capture(&origin.file.maps))
        .unwrap();
    let lb = pb.open().unwrap().unwrap();
    let mut local = Store::open(la.path(), None).unwrap();
    let mut peer = Store::open(lb.path(), None).unwrap();
    let mut cache = Cache::default();
    let mut other = Cache::default();
    pa.exchange(&la, &local.store, &mut cache).unwrap();
    pb.exchange(&lb, &peer.store, &mut other).unwrap();
    let before = fs::metadata(la.path()).unwrap().len();
    assert!(before > 98000);
    for node in &mut local.file.maps[0].scene.nodes {
        node.pos.x += 52.;
    }
    local
        .store
        .save(&Layout::capture(&local.file.maps))
        .unwrap();
    let stats = pa.exchange(&la, &local.store, &mut cache).unwrap();
    eprintln!("Moved 8 notes in {before} byte workspace. Sent {stats:?}");
    assert_eq!(stats.uploaded, 9);
    assert!(stats.sent < 4096);
    pb.exchange(&lb, &peer.store, &mut other).unwrap();
    reconcile(&mut peer);
    // The live editor keeps coordinates in the scene. Reopen the saved
    // projection to compare both complete on-disk notes, including x and y.
    let saved = Store::open(la.path(), None).unwrap();
    for node in &local.file.maps[0].scene.nodes {
        let other = peer.file.maps[0]
            .scene
            .nodes
            .iter()
            .find(|n| n.id == node.id)
            .unwrap();
        assert_eq!(other.pos, node.pos);
        assert_eq!(
            peer.store.editor_note(&node.id),
            saved.store.editor_note(&node.id)
        );
    }
    assert_eq!(pa.exchange(&la, &local.store, &mut cache).unwrap().sent, 0);
}
