// A uses the old shared code, upgrades to a personal device and publishes.
// B has the same machine name. Both operations must pick by public ID.
use crate::server_ui::DeviceAction as DeviceOp;

fn device_password(h: WindowRef, cx: &mut AsyncApp, upgrade: bool) {
    let password = zeroize::Zeroizing::new(std::env::var("VIDERON_SERVER_PASSWORD").unwrap());
    h.update(cx, |v, w, cx| {
        let state = &v.library.server;
        let f = if upgrade {
            state.devices.as_ref().unwrap().password.as_ref().unwrap()
        } else {
            state.password.as_ref().unwrap()
        };
        f.read(cx).focus_handle(cx).focus(w, cx);
        f.update(cx, |f, cx| {
            f.replace_text_in_range(Some(0..usize::MAX), &password, w, cx);
            assert!(!f.as_str().contains(password.as_str()));
        });
    })
    .unwrap();
    press(h, cx, "enter");
}

async fn verify_legacy_device(h: WindowRef, cx: &mut AsyncApp) {
    catalog(h, cx, Catalog::Device(DeviceOp::Open));
    filter_snapshot(h, cx, "devices-password-dark");
    device_password(h, cx, true);
    wait_for(h, cx, "registered separate grant", |v| {
        let s = &v.library.server;
        let p = s.devices.as_ref().unwrap();
        assert_eq!(p.error, None);
        !s.busy && !p.busy() && s.online() && p.rows.iter().any(|d| d.current)
    })
    .await;
    press(h, cx, "escape");
    assert!(
        h.read_with(cx, |v, _| v.library.server.devices.is_none())
            .unwrap()
    );
}

async fn device_list(h: WindowRef, cx: &mut AsyncApp, theme: &str) -> String {
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    let send = |cx: &mut AsyncApp, op| catalog(h, cx, Catalog::Device(op));
    for _ in 0..2 {
        send(cx, DeviceOp::Open);
        wait_for(h, cx, "two device grants", |v| {
            let p = v.library.server.devices.as_ref().unwrap();
            assert_eq!(p.error, None);
            !p.busy() && p.rows.iter().filter(|d| !d.legacy).count() == 2
        })
        .await;
    }
    let (own, other, shared) = h
        .read_with(cx, |v, _| {
            let s = &v.library.server;
            let rows = &s.devices.as_ref().unwrap().rows;
            let owner = &rows[0];
            let peer = &rows[1];
            assert!(owner.current && !peer.current && !peer.legacy);
            assert_eq!(owner.name, peer.name);
            assert_ne!(owner.id, peer.id);
            assert_eq!(owner.id, s.access.as_ref().unwrap().device_id());
            (
                owner.id.clone(),
                peer.id.clone(),
                rows.iter().find(|d| d.legacy).unwrap().id.clone(),
            )
        })
        .unwrap();
    send(cx, DeviceOp::Ask(own));
    send(cx, DeviceOp::Revoke(other.clone()));
    assert!(
        h.read_with(cx, |v, _| {
            let p = v.library.server.devices.as_ref().unwrap();
            p.target.is_none() && !p.busy()
        })
        .unwrap()
    );
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;
    filter_snapshot(h, cx, &format!("devices-{theme}"));
    send(cx, DeviceOp::Ask(shared));
    filter_snapshot(h, cx, &format!("devices-shared-{theme}"));
    press(h, cx, "escape");
    send(cx, DeviceOp::Ask(other.clone()));
    press(h, cx, "enter");
    assert!(
        h.read_with(cx, |v, _| {
            let p = v.library.server.devices.as_ref().unwrap();
            p.target.as_ref().is_some_and(|d| d.id == other) && !p.busy()
        })
        .unwrap()
    );
    filter_snapshot(h, cx, &format!("devices-revoke-{theme}"));
    other
}

async fn revoke_other(h: WindowRef, cx: &mut AsyncApp, id: String) {
    catalog(h, cx, Catalog::Device(DeviceOp::Revoke(id.clone())));
    wait_for(h, cx, "device revoked", |v| {
        let p = v.library.server.devices.as_ref().unwrap();
        assert_eq!(p.error, None);
        p.revoked && p.target.is_none() && !p.busy() && !p.rows.iter().any(|d| d.id == id)
    })
    .await;
    catalog(h, cx, Catalog::Device(DeviceOp::Open));
    wait_for(h, cx, "rechecked server grants", |v| {
        let p = v.library.server.devices.as_ref().unwrap();
        !p.busy() && p.rows.iter().filter(|d| !d.legacy).count() == 1 && p.rows[0].current
    })
    .await;
    h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
        .unwrap();
}

fn has_device_text(v: &MapView, expected: &str) -> bool {
    let store = v.io.store.as_ref().unwrap();
    store.shared_folder()
        && v.maps[FOLDERS]
            .scene
            .nodes
            .first()
            .and_then(|n| store.editor_note(&n.id))
            .is_some_and(|n| n["plain"] == expected)
}

async fn denied_device(h: WindowRef, cx: &mut AsyncApp, url: &str, body: &str) {
    wait_for(
        h,
        cx,
        "server refused grant and local content survived",
        |v| {
            let s = &v.library.server;
            if !s.denied {
                return false;
            }
            assert!(
                s.access.is_none()
                    && !s.transfer.listening()
                    && !s.online()
                    && !v.server_delivered()
            );
            assert!(has_device_text(v, body));
            !videron_map::sync_server::remembered(&v.server_dir().unwrap(), url).unwrap()
        },
    )
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
}

async fn verify_device_return(h: WindowRef, cx: &mut AsyncApp, url: &str) {
    denied_device(h, cx, url, "offline kept").await;
    cx.background_executor()
        .timer(Duration::from_millis(210))
        .await;
    filter_snapshot(h, cx, "devices-denied-return");
}

async fn verify_two_devices(h: WindowRef, cx: &mut AsyncApp, first: bool) {
    use std::{fs, path::PathBuf};
    let control = PathBuf::from(std::env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    assert_eq!(
        control
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".local/server-test")
            .canonicalize()
            .unwrap()
    );
    let signal = |key: &str| fs::write(control.with_extension(key), b"ok").unwrap();
    let seen = |key: &str| control.with_extension(key).exists();
    let active = |v: &MapView| v.server_delivered() && v.library.server.transfer.listening();
    let update = |cx: &mut AsyncApp, body: &str| {
        let id = h
            .read_with(cx, |v, _| v.maps[FOLDERS].scene.nodes[0].id.clone())
            .unwrap();
        write_history_text(h, cx, &id, body);
        h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
            .unwrap();
    };
    wait_for(h, cx, "events active", active).await;
    if first {
        signal("device-a");
        wait_for(h, cx, "peer subscribed", |_| seen("device-b")).await;
        let peer = device_list(h, cx, "dark").await;
        revoke_other(h, cx, peer.clone()).await;
        // A pending /events can still receive a cursor. The next download
        // must be refused even if the notification arrived successfully.
        update(cx, "only on server");
        wait_for(h, cx, "peer signed back in", |v| {
            seen("device-new") && active(v)
        })
        .await;
        switch_fixture(cx, "off").await;
        wait_for(h, cx, "offline client saved and closed", |_| {
            seen("device-closed")
        })
        .await;
        switch_fixture(cx, "on").await;
        catalog(h, cx, Catalog::ServerRefresh);
        wait_for(h, cx, "owner reconnected", active).await;
        h.update(cx, |v, _, cx| {
            v.dark = Some(false);
            cx.notify()
        })
        .unwrap();
        let other = device_list(h, cx, "light").await;
        assert_ne!(other, peer);
        revoke_other(h, cx, other).await;
        assert!(
            h.read_with(cx, |v, _| has_device_text(v, "only on server"))
                .unwrap()
        );
    } else {
        let url = std::env::var("VIDERON_SERVER_URL").unwrap();
        let _ = device_list(h, cx, "light").await;
        press(h, cx, "escape");
        press(h, cx, "escape");
        catalog(h, cx, Catalog::ServerRemember);
        assert!(
            h.read_with(cx, |v, _| v.library.server.remembered && active(v))
                .unwrap()
        );
        h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
            .unwrap();
        signal("device-b");
        denied_device(h, cx, &url, "Собрать команду").await;
        cx.background_executor()
            .timer(Duration::from_millis(190))
            .await;
        filter_snapshot(h, cx, "devices-denied-light");
        device_password(h, cx, false);
        wait_for(h, cx, "fresh login", |v| {
            assert_eq!(v.library.server.error, None);
            v.library.server.online() && !v.library.server.denied
        })
        .await;
        catalog(h, cx, Catalog::ServerRemember);
        assert!(h.read_with(cx, |v, _| v.library.server.remembered).unwrap());
        h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
            .unwrap();
        // Applying a folder revision waits until the connection sheet closes.
        wait_for(h, cx, "catch up in previous working copy", |v| {
            active(v) && has_device_text(v, "only on server")
        })
        .await;
        signal("device-new");
        wait_for(h, cx, "disconnected", |v| {
            v.library.server.error == Some(videron_map::sync_server::Error::Offline)
        })
        .await;
        update(cx, "offline kept");
        wait_for(h, cx, "saved with no connection", |v| {
            !v.io.auto.dirty() && has_device_text(v, "offline kept")
        })
        .await;
    }
}
