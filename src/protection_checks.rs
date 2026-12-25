// The parent test verifies the marker directory before either client starts.
async fn verify_protection(h: WindowRef, cx: &mut AsyncApp, side: Option<bool>) {
    use crate::space_protection::{Action as Shield, Destination};
    use videron_map::sync_server::Error;
    let control = std::path::PathBuf::from(std::env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    let signal = |key: &str| std::fs::write(control.with_extension(key), b"ok").unwrap();
    let seen = |key: &str| control.with_extension(key).exists();
    match side {
        Some(true) => {
            signal("shield-a");
            wait_for(h, cx, "second window", |_| seen("shield-b")).await;
            switch_fixture(cx, "backup").await;
        }
        Some(false) => {
            signal("shield-b");
            wait_for(h, cx, "first window protected", |_| seen("shield-saved")).await;
            catalog(h, cx, Catalog::ServerSync);
            wait_for(h, cx, "password needed", |v| {
                v.library.server.transfer.error == Some(Error::Protected)
                    && !v.library.server.transfer.busy
            })
            .await;
        }
        None => {}
    }
    if side != Some(false) {
        menu(h, cx);
        catalog(h, cx, Catalog::Security);
    }
    wait_for(h, cx, "quiet before protection", |v| {
        !v.library.server.transfer.busy && !v.io.shared.busy
    })
    .await;
    catalog(h, cx, Catalog::Shield(Shield::Open));
    wait_for(h, cx, "preflight", |v| v.library.protection.is_some()).await;
    let stage = match side {
        Some(true) => "server",
        Some(false) => "adopt",
        None => "personal",
    };
    for (theme, dark) in [("dark", true), ("light", false)] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(dark);
            let form = v.library.protection.as_ref().unwrap();
            assert_eq!(form.again.is_none(), side == Some(false));
            match (&form.destination, side) {
                (Destination::Server(_, p, _), Some(first)) => {
                    assert_eq!(p.adopt, !first);
                    if first {
                        assert!(p.managed && p.count >= 1);
                    }
                }
                (Destination::Inline, None) => {}
                _ => panic!("wrong protection scope"),
            }
            cx.notify();
        })
        .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(210))
            .await;
        filter_snapshot(h, cx, &format!("protect-{stage}-{theme}"));
    }
    enter_protection_password(h, cx, side == Some(false));
    wait_for(h, cx, "encrypted store installed", |v| {
        let s = v.io.store.as_ref().unwrap();
        !v.access.menu
            && s.encrypted()
            && !v.library.cleanup_pending
            && has_device_text(v, "Собрать команду")
    })
    .await;
    if side.is_some() {
        wait_for(h, cx, "protected copy acknowledged", |v| {
            assert_eq!(v.library.server.transfer.error, None);
            v.server_delivered()
        })
        .await;
    }
    if side == Some(true) {
        signal("shield-saved");
    }
}

fn enter_protection_password(h: WindowRef, cx: &mut AsyncApp, adopting: bool) {
    for i in 0..if adopting { 1 } else { 2 } {
        h.update(cx, |v, w, cx| {
            let form = v.library.protection.as_ref().unwrap();
            let input = if i == 0 {
                &form.password
            } else {
                form.again.as_ref().unwrap()
            };
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
            input.update(cx, |f, cx| {
                f.replace_text_in_range(Some(0..usize::MAX), "test-space-78", w, cx);
                assert!(!f.as_str().contains("test-space-78"));
            });
        })
        .unwrap();
        press(h, cx, "enter");
    }
}
