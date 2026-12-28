// Independent, disposable processes. Credentials checks never use a real profile.
const LIBRARY_NEW: &str = "library-change-only";
const NOTE_NEW: &str = "note-change-only";

fn fill_protection(h: WindowRef, cx: &mut AsyncApp, values: &[&str]) {
    draw(h, cx);
    h.update(cx, |v, w, cx| {
        let d = v.io.dialog.as_ref().expect("password form");
        let fields = d
            .current
            .iter()
            .chain(&d.input)
            .chain(&d.again)
            .collect::<Vec<_>>();
        assert_eq!(fields.len(), values.len());
        for (f, value) in fields.into_iter().zip(values) {
            f.update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..usize::MAX), value, w, cx)
            });
        }
    })
    .unwrap();
}
async fn apply_protection(h: WindowRef, cx: &mut AsyncApp, values: &[&str]) {
    fill_protection(h, cx, values);
    press(h, cx, "enter");
    let label = match values.len() {
        3 => "change password",
        2 => "initial password",
        _ => "unlock or remove",
    };
    wait_for(h, cx, label, |v| !v.io.blocked()).await;
}
async fn expect_bad_current(h: WindowRef, cx: &mut AsyncApp) {
    fill_protection(h, cx, &["wrong-fixture-value", NOTE_NEW, NOTE_NEW]);
    press(h, cx, "enter");
    for _ in 0..800 {
        if h.update(cx, |v, _, _| v.io.busy.is_none()).unwrap() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    h.update(cx, |v, _, _| {
        assert_eq!(v.io.error, Some(videron_map::vault::PASSWORD));
        assert!(v.io.dialog.is_some());
    })
    .unwrap();
}
fn password_settings(h: WindowRef, cx: &mut AsyncApp) {
    menu(h, cx);
    catalog(h, cx, Catalog::Security);
}
async fn password_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = if stage.ends_with("light") {
        "light"
    } else {
        "dark"
    };
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        cx.notify();
    })
    .unwrap();
    let snap =
        |cx: &mut AsyncApp, name: &str| filter_snapshot(h, cx, &format!("password-{name}-{theme}"));
    let open_note = |cx: &mut AsyncApp, id: &str| {
        h.update(cx, |v, w, cx| {
            v.open_target(id, w, cx);
        })
        .unwrap();
        draw(h, cx);
    };
    if stage == "password-device" {
        // Device credentials were enrolled by the parent for the Go fixture.
        h.update(cx, |v, _, _| assert!(v.io.device.file.saved))
            .unwrap();
        open_note(cx, "log");
        wait_for(h, cx, "device unlock", |v| v.io.private.is_some()).await;
        click_filter(h, cx, "ed-password");
        expect_bad_current(h, cx).await;
        h.update(cx, |v, _, _| assert!(v.io.device.note.saved))
            .unwrap();
        apply_protection(h, cx, &["document-fixture-only", NOTE_NEW, NOTE_NEW]).await;
        h.update(cx, |v, _, _| {
            assert!(v.io.private.is_some() && !v.io.device.note.saved);
            assert!(v.io.device.file.saved);
        })
        .unwrap();
        click_filter(h, cx, "ed-back");
        password_settings(h, cx);
        click_filter(h, cx, "library-password");
        expect_bad_current(h, cx).await;
        h.update(cx, |v, _, _| assert!(v.io.device.file.saved))
            .unwrap();
        apply_protection(h, cx, &["workspace-fixture-only", LIBRARY_NEW, LIBRARY_NEW]).await;
        h.update(cx, |v, _, _| assert!(!v.io.device.file.saved))
            .unwrap();
        return;
    }
    if stage.starts_with("password-open-") {
        password_settings(h, cx);
        snap(cx, "settings");
        click_filter(h, cx, "library-remove-password");
        snap(cx, "remove");
        apply_protection(h, cx, &[LIBRARY_NEW]).await;
        h.update(cx, |v, _, _| {
            let s = v.io.store.as_ref().unwrap();
            assert!(!s.encrypted() && s.protected("account"));
            assert!(s.unlock("account", TEMP_PASSWORD).is_err());
            assert!(s.unlock("account", NOTE_NEW).is_ok());
        })
        .unwrap();
        return;
    }
    if stage == "password-plain" {
        h.update(cx, |v, _, _| {
            let s = v.io.store.as_ref().unwrap();
            assert!(!s.encrypted() && s.protected("account") && !s.protected("plain"));
            assert_eq!(s.public_title("plain"), Some("План на завтра"));
        })
        .unwrap();
        return;
    }
    open_note(cx, "account");
    let add = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .update(cx, |e, cx| e.insert_widget("credentials", w, cx));
        })
        .unwrap();
        draw(h, cx);
    };
    add(cx);
    snap(cx, "credentials");
    press(h, cx, "escape");
    assert!(!editor_doc(h, cx).iter().any(|b| b["type"] == "credentials"));
    add(cx);
    fill_protection(h, cx, &[TEMP_PASSWORD, "typo-fixture-only"]);
    press(h, cx, "enter");
    h.update(cx, |v, w, cx| {
        assert_eq!(v.io.error, Some("Пароли не совпадают"));
        let d = v.io.dialog.as_ref().unwrap();
        assert!(
            d.again
                .as_ref()
                .unwrap()
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
        );
    })
    .unwrap();
    apply_protection(h, cx, &[TEMP_PASSWORD, TEMP_PASSWORD]).await;
    assert_eq!(
        editor_doc(h, cx)
            .iter()
            .filter(|b| b["type"] == "credentials")
            .count(),
        1
    );
    h.update(cx, |v, w, cx| {
        let input = v
            .editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .widget_input()
            .unwrap();
        input.update(cx, |f, cx| {
            f.replace_text_in_range(None, "private-account-fixture", w, cx)
        });
    })
    .unwrap();
    draw(h, cx);
    click_filter(h, cx, "ed-password");
    snap(cx, "change-note");
    press(h, cx, "tab");
    press(h, cx, "shift-tab");
    h.update(cx, |v, w, cx| {
        let d = v.io.dialog.as_ref().unwrap();
        assert!(
            d.current
                .as_ref()
                .unwrap()
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
        );
        assert!(!v.io.private.as_ref().unwrap().can_remove_password());
    })
    .unwrap();
    expect_bad_current(h, cx).await;
    h.update(cx, |v, _, _| {
        assert!(
            v.io.store
                .as_ref()
                .unwrap()
                .unlock("account", TEMP_PASSWORD)
                .is_ok()
        )
    })
    .unwrap();
    apply_protection(h, cx, &[TEMP_PASSWORD, NOTE_NEW, NOTE_NEW]).await;
    assert!(
        editor_doc(h, cx)
            .iter()
            .any(|b| b["entries"][0]["resource"] == "private-account-fixture")
    );
    click_filter(h, cx, "ed-back");
    open_note(cx, "plain");
    editor_title(h, cx, "План на завтра");
    click_filter(h, cx, "ed-lock");
    apply_protection(h, cx, &[TEMP_PASSWORD, TEMP_PASSWORD]).await;
    h.update(cx, |v, w, cx| v.act(Action::UnlockNote, w, cx))
        .unwrap();
    // Exercise the Mac choices even on CI without a sensor. This profile
    // has no item, so retry returns to the password without touching Keychain.
    h.update(cx, |v, _, cx| {
        let path = v.io.store.as_ref().unwrap().path().parent().unwrap();
        session::set_test_profile(&path.join("empty-device"), cx);
        v.io.dialog.as_mut().unwrap().touch_id = Some(false);
        cx.notify();
    })
    .unwrap();
    snap(cx, "touch-setup");
    click_filter(h, cx, "require-touch-id");
    h.update(cx, |v, _, _| {
        assert!(v.io.remember());
        assert_eq!(v.io.dialog.as_ref().unwrap().touch_id, Some(true));
    })
    .unwrap();
    click_filter(h, cx, "require-touch-id");
    h.update(cx, |v, _, cx| {
        assert!(
            !v.io.remember(),
            "deselecting Touch ID must not permit silent access"
        );
        let target = v.io.store.as_ref().unwrap().note_target("plain").unwrap();
        let state = &mut v.io.device.note;
        state.saved = true;
        state.target = Some(target.clone());
        state.message = Some(videron_map::device::TOUCH_ID_RETRY);
        let device = session::device(cx).unwrap();
        assert!(state.can_retry_touch_id(cx));
        device.lock(&target);
        assert!(!state.can_retry_touch_id(cx));
        device.verified(&target);
        cx.notify();
    })
    .unwrap();
    h.update(cx, |v, _, cx| {
        let d = v.io.dialog.as_mut().unwrap();
        d.term = videron_map::idle::NoteTerm::Minutes(15);
        d.touch_id = None;
        cx.notify();
    })
    .unwrap();
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    draw(h, cx);
    FILTER_TARGETS.with(|buttons| {
        let buttons = buttons.borrow();
        assert!(!buttons.contains_key("remember-device"));
        assert!(!buttons.contains_key("retry-note-touch-id"));
    });
    h.update(cx, |v, _, cx| {
        v.io.dialog.as_mut().unwrap().touch_id = Some(false);
        cx.notify();
    })
    .unwrap();
    snap(cx, "touch-retry");
    click_filter(h, cx, "retry-note-touch-id");
    h.update(cx, |v, _, _| {
        assert!(
            v.io.opening_locked_note(),
            "retry did not request the same note"
        );
    })
    .unwrap();
    // Drive the render after the background job completes even when this
    // test window is occluded. sync_access installs the fallback on a frame.
    wait_for(h, cx, "device retry", |v| !v.io.device.checking).await;
    draw(h, cx);
    h.update(cx, |v, _, _| {
        assert!(v.io.dialog.is_some() && !v.io.device.note.saved);
        assert!(v.io.private.is_none() && !v.io.remember());
        assert!(v.io.device.note.message.is_none());
        assert_eq!(
            v.io.dialog.as_ref().unwrap().term,
            videron_map::idle::NoteTerm::Minutes(15)
        );
    })
    .unwrap();
    // Navigating the list must neither submit the password nor change the
    // selected policy until confirmed. Enter in the field still unlocks.
    let term = |cx: &AsyncApp| {
        h.read_with(cx, |v, _| {
            assert!(v.io.busy.is_none());
            v.io.dialog.as_ref().unwrap().term
        })
        .unwrap()
    };
    snap(cx, "unlock");
    fill_protection(h, cx, &[TEMP_PASSWORD]);
    let previous = term(cx);
    press(h, cx, "tab");
    press(h, cx, "enter");
    press(h, cx, "end");
    press(h, cx, "escape");
    assert_eq!(term(cx), previous);
    press(h, cx, "space");
    press(h, cx, "home");
    press(h, cx, "down");
    press(h, cx, "enter");
    assert_eq!(term(cx), videron_map::idle::NoteTerm::Minutes(5));
    click_filter(h, cx, "note-unlock-time");
    snap(cx, "unlock-choices");
    click_filter(h, cx, "note-unlock-time-0");
    assert_eq!(term(cx), videron_map::idle::NoteTerm::Close);
    draw(h, cx);
    h.update(cx, |v, w, cx| {
        let d = v.io.dialog.as_ref().unwrap();
        assert!(!d.remember);
        assert!(d.input.as_ref().unwrap().focus_handle(cx).is_focused(w));
    })
    .unwrap();
    press(h, cx, "enter");
    wait_for(h, cx, "unlock after choosing a duration", |v| {
        !v.io.blocked() && v.io.private.is_some()
    })
    .await;
    click_filter(h, cx, "ed-password");
    click_filter(h, cx, "remove-note-password");
    apply_protection(h, cx, &[TEMP_PASSWORD]).await;
    h.update(cx, |v, _, _| {
        assert!(!v.io.store.as_ref().unwrap().protected("plain"))
    })
    .unwrap();
    click_filter(h, cx, "ed-back");
    password_settings(h, cx);
    click_filter(h, cx, "library-password");
    snap(cx, "set");
    apply_protection(h, cx, &[TEMP_PASSWORD, TEMP_PASSWORD]).await;
    password_settings(h, cx);
    click_filter(h, cx, "library-password");
    snap(cx, "change-library");
    expect_bad_current(h, cx).await;
    apply_protection(h, cx, &[TEMP_PASSWORD, LIBRARY_NEW, LIBRARY_NEW]).await;
    h.update(cx, |v, _, _| {
        assert!(v.io.store.as_ref().unwrap().encrypted())
    })
    .unwrap();
}
