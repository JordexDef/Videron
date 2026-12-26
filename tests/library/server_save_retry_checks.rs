// A manual exchange must wait for the actual editor revision even after
// a failed checkpoint. The ordinary wait helper rejects expected UI errors.
async fn server_retry_refused(h: WindowRef, cx: &mut AsyncApp, sent: usize) {
    for _ in 0..300 {
        let failed = h
            .read_with(cx, |v, _| {
                let t = &v.library.server.transfer;
                assert!(t.requested && !v.server_delivered());
                assert_eq!(t.manual_exchanges, sent);
                !v.io.auto.running
                    && v.io.auto.dirty()
                    && v.io.auto.error.is_some()
                    && v.io.error == v.io.auto.error
            })
            .unwrap();
        if failed {
            draw(h, cx);
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    panic!("failed checkpoint did not leave the server retry available");
}

// A close while the worker is blocked must not consume the pending server
// request. Let an actual close-save fail, then cancel its confirmation.
async fn cancel_failed_server_close(h: WindowRef, cx: &mut AsyncApp, sent: usize) {
    h.update(cx, |v, w, cx| {
        assert!(!v.request_close(w, cx));
        assert!(v.io.confirming_close() && v.io.error.is_some());
        assert!(!v.request_close(w, cx));
        v.dialog_action(Action::DialogOk, w, cx);
        assert!(v.access.writing);
    })
    .unwrap();
    for _ in 0..500 {
        if h.read_with(cx, |v, _| !v.access.writing && v.io.busy.is_none())
            .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    h.update(cx, |v, w, cx| {
        assert!(!v.access.writing && v.io.confirming_close());
        assert!(v.io.error.is_some() && v.io.error == v.io.auto.error);
        v.dialog_action(Action::DialogCancel, w, cx);
        assert!(!v.io.blocked() && !v.io.closing && v.io.auto.dirty());
        assert!(v.library.server.transfer.requested && !v.server_delivered());
        assert_eq!(v.library.server.transfer.manual_exchanges, sent);
    })
    .unwrap();
    draw(h, cx);
}

async fn verify_server_save_retry(h: WindowRef, cx: &mut AsyncApp, id: &str, final_text: &str) {
    use std::{fs, path::PathBuf};
    use videron_map::{
        save_layout::Layout,
        storage::{Checkpoint, Store},
    };

    let (path, sent) = h
        .read_with(cx, |v, _| {
            (
                v.io.store.as_ref().unwrap().path().to_owned(),
                v.library.server.transfer.manual_exchanges,
            )
        })
        .unwrap();
    let fixture = PathBuf::from(std::env::var_os("VIDERON_LIBRARY_FIXTURE").unwrap());
    assert!(
        path.canonicalize()
            .unwrap()
            .starts_with(fixture.canonicalize().unwrap())
    );
    let initial = fs::read(&path).unwrap();
    let mut peer = Store::open(&path, None).unwrap();
    // Visiting a note is navigation. It must leave the acknowledged copy
    // and its entire set of immutable records untouched.
    let files = peer.store.server_files().unwrap();
    let records = files.list().unwrap();
    visit_undo_note(h, cx, id);
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    wait_for(h, cx, "read-only visit to a synced note", |v| {
        v.preview_id().is_none() && v.server_delivered()
    })
    .await;
    assert_eq!(fs::read(&path).unwrap(), initial);
    assert_eq!(files.list().unwrap(), records);
    peer.store
        .rename(id, None, "Черновик из другого окна")
        .unwrap();
    let layout = Layout::capture(&peer.file.maps);
    assert_eq!(peer.store.checkpoint(&layout).unwrap(), Checkpoint::Staged);
    let draft = "Собрать команду после обеда";
    write_history_text(h, cx, id, draft);
    wait_for(h, cx, "other window owns the checkpoint", |v| {
        v.io.auto.error.is_some() && v.io.auto.dirty()
    })
    .await;
    history_text(h, cx, draft);
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, "server-retry-light");
    click_filter(h, cx, "server-retry");
    server_retry_refused(h, cx, sent).await;
    cancel_failed_server_close(h, cx, sent).await;
    assert_eq!(fs::read(&path).unwrap(), initial);
    // The peer still owns the original journal token. Only that peer
    // discards its draft, then a different disk base must also block us.
    peer.store.discard_checkpoint().unwrap();
    let changed = [initial.as_slice(), b"\n"].concat();
    fs::write(&path, &changed).unwrap();
    click_filter(h, cx, "server-retry");
    server_retry_refused(h, cx, sent).await;
    cancel_failed_server_close(h, cx, sent).await;
    assert_eq!(fs::read(&path).unwrap(), changed);
    history_text(h, cx, draft);

    fs::write(&path, initial).unwrap();
    click_filter(h, cx, "server-retry");
    // Both another click and a newer edit precede the write callback.
    // Neither the old receipt nor acknowledgement of the draft suffices.
    h.update(cx, |v, w, cx| {
        assert!(v.io.auto.running && v.library.server.transfer.requested);
        assert_eq!(v.library.server.transfer.manual_exchanges, sent);
        v.catalog_action(Catalog::ServerSync, w, cx);
        v.dismiss_session_menu(w, cx);
    })
    .unwrap();
    press(h, cx, "ctrl-a");
    editor_text(h, cx, final_text);
    history_text(h, cx, final_text);
    wait_for(
        h,
        cx,
        "one exchange for the latest saved editor revision",
        |v| {
            let t = &v.library.server.transfer;
            assert!(t.manual_exchanges <= sent + 1);
            assert_eq!(t.error, None);
            t.manual_exchanges == sent + 1 && !t.busy && !t.requested && v.server_delivered()
        },
    )
    .await;
    let saved = Store::open(&path, None).unwrap();
    assert_eq!(saved.store.editor_note(id).unwrap()["plain"], final_text);
}
