// Called after relaunch with a fresh login but an existing working directory.
async fn check_manual_copy(h: WindowRef, cx: &mut AsyncApp) {
    let (copy, personal) = h
        .read_with(cx, |v, _| {
            let p = v.library.profile.as_ref().unwrap();
            (p.active().to_owned(), p.personal().to_owned())
        })
        .unwrap();
    let check_disconnected = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| {
            let state = &v.library.server;
            let store = v.io.store.as_ref().unwrap();
            let link = state.links.iter().find(|l| l.matches(store)).unwrap();
            assert!(state.online() && !link.paused());
            assert!(!state.permits(link) && !state.automatic.enabled(link.path()));
            assert!(!state.transfer.listening() && state.transfer.link.is_none());
            assert!(!v.poll_project(true, cx));
            let mut sent = false;
            assert!(!v.pending_server_on_close(&mut sent, cx) && !sent);
        })
        .unwrap();
    };
    check_disconnected(cx);
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, "server-manual-light");
    catalog(h, cx, Catalog::ServerResume);
    let settled = |v: &MapView| {
        !v.access.menu
            && !v.library.server.transfer.busy
            && v.server_delivered()
            && v.delivery().label() == "Синхронизировано"
    };
    wait_for(h, cx, "one visit delivery", settled).await;
    workspace_buttons(h, cx, &[("workspace-storage-Синхронизировано", true)]);
    filter_snapshot(h, cx, "server-sidebar-synced");
    h.update(cx, |v, _, cx| {
        v.library.language.start("en".to_owned());
        assert_eq!(crate::tr(v.delivery().label()).as_ref(), "Synced");
        cx.notify();
    })
    .unwrap();
    filter_snapshot(h, cx, "server-sidebar-synced-en");
    // The status opens details. It must not submit a sync request, change
    // the one-visit permission or send the user through login again.
    let sent = h
        .read_with(cx, |v, _| v.library.server.transfer.manual_exchanges)
        .unwrap();
    click_filter(h, cx, "sidebar-storage");
    h.read_with(cx, |v, _| {
        let state = &v.library.server;
        assert!(v.access.menu && matches!(v.library.page, library_ui::Page::Server));
        assert!(state.details && state.online() && !state.busy && state.password.is_none());
        assert!(state.visit.is_some() && !state.automatic.enabled(&copy));
        assert!(!state.transfer.requested && !state.transfer.busy);
        assert_eq!(state.transfer.manual_exchanges, sent);
    })
    .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;
    filter_snapshot(h, cx, "server-sidebar-details-en");
    h.update(cx, |v, _, cx| {
        v.library.language.start("ru".to_owned());
        cx.notify();
    })
    .unwrap();
    filter_snapshot(h, cx, "server-sidebar-details");
    dismiss_workspace_panel(h, cx);
    switch_fixture(cx, "off").await;
    h.update(cx, |v, _, cx| v.refresh_server(true, cx)).unwrap();
    wait_for(h, cx, "manual visit offline", |v| {
        v.library.server.error == Some(videron_map::sync_server::Error::Offline)
            && !v.io.shared.busy
    })
    .await;
    workspace_buttons(h, cx, &[("workspace-storage-Нет подключения", true)]);
    switch_fixture(cx, "on").await;
    wait_for(h, cx, "automatic retry within manual visit", |v| {
        v.server_delivered() && v.library.server.transfer.listening()
    })
    .await;
    for path in [personal, copy] {
        h.update(cx, |v, _, cx| v.switch_file(path.clone(), None, cx))
            .unwrap();
        wait_for(h, cx, "switch for one visit", |v| {
            v.io.busy.is_none() && v.io.store.as_ref().is_some_and(|s| s.path() == path)
        })
        .await;
    }
    wait_for(h, cx, "manual working copy ready", |v| {
        v.io.shared.ready && !v.io.shared.busy
    })
    .await;
    check_disconnected(cx);
    workspace_buttons(h, cx, &[("workspace-storage-Обмен приостановлен", true)]);
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    catalog(h, cx, Catalog::ServerAutomatic);
    h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
        .unwrap();
    wait_for(h, cx, "automatic delivery restored", |v| {
        v.library
            .server
            .automatic
            .enabled(v.io.store.as_ref().unwrap().path())
            && settled(v)
    })
    .await;
    workspace_buttons(h, cx, &[("workspace-storage-Синхронизировано", true)]);
}

// A debug-only observation of the Windows process. The test drives no frames
// during the sample and counts sync payload separately from process-wide I/O.
#[cfg(windows)]
async fn check_long_idle(h: WindowRef, cx: &mut AsyncApp) {
    use windows_sys::Win32::{
        Foundation::{FILETIME, HANDLE},
        System::Threading::{
            GetCurrentProcess, GetProcessIoCounters, GetProcessTimes, IO_COUNTERS,
        },
    };
    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        cb: u32,
        faults: u32,
        peak: usize,
        resident: usize,
        other: [usize; 6],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(process: HANDLE, info: *mut Memory, len: u32) -> i32;
    }
    fn counters() -> (IO_COUNTERS, u64, usize) {
        let mut io = IO_COUNTERS::default();
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        let size = size_of::<Memory>() as u32;
        let mut mem = Memory {
            cb: size,
            ..Default::default()
        };
        // SAFETY: all buffers are writable for the requested structure sizes.
        unsafe {
            let process = GetCurrentProcess();
            assert_ne!(GetProcessIoCounters(process, &mut io), 0);
            assert_ne!(
                GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user),
                0
            );
            assert_ne!(K32GetProcessMemoryInfo(process, &mut mem, size), 0);
        }
        let ticks = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) + v.dwLowDateTime as u64;
        (io, ticks(kernel) + ticks(user), mem.resident)
    }
    let mut csv = String::from(
        "online,seconds,frames,cpu_ms,rss_start,rss_end,process_read,process_written,exchanges,content_sent,content_received\n",
    );
    for online in [true, false] {
        if !online {
            switch_fixture(cx, "off").await;
            h.update(cx, |v, _, cx| v.refresh_server(true, cx)).unwrap();
        }
        wait_for(h, cx, "server stable", |v| {
            v.library.server.online() == online && v.library.server.transfer.listening() == online
        })
        .await;
        cx.background_executor().timer(Duration::from_secs(2)).await;
        let sample = |cx: &mut AsyncApp| {
            h.read_with(cx, |v, _| {
                assert_eq!(v.server_delivered(), online);
                let t = &v.library.server.transfer;
                assert_eq!(t.listening(), online);
                (
                    v.frames,
                    t.traffic,
                    v.io.store.as_ref().unwrap().server_version(),
                )
            })
            .unwrap()
        };
        let (frames, (sent, received, count), version) = sample(cx);
        let (io, cpu, rss) = counters();
        let start = std::time::Instant::now();
        cx.background_executor()
            .timer(Duration::from_secs(if online { 68 } else { 12 }))
            .await;
        let seconds = start.elapsed().as_secs_f64();
        let (end, used, resident) = counters();
        let (rendered, (up, down, n), latest) = sample(cx);
        assert_eq!(version, latest);
        assert_eq!((up, down), (sent, received), "idle sync resent content");
        assert_eq!(
            n - count,
            usize::from(online),
            "unexpected number of safety checks"
        );
        csv.push_str(&format!(
            "{online},{seconds:.3},{},{:.3},{rss},{resident},{},{},{},{},{}\n",
            rendered - frames,
            (used - cpu) as f64 / 10000.,
            end.ReadTransferCount - io.ReadTransferCount,
            end.WriteTransferCount - io.WriteTransferCount,
            n - count,
            up - sent,
            down - received
        ));
    }
    std::fs::write("output/performance-10.60-sync-idle.csv", csv).unwrap();
    switch_fixture(cx, "on").await;
    h.update(cx, |v, _, cx| v.refresh_server(true, cx)).unwrap();
    wait_for(h, cx, "reconnected after idle", |v| v.server_delivered()).await;
}
