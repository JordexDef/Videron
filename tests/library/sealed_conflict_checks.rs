// All notes, passwords and credential entries come from the disposable profile.
async fn sealed_conflict_checks(
    h: WindowRef,
    cx: &mut AsyncApp,
    stage: &str,
    path: &std::path::Path,
) {
    use videron_map::idle::NoteTerm;

    let local = ("sealed-pass-local", "Договор №12", "15 мая");
    let peer = ("sealed-pass-remote", "Договор №34", "17 июня");
    let leased = stage.ends_with("-dark");
    h.update(cx, |v, _, cx| {
        v.dark = Some(leased);
        v.switch_to(session::Target::File(path.to_owned(), None), cx);
    })
    .unwrap();
    wait_for(h, cx, "protected branches", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.shared.conflict.is_some()
    })
    .await;

    let original = h.read_with(cx, |v, _| v.io.store.clone().unwrap()).unwrap();
    // Cover both an entirely locked note and an existing, independent local
    // unlock. Even the latter must not authorize either preview.
    if leased {
        let store = original.clone();
        let note = cx
            .background_spawn(async move { store.unlock("contract", local.0).unwrap() })
            .await;
        h.update(cx, |v, _, cx| {
            v.remember_note(&note, NoteTerm::Workspace, cx)
        })
        .unwrap();
    }

    let check_public = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            assert!(v.access.menu && matches!(v.library.page, library_ui::Page::Sync));
            let c = v.io.shared.conflict.as_ref().unwrap();
            assert_eq!(c.key, "note:contract");
            assert!(c.can_preview(false) && c.can_preview(true));
            assert!(
                c.selected().is_none()
                    && c.comparison.rows.is_empty()
                    && c.comparison.previews.is_empty()
            );
            for label in [&c.local, &c.remote] {
                assert!(label.as_ref() == "Заметка под отдельным паролем");
            }
            let store = v.io.store.as_ref().unwrap();
            assert!(store.same_snapshot(&original));
            assert!(store.protected("contract") && store.public_title("contract").is_none());
            assert!(v.io.private.is_none() && v.io.dialog.is_none() && v.editors.current.is_none());
            assert!(!v.io.device.note.saved && !v.reader.sources.contains_key("contract"));
            assert_eq!(v.access.leases.contains_key("contract"), leased);
        })
        .unwrap();
    };
    let show = |cx: &mut AsyncApp, remote: bool| {
        check_public(cx);
        assert!(
            h.read_with(cx, |v, _| v.library.sealed_preview.is_none())
                .unwrap()
        );
        let id = if remote {
            "compare-show-remote"
        } else {
            "compare-show-local"
        };
        click_filter(h, cx, id);
        h.read_with(cx, |v, cx| {
            let form = v.library.sealed_preview.as_ref().unwrap();
            assert_eq!(form.remote, remote);
            assert!(!form.busy && form.error.is_none() && form.text.is_none());
            assert!(form.input.read(cx).secret() == Some(""));
        })
        .unwrap();
    };
    let type_password = |cx: &mut AsyncApp, pass: &str| {
        h.update(cx, |v, w, cx| {
            let form = v.library.sealed_preview.as_ref().unwrap();
            assert!(form.input.read(cx).focus_handle(cx).is_focused(w));
            form.input.update(cx, |field, cx| {
                field.replace_text_in_range(None, pass, w, cx);
                let shown = field
                    .text_for_range(0..usize::MAX, &mut None, w, cx)
                    .unwrap();
                assert!(!shown.is_empty() && shown.chars().all(|ch| ch == '•'));
            });
        })
        .unwrap();
    };
    let done = |v: &MapView| v.library.sealed_preview.as_ref().is_some_and(|f| !f.busy);
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;

    for (remote, selected, opposite) in [(false, local, peer), (true, peer, local)] {
        let (correct, title, date) = selected;
        let (wrong, other_title, other_date) = opposite;
        show(cx, remote);
        type_password(cx, wrong);
        press(h, cx, "enter");
        wait_for(h, cx, "reject the opposite password", done).await;
        h.read_with(cx, |v, cx| {
            let form = v.library.sealed_preview.as_ref().unwrap();
            assert_eq!(form.error, Some(videron_map::vault::PASSWORD));
            assert!(form.text.is_none() && form.input.read(cx).secret() == Some(""));
        })
        .unwrap();
        check_public(cx);
        type_password(cx, correct);
        click_filter(h, cx, "compare-preview-open");
        wait_for(h, cx, "read one protected version", done).await;
        h.read_with(cx, |v, cx| {
            let form = v.library.sealed_preview.as_ref().unwrap();
            assert!(form.error.is_none() && form.input.read(cx).secret() == Some(""));
            let text = form.text.as_ref().unwrap();
            assert!(text.contains(title) && text.contains(date));
            for marker in [
                other_title,
                other_date,
                "entry-private-",
                "sealed-pass-",
                "videron.note",
            ] {
                assert!(!text.contains(marker));
            }
        })
        .unwrap();
        check_public(cx);
        if remote {
            click_filter(h, cx, "compare-preview-close");
        } else {
            press(h, cx, "escape");
        }
        // A second visit to the same side must start with an empty prompt.
        show(cx, remote);
        press(h, cx, "escape");
    }
    check_public(cx);
    if leased {
        // Exercise the real key held by the session after reading the peer.
        catalog(h, cx, Catalog::SyncLater);
        h.update(cx, |v, _, cx| {
            v.show_revision_note("contract");
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
        wait_for(h, cx, "reuse the original local key", |v| {
            v.io.private.is_some()
        })
        .await;
        h.update(cx, |v, w, cx| {
            assert!(v.io.private.as_ref().unwrap().title() == local.1);
            v.act(Action::Close, w, cx);
        })
        .unwrap();
        draw(h, cx);
        menu(h, cx);
        catalog(h, cx, Catalog::Sync);
        cx.background_executor()
            .timer(Duration::from_millis(180))
            .await;
    }
    show(cx, true);
    type_password(cx, peer.0);
    press(h, cx, "enter");
    wait_for(h, cx, "lock with content visible", |v| {
        v.library
            .sealed_preview
            .as_ref()
            .is_some_and(|f| f.text.is_some())
    })
    .await;
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "locked comparison", |v| v.access.frozen.is_some()).await;
    h.read_with(cx, |v, _| {
        assert!(v.library.sealed_preview.is_none() && v.io.shared.conflict.is_none());
        assert!(v.access.leases.is_empty() && v.io.private.is_none() && !v.access.menu);
    })
    .unwrap();
}
