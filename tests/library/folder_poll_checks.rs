// Exercise the real folder timer and persisted updates from a second Store.
// Inject activation and connectivity at the UI callbacks. A hidden window
// must never take desktop focus or change the machine's network/session.
async fn folder_poll_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use std::{path::Path, sync::atomic::Ordering, time::Instant};
    use videron_map::{save_layout::Layout, storage::Store};

    let (home, path) = h
        .read_with(cx, |v, _| {
            let p = v.library.profile.as_ref().unwrap();
            (p.personal().to_owned(), p.external()[0].clone())
        })
        .unwrap();
    let change = |cx: &mut AsyncApp, path: &Path| {
        h.update(cx, |v, _, cx| v.switch_file(path.to_owned(), None, cx))
            .unwrap();
    };
    let ready = |v: &MapView| {
        assert_eq!(v.io.shared.error, None);
        v.io.shared.ready && v.io.shared.check_probe_idle()
    };
    let start = Instant::now();
    change(cx, &path);
    active(h, cx, "Студия").await;
    wait_for(h, cx, "folder startup probe", ready).await;
    let frames = h.read_with(cx, |v, _| v.frames).unwrap();
    // Do not request draws while waiting for the two full intervals.
    for _ in 0..500 {
        if h.read_with(cx, |v, _| v.io.shared.probe_times.len() >= 3 && ready(v))
            .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    let times = h
        .read_with(cx, |v, _| {
            assert_eq!(v.frames, frames, "unchanged folder requested a frame");
            assert!(ready(v));
            v.io.shared.probe_times.clone()
        })
        .unwrap();
    assert_eq!(times.len(), 3);
    let intervals = [times[1] - times[0], times[2] - times[1]];
    eprintln!(
        "{stage} first probe after {:?}, intervals {intervals:?}",
        times[0] - start
    );
    for delta in intervals {
        assert!((Duration::from_millis(3900)..Duration::from_secs(6)).contains(&delta));
    }

    for (focus, title) in [(true, "Фокус"), (false, "Сеть восстановлена")] {
        let mut peer = Store::open(&path, None).unwrap();
        let id = peer.file.maps[0].scene.nodes[0].id.clone();
        peer.store.rename(&id, None, title).unwrap();
        peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
        drop(peer);
        let at = Instant::now();
        h.update(cx, |v, _, cx| {
            assert_ne!(v.io.store.as_ref().unwrap().public_title(&id), Some(title));
            let old = v.io.shared.probe_times.len();
            if focus {
                v.folder_focus_changed(false, cx);
                assert_eq!(v.io.shared.probe_times.len(), old);
                v.folder_focus_changed(true, cx);
            } else {
                v.folder_network_restored(cx);
            }
            // The very same callback started a check, before any scheduled tick.
            assert_eq!(v.io.shared.probe_times.len(), old + 1);
        })
        .unwrap();
        wait_for(h, cx, title, |v| {
            ready(v) && v.io.store.as_ref().and_then(|s| s.public_title(&id)) == Some(title)
        })
        .await;
        eprintln!("{stage} {title} applied after {:?}", at.elapsed());
        assert!(at.elapsed() < Duration::from_secs(4));
    }

    let owner = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| v.io.shared.check_watcher().unwrap())
            .unwrap()
    };
    let stopped = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| {
            v.folder_focus_changed(false, cx);
            v.folder_focus_changed(true, cx);
            v.folder_network_restored(cx);
            assert!(v.io.shared.check_watcher().is_none());
            assert!(v.io.shared.probe_times.is_empty() && v.io.shared.check_probe_idle());
        })
        .unwrap();
    };
    let first = owner(cx);
    change(cx, &home);
    active(h, cx, "Личное").await;
    stopped(cx);
    // Run the macOS repeat branch against a mock enumerator. Its schedule
    // belongs to this page, not to the app, window or folder session.
    menu(h, cx);
    catalog(h, cx, Catalog::Security);
    click_filter(h, cx, "settings-voice");
    let scans = h.update(cx, |v, _, cx| v.check_macos_scan(cx)).unwrap();
    wait_for(h, cx, "two microphone scans", |v| {
        assert!(v.library.voice.is_some());
        scans.load(Ordering::Relaxed) >= 2
    })
    .await;
    dismiss_workspace_panel(h, cx);
    assert!(h.read_with(cx, |v, _| v.library.voice.is_none()).unwrap());
    let at_close = scans.load(Ordering::Relaxed);
    cx.background_executor()
        .timer(Duration::from_millis(3200))
        .await;
    assert_eq!(scans.load(Ordering::Relaxed), at_close);
    assert!(first.upgrade().is_none());
    stopped(cx);

    change(cx, &path);
    active(h, cx, "Студия").await;
    wait_for(h, cx, "reopened folder probe", ready).await;
    let last = owner(cx);
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "internal session lock", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|s| s.pending.is_none())
            && v.io.store.is_none()
    })
    .await;
    stopped(cx);
    cx.background_executor()
        .timer(Duration::from_millis(4300))
        .await;
    assert!(last.upgrade().is_none());
    stopped(cx);
}
