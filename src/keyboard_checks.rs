// Use Windows' installed layouts without activating a layout in this process
// or changing the user's keyboard. Synthetic cases below cover either layout
// on CI hosts with only one input language.
#[cfg(windows)]
fn native_layout_checks(h: WindowRef, cx: &mut AsyncApp) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let mut layouts = [std::ptr::null_mut(); 64];
    // SAFETY: user32 gets a writable buffer and its exact capacity.
    let count = unsafe { GetKeyboardLayoutList(layouts.len() as i32, layouts.as_mut_ptr()) };
    for &layout in layouts.iter().take(count.max(0) as usize) {
        let lang = layout as usize & 0xffff;
        if !matches!(lang, 0x409 | 0x419) {
            continue;
        }
        let key_for = |vk: u32| {
            // SAFETY: the layout came from GetKeyboardLayoutList.
            let code = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, layout) };
            char::from_u32(code & 65535)
                .unwrap()
                .to_ascii_lowercase()
                .to_string()
        };
        let mut shift = [0u8; 256];
        shift[VK_SHIFT as usize] = 0x80;
        let mut out = [0u16; 8];
        let vk = if lang == 0x419 {
            u32::from(b'7')
        } else {
            VK_OEM_2 as u32
        };
        // SAFETY: 256-byte keyboard state, bounded UTF-16 output, flag 4
        // forbids changes to the keyboard state (including dead keys).
        let n = unsafe {
            ToUnicodeEx(
                vk,
                MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, layout),
                shift.as_ptr(),
                out.as_mut_ptr(),
                out.len() as i32,
                4,
                layout,
            )
        };
        if n != 1 || out[0] != b'?' as u16 {
            continue;
        } // e.g. a custom remap
        let question = String::from_utf16(&out[..1]).unwrap();
        for (vk, section) in [
            (0, settings::Section::Help),
            (VK_OEM_COMMA as u32, settings::Section::General),
        ] {
            let mut k = Keystroke::default();
            if vk == 0 {
                k.key = question.clone();
                k.key_char = Some(question.clone());
            } else {
                k.modifiers.control = true;
                k.key = key_for(vk);
                if shortcuts::key(&k) != "," {
                    continue;
                }
            }
            AnyWindowHandle::from(h)
                .update(cx, |_, w, cx| w.dispatch_keystroke(k, cx))
                .unwrap();
            draw(h, cx);
            h.update(cx, |v, _, _| {
                assert_eq!(v.library.settings, Some(section), "layout {lang:x}")
            })
            .unwrap();
            press(h, cx, "escape");
        }
        let mut search = Keystroke::default();
        search.key = key_for(b'K' as u32);
        search.modifiers.control = true;
        if shortcuts::key(&search) == "k" {
            AnyWindowHandle::from(h)
                .update(cx, |_, w, cx| w.dispatch_keystroke(search, cx))
                .unwrap();
            draw(h, cx);
            h.update(cx, |v, _, _| assert!(v.search.open, "layout {lang:x}"))
                .unwrap();
            press(h, cx, "escape");
        }
        eprintln!(
            "Windows layout {lang:04x} (comma = {})",
            key_for(VK_OEM_COMMA as u32)
        );
    }
}

#[cfg(windows)]
include!("automation_windows_checks.rs");

// Exercise the actual GPUI preedit and commit entry points. Native IMEs can
// send plain navigation events in between, without prefer_character_input.
fn keyboard_preedit(h: WindowRef, cx: &mut AsyncApp) {
    let field = h
        .update(cx, |v, w, cx| {
            let field = v.explorer.naming.as_ref().unwrap().input.clone();
            assert!(field.focus_handle(cx).is_focused(w));
            field.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(
                    Some(0..usize::MAX),
                    "е\u{308}🍵",
                    Some(2..4),
                    w,
                    cx,
                );
                assert_eq!(input.marked_text_range(w, cx), Some(0..4));
                assert_eq!(input.selected_text_range(false, w, cx).unwrap().range, 2..4);
            });
            field
        })
        .unwrap();
    draw(h, cx);
    for key in [
        "delete",
        "backspace",
        "enter",
        "escape",
        "tab",
        "ctrl-tab",
        "f1",
        "f10",
        "ctrl-shift-f",
        "ctrl-n",
    ] {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                assert!(shortcuts::composing(w), "missing IME context before {key}");
                w.dispatch_event(
                    PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: Keystroke::parse(key).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
            })
            .unwrap();
        draw(h, cx);
        h.update(cx, |v, w, cx| {
            assert!(
                v.explorer.naming.is_some() && field.focus_handle(cx).is_focused(w),
                "{key}"
            );
            assert!(field.read(cx).composing());
            assert_eq!(field.read(cx).as_str(), "е\u{308}🍵");
            assert!(!v.io.blocked() && !v.access.menu && !v.search.open && v.tools.is_none());
            assert_eq!(v.scene().nodes.len(), 3);
        })
        .unwrap();
    }
    h.update(cx, |_, w, cx| {
        field.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "京", Some(1..1), w, cx);
            assert_eq!(input.marked_text_range(w, cx), Some(0..1));
            input.replace_text_in_range(None, "京都", w, cx);
            assert!(!input.composing());
            assert_eq!(input.as_str(), "京都");
        });
    })
    .unwrap();
    press(h, cx, "backspace");
    h.update(cx, |_, w, cx| {
        assert!(!shortcuts::composing(w));
        assert_eq!(field.read(cx).as_str(), "京");
    })
    .unwrap();
}

async fn keyboard_submenus(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use crate::{extension_ui::Action as Ext, library_tools::ToolsMenu, map_routes::Cmd};
    press(h, cx, "shift-f10");
    press(h, cx, "end");
    for (enter, back) in [("right", "left"), ("enter", "escape")] {
        press(h, cx, enter);
        for key in ["up", "down", "shift-tab", "tab", "delete", "ctrl-n"] {
            press(h, cx, key);
            h.update(cx, |v, _, _| {
                assert_eq!(v.explorer.routes.status(), ("list", 0, 0));
                assert_eq!(v.explorer.routes.selected_command(), Some(Cmd::New));
                assert!(v.tools.is_none() && !v.io.blocked() && v.editors.current.is_none());
            })
            .unwrap();
        }
        press(h, cx, back);
        h.update(cx, |v, _, _| {
            assert!(!v.explorer.routes.open());
            assert_eq!(v.tools, Some(ToolsMenu::View));
            assert_eq!(v.tool_cursor, Some(v.view_items().count()));
        })
        .unwrap();
    }
    press(h, cx, "escape");
    press(h, cx, "ctrl-,");
    for _ in 0..3 {
        press(h, cx, "ctrl-shift-tab");
    }
    wait_for(h, cx, "extension keyboard menu", |v| {
        v.library.extensions.as_ref().is_some_and(|p| !p.loading)
    })
    .await;
    for (key, selected) in [
        ("right", Ext::Spectrum),
        ("up", Ext::Pick),
        ("right", Ext::Pick),
        ("down", Ext::Spectrum),
        ("down", Ext::Languages),
        ("right", Ext::Use("ru".into())),
        ("shift-tab", Ext::Template),
        ("tab", Ext::Use("ru".into())),
        ("down", Ext::Use("en".into())),
        ("left", Ext::Languages),
        ("enter", Ext::Use("ru".into())),
        ("escape", Ext::Languages),
        ("delete", Ext::Languages),
    ] {
        press(h, cx, key);
        h.update(cx, |v, w, _| {
            assert_eq!(v.library.settings, Some(settings::Section::Extensions));
            let panel = v.library.extensions.as_ref().unwrap();
            assert_eq!(panel.nav.current(), Some(selected), "{key}");
            assert!(v.focus.is_focused(w) && v.access.menu && !v.io.blocked());
        })
        .unwrap();
    }
    filter_snapshot(h, cx, &format!("keyboard-extensions-{theme}"));
    press(h, cx, "escape");
    h.update(cx, |v, w, _| {
        assert!(v.focus.is_focused(w) && !v.access.menu && v.tools.is_none());
        assert_eq!(v.scene().nodes.len(), 3);
    })
    .unwrap();
}

fn keyboard_title_edit(h: WindowRef, cx: &mut AsyncApp) {
    let before = h
        .update(cx, |v, w, cx| {
            let before = v.io.store.as_ref().unwrap().search_source();
            let title = v.editors.current.as_ref().unwrap().read(cx).title.clone();
            assert_eq!(title.read(cx).value(), "plan");
            title.read(cx).focus_handle(cx).focus(w, cx);
            title.update(cx, |field, cx| {
                field.replace_text_in_range(Some(4..4), "s", w, cx);
            });
            before
        })
        .unwrap();
    draw(h, cx);
    h.update(cx, |v, _, _| {
        let after = v.io.store.as_ref().unwrap();
        let mut changed = Vec::new();
        assert_eq!(after.public_notes().count(), 3);
        for note in after.public_notes() {
            let id = note["id"].as_str().unwrap();
            if !std::ptr::eq(before.public_note(id).unwrap(), note) {
                changed.push(id);
            }
        }
        assert_eq!(changed, ["plan"]);
        let previous = before.public_note("plan").unwrap();
        let current = after.public_note("plan").unwrap();
        assert_eq!(previous["title"], "plan");
        assert_eq!(current["title"], "plans");
        assert_eq!(current["body"], previous["body"]);
    })
    .unwrap();
    editor_title(h, cx, "plan");
}

fn keyboard_catalog(h: WindowRef, cx: &mut AsyncApp) {
    use crate::library_ui::{CatalogItem as Item, Page};
    h.update(cx, |v, _, cx| {
        v.scene_mut().nodes[0].selected = true;
        assert!(v.can_delete_notes());
        cx.notify();
    })
    .unwrap();
    press(h, cx, "ctrl-shift-Щ");
    for (key, selected) in [
        ("up", Item::Manage),
        ("down", Item::Space("personal".into())),
        ("shift-tab", Item::Manage),
        ("tab", Item::Space("personal".into())),
        ("end", Item::Manage),
        ("up", Item::Security),
        ("up", Item::Server),
        ("up", Item::Export),
        ("up", Item::Import),
        ("up", Item::Open),
        ("up", Item::Attach),
        ("up", Item::Create),
        ("delete", Item::Create),
    ] {
        press(h, cx, key);
        h.read_with(cx, |v, _| {
            assert!(v.access.menu && !v.io.blocked());
            assert_eq!(v.library.menu.current(), Some(selected), "{key}");
        })
        .unwrap();
    }
    press(h, cx, "enter");
    for key in ["tab", "shift-tab", "delete", "backspace", "ctrl-n"] {
        press(h, cx, key);
        h.update(cx, |v, w, cx| {
            assert!(matches!(v.library.page, Page::Create), "{key}");
            assert!(
                v.library
                    .name
                    .as_ref()
                    .unwrap()
                    .focus_handle(cx)
                    .is_focused(w)
            );
            assert_eq!(v.scene().nodes.len(), 3);
            assert!(!v.io.blocked() && v.editors.current.is_none());
        })
        .unwrap();
    }
    press(h, cx, "escape");
    h.read_with(cx, |v, _| {
        assert!(matches!(v.library.page, Page::List) && v.access.menu)
    })
    .unwrap();
    press(h, cx, "escape");
    h.update(cx, |v, w, cx| {
        assert!(v.focus.is_focused(w) && !v.access.menu && !v.io.blocked());
        assert_eq!(v.scene().nodes.len(), 3);
        v.scene_mut().select_all(false);
        cx.notify();
    })
    .unwrap();
}

async fn keyboard_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let theme = stage.trim_start_matches("keyboard-");
    #[cfg(windows)]
    if let Some(theme) = theme.strip_prefix("uia-") {
        return automation_windows_checks(h, cx, theme).await;
    }
    h.update(cx, |v, w, _| assert_eq!(v.dark(w), theme == "dark"))
        .unwrap();
    let guided = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            let g = v.library.help.as_ref().expect("guide");
            assert!(g.input.read(cx).focus_handle(cx).is_focused(w));
            (g.page, g.hits.clone())
        })
        .unwrap()
    };
    let raw =
        |cx: &mut AsyncApp, key: &'static str, text: Option<&str>, held: bool, prefer: bool| {
            AnyWindowHandle::from(h)
                .update(cx, |_, w, cx| {
                    let mut k = Keystroke::parse(key).unwrap();
                    k.key_char = text.map(str::to_string);
                    w.dispatch_event(
                        PlatformInput::KeyDown(KeyDownEvent {
                            keystroke: k,
                            is_held: held,
                            prefer_character_input: prefer,
                        }),
                        cx,
                    );
                })
                .unwrap();
            draw(h, cx);
        };
    let query = |cx: &mut AsyncApp, q: &str| {
        press(h, cx, "ctrl-f");
        h.update(cx, |v, w, cx| {
            let g = v.library.help.as_ref().unwrap();
            g.input
                .update(cx, |input, cx| input.replace_text_in_range(None, q, w, cx));
        })
        .unwrap();
        draw(h, cx);
    };
    draw(h, cx);
    #[cfg(windows)]
    native_layout_checks(h, cx);
    raw(cx, "shift-7", Some("?"), false, false);
    let initial = guided(cx);
    assert!(initial.1.len() > 10);
    filter_snapshot(h, cx, &format!("keyboard-map-{theme}"));
    press(h, cx, "pagedown");
    assert_eq!(guided(cx).0, 1);
    press(h, cx, "tab");
    assert_ne!(guided(cx).1, initial.1);
    press(h, cx, "shift-tab");
    assert_eq!(guided(cx), initial);
    query(cx, "Ctrl+Я");
    let undo = guided(cx);
    assert!(!undo.1.is_empty());
    query(cx, "Ctrl+Z");
    assert_eq!(guided(cx), undo);
    query(cx, "⌘Я");
    assert_eq!(guided(cx), undo);
    query(cx, "⌘K");
    assert!(!guided(cx).1.is_empty());
    query(cx, "вкладк");
    assert!(guided(cx).1.len() > 3);
    filter_snapshot(h, cx, &format!("keyboard-search-{theme}"));
    press(h, cx, "escape");
    assert_eq!(guided(cx), initial);
    press(h, cx, "f1");
    raw(cx, "f1", None, true, false);
    raw(cx, "ctrl-alt-shift-Т", Some("€"), false, false);
    h.update(cx, |v, _, _| assert!(v.explorer.naming.is_none()))
        .unwrap();
    press(h, cx, "ctrl-alt-shift-Т");
    h.update(cx, |v, _, _| assert!(v.explorer.naming.is_some()))
        .unwrap();
    keyboard_preedit(h, cx);
    press(h, cx, "escape");
    raw(cx, "ctrl-alt-Т", Some("€"), false, false);
    raw(cx, "ctrl-Т", Some("Т"), false, true);
    h.update(cx, |v, _, _| {
        assert!(!v.access.menu && v.scene().nodes.len() == 3 && v.editors.current.is_none())
    })
    .unwrap();

    press(h, cx, "ctrl-2");
    h.update(cx, |v, _, _| assert!(v.listing())).unwrap();
    press(h, cx, "ctrl-1");
    h.update(cx, |v, _, _| assert!(!v.listing())).unwrap();
    press(h, cx, "ctrl-shift-Л");
    h.update(cx, |v, _, _| assert!(v.tasks.open)).unwrap();
    press(h, cx, "escape");
    keyboard_catalog(h, cx);
    press(h, cx, "f10");
    press(h, cx, "up");
    h.update(cx, |v, _, _| {
        assert_eq!(v.tool_cursor, Some(v.create_items().count()))
    })
    .unwrap();
    press(h, cx, "down");
    press(h, cx, "right");
    let (grid, grid_row) = h
        .update(cx, |v, _, _| {
            (
                v.grid,
                v.view_items().position(|(id, ..)| id == "grid").unwrap(),
            )
        })
        .unwrap();
    for _ in 0..grid_row {
        press(h, cx, "down");
    }
    press(h, cx, "enter");
    h.update(cx, |v, _, _| assert_ne!(v.grid, grid)).unwrap();
    press(h, cx, "space");
    press(h, cx, "escape");
    h.update(cx, |v, _, _| assert_eq!(v.grid, grid)).unwrap();
    keyboard_submenus(h, cx, theme).await;

    press(h, cx, "ctrl-shift-У");
    press(h, cx, "end");
    press(h, cx, "space");
    press(h, cx, "shift-up");
    h.update(cx, |v, _, _| {
        assert_eq!(v.explorer.selection.notes.len(), 2)
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("keyboard-tree-{theme}"));
    press(h, cx, "ctrl-Ь");
    h.update(cx, |v, _, _| assert!(v.explorer.selection.choosing))
        .unwrap();
    press(h, cx, "escape");
    press(h, cx, "escape");
    press(h, cx, "ctrl-shift-e");
    press(h, cx, "home");
    press(h, cx, "right");
    press(h, cx, "ctrl-Д");
    h.update(cx, |v, _, _| assert!(v.search.open)).unwrap();
    press(h, cx, "escape");
    press(h, cx, "ctrl-shift-e");
    press(h, cx, "end");
    press(h, cx, "enter");
    h.update(cx, |v, _, _| assert!(v.editors.current.is_some()))
        .unwrap();
    press(h, cx, "escape");
    press(h, cx, "ctrl-Л");
    h.update(cx, |v, _, _| assert!(v.search.open)).unwrap();
    press(h, cx, "escape");
    write_history_text(h, cx, "plan", "План");
    press(h, cx, "f1");
    assert_ne!(guided(cx).1, initial.1);
    filter_snapshot(h, cx, &format!("keyboard-text-{theme}"));
    press(h, cx, "escape");
    editor_text(h, cx, " поездки");
    press(h, cx, "ctrl-Ф");
    let unstyled = editor_doc(h, cx);
    press(h, cx, "ctrl-И");
    assert_ne!(editor_doc(h, cx), unstyled);
    press(h, cx, "ctrl-Я");
    assert_eq!(editor_doc(h, cx), unstyled);
    history_text(h, cx, "План поездки");
    press(h, cx, "end");
    press(h, cx, "ctrl-shift-Ш");
    filter_snapshot(h, cx, &format!("keyboard-insert-{theme}"));
    press(h, cx, "end");
    press(h, cx, "enter");
    assert!(editor_doc(h, cx).len() > 1);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx).len(), 1);
    press(h, cx, "ctrl-shift-З");
    press(h, cx, "home");
    press(h, cx, "down");
    press(h, cx, "enter");
    assert_eq!(editor_doc(h, cx)[0]["type"], "heading");
    press(h, cx, "ctrl-Я");
    press(h, cx, "ctrl-shift-С");
    press(h, cx, "tab");
    h.update(cx, |v, w, cx| {
        assert!(
            !v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .focus
                .is_focused(w)
        )
    })
    .unwrap();
    press(h, cx, "escape");
    press(h, cx, "end");
    press(h, cx, "ctrl-shift-А");
    h.update(cx, |v, _, _| assert!(v.search.open)).unwrap();
    press(h, cx, "escape");
    press(h, cx, "ctrl-shift-e");
    press(h, cx, "escape");
    press(h, cx, "f6");
    raw(cx, "delete", None, true, false);
    h.update(cx, |v, w, _| {
        assert!(v.tab_focus.is_focused(w) && v.preview_id() == Some("plan"))
    })
    .unwrap();
    press(h, cx, "f6");
    editor_text(h, cx, "?");
    history_text(h, cx, "План поездки?");
    wait_for(h, cx, "keyboard save before IO", |v| v.io.auto.saved()).await;
    keyboard_title_edit(h, cx);
    wait_for(h, cx, "keyboard title save", |v| v.io.auto.saved()).await;
    crate::persist_ui::check_editor_focus(h, cx).await;
    press(h, cx, "ctrl-Б");
    h.update(cx, |v, _, _| {
        assert_eq!(v.library.settings, Some(settings::Section::General))
    })
    .unwrap();
    press(h, cx, "escape");
    press(h, cx, "ctrl-Ц");
    press(h, cx, "ctrl-Т");
    wait_for(h, cx, "text note from tree", |v| {
        v.scene().nodes.len() == 4 && v.preview.is_some()
    })
    .await;
    h.update(cx, |v, _, cx| {
        assert!(!v.editors.current.as_ref().unwrap().read(cx).is_canvas())
    })
    .unwrap();
    press(h, cx, "ctrl-shift-Т");
    wait_for(h, cx, "canvas in Russian layout", |v| {
        v.scene().nodes.len() == 5 && v.preview.is_some()
    })
    .await;
    h.update(cx, |v, _, cx| {
        assert!(v.editors.current.as_ref().unwrap().read(cx).is_canvas())
    })
    .unwrap();
    press(h, cx, "f1");
    let _ = guided(cx);
    filter_snapshot(h, cx, &format!("keyboard-canvas-{theme}"));
    press(h, cx, "escape");
    press(h, cx, "ctrl-w");
    wait_for(h, cx, "keyboard edits", |v| !v.io.auto.dirty()).await;
}
