// An isolated local folder and an offline profile. No actual account or
// network connection is used in this window. See server_management for peers.
async fn working_copy_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use library_ui::{Page, working_copy::Action as Op};
    let dark = stage.ends_with("dark");
    let theme = if dark { "dark" } else { "light" };
    let act = |cx: &mut AsyncApp, action| catalog(h, cx, Catalog::Copy(action));
    let file = h
        .update(cx, |v, w, cx| {
            v.dark = Some(dark);
            v.focus.focus(w, cx);
            cx.notify();
            let store = v.io.store.as_ref().unwrap();
            assert_eq!(store.encrypted(), dark);
            assert_eq!(store.current_space().notes, 1);
            store.path().to_owned()
        })
        .unwrap();
    let before = std::fs::read(&file).unwrap();
    check_workspace_menu(h, cx, false, dark);
    let unchanged = |cx: &mut AsyncApp| {
        assert_eq!(std::fs::read(&file).unwrap(), before);
        h.read_with(cx, |v, _| {
            assert_eq!(v.io.store.as_ref().unwrap().path(), file);
            assert!(v.library.detach.is_none());
        })
        .unwrap();
    };
    menu(h, cx);
    catalog(h, cx, Catalog::Manage);
    catalog(h, cx, Catalog::Forget(file.clone()));
    press(h, cx, "escape");
    unchanged(cx);
    click_filter(h, cx, "copy-options");
    wait_for(
        h,
        cx,
        "offline working copy",
        |v| matches!(&v.library.page, Page::Copy(r) if r.link.is_some()),
    )
    .await;
    workspace_buttons(h, cx, &[("copy-detach", true), ("copy-remove", true)]);
    cx.background_executor()
        .timer(Duration::from_millis(170))
        .await;
    filter_snapshot(h, cx, &format!("copy-options-{theme}"));
    act(cx, Op::Remove);
    press(h, cx, "enter");
    act(cx, Op::Confirm);
    unchanged(cx);
    filter_snapshot(h, cx, &format!("copy-offline-{theme}"));
    act(cx, Op::Acknowledge);
    press(h, cx, "enter");
    unchanged(cx);
    press(h, cx, "escape");
    act(cx, Op::Remove);
    h.read_with(cx, |v, _| {
        assert!(matches!(&v.library.page,Page::Copy(r) if !r.acknowledged))
    })
    .unwrap();
    press(h, cx, "escape");
    act(cx, Op::Detach);
    filter_snapshot(h, cx, &format!("copy-detach-{theme}"));
    press(h, cx, "enter");
    unchanged(cx);
    if dark {
        // Detaching retains the encrypted local file. A later delete must
        // ask again, now warning that there may be no second copy at all.
        act(cx, Op::Confirm);
        wait_for(h, cx, "detached without login", |v| !v.access.menu).await;
        unchanged(cx);
        menu(h, cx);
        catalog(h, cx, Catalog::Manage);
        act(cx, Op::Options);
        wait_for(
            h,
            cx,
            "no server link",
            |v| matches!(&v.library.page,Page::Copy(r) if r.link.is_none()),
        )
        .await;
        workspace_buttons(h, cx, &[("copy-detach", false), ("copy-remove", true)]);
    } else {
        press(h, cx, "escape");
    }
    act(cx, Op::Remove);
    act(cx, Op::Acknowledge);
    act(cx, Op::Confirm);
    if dark {
        wait_for(h, cx, "unlock personal before delete", |v| {
            v.io.dialog.is_some() || v.io.pending_path.is_some()
        })
        .await;
        press(h, cx, "escape");
        unchanged(cx);
        menu(h, cx);
        catalog(h, cx, Catalog::Manage);
        act(cx, Op::Options);
        wait_for(
            h,
            cx,
            "review again",
            |v| matches!(&v.library.page, Page::Copy(r) if r.link.is_none()),
        )
        .await;
        act(cx, Op::Remove);
        act(cx, Op::Acknowledge);
        act(cx, Op::Confirm);
        wait_for(h, cx, "confirm on personal unlock", |v| {
            v.io.dialog.is_some() || v.io.pending_path.is_some()
        })
        .await;
        fill_protection(h, cx, &[LIBRARY_NEW]);
        press(h, cx, "enter");
    }
    wait_for(h, cx, "personal after local delete", |v| {
        v.io.store.as_ref().is_some_and(|s| s.library()) && !v.access.menu
    })
    .await;
    assert!(!file.exists());
    h.read_with(cx, |v, _| {
        let profile = v.library.profile.as_ref().unwrap();
        assert_eq!(profile.active(), profile.personal());
        assert!(profile.external().is_empty());
        assert!(v.access.recent.iter().all(|(p, _)| p != &file));
        assert!(v.library.detach.is_none());
    })
    .unwrap();
}
