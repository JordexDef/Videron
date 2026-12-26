async fn extension_checks(
    h: WindowRef,
    cx: &mut AsyncApp,
    dir: &std::path::Path,
    use_engine: bool,
) {
    use crate::extension_ui::{Action as Ext, Screen};
    use videron_map::extensions::Manifest;
    async fn manager(h: WindowRef, cx: &mut AsyncApp) {
        h.update(cx, |v, _, cx| v.open_catalog(cx)).unwrap();
        catalog(h, cx, Catalog::Security);
        click_filter(h, cx, "ext-open");
        wait_for(h, cx, "extensions loaded", |v| {
            v.library
                .extensions
                .as_ref()
                .is_some_and(|p| !p.loading && p.unavailable.is_none())
        })
        .await;
    }
    async fn settled(h: WindowRef, cx: &mut AsyncApp) {
        wait_for(h, cx, "extension saved", |v| {
            !v.io.auto.running && v.library.extensions.is_some()
        })
        .await;
    }
    h.update(cx, |v, _, cx| {
        for n in &mut v.scene_mut().nodes {
            n.selected = n.id == "plan";
        }
        cx.notify();
    })
    .unwrap();
    click_filter(h, cx, "ext-note");
    wait_for(h, cx, "note commands on the map", |v| {
        v.library
            .extensions
            .as_ref()
            .is_some_and(|p| !p.loading && p.target.as_deref() == Some("plan"))
    })
    .await;
    press(h, cx, "escape");
    h.read_with(cx, |v, _| assert!(!v.access.menu)).unwrap();
    for theme in ["light", "dark"] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            cx.notify();
        })
        .unwrap();
        manager(h, cx).await;
        // Replace only the OS file chooser. Exercise the same parser, consent
        // controls, background writer and reload as an interactive install.
        h.update(cx, |v, _, cx| {
            let panel = v.library.extensions.as_mut().unwrap();
            assert!(panel.views.is_empty());
            panel.screen = Screen::Install(Manifest::from_path(&dir.join("view.json")).unwrap());
            cx.notify()
        })
        .unwrap();
        click_filter(h, cx, "ext-confirm");
        settled(h, cx).await;
        filter_snapshot(h, cx, &format!("extension-details-{theme}"));
        click_filter(h, cx, "ext-toggle");
        settled(h, cx).await;
        h.read_with(cx, |v, _| {
            assert!(!v.library.extensions.as_ref().unwrap().views[0].enabled)
        })
        .unwrap();
        click_filter(h, cx, "ext-toggle");
        settled(h, cx).await;
        press(h, cx, "escape");
        filter_snapshot(h, cx, &format!("extensions-{theme}"));
        // Enter the tag list, descend one more level and return to the
        // original row. Visiting the note still requires Enter.
        for key in ["right", "right", "right"] {
            press(h, cx, key);
        }
        h.read_with(cx, |v, _| {
            let panel = v.library.extensions.as_ref().unwrap();
            assert!(matches!(panel.screen, Screen::Spectrum(_, Some(0))));
            assert!(matches!(panel.nav.current(), Some(Ext::Visit(_))));
        })
        .unwrap();
        for (key, selected) in [
            ("escape", Ext::Tag(0)),
            ("left", Ext::Spectrum),
            ("down", Ext::Languages),
            ("down", Ext::Pick),
            ("down", Ext::Details(0)),
            ("right", Ext::View(None)),
        ] {
            press(h, cx, key);
            h.read_with(cx, |v, _| {
                let panel = v.library.extensions.as_ref().unwrap();
                assert_eq!(panel.nav.current(), Some(selected), "{key}");
            })
            .unwrap();
        }
        // Right opens the grant review, but cannot itself grant permission.
        for key in ["right", "right", "shift-tab", "right", "tab"] {
            press(h, cx, key);
            h.read_with(cx, |v, _| {
                assert!(matches!(
                    v.library.extensions.as_ref().unwrap().screen,
                    Screen::Ask(0, _)
                ));
            })
            .unwrap();
        }
        press(h, cx, "left");
        press(h, cx, "escape");
        h.read_with(cx, |v, _| {
            let panel = v.library.extensions.as_ref().unwrap();
            assert!(matches!(panel.screen, Screen::List));
            assert_eq!(panel.nav.current(), Some(Ext::Details(0)));
        })
        .unwrap();
        press(h, cx, "left");
        click_filter(h, cx, "ext-spectrum-0");
        filter_snapshot(h, cx, &format!("extension-tags-{theme}"));
        click_filter(h, cx, "ext-tag-0");
        h.read_with(cx, |v, _| {
            let Screen::Spectrum(tags, Some(0)) = &v.library.extensions.as_ref().unwrap().screen
            else {
                panic!("missing tags")
            };
            assert_eq!(tags[0].0, "поездка");
            assert_eq!(tags[0].1.len(), 2);
        })
        .unwrap();
        click_filter(h, cx, "ext-visit-0");
        h.read_with(cx, |v, _| assert!(v.preview_id().is_some()))
            .unwrap();
        visit_undo_note(h, cx, "plan");
        manager(h, cx).await;
        click_filter(h, cx, "ext-direct-0");
        filter_snapshot(h, cx, &format!("extension-access-{theme}"));
        click_filter(h, cx, "ext-cancel");
        history_text(h, cx, "Маршрут");
        click_filter(h, cx, "ext-command-0");
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        if use_engine {
            click_filter(h, cx, "ext-confirm");
            wait_for(h, cx, "append and open", |v| {
                !v.access.menu && v.preview_id() == Some("plan")
            })
            .await;
            history_text(h, cx, "Маршрут\nИтог #финиш");
            h.read_with(cx, |v, _| {
                let tags = v.io.store.as_ref().unwrap().public_tags("plan");
                assert!(tags.contains(&"поездка".to_owned()) && tags.contains(&"финиш".to_owned()));
            })
            .unwrap();
            press(h, cx, "ctrl-z");
            history_text(h, cx, "Маршрут");
            h.read_with(cx, |v, _| {
                assert_eq!(
                    v.io.store.as_ref().unwrap().public_tags("plan"),
                    ["поездка", "лето"]
                );
            })
            .unwrap();
            manager(h, cx).await;
            if theme == "light" {
                click_filter(h, cx, "ext-view-0");
                click_filter(h, cx, "ext-command-1");
                click_filter(h, cx, "ext-confirm");
                wait_for(h, cx, "create and open", |v| {
                    !v.access.menu
                        && v.preview_id().is_some_and(|id| {
                            v.io.store.as_ref().unwrap().public_title(id) == Some("Черновик")
                        })
                })
                .await;
                history_text(h, cx, "Путь");
                manager(h, cx).await;
            }
        }
        if !use_engine {
            catalog(h, cx, Catalog::Extension(Ext::Back));
            catalog(h, cx, Catalog::Extension(Ext::Back));
        }
        click_filter(h, cx, "ext-view-0");
        click_filter(h, cx, "ext-remove");
        click_filter(h, cx, "ext-cancel");
        click_filter(h, cx, "ext-remove");
        click_filter(h, cx, "ext-confirm");
        settled(h, cx).await;
        h.read_with(cx, |v, _| {
            assert!(v.library.extensions.as_ref().unwrap().views.is_empty())
        })
        .unwrap();
        catalog(h, cx, Catalog::Extension(Ext::Back));
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if use_engine {
        manager(h, cx).await;
        h.update(cx, |v, _, cx| {
            // Keep the installed catalogue empty for the restart assertion.
            v.library
                .extensions
                .as_mut()
                .unwrap()
                .views
                .push(Manifest::from_path(&dir.join("view.json")).unwrap());
            cx.notify()
        })
        .unwrap();
        click_filter(h, cx, "ext-view-0");
        click_filter(h, cx, "ext-launch-0");
        click_filter(h, cx, "ext-confirm");
        wait_for(h, cx, "view ready before lock", |v| {
            v.library.extensions.as_ref().is_some_and(|p| {
                matches!(p.screen, Screen::Running(_))
                    && p.run_status(true) == "Окно расширения открыто"
            })
        })
        .await;
        h.update(cx, |v, w, cx| {
            v.lock_session(w, cx);
            assert!(v.library.extensions.is_none() && !v.access.menu);
        })
        .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(650))
            .await;
        h.read_with(cx, |v, _| assert!(v.library.extensions.is_none()))
            .unwrap();
    }
}
