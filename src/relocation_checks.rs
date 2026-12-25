// Native GPUI scenario. Only the OS picker result is supplied by the fixture.
async fn relocation_checks(h: WindowRef, cx: &mut AsyncApp, dir: &std::path::Path, stage: &str) {
    let dark = stage.ends_with("dark");
    let from = dir.join("Рабочая");
    let target = dir.join("Новая папка");
    let moved = target.join("Videron.space");
    h.update(cx, |v, w, cx| {
        v.dark = Some(dark);
        v.focus.focus(w, cx);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    if stage.starts_with("relocation-inline-") || stage.starts_with("relocation-reopen-inline-") {
        if stage.starts_with("relocation-inline-") {
            let id = active(h, cx, "Идеи").await;
            assert_eq!(id, "my-project");
            menu(h, cx);
            catalog(h, cx, Catalog::Manage);
            catalog(h, cx, Catalog::Relocate);
            h.update(cx, |v, _, cx| {
                assert!(v.can_move_inline() && !v.can_relocate());
                assert_eq!(v.library.move_password.is_some(), dark);
                v.library.directory = Some(target.clone());
                cx.notify();
            })
            .unwrap();
            capture(
                h,
                cx,
                if dark {
                    "workspace-inline-protected"
                } else {
                    "workspace-inline"
                },
            )
            .await;
            if dark {
                h.update(cx, |v, w, cx| {
                    let field = v.library.move_password.as_ref().unwrap();
                    field.update(cx, |f, cx| {
                        f.replace_text_in_range(None, TEMP_PASSWORD, w, cx)
                    });
                })
                .unwrap();
            }
            catalog(h, cx, Catalog::Submit);
            wait_for(h, cx, "moving an inline workspace", |v| {
                v.io.busy.is_none() && v.can_relocate()
            })
            .await;
        }
        active(h, cx, "Идеи").await;
        h.read_with(cx, |v, _| {
            let store = v.io.store.as_ref().unwrap();
            assert!(v.can_relocate() && !v.can_move_inline());
            assert!(v.library.move_password.is_none());
            assert_eq!(store.encrypted(), dark);
            assert_eq!(store.public_title("brief"), Some("Эскиз"));
            assert_eq!(
                store.path().canonicalize().unwrap(),
                moved.canonicalize().unwrap()
            );
        })
        .unwrap();
        return;
    }
    let verify = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            let profile = v.library.profile.as_ref().unwrap();
            let store = v.io.store.as_ref().unwrap();
            assert_eq!(store.path(), profile.active());
            assert_eq!(profile.external(), &[profile.active().to_owned()]);
            assert_eq!(
                store.path().canonicalize().unwrap(),
                moved.canonicalize().unwrap()
            );
            assert_eq!(store.encrypted(), dark);
            assert_eq!(v.explorer.width, 307.);
            assert!(v.can_relocate());
        })
        .unwrap();
        check_folder(h, cx, "Недавняя правка");
    };
    if stage == "relocation-editor-light" {
        active(h, cx, "Расчёты").await;
        let id = h
            .read_with(cx, |v, _| v.maps[FOLDERS].scene.nodes[0].id.clone())
            .unwrap();
        visit_undo_note(h, cx, &id);
        click_filter(h, cx, "grid-table");
        data_idle(h, cx).await;
        click_filter(h, cx, "grid-cell-2-3");
        press(h, cx, "f2");
        grid_type(h, cx, "Неотправленная правка");
        assert!(!data_text(h, cx).contains("Неотправленная правка"));
        // Submit without blurring the cell. The move itself must capture it.
        h.update(cx, |v, _, cx| {
            let path = v.io.store.as_ref().unwrap().path().to_owned();
            v.relocate_workspace(path, from, cx);
        })
        .unwrap();
        wait_for(h, cx, "move during CSV edit", |v| {
            v.io.store.as_ref().is_some_and(|s| s.path() != moved)
        })
        .await;
        h.read_with(cx, |v, _| {
            assert_eq!(v.preview_id(), Some(id.as_str()));
            assert!(
                v.io.store.as_ref().unwrap().data_note(&id).unwrap()["dataText"]
                    .as_str()
                    .unwrap()
                    .contains("Неотправленная правка")
            );
        })
        .unwrap();
        return;
    }
    if stage == "relocation-locked-dark" {
        active(h, cx, "Мастерская").await;
        verify(cx);
        let final_dir = dir.join("После блокировки");
        std::fs::create_dir(&final_dir).unwrap();
        h.update(cx, |v, w, cx| {
            v.open_catalog(cx);
            v.catalog_action(Catalog::Manage, w, cx);
            v.catalog_action(Catalog::Relocate, w, cx);
            v.library.directory = Some(final_dir.clone());
            v.catalog_action(Catalog::Submit, w, cx);
            assert!(v.access.relocating.is_some());
            // Lock in the submitting event so the write cannot complete first.
            v.lock_session(w, cx);
            assert!(v.shielded());
        })
        .unwrap();
        wait_for(h, cx, "relocated while locked", |v| {
            v.access.frozen.is_some() && v.io.store.is_none()
        })
        .await;
        h.update(cx, |v, w, cx| {
            assert!(v.access.frozen.as_ref().unwrap().encrypted);
            assert!(v.access.recent.is_empty() && v.access.leases.is_empty());
            v.resume_session(w, cx);
        })
        .unwrap();
        draw(h, cx);
        h.update(cx, |v, w, cx| {
            let input = v.io.dialog.as_ref().unwrap().input.as_ref().unwrap();
            input.update(cx, |field, cx| {
                field.replace_text_in_range(None, TEMP_PASSWORD, w, cx)
            });
        })
        .unwrap();
        press(h, cx, "enter");
        active(h, cx, "Мастерская").await;
        check_folder(h, cx, "Недавняя правка");
        h.read_with(cx, |v, _| {
            assert_eq!(
                v.io.store.as_ref().unwrap().path().canonicalize().unwrap(),
                final_dir.join("Videron.space").canonicalize().unwrap()
            );
        })
        .unwrap();
        return;
    }
    if stage.starts_with("relocation-reopen-") {
        active(h, cx, "Мастерская").await;
        verify(cx);
        #[cfg(windows)]
        if !dark && std::env::var("VD_CHECK_REVEAL").as_deref() == Ok("1") {
            menu(h, cx);
            catalog(h, cx, Catalog::Manage);
            catalog(h, cx, Catalog::Reveal);
            // Optional shell integration, restricted to this disposable project.
            let check = cx.background_executor().spawn(async move {
                use std::os::windows::process::CommandExt;
                std::process::Command::new("powershell.exe")
                    .creation_flags(0x08000000)
                    .env("VD_REVEALED_FILE", moved)
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-Command",
                        r#"
                        $shell = New-Object -ComObject Shell.Application
                        $file = $env:VD_REVEALED_FILE
                        $parent = Split-Path -LiteralPath $file
                        for ($i=0; $i -lt 100; $i++) {
                            foreach ($window in $shell.Windows()) {
                                if ($window.Document.Folder.Self.Path -ne $parent) { continue }
                                $selection = $window.Document.SelectedItems()
                                if ($selection.Count -eq 1 -and $selection.Item(0).Path -eq $file) {
                                    $window.Quit()
                                    exit 0
                                }
                            }
                            Start-Sleep -Milliseconds 100
                        }
                        exit 1
                    "#,
                    ])
                    .status()
                    .unwrap()
            });
            assert!(
                check.await.success(),
                "Explorer did not select the new working file"
            );
            println!("Explorer selected Videron.space in the new working folder");
        }
        return;
    }
    active(h, cx, "Личное").await;
    menu(h, cx);
    catalog(h, cx, Catalog::Create);
    enter_name(h, cx, "Мастерская");
    if dark {
        catalog(h, cx, Catalog::Protect);
    }
    h.update(cx, |v, w, cx| {
        v.library.folder = true;
        v.library.directory = Some(from.clone());
        if let Some(fields) = v.library.passwords.as_ref() {
            for field in fields {
                field.update(cx, |f, cx| {
                    f.replace_text_in_range(None, TEMP_PASSWORD, w, cx)
                });
            }
        }
    })
    .unwrap();
    catalog(h, cx, Catalog::Submit);
    active(h, cx, "Мастерская").await;
    menu(h, cx);
    catalog(h, cx, Catalog::Manage);
    if !dark {
        capture(h, cx, "workspace-location").await;
    }
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        cx.notify();
    })
    .unwrap();
    catalog(h, cx, Catalog::Relocate);
    let choose = |cx: &mut AsyncApp, path: &std::path::Path| {
        h.update(cx, |v, _, cx| {
            assert!(matches!(v.library.page, library_ui::Page::Relocate(_)));
            v.library.directory = Some(path.to_owned());
            cx.notify();
        })
        .unwrap();
    };
    choose(cx, &target);
    if dark {
        capture(h, cx, "workspace-move").await;
    }
    press(h, cx, "escape");
    assert_eq!(target.read_dir().unwrap().count(), 0);
    catalog(h, cx, Catalog::Relocate);
    for failure in ["Занятая", "Нет диска"] {
        choose(cx, &dir.join(failure));
        catalog(h, cx, Catalog::Submit);
        for _ in 0..500 {
            if h.read_with(cx, |v, _| v.io.busy.is_none()).unwrap() {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        h.update(cx, |v, _, _| {
            assert!(v.access.menu && v.io.error.take().is_some());
            assert_eq!(
                v.io.store
                    .as_ref()
                    .unwrap()
                    .path()
                    .parent()
                    .unwrap()
                    .canonicalize()
                    .unwrap(),
                from.canonicalize().unwrap()
            );
            assert!(v.can_relocate());
        })
        .unwrap();
    }
    h.update(cx, |v, w, cx| {
        v.dismiss_session_menu(w, cx);
        v.explorer.width = 307.;
        v.create_folder("Недавняя правка".to_owned(), w, cx);
        v.open_catalog(cx);
        v.catalog_action(Catalog::Manage, w, cx);
        v.catalog_action(Catalog::Relocate, w, cx);
        v.library.directory = Some(target.clone());
        v.catalog_action(Catalog::Submit, w, cx);
        assert!(v.io.busy.is_some());
    })
    .unwrap();
    active(h, cx, "Мастерская").await;
    verify(cx);
}
