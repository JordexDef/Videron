// Only the explicitly ignored test installs a device in this hidden window.
// The ordinary test exercises a live session lease without touching the OS store.
async fn delete_locked_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str, dir: &std::path::Path) {
    active(h, cx, "Личное").await;
    let enroll = stage == "locked-batch-device";
    assert!(cx.update(|cx| session::device(cx).is_none()));
    if enroll {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
        let library: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("library.json")).unwrap()).unwrap();
        assert!(library["spaces"]["personal"]["notes"] == fixture["space"]["notes"]);
        cx.update(|cx| session::set_test_profile(dir, cx));
    }

    let check_locked = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, _| {
            let store = v.io.store.as_ref().unwrap();
            assert!(store.protected("log"));
            assert_eq!(store.public_title("log"), None);
            assert!(store.public_links("log").eq(["scheme"]));
            let log = v.scene().nodes.iter().find(|n| n.id == "log").unwrap();
            assert_eq!(log.title, "Зашифрованная заметка");
            assert!(log.plain.is_empty());
            assert!(v.io.private.is_none() && !v.reader.sources.contains_key("log"));
            assert!(
                v.explorer
                    .tab_names
                    .iter()
                    .all(|n| !n.contains("Полевой журнал"))
            );
        })
        .unwrap();
    };
    check_locked(cx);
    if stage != "locked-batch-reopen" {
        // Leaving the editor intentionally retains a workspace lease. Cancel
        // must preserve it and the optional device entry, confirmation must not.
        open_locked_batch(h, cx, enroll).await;
        h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
            .unwrap();
        draw(h, cx);
        check_locked(cx);
        if !enroll {
            capture(h, cx, "protected-titles").await;
            protected_title_checks(h, cx);
            check_locked(cx);
        }
        let (at, credential) = h
            .update(cx, |v, w, cx| {
                let log = v.scene().nodes.iter().find(|n| n.id == "log").unwrap();
                let target = session::device(cx)
                    .map(|d| (d, v.io.store.as_ref().unwrap().note_target("log").unwrap()));
                (v.center(w) + v.scene().camera.screen(log.pos), target)
            })
            .unwrap();
        click(h, cx, at.x, at.y);
        press(h, cx, "delete");
        h.update(cx, |v, _, _| assert!(v.io.dialog.is_some()))
            .unwrap();
        if !enroll {
            capture(h, cx, "map-delete-locked").await;
        }
        press(h, cx, "escape");
        check_locked(cx);
        h.update(cx, |v, _, _| {
            assert!(v.io.dialog.is_none() && v.access.leases.contains_key("log"));
            assert_eq!(v.scene().count(), 1);
        })
        .unwrap();
        if let Some((device, target)) = &credential {
            assert!(device.enabled(target).unwrap());
        }
        press(h, cx, "delete");
        press(h, cx, "enter");
        wait_for(h, cx, "save protected deletion", |v| {
            assert_eq!(v.io.auto.error, None);
            v.scene().nodes.len() == 1 && v.io.auto.saved()
        })
        .await;
        h.update(cx, |v, _, _| {
            assert!(!v.access.leases.contains_key("log"));
            assert!(!v.io.store.as_ref().unwrap().protected("log"));
            assert!(v.explorer.tabs.is_empty());
            assert_eq!(v.scene().nodes.len(), 1);
            assert_eq!(v.scene().nodes[0].id, "scheme");
        })
        .unwrap();
        if let Some((device, target)) = &credential {
            assert!(!device.enabled(target).unwrap());
        }
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("library.json")).unwrap()).unwrap();
        let notes = saved["spaces"]["personal"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0]["id"], "scheme");
        press(h, cx, "ctrl-z");
        wait_for(h, cx, "save protected restore", |v| v.io.auto.saved()).await;
        check_locked(cx);
    }
    // Both immediately after undo and in a new process the private title and
    // attachment must only reappear after explicit authentication.
    h.update(cx, |v, _, cx| {
        assert!(!v.access.leases.contains_key("log"));
        assert!(v.visible_private_caption("log", cx).is_none());
    })
    .unwrap();
    if stage == "locked-batch-reopen" {
        // This fresh process has neither a session lease nor an OS device.
        // Partial input must be discarded when the user returns to the map.
        double_click_locked_log(h, cx, false);
        check_locked(cx);
        h.update(cx, |v, w, cx| {
            let input = v.io.dialog.as_ref().unwrap().input.as_ref().unwrap();
            input.update(cx, |field, cx| {
                field.replace_text_in_range(None, "discard-me", w, cx);
            });
        })
        .unwrap();
        press(h, cx, "escape");
        draw(h, cx);
        check_locked(cx);
        h.update(cx, |v, _, cx| {
            assert!(v.io.dialog.is_none() && !v.io.opening_locked_note());
            assert!(v.preview.is_none() && v.editors.current.is_none());
            assert!(!v.access.leases.contains_key("log"));
            assert!(v.visible_private_caption("log", cx).is_none());
        })
        .unwrap();
        h.update(cx, |v, _, cx| {
            v.library.language.start("en".to_owned());
            v.library.language.bind();
            cx.notify();
        })
        .unwrap();
        double_click_locked_log(h, cx, false);
        check_locked(cx);
        capture(h, cx, "english-note-unlock").await;
        submit_locked_batch_password(h, cx, false).await;
    } else {
        open_locked_batch(h, cx, false).await;
    }
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(h, cx);
    check_locked(cx);
    if stage == "locked-batch-reopen" {
        // The user selected a workspace lease. Reopening in this session
        // should reuse it without a password prompt, even for one frame.
        double_click_locked_log(h, cx, true);
        wait_for(h, cx, "resume protected note", |v| v.io.private.is_some()).await;
        h.update(cx, |v, w, cx| {
            assert!(v.io.dialog.is_none());
            assert_eq!(v.io.private.as_ref().unwrap().id(), "log");
            v.act(Action::Close, w, cx);
        })
        .unwrap();
        draw(h, cx);
        check_locked(cx);
    }
}

fn protected_title_checks(h: WindowRef, cx: &mut AsyncApp) {
    use crate::protected_title::Sample;
    let (tab, tree, labels, original, lease) = h
        .update(cx, |v, w, cx| {
            // A workspace lease still exposes the real caption after the editor closes.
            // Test the locked animation only while the simulated scene has no lease.
            assert_eq!(v.visible_private_caption("log", cx), Some("Полевой журнал"));
            let lease = v.access.leases.remove("log").unwrap();
            assert!(v.visible_private_caption("log", cx).is_none());
            let tab = v
                .explorer
                .tabs
                .iter()
                .position(|t| t == &Tab::Note("log".into()))
                .unwrap();
            // Only swap the presentation for these synchronous draws. Preserve
            // the real scene, history, and encrypted store for the deletion test.
            let original = std::mem::take(v.scene_mut());
            let log = original.nodes.iter().find(|n| n.id == "log").unwrap();
            let offsets = [
                p(0., 0.),
                p(-160., 0.),
                p(160., 0.),
                p(0., -140.),
                p(0., 140.),
            ];
            for (i, pos) in offsets.into_iter().enumerate() {
                let mut node = log.clone();
                if i != 0 {
                    node.id = format!("sealed-{i}");
                }
                node.pos = pos;
                node.pinned = true;
                node.selected = false;
                // Simulate stale private data in a projection. None of it
                // may affect the tab cache or the size and position of dots.
                node.title = format!("stale-private-{}", "x".repeat(i * 24));
                v.scene_mut().nodes.push(node);
            }
            let old = (tab, v.explorer.tree, v.labels, original, lease);
            v.explorer.tree = true;
            v.labels = true;
            v.sync_explorer(true);
            assert!(v.tab_hidden(&v.explorer.tabs[tab]));
            assert!(!v.explorer.tab_names[tab].contains("stale-private"));
            v.focus.focus(w, cx);
            cx.notify();
            old
        })
        .unwrap();
    let motion = |cx: &mut AsyncApp, at| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.simulate_mouse_move(at, cx))
            .unwrap();
    };
    for theme in ["light", "dark"] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            v.scene_mut().camera.center = p(0., 0.);
            v.scene_mut().camera.zoom = 1.;
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
        // Drive full GPUI paints with an unchanged pointer. Count actual
        // next-frame callbacks, including after an unrelated later redraw.
        let probe = |cx: &mut AsyncApp, name: &str, moving: bool| {
            AnyWindowHandle::from(h)
                .update(cx, |_, w, cx| {
                    w.simulate_next_frame(cx);
                    let start = std::time::Instant::now();
                    for (ms, reduced) in [
                        (0, true),
                        (0, false),
                        (400, false),
                        (1150, false),
                        (6000, false),
                    ] {
                        cx.set_global(Sample {
                            now: start + Duration::from_millis(ms),
                            reduced,
                        });
                        w.refresh();
                        w.draw(cx).clear(cx);
                        cx.remove_global::<Sample>();
                        assert_eq!(
                            w.simulate_next_frame(cx),
                            usize::from(!reduced && moving && ms < 1150),
                            "{theme} {name} {ms} reduced={reduced}"
                        );
                        if ms == 400 && (moving || name == "idle") {
                            w.render_to_image()
                                .unwrap()
                                .save(format!("output/protected-titles-{name}-{theme}.png"))
                                .unwrap();
                        }
                    }
                })
                .unwrap();
        };
        let (map, strip) = h
            .update(cx, |v, w, _| {
                let scroll = &v.explorer.tab_scroll;
                let center = v.center(w);
                assert!((0..5).all(|i| v.label_hits.borrow().center(i).is_some()));
                (
                    point(px(center.x), px(center.y)),
                    scroll.bounds_for_item(tab).unwrap().center() + scroll.offset(),
                )
            })
            .unwrap();
        let away = point(px(1.), px(1.));
        motion(cx, away);
        probe(cx, "idle", false);
        motion(cx, map);
        probe(cx, "map", true);
        h.update(cx, |v, _, _| {
            v.scene_mut().press(p(0., 0.), true, false);
            v.scene_mut().drag(p(12., 0.));
        })
        .unwrap();
        probe(cx, "drag", false);
        h.update(cx, |v, w, cx| v.map_multitouch(map, map, 1., w, cx))
            .unwrap();
        probe(cx, "pinch", false);
        let (x, y) = batch_row(h, cx, "log", false);
        motion(cx, point(px(x), px(y)));
        probe(cx, "pair", true);
        motion(cx, strip);
        probe(cx, "tab-hover", true);
        motion(cx, away);
        probe(cx, "leave", false);
        h.update(cx, |v, w, cx| v.focus_tab(tab, w, cx)).unwrap();
        probe(cx, "tab-focus", true);
        h.update(cx, |v, w, cx| v.leave_tabs(w, cx)).unwrap();
        probe(cx, "blur", false);
    }
    h.update(cx, |v, _, cx| {
        v.explorer.tree = tree;
        v.labels = labels;
        *v.scene_mut() = original;
        assert!(v.access.leases.insert("log".into(), lease).is_none());
        assert_eq!(v.visible_private_caption("log", cx), Some("Полевой журнал"));
        v.sync_explorer(false);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
}

fn double_click_locked_log(h: WindowRef, cx: &mut AsyncApp, leased: bool) {
    draw(h, cx);
    let at = h
        .update(cx, |v, w, cx| {
            assert!(session::device(cx).is_none());
            let scene = v.scene();
            let log = scene.nodes.iter().find(|n| n.id == "log").unwrap();
            v.center(w) + scene.camera.screen(log.pos)
        })
        .unwrap();
    click(h, cx, at.x, at.y);
    h.update(cx, |v, _, _| {
        assert!(v.preview.is_none() && v.io.dialog.is_none());
    })
    .unwrap();
    let position = point(px(at.x), px(at.y));
    let button = MouseButton::Left;
    for event in [
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            click_count: 2,
            ..Default::default()
        }),
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            click_count: 2,
            ..Default::default()
        }),
    ] {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
        // No extra command or polling. The first frame must already accept
        // a password, and the trailing mouse-up must not dismiss the prompt.
        h.update(cx, |v, w, cx| {
            assert_eq!(v.preview_id(), Some("log"));
            if leased {
                assert!(v.io.dialog.is_none());
                assert!(v.io.busy.is_some() || v.io.private.is_some());
                return;
            }
            assert!(v.io.opening_locked_note() && v.io.private.is_none());
            assert!(!v.access.leases.contains_key("log"));
            let dialog = v.io.dialog.as_ref().expect("expected password prompt");
            assert!(!dialog.remember);
            let input = dialog.input.as_ref().unwrap().read(cx);
            assert!(input.as_str().is_empty());
            assert!(input.focus_handle(cx).is_focused(w));
        })
        .unwrap();
    }
}

async fn open_locked_batch(h: WindowRef, cx: &mut AsyncApp, enroll: bool) {
    h.update(cx, |v, _, cx| {
        v.show_revision_note("log");
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    wait_for(h, cx, "protected preview", |v| {
        v.preview_id() == Some("log")
    })
    .await;
    h.update(cx, |v, w, cx| {
        assert!(v.io.private.is_none() && !v.reader.sources.contains_key("log"));
        v.act(Action::UnlockNote, w, cx);
    })
    .unwrap();
    submit_locked_batch_password(h, cx, enroll).await;
}

async fn submit_locked_batch_password(h: WindowRef, cx: &mut AsyncApp, enroll: bool) {
    h.update(cx, |v, w, cx| {
        let dialog = v.io.dialog.as_mut().unwrap();
        assert!(!dialog.remember);
        dialog.term = videron_map::idle::NoteTerm::Workspace;
        dialog.remember = enroll;
        dialog.input.as_ref().unwrap().update(cx, |field, cx| {
            field.replace_text_in_range(None, "document-fixture-only", w, cx);
        });
    })
    .unwrap();
    press(h, cx, "enter");
    wait_for(h, cx, "explicit password", |v| v.io.private.is_some()).await;
    h.update(cx, |v, _, _| {
        assert_eq!(v.io.private.as_ref().unwrap().title(), "Полевой журнал");
        assert_eq!(v.io.device.note.saved, enroll);
        assert_eq!(v.reader.sources["log"].open().files[0].data.len(), 40521);
    })
    .unwrap();
}
