// Exercise GPUI's real close guard in a separate process. Never send
// messages to an active window or search by title.
async fn exit_check(h: WindowRef, cx: &mut AsyncApp, stage: &str, dir: &std::path::Path) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{IsWindowVisible, SendMessageW, WM_CLOSE},
    };
    let theme = stage.rsplit('-').next().unwrap();
    let vault = stage.contains("-vault-");
    active(
        h,
        cx,
        if vault {
            "Северный берег"
        } else {
            "Личное"
        },
    )
    .await;
    let space = stage.contains("-space-");
    if space {
        let path = dir.join("Vault").join("Videron.space");
        h.update(cx, |v, _, cx| {
            v.switch_file(
                path.clone(),
                Some(zeroize::Zeroizing::new("workspace-fixture-only".into())),
                cx,
            );
        })
        .unwrap();
        wait_for(h, cx, "encrypted folder", |v| {
            v.io.store
                .as_ref()
                .is_some_and(|s| s.encrypted() && !s.library())
        })
        .await;
        assert!(
            h.read_with(cx, |v, _| v.io.store.as_ref().unwrap().path() == path)
                .unwrap()
        );
    }
    let hwnd = h
        .update(cx, |v, w, cx| {
            assert_eq!(v.dark(w), theme == "dark");
            let p = display::placement::snapshot(w, cx).unwrap();
            let file = v.window_file.as_ref().unwrap();
            if stage.contains("-reopen-") {
                let previous = file.previous.as_ref().unwrap();
                assert_eq!(previous.display, p.display);
                assert!(
                    (previous.width - p.width).abs() <= 1.1
                        && (previous.height - p.height).abs() <= 1.1
                );
            } else {
                assert!(file.previous.is_none());
            }
            let RawWindowHandle::Win32(native) =
                HasWindowHandle::window_handle(w).unwrap().as_raw()
            else {
                unreachable!()
            };
            native.hwnd.get()
        })
        .unwrap();
    let close = || {
        // SAFETY: this is our own hidden GPUI window on this thread. The
        // process fixture keeps it alive until the closing operation succeeds.
        unsafe {
            assert_eq!(IsWindowVisible(hwnd as HWND), 0);
            SendMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
        }
    };
    if stage.contains("-shutdown-") {
        // Exercise the WM_ENDSESSION observer without signalling the desktop.
        // Mimic an editor notification arriving before autosave can start.
        let task = h
            .update(cx, |v, _, cx| {
                assert!(!v.access.writing && !v.io.auto.dirty());
                let store = v.io.store.as_mut().unwrap();
                let title = "Перед завершением сеанса";
                if vault {
                    let mut note = store.unlock("log", "document-fixture-only").unwrap();
                    store.rename("log", Some(&mut note), title).unwrap();
                } else {
                    store.rename("plan", None, title).unwrap();
                }
                if stage.contains("-foreign-") {
                    let path = dir.join("library.json");
                    let original = std::fs::read(&path).unwrap();
                    std::fs::write(&path, [original.as_slice(), b"\n"].concat()).unwrap();
                }
                v.shutdown_checkpoint(cx)
            })
            .unwrap();
        task.await;
        return;
    }
    let unlocking = stage.starts_with("exit-vault-unlock-");
    let invalid_password = stage.starts_with("exit-vault-prompt-");
    if unlocking || invalid_password {
        h.update(cx, |v, w, cx| {
            v.show_revision_note("log");
            v.act(Action::UnlockNote, w, cx);
            let input = v.io.dialog.as_ref().unwrap().input.as_ref().unwrap();
            input.update(cx, |field, cx| {
                let password = if invalid_password {
                    "wrong-test-password"
                } else {
                    "document-fixture-only"
                };
                field.replace_text_in_range(None, password, w, cx);
            });
            v.dialog_action(Action::DialogOk, w, cx);
            assert!(v.io.busy.is_some() && v.io.private.is_none());
        })
        .unwrap();
        if invalid_password {
            close();
            close();
            assert!(h.read_with(cx, |v, _| v.io.waiting_to_close()).unwrap());
            for _ in 0..500 {
                if h.read_with(cx, |v, _| !v.io.waiting_to_close() && v.io.busy.is_none())
                    .unwrap()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
            h.update(cx, |v, _, _| {
                assert!(v.io.dialog.is_some() && v.io.error.is_some());
                assert!(v.io.private.is_none() && v.window_file.is_some());
                assert!(!v.io.waiting_to_close() && !v.io.confirming_close());
            })
            .unwrap();
            press(h, cx, "escape");
        }
    } else if stage.contains("-caption-") {
        h.update(cx, |v, w, cx| {
            v.act(Action::Ink(InkAction::Tool(sketch::Tool::Text)), w, cx);
            assert!(v.ink_down(p(125., 100.), &MouseDownEvent::default(), w, cx));
            v.drawing.editor().update(cx, |field, cx| {
                field.replace_text_in_range(None, "Встреча в пятницу", w, cx)
            });
        })
        .unwrap();
    } else if stage.contains("-track-") {
        h.update(cx, |v, w, cx| {
            v.act(Action::NewTrack, w, cx);
            v.stage_popup
                .as_ref()
                .unwrap()
                .input
                .as_ref()
                .unwrap()
                .update(cx, |t, cx| {
                    t.replace_text_in_range(Some(0..usize::MAX), "Рабочий план", w, cx)
                });
        })
        .unwrap();
    } else if stage.contains("-folder-") {
        use map_routes::Cmd;
        h.update(cx, |v, w, cx| {
            v.route_cmd(Cmd::List, w, cx);
            v.route_cmd(Cmd::New, w, cx);
            v.route_cmd(Cmd::Pick(FOLDERS, 0), w, cx);
            assert!(v.explorer.routes.editing());
        })
        .unwrap();
        close();
        h.update(cx, |v, w, cx| {
            assert!(v.explorer.routes.editing() && v.window_file.is_some());
            v.route_cmd(Cmd::Exit, w, cx);
        })
        .unwrap();
        press(h, cx, "ctrl-alt-shift-n");
        let name = |cx: &mut AsyncApp, value: &str| {
            h.update(cx, |v, w, cx| {
                v.explorer
                    .naming
                    .as_ref()
                    .unwrap()
                    .input
                    .update(cx, |t, cx| {
                        t.replace_text_in_range(Some(0..usize::MAX), value, w, cx)
                    });
            })
            .unwrap();
        };
        name(cx, "   ");
        close();
        name(cx, "Материалы");
    } else {
        if vault || space {
            authenticate_undo_note(h, cx).await;
        } else {
            visit_undo_note(h, cx, "plan");
        }
        if stage.contains("-reopen-") {
            assert!(
                editor_doc(h, cx)
                    .iter()
                    .any(|b| b.to_string().contains("Последняя правка"))
            );
            return;
        }
        press(h, cx, "home");
        editor_text(h, cx, "Начало. ");
        if stage.contains("-manual-") {
            wait_for(h, cx, "quiet before Ctrl+S", |v| v.io.auto.staged()).await;
            press(h, cx, "ctrl-s");
            h.update(cx, |v, _, _| {
                assert!(v.access.writing && !v.io.auto.running)
            })
            .unwrap();
        } else {
            // Do not yield between these edits or the close. A checkpoint
            // of the first edit must not consume the second one.
            h.update(cx, |v, _, _| assert!(v.io.auto.running)).unwrap();
            editor_text(h, cx, "Последняя правка. ");
            if stage.contains("-queued-") {
                press(h, cx, "ctrl-s");
                h.update(cx, |v, _, _| assert!(v.io.auto.after.is_some()))
                    .unwrap();
            }
        }
    }

    let switching = stage.contains("-switch-");
    let password = stage.contains("-password-");
    if switching || stage.contains("-lock-") {
        // The switch is queued behind the first, still unpublished edit.
        // Neither the first close nor a double click may replace that action.
        switch(h, cx, "Студия");
        h.update(cx, |v, _, _| {
            assert!(v.io.auto.after.is_some() && v.io.busy.is_some());
        })
        .unwrap();
        if !switching {
            close();
            close();
            h.update(cx, |v, _, cx| {
                assert!(v.io.waiting_to_close());
                session::lock_all(cx);
            })
            .unwrap();
            wait_for(h, cx, "write before lock", |v| v.shielded()).await;
            h.update(cx, |v, w, cx| {
                assert!(!v.io.waiting_to_close());
                v.resume_session(w, cx);
            })
            .unwrap();
            active(h, cx, "Личное").await;
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            h.update(cx, |v, _, _| {
                assert!(!v.io.waiting_to_close() && v.window_file.is_some());
                assert_eq!(
                    v.io.store.as_ref().unwrap().editor_note("plan").unwrap()["plain"],
                    "Начало. Последняя правка. План",
                );
            })
            .unwrap();
        }
    } else if password {
        wait_for(h, cx, "before setting the password", |v| v.io.auto.saved()).await;
        click_filter(h, cx, "ed-back");
        password_settings(h, cx);
        click_filter(h, cx, "library-password");
        fill_protection(h, cx, &[LIBRARY_NEW, LIBRARY_NEW]);
        press(h, cx, "enter");
        h.update(cx, |v, _, _| {
            assert!(v.access.writing && v.io.busy.is_some())
        })
        .unwrap();
    }

    let fault =
        stage.contains("-retry-") || stage.contains("-discard-") || stage.contains("-cancel-");
    if fault {
        // Simulate another writer. No timing assumptions about the first
        // checkpoint. The failed publication must leave this file untouched.
        let path = dir.join("library.json");
        let original = std::fs::read(&path).unwrap();
        let external = [original.as_slice(), b"\n"].concat();
        std::fs::write(&path, &external).unwrap();
        close();
        for _ in 0..500 {
            if h.read_with(cx, |v, _| v.io.error.is_some() && v.io.busy.is_none())
                .unwrap()
            {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        h.update(cx, |v, _, _| {
            assert!(v.io.confirming_close() && v.io.error.is_some() && v.window_file.is_some());
            assert!(!v.access.writing);
        })
        .unwrap();
        assert!(h.read_with(cx, |v, _| v.io.auto.error.is_some()).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), external);
        assert!(!dir.join("window.json").exists());
        filter_snapshot(h, cx, &format!("exit-error-{theme}"));
        close();
        assert!(h.read_with(cx, |v, _| v.io.confirming_close()).unwrap());
        if stage.contains("-retry-") {
            std::fs::write(&path, original).unwrap();
        } else if stage.contains("-cancel-") {
            press(h, cx, "escape");
            assert!(
                editor_doc(h, cx)
                    .iter()
                    .any(|b| b.to_string().contains("Последняя правка"))
            );
            std::fs::write(&path, original).unwrap();
            editor_text(h, cx, "После ошибки. ");
        }
    }

    let finished = dir.join("closed.us");
    let started = Instant::now();
    cx.update(|cx| {
        cx.on_window_closed(move |_, _| {
            std::fs::write(&finished, started.elapsed().as_micros().to_string()).unwrap();
        })
        .detach()
    });
    if stage.contains("-discard-") {
        h.update(cx, |v, w, cx| v.dialog_action(Action::Discard, w, cx))
            .unwrap();
    } else if stage.contains("-retry-") {
        press(h, cx, "enter");
    } else {
        close();
        if switching || password || unlocking {
            close();
            h.update(cx, |v, _, _| {
                assert!(v.io.waiting_to_close() && v.window_file.is_some());
            })
            .unwrap();
        }
        if fault
            && h.read_with(cx, |v, _| v.io.confirming_close() && v.io.busy.is_none())
                .unwrap_or(false)
        {
            press(h, cx, "enter");
        }
    }
    // No draw() or cx.quit() here. The last window has to go away on its
    // own, even if it is minimized and never paints a single extra frame.
    cx.background_executor()
        .timer(Duration::from_secs(10))
        .await;
    let state = h.read_with(cx, |v, _| {
        (
            v.io.busy,
            v.io.error,
            v.io.auto.error,
            v.io.confirming_close(),
        )
    });
    panic!("native close stalled at {stage}: {state:?}");
}
