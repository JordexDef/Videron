// The UIA client must not share GPUI's UI thread. AccessKit activates on
// WM_GETOBJECT, then publishes the tree after the next draw, even when hidden.
async fn automation_windows_checks(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        io::{BufRead, BufReader, Write},
        os::windows::process::CommandExt,
        process::{Child, Command, Stdio},
        sync::mpsc,
        time::Instant,
    };
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindowVisible},
    };

    // Populate only the disposable scene and tab cache with canaries. A
    // locked note must expose neither its title nor its body via UIA, even
    // if a previously visible name remained in memory after locking.
    h.update(cx, |v, _, _| {
        let n = v.maps[FOLDERS]
            .scene
            .nodes
            .iter_mut()
            .find(|n| n.locked)
            .expect("protected UIA fixture");
        n.title = "VD_PRIVATE_TITLE".into();
        n.plain = "VD_PRIVATE_BODY".into();
        v.explorer.tabs.push(Tab::Note(n.id.clone().into()));
        v.sync_explorer(false);
        v.explorer.tab_names[0] = "VD_PRIVATE_TAB".into();
    })
    .unwrap();
    let handle = h
        .update(cx, |v, w, _| {
            assert_eq!(v.dark(w), theme == "dark");
            assert!(v.explorer.tree && w.is_a11y_enabled());
            let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(w).unwrap().as_raw()
            else {
                unreachable!()
            };
            raw.hwnd.get()
        })
        .unwrap();
    let check_window = || {
        let mut pid = 0;
        // SAFETY: this is the live fixture window, and pid is a writable u32.
        unsafe {
            assert_ne!(GetWindowThreadProcessId(handle as HWND, &mut pid), 0);
            assert_eq!(pid, std::process::id());
            assert_eq!(IsWindowVisible(handle as HWND), 0);
        }
    };
    check_window();
    draw(h, cx);

    struct Observer(Child);
    impl Drop for Observer {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let powershell = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let moved = |position| {
        crate::tr_format(
            "Блок перемещён на позицию {position} из {total}",
            &[("position", position), ("total", "3")],
        )
    };
    let mut observer = Observer(
        Command::new(powershell)
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(include_str!("../tools/check-window-automation.ps1"))
            .env("VD_UIA_HWND", handle.to_string())
            .env("VD_UIA_OWNER", std::process::id().to_string())
            .env(
                "VD_UIA_LABEL",
                crate::tr("Зашифрованная заметка").to_string(),
            )
            .env(
                "VD_UIA_FIRST",
                crate::tr("Пароль · от 8 символов").to_string(),
            )
            .env("VD_UIA_SECOND", crate::tr("Повторите пароль").to_string())
            .env("VD_UIA_DOWN", moved("2"))
            .env("VD_UIA_UP", moved("1"))
            .env("VD_UIA_OPEN", crate::tr("Проверяю папку и загружаю историю проекта…").as_ref())
            .env("VD_UIA_CREATE", crate::tr("Создаю проект и рабочую копию…").as_ref())
            .env("VD_UIA_RELOCATE", crate::tr("Переношу проект и историю…").as_ref())
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("Windows PowerShell with UI Automation"),
    );
    let stdout = observer.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(|line| line.ok()) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let started = Instant::now();
    let phases = [
        "map",
        "hidden",
        "restored",
        "search",
        "home",
        "settings",
        "space",
        "general",
        "help",
        "general-wrap",
        "help",
        "home",
        "library",
        "manage",
        "form",
        "folder",
        "protected",
        "sensitive",
        "back",
        "home",
        "blocks",
        "move-down",
        "move-up",
        "open",
        "create",
        "relocate",
        "cleared",
    ];
    let mut observed = 0;
    loop {
        while let Ok(report) = rx.try_recv() {
            let phase = phases[observed];
            assert!(report.starts_with(&format!("phase={phase} ")));
            check_window();
            let next = phases.get(observed + 1).copied().unwrap_or("done");
            inspect_dialog(h, cx, phase, next);
            eprintln!("Windows UI Automation [{theme}] {report}");
            observed += 1;
            draw(h, cx);
            writeln!(observer.0.stdin.as_mut().unwrap(), "{next}").unwrap();
        }
        if let Some(status) = observer.0.try_wait().unwrap() {
            assert!(
                status.success(),
                "UI Automation client exited with {status}"
            );
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(43),
            "UI Automation observer timed out"
        );
        cx.background_executor()
            .timer(Duration::from_millis(55))
            .await;
        draw(h, cx);
    }
    reader.join().unwrap();
    assert_eq!(observed, phases.len());
    check_window();
}

fn inspect_dialog(h: WindowRef, cx: &mut AsyncApp, phase: &str, next: &str) {
    use crate::{library_ui::Page, settings::Section};

    h.update(cx, |v, w, cx| {
        assert!(w.is_a11y_active(), "GPUI accessibility never activated");
        assert_eq!(v.explorer.tree, phase != "hidden");
        let lib = &v.library;
        let root_focus = || v.focus.is_focused(w);
        match phase {
            "map" | "hidden" => v.act(Action::Browse(Browse::ToggleTree), w, cx),
            "restored" => assert!(!v.access.menu && !v.search.open),
            "search" => {
                let field = v.search.check_input();
                assert!(field.read(cx).as_str().is_empty());
                assert!(field.read(cx).focus_handle(cx).is_focused(w));
            }
            "home" => {
                assert!(!v.access.menu && !v.search.open && root_focus());
                assert!(lib.passwords.is_none() && lib.settings.is_none());
            }
            "settings" | "general" | "general-wrap" | "space" => {
                let section = if phase == "space" {
                    Section::Space
                } else {
                    Section::General
                };
                assert_eq!(lib.settings, Some(section));
                assert!(v.access.menu && root_focus() && v.settings_back().is_none());
            }
            "help" => assert!(v.access.menu && lib.settings == Some(Section::Help)),
            "library" | "back" => {
                assert!(matches!(lib.page, Page::List) && root_focus());
                assert!(lib.passwords.is_none() && lib.name.is_none());
            }
            "manage" => assert!(matches!(lib.page, Page::Manage) && root_focus()),
            "form" | "folder" => {
                assert!(matches!(lib.page, Page::Create));
                assert!(
                    lib.name
                        .as_ref()
                        .unwrap()
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(w)
                );
                if phase == "form" {
                    // Simulate only the chooser's return value. Never open a
                    // native picker, submit the form or create a directory.
                    v.library.folder = true;
                    v.library.directory = Some(
                        std::path::PathBuf::from(
                            std::env::var_os("VIDERON_LIBRARY_FIXTURE").unwrap(),
                        )
                        .join("VD_PRIVATE_FOLDER"),
                    );
                    cx.notify();
                }
            }
            "protected" | "sensitive" => assert!(lib.passwords.is_some() && lib.folder),
            "open" | "create" => assert!(lib.server.form.job.is_some()),
            "relocate" => assert!(v.io.busy.is_some()),
            "cleared" => assert!(v.io.busy.is_none() && lib.server.form.job.is_none()),
            "blocks" | "move-down" | "move-up" => {
                let editor = v.editors.current.as_ref().unwrap().read(cx);
                let row = usize::from(phase == "move-down");
                let grip = (phase != "blocks").then_some(row);
                assert_eq!(editor.check_grip(w), (None, grip));
                assert_eq!(editor.doc.caret.row, row);
                assert_eq!(editor.doc.body[row]["runs"][0]["text"], "First");
            }
            _ => unreachable!(),
        }
    })
    .unwrap();

    match phase {
        "search" | "sensitive" | "back" => press(h, cx, "escape"),
        "home" if next == "blocks" => {
            visit_undo_note(h, cx, "uia-blocks");
            press(h, cx, "ctrl-home");
        }
        // Freeze the real progress panels at each phase for UIA without
        // depending on a fast network request lasting until the observer polls.
        "move-up" | "open" | "create" | "relocate" => h.update(cx, |v, _, cx| {
            let form = &mut v.library.server.form;
            match next {
                "open" | "create" => {
                    v.access.menu = true;
                    v.library.page = Page::Server;
                    form.job = Some(Default::default());
                    form.status = if next == "open" {
                        "Проверяю папку и загружаю историю проекта…"
                    } else {
                        "Создаю проект и рабочую копию…"
                    };
                }
                "relocate" => {
                    form.job = None;
                    v.access.menu = false;
                    v.io.busy = Some("Переношу проект и историю…");
                }
                "cleared" => v.io.busy = None,
                _ => unreachable!(),
            }
            cx.notify();
        }).unwrap(),
        "blocks" => press(h, cx, "alt-down"),
        // An unmodified arrow only moves the block when the grip kept focus.
        "move-down" => press(h, cx, "up"),
        "settings" => press(h, cx, "tab"),
        "space" => press(h, cx, "shift-tab"),
        "general" => press(h, cx, "shift-tab"),
        "general-wrap" => press(h, cx, "f1"),
        "help" => {
            let hits = |cx: &mut AsyncApp| {
                h.update(cx, |v, w, cx| {
                    let g = v.library.help.as_ref().unwrap();
                    assert!(g.input.read(cx).focus_handle(cx).is_focused(w));
                    g.hits.clone()
                })
                .unwrap()
            };
            let first = hits(cx);
            press(h, cx, "tab");
            assert_ne!(first, hits(cx));
            press(h, cx, "shift-tab");
            assert_eq!(first, hits(cx));
            press(
                h,
                cx,
                if next == "general-wrap" {
                    "ctrl-tab"
                } else {
                    "escape"
                },
            );
        }
        "protected" => {
            let field = |cx: &mut AsyncApp, index: usize, marker: Option<&str>| {
                h.update(cx, |v, w, cx| {
                    let [first, repeat] = v.library.passwords.as_ref().unwrap();
                    let fields = [v.library.name.as_ref().unwrap(), first, repeat];
                    for (i, input) in fields.iter().enumerate() {
                        assert_eq!(input.read(cx).focus_handle(cx).is_focused(w), i == index);
                    }
                    if let Some(marker) = marker {
                        fields[index].update(cx, |input, cx| {
                            input.replace_text_in_range(None, marker, w, cx);
                            if index != 0 {
                                assert!(input.secret() == Some(marker));
                            }
                        });
                    }
                })
                .unwrap();
            };
            field(cx, 1, Some("VD_PRIVATE_FIRST"));
            press(h, cx, "tab");
            field(cx, 2, Some("VD_PRIVATE_SECOND"));
            press(h, cx, "tab");
            field(cx, 0, Some("VD_PRIVATE_NAME"));
            press(h, cx, "shift-tab");
            field(cx, 2, None);
            press(h, cx, "shift-tab");
            field(cx, 1, None);
        }
        _ => {}
    }
}
