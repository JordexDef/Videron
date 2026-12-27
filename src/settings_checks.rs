// Test the real sidebar, map and editor shortcuts. Each pair of launches shares
// one disposable profile. The voice probe uses the in-memory meter fixture.
async fn settings_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::settings::Section::*;
    let theme = stage.rsplit('-').next().unwrap();
    let dark = theme == "dark";
    active(h, cx, "Личное").await;
    #[cfg(windows)]
    if stage.starts_with("settings-shutdown-") {
        return stop_session_services(h, cx).await;
    }
    let section = |cx: &mut AsyncApp, expected: Option<crate::settings::Section>| {
        h.read_with(cx, |v, _| {
            assert_eq!(v.library.settings, expected);
            assert_eq!(v.access.menu, expected.is_some());
            assert_eq!(v.library.voice.is_some(), expected == Some(Voice));
            assert_eq!(v.library.extensions.is_some(), expected == Some(Extensions));
            assert_eq!(v.library.agents.is_some(), expected == Some(Agents));
        })
        .unwrap();
    };
    let check_theme = |cx: &mut AsyncApp, selected: Option<bool>| {
        h.update(cx, |v, w, _| {
            assert_eq!(v.dark, selected);
            if let Some(value) = selected {
                assert_eq!(v.dark(w), value);
            }
        })
        .unwrap()
    };
    section(cx, None);
    if stage.starts_with("settings-reopen-") {
        check_theme(cx, Some(dark));
        visit_undo_note(h, cx, "plan");
        history_text(h, cx, "План поездки");
        return;
    }

    check_theme(cx, None);
    click_filter(h, cx, "sidebar-settings");
    for (id, value) in [
        ("theme-dark", Some(true)),
        ("theme-light", Some(false)),
        ("theme-system", None),
    ] {
        click_filter(h, cx, id);
        section(cx, Some(General));
        check_theme(cx, value);
    }
    press(h, cx, "right");
    check_theme(cx, Some(false));
    press(h, cx, "left");
    check_theme(cx, None);
    click_filter(h, cx, if dark { "theme-dark" } else { "theme-light" });
    check_theme(cx, Some(dark));
    filter_snapshot(h, cx, &format!("settings-general-{theme}"));
    #[cfg(windows)]
    {
        wait_for(h, cx, "update preferences", |v| v.updates.initialized).await;
        // Use the ordinary settings controls in a disposable profile. Neither
        // startup nor a manual click in the smoke harness may contact GitHub.
        let automatic = h.read_with(cx, |v, _| v.updates.prefs.automatic).unwrap();
        for expected in [!automatic, automatic] {
            click_filter(h, cx, "updates-auto");
            h.read_with(cx, |v, _| {
                let profile = v.library.profile.as_ref().unwrap();
                assert_eq!(profile.load_updates().unwrap().automatic, expected);
                assert_eq!(v.updates.prefs.automatic, expected);
            })
            .unwrap();
        }
        click_filter(h, cx, "updates-action");
        h.read_with(cx, |v, _| {
            assert_eq!(v.updates.phase, crate::update_ui::Phase::Idle);
            assert!(!v.updates.badge());
        })
        .unwrap();
    }

    for (key, page) in [
        ("ctrl-tab", Space),
        ("ctrl-shift-tab", General),
        ("down", Space),
        ("up", General),
    ] {
        press(h, cx, key);
        section(cx, Some(page));
    }
    for (id, page) in [
        ("settings-space", Space),
        ("settings-security", Security),
        ("settings-sync", Sync),
        ("settings-voice", Voice),
    ] {
        click_filter(h, cx, id);
        section(cx, Some(page));
        filter_snapshot(h, cx, &format!("{id}-{theme}"));
        if page == Security {
            check_idle_picker(h, cx, theme);
            section(cx, Some(Security));
        }
    }
    click_filter(h, cx, "settings-sync");
    click_filter(h, cx, "settings-server");
    h.read_with(cx, |v, _| {
        assert!(matches!(v.library.page, crate::library_ui::Page::Server));
        assert!(v.library.server.password.is_some());
    })
    .unwrap();
    let address = "settings-test.invalid:8743";
    enter_name(h, cx, address);
    for pair in [true, false] {
        h.update(cx, |v, w, cx| {
            let input = v.library.server.password.as_ref().unwrap();
            input.update(cx, |f, cx| {
                f.replace_text_in_range(None, "test value", w, cx);
                assert_eq!(f.secret(), Some("test value"));
            });
        })
        .unwrap();
        catalog(h, cx, Catalog::ServerMode);
        h.update(cx, |v, w, cx| {
            assert_eq!(v.library.server.pair, pair);
            assert_eq!(v.library.name.as_ref().unwrap().read(cx).as_str(), address);
            let input = v.library.server.password.as_ref().unwrap().read(cx);
            assert_eq!(input.secret(), Some(""));
            assert!(input.focus_handle(cx).is_focused(w));
        })
        .unwrap();
    }
    click_filter(h, cx, "settings-back");
    section(cx, Some(Sync));
    h.read_with(cx, |v, _| {
        assert!(v.library.server.password.is_none() && v.library.name.is_none());
    })
    .unwrap();
    click_filter(h, cx, "settings-space");
    click_filter(h, cx, "settings-manage");
    catalog(h, cx, Catalog::Relocate);
    h.read_with(cx, |v, _| {
        assert!(matches!(
            v.library.page,
            crate::library_ui::Page::Relocate(_)
        ));
    })
    .unwrap();
    click_filter(h, cx, "settings-back");
    h.read_with(cx, |v, _| {
        assert!(matches!(v.library.page, crate::library_ui::Page::Manage));
    })
    .unwrap();
    click_filter(h, cx, "settings-back");
    section(cx, Some(Space));
    click_filter(h, cx, "settings-protect");
    section(cx, Some(Security));
    click_filter(h, cx, "settings-voice");
    // The device picker owns arrows and the first Escape while expanded.
    click_filter(h, cx, "voice-list");
    press(h, cx, "down");
    press(h, cx, "escape");
    section(cx, Some(Voice));
    h.read_with(cx, |v, _| {
        v.library.voice.as_ref().unwrap().check_inactive(
            None,
            videron_map::voice::Language::Ru,
            None,
        )
    })
    .unwrap();
    click_filter(h, cx, "voice-test");
    let meter = h
        .read_with(cx, |v, _| v.library.voice.as_ref().unwrap().check_meter())
        .unwrap();
    click_filter(h, cx, "settings-voice");
    assert!(std::sync::Arc::ptr_eq(
        &meter,
        &h.read_with(cx, |v, _| v.library.voice.as_ref().unwrap().check_meter())
            .unwrap()
    ));
    click_filter(h, cx, "ext-open");
    wait_meter(cx, &meter, 1).await;
    section(cx, Some(Extensions));
    wait_for(h, cx, "extensions in settings", |v| {
        v.library.extensions.as_ref().is_some_and(|p| !p.loading)
    })
    .await;
    filter_snapshot(h, cx, &format!("settings-extensions-{theme}"));
    click_filter(h, cx, "agent-settings");
    section(cx, Some(Agents));
    wait_for(h, cx, "agents in settings", |v| {
        v.library.agents.as_ref().is_some_and(|p| !p.busy)
    })
    .await;
    filter_snapshot(h, cx, &format!("settings-agents-{theme}"));
    click_filter(h, cx, "settings-help");
    section(cx, Some(Help));
    filter_snapshot(h, cx, &format!("settings-help-{theme}"));
    click_filter(h, cx, "settings-general");
    section(cx, Some(General));
    press(h, cx, "escape");
    section(cx, None);

    press(h, cx, "ctrl-,");
    section(cx, Some(General));
    click_filter(h, cx, "settings-voice");
    section(cx, Some(Voice));
    press(h, cx, "escape");
    section(cx, None);

    // A settings shortcut must not close the editor, switch document tabs or
    // lose the insertion point, even when opened immediately after an edit.
    write_history_text(h, cx, "plan", "План");
    press(h, cx, "ctrl-,");
    section(cx, Some(General));
    press(h, cx, "ctrl-tab");
    section(cx, Some(Space));
    press(h, cx, "escape");
    section(cx, None);
    editor_text(h, cx, " поездки");
    history_text(h, cx, "План поездки");
    wait_for(h, cx, "save after closing settings", |v| v.io.auto.saved()).await;
    check_theme(cx, Some(dark));

    let initial = h
        .update(cx, |_, w, _| {
            let initial = w.viewport_size();
            w.resize(size(px(860.), px(480.)));
            initial
        })
        .unwrap();
    for _ in 0..100 {
        if h.update(cx, |_, w, _| w.viewport_size().height <= px(481.))
            .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    h.update(cx, |_, w, _| assert!(w.viewport_size().height <= px(481.)))
        .unwrap();
    press(h, cx, "ctrl-,");
    click_filter(h, cx, "settings-security");
    section(cx, Some(Security));
    let lock = filter_target_center(h, cx, "manual-lock");
    let timer = filter_target_center(h, cx, "idle-time");
    assert!(timer.y < lock.y && lock.y < px(480.));
    click_filter(h, cx, "idle-time");
    filter_snapshot(h, cx, &format!("idle-short-{theme}"));
    let first = filter_target_center(h, cx, "idle-time-0");
    let last = filter_target_center(h, cx, "idle-time-6");
    assert!(first.y >= px(15.) && first.y < last.y && last.y <= px(465.));
    click_filter(h, cx, "idle-time-6");
    filter_target_center(h, cx, "apply-minutes");
    click_filter(h, cx, "cancel-minutes");
    click_filter(h, cx, "settings-help");
    section(cx, Some(Help));
    click_filter(h, cx, "settings-general");
    section(cx, Some(General));
    press(h, cx, "escape");
    h.update(cx, |_, w, _| w.resize(initial)).unwrap();
}

// Exercise the rendered language picker, then relaunch from the same profile.
// The first two note titles deliberately collide with interface keys.
async fn check_english_ui(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = stage.rsplit('-').next().unwrap();
    active(h, cx, "Atlas").await;
    let labels = |cx: &mut AsyncApp, language: &str| {
        h.read_with(cx, |v, _| {
            assert_eq!(v.library.language.locale(), language);
            let name = |id: &str| {
                v.maps[FOLDERS]
                    .scene
                    .nodes
                    .iter()
                    .find(|n| n.id == id)
                    .unwrap()
                    .title
                    .as_str()
            };
            assert_eq!(name("plan"), "Карта");
            assert_eq!(name("literal"), "Без названия");
            assert_eq!(
                name("empty"),
                if language == "en" {
                    "Untitled"
                } else {
                    "Без названия"
                }
            );
            assert_eq!(v.io.store.as_ref().unwrap().public_title("empty"), Some(""));
        })
        .unwrap();
    };
    if stage.starts_with("settings-en-return-") {
        labels(cx, "en");
        h.update(cx, |v, w, _| assert_eq!(v.dark(w), theme == "dark"))
            .unwrap();
        visit_undo_note(h, cx, "plan");
        history_text(h, cx, "Настройки {title} · Карта");
        return;
    }
    labels(cx, "ru");
    let shot =
        |cx: &mut AsyncApp, name: &str| filter_snapshot(h, cx, &format!("english-{name}-{theme}"));
    press(h, cx, "ctrl-,");
    click_filter(
        h,
        cx,
        if theme == "dark" {
            "theme-dark"
        } else {
            "theme-light"
        },
    );
    click_filter(h, cx, "language-settings");
    wait_for(h, cx, "language list", |v| {
        v.library.extensions.as_ref().is_some_and(|p| !p.loading)
    })
    .await;
    for (id, language) in [
        ("lang-builtin-1", "en"),
        ("lang-builtin-0", "ru"),
        ("lang-builtin-1", "en"),
    ] {
        click_filter(h, cx, id);
        labels(cx, language);
    }
    press(h, cx, "escape");
    for tab in crate::settings::Section::ALL {
        click_filter(h, cx, tab.id());
        wait_for(h, cx, "loaded English section", |v| {
            v.library.extensions.as_ref().is_none_or(|p| !p.loading)
                && v.library.agents.as_ref().is_none_or(|p| !p.busy)
        })
        .await;
        assert!(crate::tr(tab.title()).is_ascii());
        shot(cx, tab.id());
        if tab == crate::settings::Section::Sync {
            click_filter(h, cx, "settings-server");
            shot(cx, "server");
            click_filter(h, cx, "settings-back");
        }
    }
    press(h, cx, "escape");
    labels(cx, "en");
    shot(cx, "map");
    press(h, cx, "ctrl-k");
    global_query(h, cx, "Настройки {title}", &["plan"]).await;
    shot(cx, "search");
    press(h, cx, "escape");
    for id in ["plan", "board", "quick", "d"] {
        visit_undo_note(h, cx, id);
        if id == "plan" {
            history_text(h, cx, "Настройки {title} · Карта");
        }
        if id == "d" {
            data_idle(h, cx).await;
        }
        shot(cx, id);
    }
    let raw = data_text(h, cx);
    click_filter(h, cx, "grid-table");
    data_idle(h, cx).await;
    assert_eq!(grid_state(h, cx).0, 2); // header plus two records
    shot(cx, "csv");
    click_filter(h, cx, "grid-text");
    assert_eq!(data_text(h, cx), raw);
    wait_for(h, cx, "clean library", |v| {
        !v.io.auto.dirty() && v.io.auto.error.is_none()
    })
    .await;
}

// Settings uses the synthetic level meter in smoke builds. Never open a
// physical microphone or send a shutdown or lock event to the desktop.
#[cfg(windows)]
async fn stop_session_services(h: WindowRef, cx: &mut AsyncApp) {
    click_filter(h, cx, "sidebar-settings");
    click_filter(h, cx, "settings-voice");
    click_filter(h, cx, "voice-test");
    let meter = h
        .read_with(cx, |v, _| v.library.voice.as_ref().unwrap().check_meter())
        .unwrap();
    for _ in 0..100 {
        if cx.update(|cx| session::watching_session(cx)) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    assert!(cx.update(|cx| session::watching_session(cx)));
    h.update(cx, |v, _, cx| v.shutdown_checkpoint(cx))
        .unwrap()
        .await;
    wait_meter(cx, &meter, 1).await;
    h.update(cx, |v, _, cx| {
        assert!(v.library.voice.is_none() && v.library.shared_note.is_none());
        v.clear_projection(cx);
        v.io.store = None;
    })
    .unwrap();
    for _ in 0..2 {
        h.update(cx, |v, _, cx| {
            assert!(v.io.store.is_none());
            session::stop_observation(cx);
            assert!(!session::watching_session(cx));
            v.shutdown_checkpoint(cx)
        })
        .unwrap()
        .await;
    }
}

// Smoke profiles start with no timer. Navigation alone must never change
// the lock policy, including when a custom value is already selected.
fn check_idle_picker(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    let minutes = |cx: &mut AsyncApp| cx.update(|cx| session::preferences(cx).idle_minutes);
    assert_eq!(minutes(cx), 0);
    press(h, cx, "tab");
    press(h, cx, "space");
    press(h, cx, "down");
    assert_eq!(minutes(cx), 0);
    filter_snapshot(h, cx, &format!("idle-menu-{theme}"));
    filter_target_center(h, cx, "idle-time-0");
    press(h, cx, "escape");
    assert_eq!(minutes(cx), 0);
    press(h, cx, "space");
    press(h, cx, "down");
    press(h, cx, "shift-tab");
    h.update(cx, |v, w, _| {
        assert!(v.focus.is_focused(w));
        assert!(!v.library.idle_picker.get().is_some_and(|p| p.is_open()));
    })
    .unwrap();
    assert_eq!(minutes(cx), 0);

    click_filter(h, cx, "idle-time");
    click_filter(h, cx, "idle-time-2");
    assert_eq!(minutes(cx), 5);
    for apply in [false, true] {
        click_filter(h, cx, "idle-time");
        press(h, cx, "end");
        press(h, cx, "enter");
        h.update(cx, |v, w, cx| {
            let input = v.access.custom.as_ref().expect("custom idle time");
            input.update(cx, |field, cx| {
                assert!(field.focus_handle(cx).is_focused(w));
                assert_eq!(field.as_str(), "5");
                field.replace_text_in_range(None, "17", w, cx);
                assert_eq!(field.as_str(), "17");
            });
        })
        .unwrap();
        assert_eq!(minutes(cx), 5);
        if apply {
            press(h, cx, "enter");
            assert_eq!(minutes(cx), 17);
        } else {
            click_filter(h, cx, "cancel-minutes");
            assert_eq!(minutes(cx), 5);
        }
    }
    filter_snapshot(h, cx, &format!("idle-custom-{theme}"));
    click_filter(h, cx, "idle-time");
    press(h, cx, "home");
    assert_eq!(minutes(cx), 17);
    press(h, cx, "enter");
    assert_eq!(minutes(cx), 0);
}

// Simulate both values of the OS appearance callback without changing the
// desktop of the user running this test. All controls are real GPUI elements.
async fn display_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::display::Display;
    if stage == "display-two-windows" {
        return display_two_windows(h, cx).await;
    }
    let theme = stage.rsplit('-').next().unwrap();
    let dark = theme == "dark";
    active(h, cx, "Личное").await;
    let os = |cx: &mut AsyncApp, next: bool, expected: bool| {
        h.update(cx, |v, w, cx| {
            Display::simulate_theme(cx, Some(next));
            v.system_theme_changed(w, cx);
            assert_eq!(v.dark(w), expected);
        })
        .unwrap();
        draw(h, cx);
        h.read_with(cx, |v, cx| {
            assert_eq!(v.display.dark.get(), expected);
            if let Some(editor) = &v.editors.current {
                let e = editor.read(cx);
                assert_eq!(e.pal.bg, if expected { DARK.bg } else { LIGHT.bg });
                assert_eq!(e.title.read(cx).dark, expected);
            }
            if let Some(field) = &v.library.server.password {
                assert_eq!(field.read(cx).dark, expected);
            }
        })
        .unwrap();
    };
    let assert_scale = |cx: &mut AsyncApp, n: u16, reduced: bool| {
        h.update(cx, |v, w, cx| {
            assert_eq!(Display::options(cx).percent, n);
            assert_eq!(Display::options(cx).reduce_motion, reduced);
            assert!(v.display.percent() <= n);
            if reduced {
                assert!(v.reduced_motion(cx))
            }
            let pt = point(px(100.), px(52.));
            let bounds = Bounds::new(pt, size(px(40.), px(12.)));
            let native = crate::display::ime_bounds(bounds, w, cx);
            let back = crate::display::ime_point(native.origin, w, cx);
            assert!((back.x - pt.x).abs() < px(0.01));
            assert!(
                (native.size.height.as_f32() - 12. * v.display.percent() as f32 / 100.).abs()
                    < 0.01
            );
        })
        .unwrap();
    };
    let shot =
        |cx: &mut AsyncApp, name: &str| filter_snapshot(h, cx, &format!("display-{name}-{theme}"));
    // The test must also work on machines with reduced motion enabled.
    cx.update(|cx| {
        Display::simulate_native_motion(cx, Some(false));
        cx.set_reduce_motion(false);
    });
    os(cx, !dark, !dark);
    os(cx, dark, dark);
    if stage.starts_with("display-reopen-") {
        assert_scale(cx, 120, true);
        visit_undo_note(h, cx, "plan");
        history_text(h, cx, "План поездки");
        press(h, cx, "ctrl-,");
        click_filter(h, cx, "scale-reset");
        click_filter(h, cx, "reduce-motion");
        assert_scale(cx, 100, false);
        return;
    }
    assert_scale(cx, 100, false);
    let initial = h
        .update(cx, |v, w, _| {
            (w.viewport_size(), w.scale_factor(), v.scene().camera.zoom)
        })
        .unwrap();
    click_filter(h, cx, "sidebar-settings");
    // Simulate the accessibility override without changing host preferences.
    cx.update(|cx| cx.set_reduce_motion(true));
    h.read_with(cx, |v, cx| {
        assert!(crate::display::reduced_motion(cx) && v.reduced_motion(cx));
        assert!(!Display::options(cx).reduce_motion);
    })
    .unwrap();
    shot(cx, "system-motion");
    click_filter(h, cx, "system-motion");
    FILTER_TARGETS.with(|buttons| assert!(!buttons.borrow().contains_key("reduce-motion")));
    assert_scale(cx, 100, false);
    cx.update(|cx| cx.set_reduce_motion(false));
    click_filter(h, cx, if dark { "theme-dark" } else { "theme-light" });
    os(cx, !dark, dark);
    click_filter(h, cx, "theme-system");
    os(cx, dark, dark);
    click_filter(h, cx, "scale-down");
    assert_scale(cx, 90, false);
    press(h, cx, "ctrl-0");
    assert_scale(cx, 100, false);
    for _ in 0..2 {
        click_filter(h, cx, "scale-up");
    }
    click_filter(h, cx, "reduce-motion");
    assert_scale(cx, 120, true);
    h.update(cx, |v, w, _| {
        let z = v.display.percent() as f32 / 100.;
        assert!((initial.1 * z - w.scale_factor()).abs() < 0.001);
        assert!((w.viewport_size().width * z - initial.0.width).abs() < px(0.1));
        assert_eq!(v.scene().camera.zoom, initial.2);
    })
    .unwrap();
    shot(cx, "settings");
    cx.update(|cx| Display::simulate_native_motion(cx, Some(true)));
    click_filter(h, cx, "system-motion");
    assert_scale(cx, 120, true);
    cx.update(|cx| Display::simulate_native_motion(cx, Some(false)));
    filter_target_center(h, cx, "reduce-motion");
    assert_scale(cx, 120, true);
    for _ in 0..3 {
        click_filter(h, cx, "scale-up");
    }
    assert_scale(cx, 150, true);
    h.update(cx, |v, w, _| {
        let size = w.viewport_size();
        assert!(size.width.as_f32() >= crate::display::MIN_WIDTH - 1.);
        assert!(size.height.as_f32() >= crate::display::MIN_HEIGHT - 1.);
        assert!(v.display.percent() <= 150);
    })
    .unwrap();
    shot(cx, "limit");
    for _ in 0..3 {
        click_filter(h, cx, "scale-down");
    }
    assert_scale(cx, 120, true);
    click_filter(h, cx, "settings-sync");
    click_filter(h, cx, "settings-server");
    os(cx, !dark, !dark);
    os(cx, dark, dark);
    shot(cx, "server");
    click_filter(h, cx, "settings-back");
    press(h, cx, "escape");
    h.update(cx, |v, _, cx| {
        v.io.busy = Some("Открываю пространство…");
        cx.notify();
    })
    .unwrap();
    shot(cx, "busy");
    h.update(cx, |v, _, cx| {
        v.io.busy = None;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    write_history_text(h, cx, "plan", "План");
    os(cx, !dark, !dark);
    os(cx, dark, dark);
    editor_text(h, cx, " поездки");
    history_text(h, cx, "План поездки");
    shot(cx, "editor");
    wait_for(h, cx, "saved display test", |v| v.io.auto.saved()).await;
}

async fn display_two_windows(first: WindowRef, cx: &mut AsyncApp) {
    use crate::display::Display;
    use videron_map::canvas_model::world_point;
    active(first, cx, "Личное").await;
    let (path, profile) = first
        .read_with(cx, |v, _| {
            (
                v.io.store
                    .as_ref()
                    .unwrap()
                    .path()
                    .with_file_name("second.json"),
                v.library.profile.clone(),
            )
        })
        .unwrap();
    let file = workspace_file::load_file(&path, None).unwrap();
    let options = cx.update(|cx| window_options(true, cx));
    let second = cx
        .open_window(options, |w, cx| {
            cx.new(move |cx| {
                let mut view = MapView::initial(w, cx, Some(file));
                view.library.profile = profile;
                view
            })
        })
        .await
        .unwrap();
    // Hidden native windows can start with a 1px swap chain. Follow the
    // same sizing path as the primary smoke window before fitting the board.
    second
        .update(cx, |_, w, _| w.resize(size(px(1220.), px(840.))))
        .unwrap();
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        if second.update(cx, |_, w, _| viewport(w).x > 800.).unwrap() {
            break;
        }
    }
    let windows = [(first, "first"), (second, "second")].map(|(h, id)| {
        draw(h, cx);
        visit_undo_note(h, cx, id);
        let editor = h
            .read_with(cx, |v, _| v.editors.current.clone().unwrap())
            .unwrap();
        (h, id, editor, editor_doc(h, cx))
    });
    // Both surfaces have painted before the first event. Observe one OS
    // appearance in both windows before inspecting either rendered frame.
    for (dark, theme) in [(false, "light"), (true, "dark"), (false, "return")] {
        cx.update(|cx| Display::simulate_theme(cx, Some(dark)));
        for (h, ..) in &windows {
            h.update(cx, |v, w, cx| {
                assert!(v.dark.is_none());
                v.system_theme_changed(w, cx);
                assert_eq!(v.dark(w), dark);
            })
            .unwrap();
        }
        for (h, id, editor, original) in &windows {
            draw(*h, cx);
            assert_eq!(editor_doc(*h, cx), *original);
            h.update(cx, |v, w, cx| {
                assert_eq!(v.editors.current.as_ref(), Some(editor));
                let ed = editor.read(cx);
                let pal = if dark { DARK } else { LIGHT };
                assert_eq!(ed.pal.bg, pal.bg);
                let items = &ed.doc.body[0]["board"]["elements"];
                let edge = |i: usize| ed.check_canvas_screen(world_point(&items[i], p(0., 48.)));
                let frame = w.render_to_image().unwrap();
                frame
                    .save(format!("output/display-{id}-{theme}.png"))
                    .unwrap();
                let size = w.viewport_size();
                let sample = |name: &str, at: Point<Pixels>, rgb: u32| {
                    let x = (f32::from(at.x) * frame.width() as f32 / f32::from(size.width)) as u32;
                    let y =
                        (f32::from(at.y) * frame.height() as f32 / f32::from(size.height)) as u32;
                    let [_, r, g, b] = rgb.to_be_bytes();
                    assert!(
                        x > 4 && y > 4 && x + 4 < frame.width() && y + 4 < frame.height(),
                        "{id} {name} lies outside the visible frame"
                    );
                    let count = (x - 4..=x + 4)
                        .flat_map(|x| (y - 4..=y + 4).map(move |y| (x, y)))
                        .filter(|&(x, y)| {
                            let c = frame.get_pixel(x, y).0;
                            c[0].abs_diff(r) < 4 && c[1].abs_diff(g) < 4 && c[2].abs_diff(b) < 4
                        })
                        .count();
                    assert!(
                        count >= 18,
                        "{id} {theme} {name} ({x},{y}) expected #{rgb:06x}, got {:?}",
                        frame.get_pixel(x, y)
                    );
                };
                sample(
                    "theme stroke",
                    edge(0),
                    if dark { 0xd4d4d4 } else { 0x232323 },
                );
                sample("fixed stroke", edge(1), 0xd4d4d4);
                sample(
                    "header",
                    ed.check_workbook_cell(2, 0, 2),
                    if dark { 0x2a2a2a } else { 0xe9eaee },
                );
                sample("body", ed.check_workbook_cell(2, 2, 2), pal.bg);
            })
            .unwrap();
        }
    }
    cx.update(|cx| Display::simulate_theme(cx, None));
    second.update(cx, |_, w, _| w.remove_window()).unwrap();
}

#[cfg(windows)]
async fn placement_check(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::display::placement::{apply_hidden, snapshot};
    let theme = stage.rsplit('-').next().unwrap();
    active(h, cx, "Личное").await;
    draw(h, cx);
    let initial = h
        .update(cx, |v, w, cx| {
            assert_eq!(v.dark(w), theme == "dark");
            let s = snapshot(w, cx).unwrap();
            let previous = v.window_file.as_ref().unwrap().previous.as_ref();
            assert_eq!(previous.is_some(), stage.contains("reopen"));
            if let Some(previous) = previous {
                assert_eq!(s.display, previous.display);
            }
            let mut options = WindowOptions::default();
            crate::display::placement::secondary(w, cx, &mut options);
            assert!(options.display_id.is_some());
            assert!(matches!(
                options.window_bounds,
                Some(WindowBounds::Windowed(_))
            ));
            s
        })
        .unwrap();
    let expected = h
        .update(cx, |_, w, cx| {
            let display = w.display(cx).unwrap();
            let work = display.visible_bounds().size;
            let width = (work.width - px(160.)).clamp(px(890.), px(1080.));
            let height = (work.height - px(140.)).clamp(px(500.), px(720.));
            let offset = point(px(67.), px(73.));
            Bounds::new(display.bounds().origin + offset, size(width, height))
        })
        .unwrap();
    if !stage.contains("reopen") {
        assert!(!initial.maximized);
        apply_hidden(h, cx, WindowBounds::Windowed(expected));
    }
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    draw(h, cx);
    h.update(cx, |v, w, cx| {
        let p = snapshot(w, cx).unwrap();
        eprintln!("{stage} {p:?}, viewport {:?}", w.viewport_size());
        for (actual, expected) in [
            (p.x, 67.),
            (p.y, 73.),
            (p.width, expected.size.width.as_f32()),
            (p.height, expected.size.height.as_f32()),
        ] {
            assert!(
                (actual - expected).abs() <= 1.1,
                "{stage} {actual} expected {expected}"
            );
        }
        assert!(
            (w.viewport_size().width.as_f32() * v.display.percent() as f32 / 100. - p.width).abs()
                < 2.
        );
        let before = v.io.busy.replace("test");
        assert!(!v.request_close(w, cx));
        // This synthetic busy state has no completion callback. Withdraw
        // its deferred close before exercising DPI and placement changes.
        v.io.cancel_close_wait();
        v.io.busy = before;
        assert!(v.window_file.is_some());
    })
    .unwrap();
    press(h, cx, "ctrl-,");
    if !stage.contains("reopen") {
        check_dpi_change(h, cx, |cx, dpi| {
            if dpi == 144 {
                cx.update(|cx| {
                    crate::display::Display::simulate_native_motion(cx, Some(false));
                    cx.set_reduce_motion(false);
                });
                filter_snapshot(h, cx, &format!("window-dpi-{theme}"));
                for desired in [true, false] {
                    click_filter(h, cx, "reduce-motion");
                    assert_eq!(
                        cx.update(|cx| crate::display::Display::options(cx).reduce_motion),
                        desired
                    );
                }
            }
        })
        .await;
    }
    filter_snapshot(h, cx, &format!("window-{theme}"));
    press(h, cx, "escape");
    h.update(cx, |v, w, cx| {
        assert!(v.request_close(w, cx));
        assert!(v.window_file.is_none());
    })
    .unwrap();
}

// Exercise GPUI's Windows message handler in the isolated hidden window.
// The real desktop DPI and monitor arrangement are left untouched.
#[cfg(windows)]
async fn check_dpi_change(
    h: WindowRef,
    cx: &mut AsyncApp,
    mut check: impl FnMut(&mut AsyncApp, usize),
) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::{
            GetClientRect, GetWindowRect, IsWindowVisible, SendMessageW, WM_DPICHANGED,
        },
    };
    let (hwnd, scale, view, zoom) = h
        .update(cx, |v, w, _| {
            let RawWindowHandle::Win32(native) =
                HasWindowHandle::window_handle(w).unwrap().as_raw()
            else {
                unreachable!()
            };
            (
                native.hwnd.get() as HWND,
                w.scale_factor(),
                w.viewport_size(),
                v.display.percent() as f32 / 100.,
            )
        })
        .unwrap();
    let mut outer = RECT::default();
    let mut client = RECT::default();
    unsafe {
        assert_eq!(IsWindowVisible(hwnd), 0);
        assert_ne!(GetWindowRect(hwnd, &mut outer), 0);
        assert_ne!(GetClientRect(hwnd, &mut client), 0);
    }
    let base = (scale / zoom * 96.).round() as usize;
    for dpi in [120, 144, base] {
        let factor = dpi as f32 / base as f32;
        // The real non-client frame dimensions remain fixed for this simulation.
        let mut suggested = outer;
        suggested.right += (client.right as f32 * (factor - 1.)).round() as i32;
        suggested.bottom += (client.bottom as f32 * (factor - 1.)).round() as i32;
        // SAFETY: the test owns this window on the current thread. SendMessageW
        // synchronously consumes the suggested rect before it goes out of scope.
        unsafe {
            SendMessageW(
                hwnd,
                WM_DPICHANGED,
                dpi | (dpi << 16),
                (&suggested as *const RECT) as isize,
            );
        }
        cx.background_executor()
            .timer(Duration::from_millis(45))
            .await;
        draw(h, cx);
        h.update(cx, |v, w, _| {
            assert_eq!(v.display.percent(), (zoom * 100.).round() as u16);
            assert!((w.scale_factor() - zoom * dpi as f32 / 96.).abs() < 0.001);
            assert!((view.width - w.viewport_size().width).abs() < px(1.));
            assert!((view.height - w.viewport_size().height).abs() < px(1.));
        })
        .unwrap();
        check(cx, dpi);
    }
}
