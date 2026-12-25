//! Hidden-window checks on disposable copies of the encrypted Go library.
use super::*;
use std::{fs, path::Path, time::Duration};
use videron_map::idle::NoteTerm;

pub(super) fn themes(handle: WindowHandle<MapView>, cx: &mut AsyncApp, _name: &str) {
    for theme in ["light", "dark"] {
        handle
            .update(cx, |v, _, cx| {
                v.dark = Some(theme == "dark");
                cx.notify();
            })
            .unwrap();
        draw(handle, cx);
        #[cfg(feature = "screenshots")]
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, _| {
                w.render_to_image()
                    .unwrap()
                    .save(format!("output/{_name}-{theme}.png"))
                    .unwrap();
            })
            .unwrap();
    }
}

const PROJECT: &str = "workspace-fixture-only";
const NOTE: &str = "document-fixture-only";
const TITLE: &str = "Журнал · правка в момент блокировки";

pub(super) fn draw(handle: WindowHandle<MapView>, cx: &mut AsyncApp) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
}

fn type_in_dialog(handle: WindowHandle<MapView>, cx: &mut AsyncApp, text: &str, submit: bool) {
    draw(handle, cx);
    handle
        .update(cx, |v, w, cx| {
            let field =
                v.io.dialog
                    .as_ref()
                    .and_then(|d| d.input.clone())
                    .expect("prompt");
            assert!(field.read(cx).focus_handle(cx).is_focused(w));
            field.update(cx, |f, cx| {
                f.replace_text_in_range(Some(0..usize::MAX), text, w, cx);
            });
        })
        .unwrap();
    if submit {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx)
            })
            .unwrap();
    }
}

pub(super) async fn wait_for(
    handle: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    stage: &str,
    ready: impl Fn(&MapView) -> bool,
) {
    for _ in 0..1000 {
        if handle
            .update(cx, |v, _, _| {
                assert_eq!(v.io.error, None, "{stage}");
                v.io.busy.is_none() && !v.access.writing && ready(v)
            })
            .unwrap()
        {
            draw(handle, cx);
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    panic!("session smoke timed out at {stage}");
}

async fn check_open(handle: WindowHandle<MapView>, cx: &mut AsyncApp, path: &Path, id: &str) {
    wait_for(handle, cx, "open workspace", |v| v.access.frozen.is_none()).await;
    handle
        .update(cx, |v, _, _| {
            assert!(
                v.io.dialog.is_none() && v.io.pending_path.is_none(),
                "unexpected password prompt"
            );
            let store = v.io.store.as_ref().unwrap();
            assert_eq!(store.path(), path);
            assert_eq!(store.active(), Some(id));
            assert!(store.encrypted() && v.io.private.is_none());
        })
        .unwrap();
}

async fn open_note(handle: WindowHandle<MapView>, cx: &mut AsyncApp) {
    handle
        .update(cx, |v, w, cx| {
            v.show_revision_note("log");
            assert!(v.io.private.is_none() && !v.reader.sources.contains_key("log"));
            v.act(Action::UnlockNote, w, cx);
        })
        .unwrap();
    type_in_dialog(handle, cx, NOTE, true);
    wait_for(handle, cx, "unlock note", |v| v.io.private.is_some()).await;
    wait_for(handle, cx, "decode attachment", |v| {
        v.reader.current.is_some()
    })
    .await;
}

pub(super) async fn sessions(handle: WindowHandle<MapView>, cx: &mut AsyncApp) {
    let temp = tempfile::tempdir().unwrap();
    let a = temp.path().join("first.json");
    let b = temp.path().join("second.json");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/protected/library.json");
    fs::copy(&source, &a).unwrap();
    fs::copy(&source, &b).unwrap();
    let file = workspace_file::load_file(&a, Some(PROJECT)).unwrap();
    handle
        .update(cx, |v, w, cx| {
            v.reader.release(cx);
            *v = MapView::initial(w, cx, Some(file));
            cx.notify();
        })
        .unwrap();
    check_open(handle, cx, &a, "personal").await;

    // Both files begin with identical bytes. Separate edits must follow their
    // own file even after returning through the in-memory key cache.
    for (path, title) in [(&b, "Схема · первая"), (&a, "Схема · вторая")] {
        handle
            .update(cx, |v, w, cx| {
                v.show_revision_note("scheme");
                v.act(Action::RenameNote, w, cx);
            })
            .unwrap();
        type_in_dialog(handle, cx, title, true);
        handle
            .update(cx, |v, _, cx| {
                assert_eq!(
                    v.io.store.as_ref().unwrap().public_title("scheme"),
                    Some(title)
                );
                v.switch_file(path.to_path_buf(), None, cx);
            })
            .unwrap();
        if path == &b {
            wait_for(handle, cx, "first file prompt", |v| {
                v.io.pending_path.is_some() || v.io.dialog.is_some()
            })
            .await;
            type_in_dialog(handle, cx, PROJECT, true);
        }
        check_open(handle, cx, path, "personal").await;
    }
    for id in ["archive", "personal"] {
        handle
            .update(cx, |v, _, cx| v.switch_inline(id.to_owned(), cx))
            .unwrap();
        check_open(handle, cx, &a, id).await;
    }
    handle
        .update(cx, |v, _, _| {
            assert_eq!(
                v.io.store.as_ref().unwrap().public_title("scheme"),
                Some("Схема · первая")
            );
            assert!(!v.access.recent.is_empty());
        })
        .unwrap();
    let second = workspace_file::load_file(&b, Some(PROJECT))
        .unwrap()
        .store
        .unwrap();
    assert_eq!(second.public_title("scheme"), Some("Схема · вторая"));
    drop(second);
    // Keep an independent second file open. A single WTS notification must
    // cover unfocused windows too, even if a normal Ctrl+S is still running.
    let other_file = workspace_file::load_file(&b, Some(PROJECT)).unwrap();
    let options = cx.update(|cx| window_options(true, cx));
    let second = cx
        .open_window(options, |w, cx| {
            cx.new(move |cx| MapView::initial(w, cx, Some(other_file)))
        })
        .await
        .unwrap();
    draw(second, cx);

    handle
        .update(cx, |v, w, cx| v.act(Action::SessionMenu, w, cx))
        .unwrap();
    themes(handle, cx, "session");
    handle
        .update(cx, |v, w, cx| {
            v.dismiss_session_menu(w, cx);
            v.show_revision_note("log");
            v.act(Action::UnlockNote, w, cx);
            v.io.dialog.as_mut().unwrap().term = NoteTerm::Minutes(5);
        })
        .unwrap();
    themes(handle, cx, "note-period");
    type_in_dialog(handle, cx, "Демо🔑", false);
    let peek = handle
        .update(cx, |v, w, cx| {
            let field = v.io.dialog.as_ref().unwrap().input.clone().unwrap();
            field.update(cx, |f, cx| {
                f.toggle_peek(w, cx);
                assert!(f.peeking());
                assert_eq!(f.value(), "•••••");
                assert_eq!(
                    f.text_for_range(0..5, &mut None, w, cx).as_deref(),
                    Some("•••••")
                );
            });
            field
        })
        .unwrap();
    themes(handle, cx, "note-peek");
    handle.update(cx, |v, w, cx| v.focus.focus(w, cx)).unwrap();
    draw(handle, cx);
    handle
        .update(cx, |_, w, cx| {
            assert!(!peek.read(cx).peeking());
            peek.read(cx).focus_handle(cx).focus(w, cx);
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |_, w, cx| {
            assert!(peek.read(cx).focus_handle(cx).is_focused(w));
            assert!(
                !peek.read(cx).peeking(),
                "refocusing must not reveal the password"
            );
        })
        .unwrap();
    type_in_dialog(handle, cx, NOTE, false);
    handle
        .update(cx, |_, w, cx| peek.update(cx, |f, cx| f.toggle_peek(w, cx)))
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx)
        })
        .unwrap();
    handle
        .update(cx, |_, _, cx| assert!(!peek.read(cx).peeking()))
        .unwrap();
    wait_for(handle, cx, "temporary note", |v| v.io.private.is_some()).await;
    themes(handle, cx, "note-unlocked");
    handle
        .update(cx, |v, w, cx| {
            assert_eq!(session::preferences(cx).note, NoteTerm::Minutes(5));
            v.act(Action::Close, w, cx);
        })
        .unwrap();
    draw(handle, cx);
    themes(handle, cx, "note-leased");
    handle
        .update(cx, |v, _, cx| {
            assert!(v.io.private.is_none() && v.access.leases.contains_key("log"));
            assert_eq!(v.visible_private_caption("log", cx), Some("Полевой журнал"));
            assert!(
                v.explorer
                    .tab_names
                    .iter()
                    .all(|n| !n.contains("Полевой журнал"))
            );
            assert!(
                v.maps
                    .iter()
                    .flat_map(|m| &m.scene.nodes)
                    .all(|n| n.id != "log" || n.title != "Полевой журнал")
            );
            v.show_revision_note("log");
            cx.notify()
        })
        .unwrap();
    draw(handle, cx);
    wait_for(handle, cx, "reuse note key", |v| v.io.private.is_some()).await;
    handle
        .update(cx, |v, _, cx| session::simulate_elapsed(v, false, cx))
        .unwrap();
    wait_for(handle, cx, "expire while active", |v| {
        v.io.private.is_none() && v.access.leases.is_empty()
    })
    .await;
    handle
        .update(cx, |v, _, cx| {
            assert!(v.visible_private_caption("log", cx).is_none())
        })
        .unwrap();
    open_note(handle, cx).await;
    let before = fs::read(&a).unwrap();
    handle
        .update(cx, |v, w, cx| {
            assert_eq!(v.io.private.as_ref().unwrap().title(), "Полевой журнал");
            let index = v.preview.unwrap();
            v.scene_mut().nodes[index].pos.x = 613.;
            v.act(Action::RenameNote, w, cx);
        })
        .unwrap();
    // Leave the native input focused. No Enter and no Ctrl+S.
    type_in_dialog(handle, cx, TITLE, false);
    assert!(fs::read(&a).unwrap() == before);
    second
        .update(cx, |v, _, cx| {
            v.io.store
                .as_mut()
                .unwrap()
                .rename("scheme", None, "Другое окно")
                .unwrap();
            v.save_file(false, cx);
            assert!(v.access.writing);
        })
        .unwrap();
    #[cfg(windows)]
    assert!(cx.update(|cx| session::simulate_lock(cx)));
    #[cfg(not(windows))]
    cx.update(|cx| session::lock_all(cx));
    wait_for(handle, cx, "lock and save", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|s| s.pending.is_none())
    })
    .await;
    handle
        .update(cx, |v, _, _| {
            let frozen = v.access.frozen.as_ref().unwrap();
            assert!(frozen.encrypted && frozen.error.is_none());
            assert!(v.io.store.is_none() && v.io.private.is_none() && v.io.dialog.is_none());
            assert!(
                v.preview.is_none() && v.reader.current.is_none() && v.reader.sources.is_empty()
            );
            assert!(v.access.recent.is_empty() && v.access.leases.is_empty());
            assert!(v.maps.iter().all(|m| {
                m.scene
                    .nodes
                    .iter()
                    .all(|n| n.id != "log" && n.id != "scheme")
            }));
        })
        .unwrap();
    wait_for(second, cx, "other window", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|s| s.pending.is_none() && s.error.is_none())
    })
    .await;
    second
        .update(cx, |v, w, _| {
            assert!(v.io.store.is_none() && v.reader.sources.is_empty());
            w.remove_window();
        })
        .unwrap();
    assert_eq!(
        workspace_file::load_file(&b, Some(PROJECT))
            .unwrap()
            .store
            .unwrap()
            .public_title("scheme"),
        Some("Другое окно")
    );
    themes(handle, cx, "locked");
    let disk = fs::read_to_string(&a).unwrap();
    assert!(disk.as_bytes() != before && !disk.contains(TITLE));
    assert!(matches!(
        workspace_file::load(&a),
        Err(videron_map::storage::LOCKED)
    ));
    // Verify the file through a fresh reader, independent of the UI session.
    let path = a.clone();
    cx.background_spawn(async move {
        let file = workspace_file::load_file(&path, Some(PROJECT)).unwrap();
        assert_eq!(
            file.file.maps[0]
                .scene
                .nodes
                .iter()
                .find(|n| n.id == "log")
                .unwrap()
                .pos
                .x,
            613.
        );
        let fresh = file.store.unwrap();
        assert_eq!(fresh.public_title("scheme"), Some("Схема · первая"));
        assert_eq!(fresh.unlock("log", NOTE).unwrap().title(), TITLE);
    })
    .await;
    handle
        .update(cx, |v, w, cx| v.resume_session(w, cx))
        .unwrap();
    type_in_dialog(handle, cx, PROJECT, true);
    check_open(handle, cx, &a, "personal").await;
    open_note(handle, cx).await;
    handle
        .update(cx, |v, _, _| {
            assert_eq!(v.io.private.as_ref().unwrap().title(), TITLE);
            let page = v.reader.current.as_ref().unwrap();
            assert_eq!(page.document.files[0].data.len(), 40521);
            assert!(page.images[0].is_some());
        })
        .unwrap();
    // An external writer must never be overwritten, including on idle lock.
    let saved = fs::read(&a).unwrap();
    handle
        .update(cx, |v, w, cx| {
            v.act(Action::RenameNote, w, cx);
        })
        .unwrap();
    type_in_dialog(handle, cx, "Повторная запись", true);
    let other = fs::read(&b).unwrap();
    fs::write(&a, &other).unwrap();
    draw(handle, cx);
    handle
        .update(cx, |v, _, cx| {
            session::set_minutes(1, cx).unwrap();
            session::simulate_elapsed(v, true, cx);
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx)
        })
        .unwrap();
    wait_for(handle, cx, "retry shield", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|s| s.pending.is_some() && s.error.is_some())
    })
    .await;
    assert!(fs::read(&a).unwrap() == other);
    fs::write(&a, saved).unwrap();
    handle
        .update(cx, |v, w, cx| {
            assert!(v.io.store.is_none() && v.io.private.is_none() && v.reader.sources.is_empty());
            session::set_minutes(0, cx).unwrap();
            v.resume_session(w, cx);
        })
        .unwrap();
    wait_for(handle, cx, "retry after recovery", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|s| s.pending.is_none() && s.error.is_none())
    })
    .await;
    let saved = workspace_file::load_file(&a, Some(PROJECT))
        .unwrap()
        .store
        .unwrap();
    assert_eq!(
        saved.unlock("log", NOTE).unwrap().title(),
        "Повторная запись"
    );
    // Make a correct unlock race the next lock. Its worker cannot reopen this window.
    handle
        .update(cx, |v, w, cx| v.resume_session(w, cx))
        .unwrap();
    type_in_dialog(handle, cx, PROJECT, true);
    cx.update(|cx| session::lock_all(cx));
    wait_for(handle, cx, "interrupt unlock", |v| {
        v.io.dialog.is_none() && v.shielded()
    })
    .await;
    cx.background_executor()
        .timer(Duration::from_millis(450))
        .await;
    handle
        .update(cx, |v, _, _| assert!(v.shielded() && v.io.store.is_none()))
        .unwrap();
    println!("Workspace switching, deadlines, lock, save, retry and reauthentication smoke passed");
}
#[cfg(feature = "screenshots")]
pub(super) fn click_device_control(
    handle: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    x: f32,
    y: f32,
) {
    draw(handle, cx);
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            let position = point(px(x), px(y));
            let button = MouseButton::Left;
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    draw(handle, cx);
}

// Each phase runs in a brand new GPUI process. Only the fixture copy, the
// isolated consent directory and actual system credential service are shared.
#[cfg(feature = "screenshots")]
pub(super) async fn device_stage(handle: WindowHandle<MapView>, cx: &mut AsyncApp, stage: &str) {
    let dir = std::path::PathBuf::from(std::env::var_os("VIDERON_DEVICE_FIXTURE").unwrap());
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("vd-device-test-")
    );
    fs::create_dir_all("output").unwrap();
    let path = dir.join("library.json");
    assert!(fs::read(&path).unwrap() == include_bytes!("../fixtures/protected/library.json"));
    cx.update(|cx| session::set_test_profile(&dir, cx));
    handle
        .update(cx, |v, _, cx| v.load_path(path.clone(), None, cx))
        .unwrap();
    let enrolling = stage == "enrol";
    if enrolling || stage == "manual" {
        wait_for(handle, cx, "workspace prompt", |v| {
            v.io.pending_path.is_some() || v.io.dialog.is_some()
        })
        .await;
        handle
            .update(cx, |v, _, _| {
                let d = v.io.dialog.as_mut().unwrap();
                assert!(!d.remember);
            })
            .unwrap();
        if enrolling {
            click_device_control(handle, cx, 510., 462.);
            assert!(handle.update(cx, |v, _, _| v.io.remember()).unwrap());
            themes(handle, cx, "remember-file");
            type_in_dialog(handle, cx, "wrong-fixture-value", true);
            for _ in 0..800 {
                if handle.update(cx, |v, _, _| v.io.busy.is_none()).unwrap() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
            handle
                .update(cx, |v, _, _| {
                    assert!(v.io.error.is_some() && v.io.dialog.is_some())
                })
                .unwrap();
            assert!(!session_key_exists(&path, &dir));
        }
        type_in_dialog(handle, cx, PROJECT, true);
    }
    wait_for(handle, cx, "workspace loaded", |_| true).await;
    handle
        .update(cx, |v, _, _| {
            assert!(
                v.io.dialog.is_none() && v.io.pending_path.is_none(),
                "unexpected password prompt"
            )
        })
        .unwrap();
    let file = cx.update(|cx| {
        cx.windows()
            .iter()
            .filter_map(|win| win.downcast::<MapView>())
            .find(|h| h != &handle)
            .unwrap()
    });
    // The second hidden Win32 surface starts at 1×1 until explicitly sized.
    file.update(cx, |_, w, _| w.resize(size(px(1220.), px(840.))))
        .unwrap();
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        if file.update(cx, |_, w, _| viewport(w).x > 800.).unwrap() {
            break;
        }
    }
    assert!(file.update(cx, |_, w, _| viewport(w).x > 800.).unwrap());
    check_open(file, cx, &path, "personal").await;
    file.update(cx, |v, _, cx| {
        assert_eq!(v.io.device.file.saved, stage != "manual");
        v.show_revision_note("log");
        cx.notify()
    })
    .unwrap();
    draw(file, cx);
    wait_for(file, cx, "note lookup", |v| {
        v.io.device.preview.as_deref() == Some("log")
    })
    .await;
    if matches!(stage, "enrol" | "remove-file" | "manual") {
        file.update(cx, |v, w, cx| {
            assert!(v.io.private.is_none() && !v.reader.sources.contains_key("log"));
            v.act(Action::UnlockNote, w, cx);
            let d = v.io.dialog.as_mut().unwrap();
            assert!(!d.remember);
        })
        .unwrap();
        if enrolling {
            click_device_control(file, cx, 510., 502.);
            assert!(file.update(cx, |v, _, _| v.io.remember()).unwrap());
            themes(file, cx, "remember-note");
        }
        type_in_dialog(file, cx, NOTE, true);
    }
    wait_for(file, cx, "open private note", |v| v.io.private.is_some()).await;
    file.update(cx, |v, _, _| {
        assert_eq!(v.io.private.as_ref().unwrap().title(), "Полевой журнал");
        assert_eq!(
            v.io.device.note.saved,
            matches!(stage, "enrol" | "automatic" | "remove-note")
        );
    })
    .unwrap();
    wait_for(file, cx, "note content after device unlock", |v| {
        v.reader.current.is_some()
    })
    .await;
    match stage {
        "automatic" => {
            // A full lock overrides device convenience until manual authentication.
            cx.update(|cx| session::lock_all(cx));
            wait_for(file, cx, "locked with device consent", |v| v.shielded()).await;
            file.update(cx, |v, w, cx| v.resume_session(w, cx)).unwrap();
            draw(file, cx);
            file.update(cx, |v, _, _| assert!(v.shielded() && v.io.dialog.is_some()))
                .unwrap();
            type_in_dialog(file, cx, PROJECT, true);
            check_open(file, cx, &path, "personal").await;
            file.update(cx, |v, _, cx| {
                v.show_revision_note("log");
                cx.notify()
            })
            .unwrap();
            draw(file, cx);
            wait_for(file, cx, "note blocked after full lock", |v| {
                v.io.device.preview.is_some()
            })
            .await;
            file.update(cx, |v, _, _| assert!(v.io.private.is_none()))
                .unwrap();
        }
        "remove-note" => {
            themes(file, cx, "remembered-note");
            crate::library_checks::click_filter(file, cx, "forget-note");
            wait_for(file, cx, "forget note", |v| !v.io.device.note.saved).await;
            file.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
                .unwrap();
            draw(file, cx);
            file.update(cx, |v, _, cx| {
                v.show_revision_note("log");
                cx.notify()
            })
            .unwrap();
            draw(file, cx);
            wait_for(file, cx, "manual note on next open", |v| {
                v.io.device.preview.is_some()
            })
            .await;
            file.update(cx, |v, _, _| {
                assert!(v.io.private.is_none() && v.io.device.file.saved)
            })
            .unwrap();
        }
        "remove-file" => {
            file.update(cx, |v, w, cx| {
                v.act(Action::SessionMenu, w, cx);
                v.catalog_action(library_ui::Command::Security, w, cx);
                assert!(v.io.device.file.saved);
            })
            .unwrap();
            themes(file, cx, "remembered-file");
            crate::library_checks::click_filter(file, cx, "forget-file");
            wait_for(file, cx, "forget file", |v| !v.io.device.file.saved).await;
        }
        "enrol" | "manual" => {}
        _ => panic!("unsupported check"),
    }
    println!("Passed device scenario {stage}");
}
#[cfg(feature = "screenshots")]
fn session_key_exists(path: &Path, dir: &Path) -> bool {
    let key = videron_map::storage::Store::file_target(path).unwrap();
    videron_map::device::Device::in_profile(dir)
        .enabled(&key)
        .unwrap()
}
#[cfg(feature = "screenshots")]
#[path = "autosave_checks.rs"]
mod autosave_checks;
#[cfg(feature = "screenshots")]
pub(crate) use autosave_checks::recovery_stage;
