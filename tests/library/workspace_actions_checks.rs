include!("layer_cleanup_checks.rs");
include!("folder_poll_checks.rs");

// Collect the freshly painted button targets. Clear the previous frame first
// so a button left behind by a different workspace cannot satisfy a check.
fn workspace_buttons(h: WindowRef, cx: &mut AsyncApp, expected: &[(&str, bool)]) {
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    h.update(cx, |_, _, cx| cx.notify()).unwrap();
    draw(h, cx);
    FILTER_TARGETS.with(|buttons| {
        let buttons = buttons.borrow();
        for &(name, visible) in expected {
            assert_eq!(
                buttons.contains_key(name),
                visible,
                "{name}, visible controls: {:?}",
                buttons.keys()
            );
        }
    });
}

fn dismiss_workspace_panel(h: WindowRef, cx: &mut AsyncApp) {
    h.update(cx, |v, w, cx| {
        assert!(v.access.menu);
        v.dismiss_session_menu(w, cx);
    })
    .unwrap();
    draw(h, cx);
}

fn check_workspace_menu(h: WindowRef, cx: &mut AsyncApp, personal: bool, encrypted: bool) {
    use library_ui::Page;
    for id in [
        "space-import",
        "space-export",
        "space-server",
        "security",
        "manage",
    ] {
        menu(h, cx);
        workspace_buttons(
            h,
            cx,
            &[
                ("space-import", true),
                ("space-export", true),
                ("space-server", true),
                ("security", true),
                ("manage", true),
                ("attach-folder", true),
                ("session-open", true),
            ],
        );
        click_filter(h, cx, id);
        h.read_with(cx, |v, _| {
            assert!(v.access.menu);
            match id {
                "space-import" => {
                    assert!(matches!(v.library.page, Page::Import) && v.library.importing.is_some())
                }
                "space-export" => {
                    assert!(matches!(v.library.page, Page::Export));
                    let panel = v.library.exporting.as_ref().unwrap();
                    assert_eq!(panel.source.encrypted(), encrypted);
                    assert!(panel.summary().notes > 0);
                    assert_eq!(panel.enabled(), !encrypted);
                }
                "space-server" => {
                    assert!(matches!(v.library.page, Page::Server));
                    assert!(
                        v.library.server.access.is_none() && v.library.server.password.is_some()
                    );
                }
                "security" => assert!(matches!(v.library.page, Page::Security)),
                "manage" => assert!(matches!(v.library.page, Page::Manage)),
                _ => unreachable!(),
            }
        })
        .unwrap();
        match id {
            "space-server" => workspace_buttons(h, cx, &[("new-server-project", false)]),
            "security" => workspace_buttons(
                h,
                cx,
                &[
                    ("protect-space", personal || !encrypted),
                    ("library-password", personal),
                    ("library-remove-password", personal && encrypted),
                ],
            ),
            "manage" => workspace_buttons(
                h,
                cx,
                &[
                    ("reveal-workspace", true),
                    ("move-workspace", true),
                    ("copy-options", !personal),
                ],
            ),
            _ => {}
        }
        dismiss_workspace_panel(h, cx);
    }
}

async fn workspace_action_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    if stage.starts_with("workspace-actions-async-") {
        layer_cleanup_checks(h, cx, stage.ends_with("-dark")).await;
        return;
    }
    if stage.starts_with("workspace-actions-poll-") {
        folder_poll_checks(h, cx, stage).await;
        return;
    }
    if stage.starts_with("workspace-actions-notes-") {
        check_workspace_menu(h, cx, true, false);
        check_note_commands(h, cx).await;
        check_workspace_destination(h, cx).await;
        return;
    }
    let hidden = stage.starts_with("workspace-actions-hidden-");
    let empty = |cx: &mut AsyncApp, demo| {
        h.read_with(cx, |v, _| {
            assert!(v.empty_workspace() && !v.listing() && !v.show_tiles());
            assert_eq!(v.io.store.as_ref().unwrap().demo_available(), demo);
        })
        .unwrap();
        workspace_buttons(
            h,
            cx,
            &[
                ("empty-note", true),
                ("empty-import", true),
                ("empty-demo", demo),
            ],
        );
    };
    empty(cx, !hidden);
    menu(h, cx);
    workspace_buttons(h, cx, &[("open-demo", !hidden)]);
    dismiss_workspace_panel(h, cx);
    click_filter(h, cx, "empty-import");
    h.update(cx, |v, _, cx| {
        assert!(v.access.menu && matches!(v.library.page, library_ui::Page::Import));
        let file =
            v.io.store
                .as_ref()
                .unwrap()
                .path()
                .with_file_name("Запись.md");
        v.read_import(
            vec![file],
            Some(videron_map::note_import::Mode::File),
            FOLDERS,
            cx,
        );
    })
    .unwrap();
    wait_for(h, cx, "first import preview", |v| {
        v.library
            .importing
            .as_ref()
            .is_some_and(|p| p.batch.is_some())
    })
    .await;
    if hidden {
        press(h, cx, "enter");
        wait_for(h, cx, "first import", |v| {
            !v.access.menu
                && v.io
                    .store
                    .as_ref()
                    .is_some_and(|s| s.current_space().notes == 1)
        })
        .await;
    } else {
        press(h, cx, "escape");
        empty(cx, true);
        click_filter(h, cx, "empty-demo");
        assert_eq!(active(h, cx, "Пример карты").await, "demo");
        assert!(h.read_with(cx, |v, _| !v.scene().nodes.is_empty()).unwrap());
        switch(h, cx, "Личное");
        active(h, cx, "Личное").await;
        empty(cx, false);
        click_filter(h, cx, "empty-note");
        created_in(h, cx, "", 1, "text").await;
    }
    workspace_buttons(
        h,
        cx,
        &[
            ("empty-note", false),
            ("empty-import", false),
            ("empty-demo", false),
        ],
    );
}

async fn check_note_commands(h: WindowRef, cx: &mut AsyncApp) {
    let select = |cx: &mut AsyncApp, id: &str, unlocked: bool| {
        let allowed = id != "log";
        let at = h
            .update(cx, |v, w, _| {
                let scene = v.scene();
                let node = scene.nodes.iter().find(|n| n.id == id).unwrap();
                assert_eq!(node.locked, !allowed);
                assert_eq!(v.access.leases.contains_key("log"), unlocked);
                v.center(w) + scene.camera.screen(node.pos)
            })
            .unwrap();
        click(h, cx, at.x, at.y);
        h.read_with(cx, |v, _| {
            assert_eq!(v.scene().count(), 1);
            assert!(v.scene().nodes.iter().any(|n| n.id == id && n.selected));
        })
        .unwrap();
        workspace_buttons(
            h,
            cx,
            &[
                ("bind-metric", allowed),
                ("map-ai", allowed),
                ("map-mcp", allowed),
                ("ext-note", allowed),
            ],
        );
        let strip = FILTER_TARGETS.with(|buttons| {
            let buttons = buttons.borrow();
            let strip = buttons["note-action-strip"];
            let zoom = buttons["folder-camera-minus"];
            let view = buttons["map-view-menu"];
            assert!(strip.top() > view.bottom());
            assert!(strip.contains(&buttons["note-appearance"].center()));
            assert!(strip.bottom() <= zoom.top() || strip.right() < zoom.left());
            if allowed {
                for action in ["bind-metric", "map-ai", "map-mcp", "ext-note"] {
                    assert!(strip.contains(&buttons[action].center()), "{action}");
                }
            }
            strip
        });
        h.update(cx, |v, w, cx| {
            let center = v.center(w);
            let edge = center.y + v.extent(w).y * 0.5;
            assert!((f32::from(strip.center().x) - center.x).abs() <= 2.);
            assert!(f32::from(strip.bottom()) > edge - 85.);
            assert!(f32::from(strip.top()) >= edge - v.note_dock.unwrap().clearance);
            v.notice = Some("Файл сохранён");
            cx.notify();
        })
        .unwrap();
        workspace_buttons(h, cx, &[("note-action-strip", true)]);
        FILTER_TARGETS.with(|buttons| assert_eq!(buttons.borrow()["note-action-strip"], strip));
        h.update(cx, |v, _, cx| {
            v.notice = None;
            cx.notify();
        })
        .unwrap();
        if !unlocked {
            let theme = h
                .read_with(cx, |v, _| {
                    if v.dark == Some(true) {
                        "dark"
                    } else {
                        "light"
                    }
                })
                .unwrap();
            filter_snapshot(h, cx, &format!("note-actions-{id}-{theme}"));
        }
        creation_pointer(h, cx, at, MouseButton::Right, 1);
        workspace_buttons(
            h,
            cx,
            &[
                ("График", allowed),
                ("Копировать для ИИ", allowed),
                ("Расширения", allowed),
                ("Защитить заметку", allowed),
                ("Заблокировать", !allowed && unlocked),
            ],
        );
        press(h, cx, "escape");
    };
    select(cx, "scheme", false);
    select(cx, "log", false);
    open_locked_batch(h, cx, false).await;
    camera_action(h, cx, Action::Close);
    select(cx, "log", true);
    select(cx, "scheme", true);
    let restore = h
        .update(cx, |_, w, _| {
            let size_before = w.viewport_size();
            w.resize(size(px(crate::display::MIN_WIDTH), px(540.)));
            size_before
        })
        .unwrap();
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        draw(h, cx);
        if h.update(cx, |_, w, _| {
            w.viewport_size().width <= px(crate::display::MIN_WIDTH + 1.)
        })
        .unwrap()
        {
            break;
        }
    }
    workspace_buttons(h, cx, &[("note-action-strip", true), ("map-ai", true)]);
    let strip = FILTER_TARGETS.with(|buttons| buttons.borrow()["note-action-strip"]);
    let dark = h
        .update(cx, |v, w, _| {
            let half = v.extent(w) * 0.5;
            let center = v.center(w);
            assert!(f32::from(strip.left()) >= center.x - half.x);
            assert!(f32::from(strip.right()) <= center.x + half.x);
            assert!(f32::from(strip.bottom()) <= center.y + half.y - 65.);
            assert!(f32::from(strip.top()) >= center.y + half.y - v.note_dock.unwrap().clearance);
            v.dark == Some(true)
        })
        .unwrap();
    filter_snapshot(
        h,
        cx,
        if dark {
            "note-actions-narrow-dark"
        } else {
            "note-actions-narrow-light"
        },
    );
    h.update(cx, |_, w, _| w.resize(restore)).unwrap();
    draw(h, cx);
}

async fn check_workspace_destination(h: WindowRef, cx: &mut AsyncApp) {
    let (home, other, project, camera) = h
        .update(cx, |v, _, cx| {
            v.scene_mut().camera.center = p(22., 11.);
            v.scene_mut().camera.zoom = 1.15;
            let profile = v.library.profile.as_ref().unwrap();
            let paths = (
                profile.personal().to_owned(),
                profile.external()[0].clone(),
                profile.external()[1].clone(),
                v.scene().camera,
            );
            cx.notify();
            paths
        })
        .unwrap();
    draw(h, cx);
    let change = |cx: &mut AsyncApp, path| {
        menu(h, cx);
        h.update(cx, |v, w, cx| {
            v.choose_catalog_item(library_ui::CatalogItem::File(path), w, cx)
        })
        .unwrap();
    };
    workspace_buttons(h, cx, &[("workspace-storage-Локальное хранилище", true)]);
    change(cx, other);
    active(h, cx, "Студия").await;
    wait_for(h, cx, "shared folder ready", |v| {
        v.io.shared.ready
            && !v.io.shared.busy
            && v.io.shared.binding == crate::folder_sync::Binding::Folder
    })
    .await;
    workspace_buttons(
        h,
        cx,
        &[
            ("workspace-storage-Папка сверена", true),
            ("workspace-storage-Локальное хранилище", false),
        ],
    );
    check_workspace_menu(h, cx, false, false);
    // Both folders are locally up to date. Only one has a server binding,
    // which must be recognised before any login or transfer has happened.
    change(cx, project);
    active(h, cx, "Проект").await;
    wait_for(h, cx, "offline working copy ready", |v| {
        v.io.shared.ready
            && !v.io.shared.busy
            && v.io.shared.binding == crate::folder_sync::Binding::Linked
    })
    .await;
    workspace_buttons(
        h,
        cx,
        &[
            ("workspace-storage-Нет подключения", true),
            ("workspace-storage-Папка сверена", false),
        ],
    );
    click_filter(h, cx, "sidebar-storage");
    h.read_with(cx, |v, _| {
        assert!(v.access.menu && matches!(v.library.page, library_ui::Page::Server));
        let state = &v.library.server;
        assert!(state.password.is_some() && state.access.is_none() && !state.busy);
        assert!(state.transfer.link.is_none() && !state.transfer.requested);
    })
    .unwrap();
    dismiss_workspace_panel(h, cx);
    // Load the real binding from this disposable profile. Simulate only the
    // offline result of the last exchange, with no live login or transport.
    h.update(cx, |v, _, cx| {
        use videron_map::sync_server::{Error, project::Link};
        assert!(v.library.server.access.is_none() && !v.library.server.online());
        let store = v.io.store.as_ref().unwrap();
        let link = Link::local_for(&v.server_dir().unwrap(), store)
            .unwrap()
            .unwrap();
        assert!(link.matches(store));
        let transfer = &mut v.library.server.transfer;
        transfer.link = Some(link);
        transfer.error = Some(Error::Offline);
        cx.notify();
    })
    .unwrap();
    camera_action(h, cx, Action::Browse(Browse::List(true)));
    camera_action(h, cx, Action::Hand(true));
    h.read_with(cx, |v, _| {
        assert!(v.listing() && v.hand);
        assert_ne!(v.scene().camera, camera);
        assert!(v.access.leases.is_empty());
    })
    .unwrap();
    workspace_buttons(h, cx, &[("workspace-storage-Нет подключения", true)]);
    change(cx, home);
    active(h, cx, "Личное").await;
    draw(h, cx);
    h.read_with(cx, |v, _| {
        assert_eq!(v.idx, FOLDERS);
        assert!(!v.listing() && !v.show_tiles() && !v.hand && !v.space && v.drawing.choosing());
        assert!(v.explorer.selection.is_empty() && v.scene().count() == 0);
        assert_eq!(v.scene().camera, camera);
        assert!(!v.io.shared.ready && !v.io.shared.busy && !v.io.shared.requested);
        let transfer = &v.library.server.transfer;
        assert!(
            transfer.link.is_none()
                && transfer.error.is_none()
                && !transfer.busy
                && !transfer.requested
        );
        assert!(!v.server_delivered() && v.access.leases.is_empty());
    })
    .unwrap();
    workspace_buttons(
        h,
        cx,
        &[
            ("workspace-storage-Папка сверена", false),
            ("workspace-storage-Нет подключения", false),
            ("workspace-storage-Локальное хранилище", true),
        ],
    );
}
