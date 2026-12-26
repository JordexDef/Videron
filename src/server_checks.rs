// Only the disposable loopback fixture in tools/server-test.ps1 is eligible.
async fn server_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let url = std::env::var("VIDERON_SERVER_URL").unwrap();
    let address = url
        .strip_prefix("https://")
        .and_then(|s| s.parse::<std::net::SocketAddr>().ok())
        .expect("expected the loopback server fixture");
    assert!(address.ip().is_loopback() && address.port() != 0);
    if stage == "server-restored" {
        wait_for(h, cx, "automatic login", |v| {
            v.library.server.online()
                && v.library.server.strict
                && v.library.server.remembered
                && v.library.server.projects().len() == 2
        })
        .await;
        menu(h, cx);
        catalog(h, cx, Catalog::Server);
        catalog(h, cx, Catalog::ServerRemember);
        wait_for(h, cx, "turn off saved session", |v| {
            v.library.server.online() && !v.library.server.remembered
        })
        .await;
        return;
    }
    if stage == "server-disabled" {
        cx.background_executor()
            .timer(Duration::from_millis(380))
            .await;
        menu(h, cx);
        catalog(h, cx, Catalog::Server);
        h.update(cx, |v, _, cx| {
            assert!(!v.library.server.online() && !v.library.server.busy);
            assert_eq!(v.library.name.as_ref().unwrap().read(cx).as_str(), url);
            assert_eq!(
                v.library
                    .server
                    .password
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .secret(),
                Some("")
            );
        })
        .unwrap();
        return;
    }
    const TITLE: &str = "Встреча в студии";
    const ORIGINAL: &str = "Собрать команду";
    const UPDATED: &str = "Собрать команду в пятницу";
    let devices = stage.strip_prefix("server-device-");
    if devices == Some("return") {
        verify_device_return(h, cx, &url).await;
        return;
    }
    let backup = stage.strip_prefix("server-backups-");
    let audit = stage.strip_prefix("server-audit-");
    let shield = stage.strip_prefix("server-shield-");
    let inline = stage == "server-inline-protection";
    let paired = stage
        .strip_prefix("server-live-")
        .or(devices)
        .or(shield)
        .or(backup)
        .or(audit);
    let project = paired
        .map(|side| if side == "a" { "publish" } else { "open" })
        .or_else(|| stage.strip_prefix("server-project-"));
    let management = stage.strip_prefix("server-management-");
    let password = zeroize::Zeroizing::new(std::env::var("VIDERON_SERVER_PASSWORD").unwrap());
    assert!(!password.is_empty());
    let theme = match project {
        Some("publish" | "return") => "dark",
        None if inline => "light",
        Some("open" | "manual") => "light",
        Some(_) => panic!("unknown server project stage"),
        None => match management {
            Some("dark" | "return") => "dark",
            Some("light") => "light",
            Some(_) => panic!("unknown server management stage"),
            None => stage.strip_prefix("server-").unwrap(),
        },
    };
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        cx.notify();
    })
    .unwrap();
    if project == Some("publish") || management == Some("dark") || inline {
        press(h, cx, "ctrl-n");
        wait_for(h, cx, "new local note", |v| v.preview_id().is_some()).await;
        editor_title(h, cx, TITLE);
        editor_text(h, cx, ORIGINAL);
        h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
            .unwrap();
        wait_for(h, cx, "personal note saved", |v| {
            v.preview_id().is_none()
                && !v.io.auto.dirty()
                && v.maps[FOLDERS].scene.nodes.iter().any(|n| n.title == TITLE)
        })
        .await;
    }
    if inline {
        verify_protection(h, cx, None).await;
        return;
    }
    if project == Some("return") {
        h.update(cx, |v, _, _| {
            assert!(v.io.store.as_ref().unwrap().shared_folder());
            let id = &v.maps[FOLDERS].scene.nodes[0].id;
            assert_eq!(
                v.io.store.as_ref().unwrap().editor_note(id).unwrap()["plain"],
                ORIGINAL
            );
        })
        .unwrap();
    }
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    if project.is_none() && management.is_none() {
        filter_snapshot(h, cx, &format!("server-login-{theme}"));
    }
    let pair = devices == Some("a");
    if pair {
        catalog(h, cx, Catalog::ServerMode);
    }
    let secret = if pair {
        zeroize::Zeroizing::new(std::env::var("VIDERON_SERVER_PAIR").unwrap())
    } else {
        password
    };
    enter_name(h, cx, &url);
    h.update(cx, |v, w, cx| {
        assert!(!v.library.server.online());
        assert_eq!(v.library.name.as_ref().unwrap().read(cx).as_str(), url);
        let input = v.library.server.password.as_ref().unwrap();
        input.read(cx).focus_handle(cx).focus(w, cx);
        input.update(cx, |f, cx| {
            f.replace_text_in_range(Some(0..usize::MAX), &secret, w, cx);
            assert!(f.secret() == Some(secret.as_str()));
            assert!(!f.as_str().contains(secret.as_str()));
        });
    })
    .unwrap();
    drop(secret);
    press(h, cx, "enter");
    wait_for(h, cx, "server catalog", |v| {
        v.library.server.online()
            && v.library.server.projects().len() == if management == Some("light") { 3 } else { 2 }
    })
    .await;
    if pair || matches!(stage, "server-light" | "server-dark") {
        let editable = h
            .read_with(cx, |v, _| {
                let connection = v.library.server.live.as_ref().unwrap();
                assert_eq!(connection.access.can_edit_catalog(), !pair);
                connection.catalog && !pair
            })
            .unwrap();
        for dark in [false, true] {
            h.update(cx, |v, _, cx| {
                v.dark = Some(dark);
                cx.notify()
            })
            .unwrap();
            workspace_buttons(h, cx, &[("new-server-project", editable)]);
        }
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            cx.notify()
        })
        .unwrap();
        draw(h, cx);
    }
    if pair {
        verify_legacy_device(h, cx).await;
    }
    if let Some(step) = management {
        manage_projects(h, cx, step).await;
        return;
    }
    if let Some(step) = project {
        if step == "manual" {
            check_manual_copy(h, cx).await;
            return;
        }
        if step != "return" {
            catalog(h, cx, Catalog::ServerProject(String::new()));
            if step == "publish" {
                wait_for(h, cx, "confirm first publication", |v| {
                    assert_eq!(v.library.server.form.error, None);
                    v.library.server.form.confirm.is_some()
                })
                .await;
                cx.background_executor()
                    .timer(Duration::from_millis(220))
                    .await;
                filter_snapshot(h, cx, "server-publish-dark");
                catalog(h, cx, Catalog::ServerPublish);
            }
        }
        let matches_note = |v: &MapView, expected: &str| {
            let Some(store) = v.io.store.as_ref() else {
                return false;
            };
            store.shared_folder()
                && store.current_space().notes == 1
                && v.maps[FOLDERS].scene.nodes.iter().any(|node| {
                    node.title == TITLE
                        && store
                            .editor_note(&node.id)
                            .is_some_and(|n| n["title"] == TITLE && n["plain"] == expected)
                })
        };
        let expected = if step == "return" { UPDATED } else { ORIGINAL };
        wait_for(h, cx, "server working copy synchronized", |v| {
            assert_eq!(v.library.server.form.error, None);
            assert_eq!(v.library.server.transfer.error, None);
            assert_eq!(v.io.shared.error, None);
            // A returning user can wait on the status page after login.
            // The peer's edit must appear without dismissing the dialog.
            if step == "return" {
                assert!(v.access.menu && matches!(v.library.page, library_ui::Page::Server));
            } else if v.access.menu {
                return false;
            }
            v.server_delivered() && matches_note(v, expected)
        })
        .await;
        if audit.is_some() {
            verify_server_audit(h, cx).await;
            return;
        }
        if backup.is_some() {
            verify_backup_windows(h, cx).await;
            return;
        }
        if let Some(side) = shield {
            verify_protection(h, cx, Some(side == "a")).await;
            return;
        }
        if let Some(side) = devices {
            verify_two_devices(h, cx, side == "a").await;
            return;
        }
        if let Some(side) = paired {
            verify_live_clients(h, cx, side == "a").await;
            return;
        }
        if step == "open" {
            let id = h
                .update(cx, |v, _, _| v.maps[FOLDERS].scene.nodes[0].id.clone())
                .unwrap();
            // On Windows reserve the final text for the native close path.
            // Client A later verifies that exact text over a separate copy.
            let interim = if cfg!(windows) {
                "Собрать команду к вечеру"
            } else {
                UPDATED
            };
            verify_server_save_retry(h, cx, &id, interim).await;
            h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
                .unwrap();
            wait_for(h, cx, "server acknowledged client B edit", |v| {
                assert_eq!(v.library.server.transfer.error, None);
                assert_eq!(v.io.shared.error, None);
                matches_note(v, interim) && v.server_delivered()
            })
            .await;
        }
        #[cfg(windows)]
        if step == "publish" && std::env::var_os("VD_PROJECT_IDLE_LONG").is_some() {
            check_long_idle(h, cx).await;
        }
        // Opt in to longer, undisturbed samples. Read the actual root render
        // count rather than forcing redraws through the normal wait helper.
        #[cfg(windows)]
        if step == "publish" && std::env::var_os("VD_PROJECT_IDLE").is_some() {
            use windows_sys::Win32::System::Threading::{
                GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS,
            };
            fn counters() -> IO_COUNTERS {
                let mut io = IO_COUNTERS::default();
                // SAFETY: pseudo-handle for this process and a writable struct.
                assert_ne!(
                    unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut io) },
                    0
                );
                io
            }
            let mut rows = String::from("online,seconds,frames,process_read,process_written\n");
            for online in [true, false] {
                if !online {
                    switch_fixture(cx, "off").await;
                    h.update(cx, |v, _, cx| v.refresh_server(true, cx)).unwrap();
                    wait_for(h, cx, "offline with working copy", |v| {
                        v.library.server.error == Some(videron_map::sync_server::Error::Offline)
                    })
                    .await;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let sample = |cx: &mut AsyncApp| {
                    h.update(cx, |v, _, _| {
                        assert_eq!(v.library.server.online(), online);
                        assert_eq!(v.server_delivered(), online);
                        assert!(matches_note(v, ORIGINAL));
                        (v.frames, v.library.server.transfer.checked)
                    })
                    .unwrap()
                };
                let (frame, checked) = sample(cx);
                let before = counters();
                let start = std::time::Instant::now();
                cx.background_executor()
                    .timer(Duration::from_millis(8500))
                    .await;
                let elapsed = start.elapsed();
                let after = counters();
                let (end, last) = sample(cx);
                assert_eq!(last, checked, "healthy idle wait was interrupted by a poll");
                assert_eq!(
                    h.read_with(cx, |v, _| v.library.server.transfer.listening())
                        .unwrap(),
                    online
                );
                rows.push_str(&format!(
                    "{online},{:.3},{},{},{}\n",
                    elapsed.as_secs_f64(),
                    end - frame,
                    after.ReadTransferCount - before.ReadTransferCount,
                    after.WriteTransferCount - before.WriteTransferCount
                ));
            }
            std::fs::write("output/performance-sync-idle-7.6.csv", rows).unwrap();
            switch_fixture(cx, "on").await;
            h.update(cx, |v, _, cx| v.refresh_server(true, cx)).unwrap();
            wait_for(h, cx, "delivery after outage", |v| {
                v.server_delivered() && matches_note(v, ORIGINAL)
            })
            .await;
        }
        if step == "publish" {
            menu(h, cx);
            catalog(h, cx, Catalog::Server);
            catalog(h, cx, Catalog::ServerAutomatic);
            h.read_with(cx, |v, _| {
                let state = &v.library.server;
                let bound = state.transfer.link.as_ref().unwrap();
                assert!(!state.automatic.enabled(bound.path()));
                assert!(state.permits(bound));
                assert!(v.server_delivered());
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(220))
                .await;
            filter_snapshot(h, cx, "server-visit-dark");
        } else {
            if step != "return" {
                menu(h, cx);
                catalog(h, cx, Catalog::Server);
            }
            cx.background_executor()
                .timer(Duration::from_millis(220))
                .await;
            h.read_with(cx, |v, _| {
                let state = &v.library.server;
                assert!(state.transfer.last_success_ms.is_some_and(|time| time > 0));
                assert!(state.last_exchange.is_some());
            })
            .unwrap();
            filter_snapshot(h, cx, &format!("server-bound-{theme}"));
            #[cfg(windows)]
            if step == "open" {
                close_during_server_exchange(h, cx, UPDATED).await;
                return;
            }
            if step == "return" {
                catalog(h, cx, Catalog::ServerPause);
                wait_for(h, cx, "pause bound project", |v| {
                    !v.server_delivered() && v.library.server.links.iter().any(|l| l.paused())
                })
                .await;
                h.update(cx, |v, _, cx| {
                    let mut sent = false;
                    assert!(!v.pending_server_on_close(&mut sent, cx) && !sent);
                })
                .unwrap();
                catalog(h, cx, Catalog::ServerProject(String::new()));
                wait_for(h, cx, "resume exact copy", |v| {
                    !v.access.menu
                        && v.server_delivered()
                        && !v.library.server.transfer.busy
                        && matches_note(v, UPDATED)
                })
                .await;
                #[cfg(windows)]
                close_with_stalled_server(h, cx).await;
            }
        }
        return;
    }
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, &format!("server-online-{theme}"));
    catalog(h, cx, Catalog::ServerDetails);
    h.read_with(cx, |v, _| assert!(v.library.server.details && v.library.server.online())).unwrap();
    filter_snapshot(h, cx, &format!("server-details-{theme}"));
    catalog(h, cx, Catalog::ServerDetails);
    h.read_with(cx, |v, _| assert!(!v.library.server.details && v.library.server.online())).unwrap();
    if theme == "dark" && cfg!(windows) {
        catalog(h, cx, Catalog::ServerStrict);
        wait_for(h, cx, "require hybrid", |v| {
            v.library.server.strict && v.library.server.online() && !v.library.server.busy
        })
        .await;
        catalog(h, cx, Catalog::ServerRemember);
        wait_for(h, cx, "consent to auto login", |v| {
            v.library.server.online() && v.library.server.remembered
        })
        .await;
        return;
    }
    switch_fixture(cx, "off").await;
    catalog(h, cx, Catalog::ServerRefresh);
    wait_for(h, cx, "offline", |v| {
        v.library.server.error == Some(videron_map::sync_server::Error::Offline)
    })
    .await;
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, &format!("server-offline-{theme}"));
    switch_fixture(cx, "on").await;
    wait_for(h, cx, "automatic retry", |v| {
        v.library.server.online() && v.library.server.projects().len() == 2
    })
    .await;
    catalog(h, cx, Catalog::ServerDisconnect);
    wait_for(h, cx, "server disconnect", |v| !v.library.server.online()).await;
}

// The native directory picker is the only substituted control. Commands,
// inputs, confirmation keys, storage and server operations use the app paths.
async fn manage_projects(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use crate::server_projects::{Action as Op, Panel};
    const DRAFT: &str = "Новая студия";
    const SHARED: &str = "Летняя студия";
    const RENAMED: &str = "Дизайн и иллюстрации";
    const EMPTY: &str = "Мастерская";
    let profile = std::path::PathBuf::from(std::env::var_os("VIDERON_LIBRARY_FIXTURE").unwrap());
    let folder = profile.join("Рабочие файлы");
    let file = folder.join("Videron.space");
    let command = |cx: &mut AsyncApp, op| catalog(h, cx, Catalog::Project(op));
    let project_id = |cx: &mut AsyncApp, name: &str| {
        h.read_with(cx, |v, _| {
            v.library
                .server
                .projects()
                .iter()
                .find(|p| p.name == name)
                .expect("named server project")
                .id
                .clone()
        })
        .unwrap()
    };
    let choose = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| {
            v.set_working_folder(Some(folder.clone()), cx);
            assert_eq!(v.library.server.form.folder.as_ref(), Some(&folder));
        })
        .unwrap();
    };
    let current_copy = |v: &MapView| {
        v.io.store.as_ref().is_some_and(|store| {
            store.shared_folder()
                && store.path().canonicalize().unwrap() == file.canonicalize().unwrap()
                && store.current_space().notes == 1
                && v.maps[FOLDERS]
                    .scene
                    .nodes
                    .iter()
                    .any(|n| n.title == "Встреча в студии")
        })
    };
    let ready = |v: &MapView| {
        let s = &v.library.server;
        assert_eq!(s.form.error, None);
        s.online() && !s.busy && !s.form.active()
    };
    if theme == "return" {
        wait_for(h, cx, "deletion learned from server", |v| {
            ready(v)
                && current_copy(v)
                && v.library.server.links.is_empty()
                && v.notice.is_some_and(|s| s.contains("удалён на сервере"))
                && !v.server_delivered()
        })
        .await;
        return;
    }
    let first = theme == "dark";
    std::fs::create_dir(&folder).unwrap();
    let start = profile.join("До переноса");
    std::fs::create_dir(&start).unwrap();
    command(cx, Op::New);
    command(cx, Op::Copy(first));
    enter_name(h, cx, if first { DRAFT } else { EMPTY });
    if first {
        choose(cx);
        command(cx, Op::DefaultFolder);
        h.read_with(cx, |v, _| assert!(v.library.server.form.folder.is_none()))
            .unwrap();
        h.update(cx, |v, _, cx| v.set_working_folder(Some(start.clone()), cx))
            .unwrap();
    }
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, &format!("project-create-{theme}"));
    if !first {
        catalog(h, cx, Catalog::Protect);
        h.update(cx, |v, w, cx| {
            for input in v.library.passwords.as_ref().unwrap() {
                input.update(cx, |field, cx| {
                    field.replace_text_in_range(None, "fixture-project-password", w, cx)
                });
            }
        })
        .unwrap();
        filter_snapshot(h, cx, "project-protect-light");
    }
    command(cx, Op::Save);
    wait_for(h, cx, "created and delivered project", |v| {
        let name = if first { DRAFT } else { EMPTY };
        ready(v)
            && !v.access.menu
            && v.server_delivered()
            && v.library.server.projects().iter().any(|p| p.name == name)
            && if first {
                v.io.store
                    .as_ref()
                    .unwrap()
                    .path()
                    .parent()
                    .unwrap()
                    .canonicalize()
                    .unwrap()
                    == start.canonicalize().unwrap()
            } else {
                v.io.store.as_ref().unwrap().current_space().notes == 0
                    && v.io.store.as_ref().unwrap().encrypted()
            }
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    // The Settings button must move the already-active project locally,
    // including an encrypted project, without opening it from the server.
    let created = project_id(cx, if first { DRAFT } else { EMPTY });
    command(cx, Op::Settings(created.clone()));
    // Exercise the long-history confirmation without uploading any extra
    // project. The on-disk generation and stale-peer checks run separately
    // in tests/server_retention.rs, against a fresh server.
    let prior = h
        .update(cx, |v, _, cx| {
            let n = v.library.server.transfer.versions.replace(1536);
            cx.notify();
            n
        })
        .unwrap();
    filter_snapshot(h, cx, &format!("project-history-{theme}"));
    command(cx, Op::Compact);
    h.read_with(cx, |v, _| {
        let form = &v.library.server.form;
        assert!(form.copy && form.compact.as_ref().is_some_and(|l| l.id() == created));
        assert!(form.job.is_none());
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("project-compact-{theme}"));
    catalog(h, cx, Catalog::ServerBack);
    h.update(cx, |v, _, cx| {
        assert!(v.library.server.form.compact.is_none());
        v.library.server.transfer.versions = prior;
        cx.notify();
    })
    .unwrap();
    command(cx, Op::Settings(created.clone()));
    let dest = if first { &folder } else { &start };
    h.update(cx, |v, _, cx| v.set_working_folder(Some(dest.clone()), cx))
        .unwrap();
    filter_snapshot(h, cx, &format!("project-relocate-{theme}"));
    command(cx, Op::OpenHere);
    wait_for(h, cx, "moved and acknowledged", |v| {
        let s = &v.library.server;
        let store = v.io.store.as_ref().unwrap();
        ready(v)
            && !v.access.menu
            && v.server_delivered()
            && store.path().parent().unwrap().canonicalize().unwrap()
                == dest.canonicalize().unwrap()
            && store.encrypted() != first
            && s.links
                .iter()
                .any(|link| link.id() == created && link.matches(store))
            && v.library.profile.as_ref().unwrap().external().len() == 1
            && (!first || current_copy(v))
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    if !first {
        // Remove the empty scratch project, then open the project created
        // by the first client in a different user-selected working folder.
        let scratch = project_id(cx, EMPTY);
        command(cx, Op::Settings(scratch));
        command(cx, Op::AskDelete);
        command(cx, Op::Delete);
        wait_for(h, cx, "scratch project removed", |v| {
            ready(v) && !v.library.server.projects().iter().any(|p| p.name == EMPTY)
        })
        .await;
        let shared = project_id(cx, SHARED);
        command(cx, Op::Settings(shared));
        choose(cx);
        command(cx, Op::OpenHere);
        wait_for(h, cx, "second client opened shared note", |v| {
            ready(v) && !v.access.menu && v.server_delivered() && current_copy(v)
        })
        .await;
        menu(h, cx);
        catalog(h, cx, Catalog::Server);
    }
    let id = project_id(cx, if first { DRAFT } else { SHARED });
    let target = if first { SHARED } else { RENAMED };
    // Keep two genuine checkouts in the same profile. Detach must not
    // reactivate the first one when a different folder is requested.
    let another = profile.join("Вторая копия");
    std::fs::create_dir(&another).unwrap();
    command(cx, Op::Settings(id.clone()));
    command(cx, Op::AskDetach);
    command(cx, Op::Detach);
    wait_for(h, cx, "first folder disconnected", |v| {
        ready(v) && current_copy(v) && !v.library.server.links.iter().any(|l| l.id() == id)
    })
    .await;
    command(cx, Op::Settings(id.clone()));
    h.update(cx, |v, _, cx| {
        v.set_working_folder(Some(another.clone()), cx)
    })
    .unwrap();
    command(cx, Op::OpenHere);
    wait_for(h, cx, "second working folder", |v| {
        ready(v)
            && !v.access.menu
            && v.server_delivered()
            && v.io
                .store
                .as_ref()
                .unwrap()
                .path()
                .parent()
                .unwrap()
                .canonicalize()
                .unwrap()
                == another.canonicalize().unwrap()
    })
    .await;
    let second = another.join("Videron.space");
    let kept = std::fs::read(&second).unwrap();
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    catalog(h, cx, Catalog::ServerPause);
    catalog(h, cx, Catalog::ServerProject(id.clone()));
    let choosing = |v: &MapView| {
        let form = &v.library.server.form;
        matches!(&form.panel, Some(Panel::Copies(entry)) if entry.id == id)
            && form.job.is_none()
            && !v.io.shared.busy
            && !v.library.server.transfer.busy
            && form.copies.len() == 2
            && form.copies[0].bound()
            && form.copies[0].path().canonicalize().unwrap() == second.canonicalize().unwrap()
            && !form.copies[1].bound()
            && form.copies[1].path().canonicalize().unwrap() == file.canonicalize().unwrap()
    };
    wait_for(
        h,
        cx,
        "two working copies offered before resuming",
        choosing,
    )
    .await;
    press(h, cx, "enter");
    h.read_with(cx, |v, _| assert!(choosing(v))).unwrap();
    filter_snapshot(h, cx, &format!("project-copies-{theme}"));
    let occupied = profile.join("Занятая папка");
    std::fs::create_dir(&occupied).unwrap();
    std::fs::write(occupied.join("keep.txt"), "keep").unwrap();
    h.update(cx, |v, _, cx| {
        v.set_working_folder(Some(occupied.clone()), cx)
    })
    .unwrap();
    command(cx, Op::OpenHere);
    wait_for(h, cx, "foreign files protected in picker", |v| {
        choosing(v) && v.library.server.form.error.is_some()
    })
    .await;
    assert_eq!(
        std::fs::read_to_string(occupied.join("keep.txt")).unwrap(),
        "keep"
    );
    assert!(!occupied.join("Videron.space").exists());
    press(h, cx, "escape");
    command(cx, Op::Settings(id.clone()));
    command(cx, Op::Copies);
    wait_for(h, cx, "two working copies in settings", choosing).await;
    let third = profile.join("Новая рабочая папка");
    std::fs::create_dir(&third).unwrap();
    h.update(cx, |v, _, cx| v.set_working_folder(Some(third.clone()), cx))
        .unwrap();
    command(cx, Op::OpenHere);
    wait_for(h, cx, "another empty folder from the picker", |v| {
        ready(v)
            && !v.access.menu
            && v.server_delivered()
            && v.io
                .store
                .as_ref()
                .unwrap()
                .path()
                .parent()
                .unwrap()
                .canonicalize()
                .unwrap()
                == third.canonicalize().unwrap()
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    command(cx, Op::Settings(id.clone()));
    command(cx, Op::Copies);
    wait_for(h, cx, "all three copies retained", |v| {
        let form = &v.library.server.form;
        form.job.is_none()
            && !v.io.shared.busy
            && !v.library.server.transfer.busy
            && form.copies.len() == 3
            && form.copies[0].bound()
    })
    .await;
    let selected = h
        .read_with(cx, |v, _| {
            v.library
                .server
                .form
                .copies
                .iter()
                .find(|c| c.path().canonicalize().unwrap() == file.canonicalize().unwrap())
                .unwrap()
                .path()
                .to_owned()
        })
        .unwrap();
    command(cx, Op::UseCopy(selected));
    wait_for(h, cx, "explicitly reattached the first working copy", |v| {
        ready(v)
            && !v.access.menu
            && current_copy(v)
            && v.server_delivered()
            && v.library
                .server
                .links
                .iter()
                .filter(|l| l.id() == id)
                .count()
                == 1
    })
    .await;
    assert_eq!(std::fs::read(second).unwrap(), kept);
    assert!(third.join("Videron.space").is_file());
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    command(cx, Op::Settings(id.clone()));
    catalog(
        h,
        cx,
        Catalog::Copy(library_ui::working_copy::Action::Remove),
    );
    wait_for(h, cx, "verified local remove from server settings", |v| {
        matches!(&v.library.page, library_ui::Page::Copy(r) if r.from_server && v.copy_delivered(r))
    }).await;
    filter_snapshot(h, cx, &format!("project-remove-copy-{theme}"));
    press(h, cx, "enter");
    press(h, cx, "escape");
    assert!(file.is_file());
    enter_name(h, cx, target);
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    filter_snapshot(h, cx, &format!("project-settings-{theme}"));
    command(cx, Op::Save);
    wait_for(h, cx, "renamed the existing project", |v| {
        ready(v)
            && current_copy(v)
            && v.display_space_name() == target
            && v.library
                .server
                .projects()
                .iter()
                .any(|p| p.id == id && p.name == target)
    })
    .await;
    command(cx, Op::Settings(id.clone()));
    command(cx, Op::AskDelete);
    press(h, cx, "enter");
    h.read_with(cx, |v, _| {
        assert!(
            matches!(&v.library.server.form.panel,Some(Panel::Delete(entry)) if entry.id == id)
        );
        assert!(v.library.server.form.job.is_none());
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("project-delete-{theme}"));
    press(h, cx, "escape");
    h.read_with(cx, |v, _| {
        assert!(
            matches!(&v.library.server.form.panel,Some(Panel::Settings(entry)) if entry.id == id)
        );
    })
    .unwrap();
    if first {
        catalog(h, cx, Catalog::ServerBack);
        catalog(h, cx, Catalog::ServerRefresh);
        wait_for(h, cx, "cancel left server project intact", |v| {
            ready(v) && current_copy(v) && v.library.server.projects().iter().any(|p| p.id == id)
        })
        .await;
        return;
    }
    command(cx, Op::AskDetach);
    command(cx, Op::Detach);
    wait_for(h, cx, "only detach on this PC", |v| {
        ready(v)
            && current_copy(v)
            && !v.server_delivered()
            && v.library.server.projects().iter().any(|p| p.id == id)
            && !v.library.server.links.iter().any(|l| l.id() == id)
    })
    .await;
    command(cx, Op::Settings(id.clone()));
    wait_for(h, cx, "suggest previous folder", |v| {
        v.library
            .server
            .form
            .previous
            .as_ref()
            .is_some_and(|p| p.canonicalize().unwrap() == file.canonicalize().unwrap())
    })
    .await;
    filter_snapshot(h, cx, "project-reconnect-light");
    command(cx, Op::Reconnect);
    wait_for(h, cx, "reattached existing folder", |v| {
        ready(v) && !v.access.menu && current_copy(v) && v.server_delivered()
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Server);
    command(cx, Op::Settings(id.clone()));
    command(cx, Op::AskDelete);
    command(cx, Op::Delete);
    wait_for(h, cx, "deleted on server, retained here", |v| {
        ready(v)
            && current_copy(v)
            && !v.server_delivered()
            && !v.library.server.projects().iter().any(|p| p.id == id)
            && !v.library.server.links.iter().any(|l| l.id() == id)
    })
    .await;
}

#[cfg(windows)]
async fn close_with_stalled_server(h: WindowRef, cx: &mut AsyncApp) {
    use videron_map::sync_server::Error;
    let start = std::time::Instant::now();
    cx.update(|cx| {
        cx.on_window_closed(move |_, _| {
            assert!(start.elapsed() >= Duration::from_secs(2));
            assert!(start.elapsed() < Duration::from_secs(8));
        })
        .detach()
    });
    h.update(cx, |v, w, cx| {
        // Simulate an exchange that never completes without delaying the
        // loopback fixture or touching its sockets.
        v.library.server.transfer.stop_listening();
        v.library.server.transfer.busy = true;
        let mut sent = false;
        v.library.server.error = Some(Error::Offline);
        assert!(!v.pending_server_on_close(&mut sent, cx) && !sent);
        v.library.server.error = None;
        v.library.server.denied = true;
        assert!(!v.pending_server_on_close(&mut sent, cx) && !sent);
        v.library.server.denied = false;
        assert!(!v.request_close(w, cx));
        assert!(!v.request_close(w, cx));
        assert!(v.io.waiting_to_close() && v.io.closing);
    })
    .unwrap();
    cx.background_executor().timer(Duration::from_secs(8)).await;
    panic!("a stalled exchange prevented native close");
}

#[cfg(windows)]
async fn close_during_server_exchange(h: WindowRef, cx: &mut AsyncApp, updated: &str) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{IsWindowVisible, SendMessageW, WM_CLOSE},
    };
    let (hwnd, id) = h
        .update(cx, |v, w, cx| {
            v.dismiss_session_menu(w, cx);
            assert!(v.poll_project(true, cx));
            let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(w).unwrap().as_raw()
            else {
                unreachable!()
            };
            (raw.hwnd.get(), v.maps[FOLDERS].scene.nodes[0].id.clone())
        })
        .unwrap();
    write_history_text(h, cx, &id, updated);
    h.update(cx, |v, _, _| {
        assert!(v.library.server.transfer.busy && v.io.auto.dirty());
        assert!(!v.server_delivered());
    })
    .unwrap();
    // SAFETY: this is our own hidden smoke window. Never activate or locate
    // another client. No yield until both WM_CLOSE messages were dispatched.
    unsafe {
        assert_eq!(IsWindowVisible(hwnd as HWND), 0);
        SendMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
        SendMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
    }
    h.update(cx, |v, _, _| {
        assert!(v.io.confirming_close() && !v.server_delivered());
        assert_ne!(v.delivery_label(), "Сохранено на сервере");
    })
    .unwrap();
    // No paint or explicit quit. The following independent "return" stage
    // must receive the new digest, not the earlier exchange's receipt.
    cx.background_executor()
        .timer(Duration::from_secs(10))
        .await;
    panic!("native close stalled during server exchange");
}

async fn switch_fixture(cx: &mut AsyncApp, mode: &str) {
    let control = std::env::var("VIDERON_SERVER_CONTROL").unwrap();
    std::fs::write(&control, mode).unwrap();
    for _ in 0..125 {
        if std::fs::read_to_string(format!("{control}.state"))
            .as_deref()
            .ok()
            == Some(mode)
        {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    panic!("loopback server did not switch");
}

// Two independent desktop processes coordinate only the test steps via
// markers. Every change to a working copy must arrive over Videron Sync.
async fn verify_live_clients(h: WindowRef, cx: &mut AsyncApp, first: bool) {
    use crate::server_projects::Action as Op;
    use std::{fs, path::PathBuf, time::Instant};
    use videron_map::sync_server::Error;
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
    let mark = |key: &str| fs::write(control.with_extension(key), b"ok").unwrap();
    let seen = |key: &str| control.with_extension(key).exists();
    let fallback = std::env::var("VIDERON_SERVER_NO_EVENTS").as_deref() == Ok("1");
    let studio = "a".repeat(64);
    let ready = |v: &MapView, id: &str| {
        let t = &v.library.server.transfer;
        assert_eq!(v.library.server.form.error, None);
        !v.access.menu
            && v.server_delivered()
            && t.listening() != fallback
            && t.link.as_ref().is_some_and(|l| l.id() == id)
    };
    let has = |v: &MapView, body: &str| {
        let nodes = &v.maps[FOLDERS].scene.nodes;
        nodes.len() == 1
            && v.io
                .store
                .as_ref()
                .unwrap()
                .editor_note(&nodes[0].id)
                .is_some_and(|n| n["plain"] == body)
    };
    let update = |cx: &mut AsyncApp, text: &str| {
        let id = h
            .read_with(cx, |v, _| v.maps[FOLDERS].scene.nodes[0].id.clone())
            .unwrap();
        write_history_text(h, cx, &id, text);
        h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
            .unwrap();
    };
    let open = |cx: &mut AsyncApp, id: &str| {
        menu(h, cx);
        catalog(h, cx, Catalog::Server);
        catalog(h, cx, Catalog::ServerProject(id.into()));
    };
    let notification_delay = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            v.library
                .server
                .transfer
                .notified_at
                .expect("missed event")
                .elapsed()
        })
        .unwrap()
    };
    let offline = |v: &MapView| {
        v.library.server.error == Some(Error::Offline) && !v.library.server.transfer.listening()
    };
    wait_for(h, cx, "subscribed to main project", |v| ready(v, "")).await;
    if first {
        let input = begin_live_search(h, cx, "live-1").await;
        mark("live-a");
        wait_for(h, cx, "automatic live change", |v| has(v, "live-1")).await;
        let first_event = (!fallback).then(|| notification_delay(cx));
        verify_live_search(h, cx, input, "live-1").await;
        let Some(first_event) = first_event else {
            assert!(
                h.read_with(cx, |v, _| v.library.server.transfer.notified_at.is_none())
                    .unwrap()
            );
            fs::write(
                control.with_extension("delivery"),
                "fallback polling delivered the remote edit",
            )
            .unwrap();
            return;
        };
        wait_for(h, cx, "ready for offline change", |v| {
            ready(v, "") && seen("live-b")
        })
        .await;
        switch_fixture(cx, "off").await;
        wait_for(h, cx, "automatic disconnect", offline).await;
        wait_for(h, cx, "other client edited offline", |_| {
            seen("offline-edited")
        })
        .await;
        switch_fixture(cx, "on").await;
        let start = Instant::now();
        wait_for(h, cx, "auto recovery", |v| {
            has(v, "offline-2") && ready(v, "")
        })
        .await;
        let reconnect = start.elapsed();
        open(cx, &studio);
        wait_for(h, cx, "empty Studio", |v| {
            v.library.server.form.confirm.as_deref() == Some(&studio)
        })
        .await;
        catalog(h, cx, Catalog::Project(Op::StartEmpty));
        catalog(h, cx, Catalog::Project(Op::Save));
        wait_for(h, cx, "switched to studio", |v| {
            ready(v, &studio) && v.maps[FOLDERS].scene.nodes.is_empty()
        })
        .await;
        h.update(cx, |v, _, cx| {
            v.dark = Some(false);
            cx.notify();
        })
        .unwrap();
        let input = begin_live_search(h, cx, "studio-1").await;
        mark("in-studio");
        wait_for(h, cx, "studio content via notification", |v| {
            assert!(v.maps[FOLDERS].scene.nodes.is_empty() || has(v, "studio-1"));
            has(v, "studio-1")
        })
        .await;
        let named_event = notification_delay(cx);
        verify_live_search(h, cx, input, "studio-1").await;
        wait_for(h, cx, "studio applied", |v| ready(v, &studio)).await;
        open(cx, "");
        wait_for(h, cx, "catch up on return", |v| {
            ready(v, "") && has(v, "main-3")
        })
        .await;
        fs::write(control.with_extension("delivery"),format!("event to map: main={first_event:?} studio={named_event:?}, restart to map including automatic retries={reconnect:?}")).unwrap();
    } else {
        update(cx, "live-1");
        // Do not yield between editing and clicking. The checkpoint may be
        // running, but no acknowledgement of the new version is possible yet.
        menu(h, cx);
        catalog(h, cx, Catalog::Server);
        h.update(cx, |v, w, cx| {
            assert!(v.io.auto.dirty());
            v.catalog_action(Catalog::ServerSync, w, cx);
            v.catalog_action(Catalog::ServerSync, w, cx);
            assert!(v.library.server.transfer.requested);
            assert_eq!(v.library.server.transfer.manual_exchanges, 0);
            v.dismiss_session_menu(w, cx);
        })
        .unwrap();
        wait_for(h, cx, "first delivery", |v| {
            let t = &v.library.server.transfer;
            ready(v, "") && has(v, "live-1") && !t.busy && t.manual_exchanges == 1
        })
        .await;
        // The next two clicks arrive during one HTTP request. A previous
        // receipt for an unchanged digest cannot prove this second check.
        menu(h, cx);
        catalog(h, cx, Catalog::Server);
        h.update(cx, |v, w, cx| {
            v.catalog_action(Catalog::ServerSync, w, cx);
            assert!(v.library.server.transfer.busy);
            v.catalog_action(Catalog::ServerSync, w, cx);
            v.catalog_action(Catalog::ServerSync, w, cx);
            assert_eq!(v.library.server.transfer.manual_exchanges, 2);
            v.dismiss_session_menu(w, cx);
        })
        .unwrap();
        wait_for(h, cx, "queued manual exchange", |v| {
            let t = &v.library.server.transfer;
            ready(v, "") && !t.busy && !t.requested && t.manual_exchanges == 3
        })
        .await;
        if fallback {
            return;
        }
        mark("live-b");
        wait_for(h, cx, "peer lost connection", offline).await;
        update(cx, "offline-2");
        wait_for(h, cx, "edit saved locally", |v| {
            !v.io.auto.dirty() && has(v, "offline-2")
        })
        .await;
        mark("offline-edited");
        wait_for(h, cx, "peer in Studio", |v| {
            ready(v, "") && seen("in-studio") && !v.library.server.transfer.busy
        })
        .await;
        // A new edit between two clicks must be acknowledged by the second
        // exchange, regardless of which worker finishes first.
        menu(h, cx);
        catalog(h, cx, Catalog::Server);
        catalog(h, cx, Catalog::ServerSync);
        let started = h
            .update(cx, |v, w, cx| {
                assert!(v.library.server.transfer.busy);
                v.dismiss_session_menu(w, cx);
                v.library.server.transfer.manual_exchanges
            })
            .unwrap();
        update(cx, "main-3");
        menu(h, cx);
        catalog(h, cx, Catalog::Server);
        catalog(h, cx, Catalog::ServerSync);
        h.update(cx, |v, w, cx| {
            assert!(v.io.auto.dirty() && v.library.server.transfer.requested);
            v.dismiss_session_menu(w, cx);
        })
        .unwrap();
        wait_for(h, cx, "main edit delivered while peer away", |v| {
            let t = &v.library.server.transfer;
            ready(v, "") && has(v, "main-3") && !t.busy && t.manual_exchanges == started + 1
        })
        .await;
        open(cx, &studio);
        wait_for(h, cx, "second client in Studio", |v| {
            ready(v, &studio) && v.maps[FOLDERS].scene.nodes.is_empty()
        })
        .await;
        press(h, cx, "ctrl-n");
        wait_for(h, cx, "new Studio note", |v| v.preview_id().is_some()).await;
        editor_title(h, cx, "Studio only");
        editor_text(h, cx, "studio-1");
        h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
            .unwrap();
        wait_for(h, cx, "studio sent", |v| {
            ready(v, &studio) && has(v, "studio-1")
        })
        .await;
    }
}

include!("device_checks.rs");
include!("../tests/library/server_save_retry_checks.rs");
include!("protection_checks.rs");
include!("backup_checks.rs");
include!("server_audit_checks.rs");

include!("../tests/library/server_visit_checks.rs");
