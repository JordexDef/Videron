// Use only the temporary profile validated by library_checks::run. The lock
// signal targets this GPUI process. No system lock or device enrollment.
async fn startup_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str, root: &std::path::Path) {
    use std::fs;
    use videron_map::{save_layout::Layout, storage::Store};
    let path = root.join("library.json");
    let dark = stage.ends_with("-dark");
    if stage.starts_with("startup-retry-") {
        let retry = async |cx: &mut AsyncApp, has_profile: bool| {
            wait_for(h, cx, "unreadable startup", |v| {
                v.notice.is_some() && !v.io.blocked()
            })
            .await;
            h.update(cx, |v, w, cx| {
                assert_eq!(v.library.profile.is_some(), has_profile);
                assert!(v.io.store.is_none() && v.editors.current.is_none());
                assert!(v.startup_retry_focused(w));
                v.dark = Some(dark);
                cx.notify();
            })
            .unwrap();
            draw(h, cx);
        };
        retry(cx, false).await;
        press(h, cx, "ctrl-k");
        press(h, cx, "ctrl-n");
        press(h, cx, "ctrl-enter");
        h.update(cx, |v, w, _| {
            assert!(!v.search.open && !v.access.menu && !v.io.blocked());
            assert!(v.startup_retry_focused(w));
        })
        .unwrap();
        press(h, cx, "tab");
        h.update(cx, |v, w, _| assert!(!v.startup_retry_focused(w)))
            .unwrap();
        press(h, cx, "shift-tab");
        h.update(cx, |v, w, _| assert!(v.startup_retry_focused(w)))
            .unwrap();
        // Recover the profile first. A second error must stay in this temporary
        // profile, not silently retry the PC user's regular library.
        fs::write(
            root.join("workspaces.json"),
            r#"{"version":1,"active":0,"external":[],"encrypted":[false]}"#,
        )
        .unwrap();
        press(h, cx, "enter");
        retry(cx, true).await;
        filter_snapshot(h, cx, stage);
        assert_eq!(fs::read(&path).unwrap(), b"{");
        fs::write(&path, fs::read(root.join("restored.json")).unwrap()).unwrap();
        press(h, cx, "space");
        active(h, cx, "Личное").await;
        h.update(cx, |v, _, _| {
            let store = v.io.store.as_ref().unwrap();
            assert_eq!(
                store.path().canonicalize().unwrap(),
                path.canonicalize().unwrap()
            );
            assert_eq!(store.public_title("shared"), Some("Мой блокнот"));
        })
        .unwrap();
        return;
    }

    assert!(cx.update(|cx| session::device(cx).is_none()));
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    let freeze = async |cx: &mut AsyncApp| {
        cx.update(|cx| session::lock_all(cx));
        wait_for(h, cx, "freeze before resume", |v| {
            v.io.store.is_none()
                && v.access
                    .frozen
                    .as_ref()
                    .is_some_and(|s| s.pending.is_none() && s.error.is_none())
        })
        .await;
        h.update(cx, |v, _, _| {
            assert!(v.io.private.is_none() && v.editors.current.is_none());
            assert!(v.access.leases.is_empty() && v.editors.recent.is_empty());
        })
        .unwrap();
    };
    let resume = async |cx: &mut AsyncApp| {
        press(h, cx, "enter");
        active(h, cx, "Личное").await;
        draw(h, cx);
    };
    visit_undo_note(h, cx, "shared");
    press(h, cx, "ctrl-end");
    editor_text(h, cx, " до паузы");
    freeze(cx).await;
    let read = || serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
    let mut revision = read();
    let notes = revision["spaces"]["personal"]["notes"]
        .as_array_mut()
        .unwrap();
    assert_eq!(notes[0]["body"][0]["runs"][0]["text"], "Черновик до паузы");
    // A second client reorders the document while the projection is gone.
    notes.swap(0, 1);
    fs::write(&path, revision.to_string()).unwrap();
    resume(cx).await;
    h.update(cx, |v, _, _| assert_eq!(v.preview_id(), Some("shared")))
        .unwrap();
    history_text(h, cx, "Черновик до паузы");

    freeze(cx).await;
    // The same note now requires an independent password.
    let peer_path = path.clone();
    cx.background_spawn(async move {
        let peer = Store::open(&peer_path, None).unwrap();
        peer.store
            .protect_note(
                "shared",
                "resume-fixture-only",
                &Layout::capture(&peer.file.maps),
            )
            .unwrap();
    })
    .await;
    resume(cx).await;
    let assert_sealed = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, _| {
            assert_eq!(v.preview_id(), Some("shared"));
            assert!(v.io.store.as_ref().unwrap().protected("shared"));
            assert!(v.io.private.is_none() && v.editors.current.is_none());
            assert!(!v.reader.sources.contains_key("shared") && v.access.leases.is_empty());
            assert!(
                !v.explorer
                    .tab_names
                    .iter()
                    .any(|name| name.contains("Мой блокнот"))
            );
        })
        .unwrap()
    };
    assert_sealed(cx);
    filter_snapshot(h, cx, stage);
    h.update(cx, |v, w, cx| {
        v.act(Action::UnlockNote, w, cx);
        v.io.dialog.as_mut().unwrap().term = videron_map::idle::NoteTerm::Workspace;
    })
    .unwrap();
    apply_protection(h, cx, &["resume-fixture-only"]).await;
    history_text(h, cx, "Черновик до паузы");
    freeze(cx).await;
    resume(cx).await;
    assert_sealed(cx);

    freeze(cx).await;
    // Remove the protected note while the client is locked. No stale index
    // may accidentally open the other note or preserve a ghost tab.
    let mut revision = read();
    revision["spaces"]["personal"]["notes"]
        .as_array_mut()
        .unwrap()
        .retain(|note| note["id"] != "shared");
    fs::write(&path, revision.to_string()).unwrap();
    resume(cx).await;
    h.update(cx, |v, _, _| {
        assert!(v.preview_id().is_none() && v.editors.current.is_none());
        assert!(v.io.private.is_none() && !v.io.blocked());
        assert!(v.explorer.tabs.is_empty());
        assert_eq!(
            v.io.store.as_ref().unwrap().public_title("other"),
            Some("Календарь")
        );
    })
    .unwrap();
}
