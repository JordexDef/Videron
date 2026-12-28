//! GPUI half of tests/library_restart.rs. Every launch enters through the
//! regular startup routine with a separate, disposable profile.
use super::*;
use library_ui::Command as Catalog;
use session_checks::{click_device_control as click, draw, themes, wait_for};
use std::time::Duration;

type WindowRef = WindowHandle<MapView>;
include!("free_layout_checks.rs");
include!("map_box_checks.rs");
include!("../tests/library/map_picker_checks.rs");
include!("canvas_checks.rs");
include!("canvas_text_checks.rs");
include!("canvas_sheet_checks.rs");
include!("inline_checks.rs");
include!("rotation_checks.rs");
include!("canvas_find_checks.rs");
include!("prose_sheet_checks.rs");
include!("sheet_gesture_checks.rs");
include!("sheet_follow_checks.rs");
include!("../tests/library/sheet_cut_checks.rs");
include!("../tests/library/sheet_transfer_checks.rs");
include!("../tests/library/sheet_mixed_checks.rs");
include!("map_pen_checks.rs");
include!("contact_checks.rs");
include!("delete_checks.rs");
include!("batch_tree_checks.rs");
include!("../tests/library/tree_drag_checks.rs");
include!("collection_checks.rs");
include!("wayfinding_checks.rs");
include!("credential_drag_checks.rs");
include!("block_transfer_checks.rs");
include!("note_style_checks.rs");
include!("arrange_checks.rs");
include!("tile_checks.rs");
include!("map_reading_checks.rs");
include!("quick_look_checks.rs");
include!("map_routes_checks.rs");
include!("map_metric_checks.rs");
include!("map_transition_checks.rs");
include!("full_text_checks.rs");
include!("filter_checks.rs");
include!("occurrence_checks.rs");
include!("map_search_checks.rs");
include!("folder_camera_checks.rs");
include!("search_grid_checks.rs");
include!("editor_find_checks.rs");
include!("editor_link_checks.rs");
include!("startup_checks.rs");
include!("canvas_media_checks.rs");
include!("../tests/library/canvas_header_checks.rs");
include!("canvas_parity_checks.rs");
include!("inline_sketch_checks.rs");
include!("editor_text_checks.rs");
include!("editor_tab_checks.rs");
include!("late_media_checks.rs");
include!("editor_code_checks.rs");
include!("note_copy_checks.rs");
include!("block_menu_checks.rs");
include!("block_grip_checks.rs");
include!("task_map_checks.rs");
include!("quick_checks.rs");
include!("quick_editor_checks.rs");
include!("voice_checks.rs");
include!("settings_checks.rs");
include!("keyboard_checks.rs");
include!("focus_mode_checks.rs");
#[cfg(windows)]
include!("power_checks.rs");
#[cfg(windows)]
include!("exit_checks.rs");
include!("speech_checks.rs");
include!("data_checks.rs");
include!("delimited_checks.rs");
include!("python_checks.rs");
include!("password_checks.rs");
include!("credential_privacy_checks.rs");
include!("../tests/library/credentials_ui_checks.rs");
include!("../tests/library/sealed_conflict_checks.rs");
include!("../tests/library/sheet_formula_checks.rs");
include!("grid_form_checks.rs");
include!("shared_checks.rs");
include!("server_checks.rs");
include!("import_checks.rs");
include!("../tests/library/map_file_drop_checks.rs");
include!("folder_keys_checks.rs");
include!("export_checks.rs");
include!("ai_checks.rs");
include!("extension_checks.rs");
#[cfg(target_os = "linux")]
include!("html_clipboard_checks.rs");
include!("mcp_checks.rs");
include!("acp_checks.rs");
include!("language_checks.rs");
include!("delete_locked_checks.rs");
include!("map_navigation_checks.rs");
include!("project_view_checks.rs");
include!("relocation_checks.rs");
include!("working_copy_checks.rs");
include!("creation_checks.rs");
include!("location_checks.rs");
include!("undo_session_checks.rs");
include!("canvas_navigation_checks.rs");
include!("reading_checks.rs");
include!("obsidian_checks.rs");
include!("../tests/library/workspace_actions_checks.rs");
const TEMP_PASSWORD: &str = "library-fixture-only";

async fn capture(h: WindowRef, cx: &mut AsyncApp, name: &str) {
    // Let the transient entrance animation finish before recording the UI.
    draw(h, cx);
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    let previous = h.update(cx, |v, _, _| v.dark).unwrap();
    themes(h, cx, name);
    if name.starts_with("canvas-") || name.starts_with("credentials-") || name == "editor-long" {
        h.update(cx, |v, _, cx| {
            v.dark = previous;
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
    }
}

fn menu(h: WindowRef, cx: &mut AsyncApp) {
    h.update(cx, |v, w, cx| {
        if !v.access.menu {
            v.act(Action::SessionMenu, w, cx);
        }
        assert!(v.access.menu);
    })
    .unwrap();
    draw(h, cx);
}

fn press(h: WindowRef, cx: &mut AsyncApp, key: &'static str) {
    draw(h, cx);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx)
        })
        .unwrap();
    draw(h, cx);
}

async fn search(h: WindowRef, cx: &mut AsyncApp) {
    press(h, cx, "ctrl-k");
    global_query(h, cx, "Нет совпадений", &[]).await;
    global_query(h, cx, "ЗАМЫСЕЛ ПРОЕКТА", &["brief"]).await;
    // The first result is a quick note on the main map. The second is
    // a CSV note in the nested Материалы folder.
    global_query(h, cx, "Пирс", &["compass", "coast"]).await;
    press(h, cx, "down");
    capture(h, cx, "library-search").await;
    press(h, cx, "enter");
    h.update(cx, |v, w, cx| {
        assert!(!v.search.open);
        assert_eq!(v.preview_id(), Some("coast"));
        assert_eq!(v.maps[v.idx].id, "references");
        v.act(Action::Close, w, cx);
    })
    .unwrap();
    press(h, cx, "ctrl-k");
    press(h, cx, "escape");
    h.update(cx, |v, _, _| {
        assert!(!v.search.open);
        assert_eq!(v.preview_id(), None);
        assert_eq!(v.maps[v.idx].id, "references");
    })
    .unwrap();
}

fn catalog(h: WindowRef, cx: &mut AsyncApp, action: Catalog) {
    h.update(cx, |v, w, cx| v.catalog_action(action, w, cx))
        .unwrap();
    draw(h, cx);
}

fn enter_name(h: WindowRef, cx: &mut AsyncApp, text: &str) {
    h.update(cx, |v, w, cx| {
        let input = v.library.name.as_ref().expect("workspace name field");
        input.update(cx, |field, cx| {
            field.replace_text_in_range(Some(0..usize::MAX), text, w, cx);
        });
    })
    .unwrap();
}

async fn active(h: WindowRef, cx: &mut AsyncApp, name: &str) -> String {
    wait_for(h, cx, name, |v| v.io.store.is_some()).await;
    h.update(cx, |v, w, cx| {
        if v.access.menu {
            v.dismiss_session_menu(w, cx);
        }
        assert!(!v.io.blocked());
        let current = v.io.store.as_ref().unwrap().current_space();
        assert_eq!(current.name, name);
        current.id
    })
    .unwrap()
}

fn switch(h: WindowRef, cx: &mut AsyncApp, name: &str) {
    h.update(cx, |v, w, cx| {
        if v.access.menu {
            v.dismiss_session_menu(w, cx);
        }
        let target =
            v.io.store
                .as_ref()
                .unwrap()
                .catalog()
                .into_iter()
                .find(|item| item.name == name)
                .expect("known workspace");
        v.switch_inline(target.id, cx);
    })
    .unwrap();
}

fn add_folder(h: WindowRef, cx: &mut AsyncApp, title: &str) {
    h.update(cx, |v, w, cx| {
        assert_eq!(v.idx, FOLDERS);
        v.create_folder(title.to_owned(), w, cx);
        assert_eq!(v.maps[FOLDERS].markers[0].title, title);
    })
    .unwrap();
    draw(h, cx);
}

fn check_folder(h: WindowRef, cx: &mut AsyncApp, title: &str) {
    h.update(cx, |v, _, _| {
        let root = &v.maps[FOLDERS];
        assert_eq!(root.markers.len(), 1);
        assert_eq!(root.markers[0].title, title);
        assert!(root.scene.nodes.is_empty());
    })
    .unwrap();
}

fn edit_title(h: WindowRef, cx: &mut AsyncApp, title: &str) {
    h.update(cx, |v, w, cx| {
        v.show_revision_note("brief");
        v.act(Action::RenameNote, w, cx);
        let field = v.io.dialog.as_ref().unwrap().input.clone().unwrap();
        field.update(cx, |f, cx| {
            f.replace_text_in_range(Some(0..usize::MAX), title, w, cx);
        });
        v.act(Action::DialogOk, w, cx);
        assert_eq!(
            v.io.store.as_ref().unwrap().public_title("brief"),
            Some(title)
        );
    })
    .unwrap();
    draw(h, cx);
}

pub(super) async fn run(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let dir = std::path::PathBuf::from(std::env::var_os("VIDERON_LIBRARY_FIXTURE").unwrap());
    assert!(
        dir.is_absolute()
            && dir
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("vd-library-test-")
    );
    let other = dir.join("Студия").join("Videron.space");
    let vault = dir.join("Vault");
    if stage.starts_with("startup-retry-") || stage.starts_with("startup-resume-") {
        return startup_checks(h, cx, stage, &dir).await;
    }
    if stage.starts_with("password-open-") {
        wait_for(h, cx, "password restart", |v| {
            v.io.dialog.is_some() || v.io.pending_path.is_some()
        })
        .await;
        fill_protection(h, cx, &[LIBRARY_NEW]);
        press(h, cx, "enter");
    }
    if stage.starts_with("exit-vault-")
        || matches!(
            stage,
            "relocation-reopen-dark"
                | "relocation-locked-dark"
                | "working-copy-dark"
                | "relocation-inline-dark"
                | "relocation-reopen-inline-dark"
        )
        || matches!(
            stage,
            "unlock"
                | "language-vault"
                | "mcp-vault"
                | "acp-vault-light"
                | "acp-vault-dark"
                | "power-vault-light"
                | "power-vault-dark"
        )
    {
        wait_for(h, cx, "encrypted startup", |v| {
            v.io.pending_path.is_some() || v.io.dialog.is_some()
        })
        .await;
        h.update(cx, |v, w, cx| {
            assert!(v.io.store.is_none());
            if stage == "language-vault" {
                assert_eq!(v.library.language.locale(), "en")
            }
            let input = v.io.dialog.as_ref().unwrap().input.as_ref().unwrap();
            input.update(cx, |field, cx| {
                field.replace_text_in_range(
                    None,
                    if stage.starts_with("exit-vault-")
                        || matches!(
                            stage,
                            "language-vault"
                                | "mcp-vault"
                                | "acp-vault-light"
                                | "acp-vault-dark"
                                | "power-vault-light"
                                | "power-vault-dark"
                        )
                    {
                        "workspace-fixture-only"
                    } else {
                        TEMP_PASSWORD
                    },
                    w,
                    cx,
                );
            });
        })
        .unwrap();
        press(h, cx, "enter");
    }
    wait_for(h, cx, "startup", |v| v.io.store.is_some()).await;
    h.update(cx, |v, _, _| {
        let expected = if stage == "return" {
            other.clone()
        } else if stage.starts_with("working-copy-") {
            dir.join("Дизайн").join("Videron.space")
        } else if stage.starts_with("relocation-reopen-")
            || stage == "relocation-locked-dark"
            || stage == "relocation-editor-light"
        {
            dir.join("Новая папка").join("Videron.space")
        } else if stage == "unlock" {
            vault.join("Videron.space")
        } else if matches!(
            stage,
            "server-project-return"
                | "server-project-manual"
                | "server-management-return"
                | "server-device-return"
        ) {
            v.library.profile.as_ref().unwrap().active().to_owned()
        } else {
            dir.join("library.json")
        };
        assert_eq!(
            v.io.store.as_ref().unwrap().path().canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
    })
    .unwrap();

    match stage {
        s if s.starts_with("creation-") => creation_checks(h, cx, s).await,
        s if s.starts_with("free-layout-") => free_layout_checks(h, cx, s).await,
        s if s.starts_with("map-box-") => map_box_checks(h, cx, s).await,
        s if s.starts_with("map-picker-") => map_picker_checks(h, cx, s).await,
        s if s.starts_with("editor-blocks-grip-") => grip_navigation_checks(h, cx, s).await,
        s if s.starts_with("editor-blocks-") => editor_block_menu_checks(h, cx, s).await,
        s if s.starts_with("editor-find-") => editor_find_checks(h, cx, s).await,
        s if s.starts_with("editor-links-") => editor_links(h, cx, s).await,
        "canvas-media-light" | "canvas-media-dark" => canvas_media_checks(h, cx, &dir, stage).await,
        "canvas-header-light" | "canvas-header-dark" => {
            canvas_header_checks(h, cx, &other, stage).await
        }
        s if s.starts_with("canvas-parity-") => canvas_parity(h, cx, s).await,
        s if s.starts_with("inline-sketch-") => inline_sketch_checks(h, cx, s).await,
        s if s.starts_with("editor-text-") => editor_text_checks(h, cx, s).await,
        s if s.starts_with("editor-tab-") => editor_tab_checks(h, cx, s).await,
        s if s.starts_with("late-media-") => late_media_checks(h, cx, s).await,
        s if s.starts_with("editor-code-") => editor_code_controls(h, cx, s).await,
        s if s.starts_with("note-copy-") => note_copy_checks(h, cx, s).await,
        s if s.starts_with("editor-location-private-") => private_location_checks(h, cx, s).await,
        s if s.starts_with("editor-location-kinds-") => other_location_checks(h, cx, s).await,
        s if s.starts_with("editor-location-") => location_checks(h, cx, s).await,
        s if s.starts_with("working-copy-") => working_copy_checks(h, cx, s).await,
        s if s.starts_with("relocation-") => relocation_checks(h, cx, &dir, s).await,
        "import-windows" => import_checks(h, cx, &dir).await,
        s if s.starts_with("map-file-drop-") => map_file_drop_checks(h, cx, &dir, s).await,
        s if s.starts_with("folder-keys-") => folder_keys_checks(h, cx, s).await,
        "export-windows" => export_checks(h, cx, &dir).await,
        "ai-windows" => ai_checks(h, cx).await,
        s if s.starts_with("acp-vault-") => acp_checks(h, cx, s, &dir).await,
        "mcp-windows" | "mcp-return" | "mcp-exit" | "mcp-vault" => mcp_checks(h, cx, stage).await,
        "extension-windows" => extension_checks(h, cx, &dir, cfg!(windows)).await,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        "extension-webkit" => extension_checks(h, cx, &dir, true).await,
        #[cfg(target_os = "linux")]
        "clipboard-html-light" | "clipboard-html-dark" => {
            clipboard_html(h, cx, stage.trim_start_matches("clipboard-html-")).await
        }
        s if s.starts_with("language-") => language_checks(h, cx, &dir, stage).await,
        s if s.starts_with("password-privacy-") => credential_privacy_checks(h, cx, stage).await,
        s if s.starts_with("grid-form-") => grid_form_checks(h, cx, s).await,
        s if s.starts_with("sheet-formula-") => sheet_formula_checks(h, cx, s).await,
        s if s.starts_with("sealed-conflict-") => sealed_conflict_checks(h, cx, s, &other).await,
        s if s.starts_with("credentials-ui-") => credentials_ui_checks(h, cx, s).await,
        s if s.starts_with("password-") => password_checks(h, cx, s).await,
        s if s.starts_with("shared-") => shared_checks(h, cx, s, &other).await,
        s if s.starts_with("server-") => server_checks(h, cx, stage).await,
        "inline-light" | "inline-dark" | "inline-reopen" | "inline-legacy" => {
            inline_drawing(h, cx, stage).await
        }
        "rotation-light" | "rotation-dark" | "rotation-reopen" => {
            board_rotation(h, cx, stage).await
        }
        "obsidian" | "obsidian-reopen" => obsidian_drawing(h, cx, &dir, stage).await,
        "legacy-excalidraw" | "legacy-excalidraw-reopen" => {
            legacy_excalidraw(h, cx, stage.ends_with("-reopen")).await
        }
        s if s.starts_with("map-nav-") => map_navigation_checks(h, cx, s).await,
        s if s.starts_with("project-view-") => project_view_checks(h, cx, s).await,
        "prose-sheets-light" | "prose-sheets-dark" | "prose-sheets-reopen" => {
            prose_sheets(h, cx, stage).await
        }
        s if s.starts_with("sheet-follow-") => sheet_follow_checks(h, cx, &s[13..]).await,
        s if s.starts_with("sheet-cut-") => sheet_cut_checks(h, cx, s).await,
        s if s.starts_with("sheet-mixed-") => sheet_mixed_checks(h, cx, s).await,
        s if s.starts_with("sheet-transfer-") => sheet_transfer_checks(h, cx, s).await,
        "sheets-light" | "sheets-dark" | "sheets-reopen" => sheet_gestures(h, cx, stage).await,
        "contact-light" | "contact-dark" | "contact-reopen" => contact_checks(h, cx, stage).await,
        s if s.starts_with("arrange-") => arrange_checks(h, cx, stage).await,
        s if s.starts_with("map-reading-") => map_reading_checks(h, cx, s).await,
        s if s.starts_with("look-") => quick_look_checks(h, cx, s).await,
        s if s.starts_with("map-routes-") => map_routes_checks(h, cx, s).await,
        #[cfg(windows)]
        s if s.starts_with("placement-") => placement_check(h, cx, s).await,
        #[cfg(windows)]
        s if s.starts_with("power-") => power_checks(h, cx, s, &dir).await,
        #[cfg(windows)]
        s if s.starts_with("exit-") => exit_check(h, cx, s, &dir).await,
        s if s.starts_with("keyboard-") => keyboard_checks(h, cx, s).await,
        s if s.starts_with("focus-mode-") => focus_mode_checks(h, cx, s).await,
        s if s.starts_with("display-") => display_checks(h, cx, s).await,
        s if s.starts_with("settings-en-") => check_english_ui(h, cx, s).await,
        s if s.starts_with("settings-") => settings_checks(h, cx, s).await,
        s if s.starts_with("map-metrics-") => map_metric_checks(h, cx, s).await,
        s if s.starts_with("map-transition-") => map_transition_checks(h, cx, s).await,
        s if s.starts_with("full-text-search-") => full_text_checks(h, cx, s).await,
        s if s.starts_with("search-filters-") => filter_checks(h, cx, s).await,
        s if s.starts_with("search-occurrences-") => occurrence_checks(h, cx, s).await,
        s if s.starts_with("task-map-") => task_map_checks(h, cx, s).await,
        s if s.starts_with("search-grid-") => search_grid_checks(h, cx, s).await,
        "map-search-edits" => map_search_edits(h, cx).await,
        "map-search-reopen" => map_search_reopen(h, cx).await,
        s if s.starts_with("map-search-") => map_search_checks(h, cx, s).await,
        s if s.starts_with("quick-capture-") => quick_checks(h, cx, s).await,
        s if s.starts_with("data-editor-") => data_checks(h, cx, s).await,
        s if s.starts_with("speech-") => speech_checks(h, cx, s).await,
        s if s.starts_with("voice-") => voice_checks(h, cx, s).await,
        s if s.starts_with("quick-editor-") => quick_editor_checks(h, cx, s).await,
        s if s.starts_with("tiles-") => tile_checks(h, cx, stage).await,
        s if s.starts_with("workspace-actions-") => workspace_action_checks(h, cx, s).await,
        s if s.starts_with("appearance-") => style_checks(h, cx, stage).await,
        s if s.starts_with("block-transfer-") => block_transfer(h, cx, stage).await,
        s if s.starts_with("collections-") => collection_checks(h, cx, stage).await,
        s if s.starts_with("wayfinding-") => wayfinding(h, cx, stage).await,
        s if s.starts_with("tree-batch-") => tree_batch(h, cx, stage).await,
        s if s.starts_with("tree-drag-") => tree_drag_checks(h, cx, stage).await,
        "batch-light" | "batch-dark" | "batch-restored" | "batch-removed" => {
            delete_checks(h, cx, stage).await
        }
        "locked-batch" | "locked-batch-device" | "locked-batch-reopen" => {
            delete_locked_checks(h, cx, stage, &dir).await
        }
        "reading-light" | "reading-dark" => reading_navigation(h, cx, stage).await,
        "undo-canvas-nav-light" | "undo-canvas-nav-dark" => canvas_navigation(h, cx, stage).await,
        "undo-light" | "undo-dark" | "undo-reopen" => undo_session(h, cx, stage).await,
        "undo-peer" => undo_peer_edits(h, cx, &other).await,
        "undo-protect-folder-dark" | "undo-protect-folder-light" => {
            undo_protected_folder(h, cx, &other, stage.ends_with("dark")).await
        }
        "undo-private" | "undo-private-reopen" => undo_private_session(h, cx, stage).await,
        "find-light" | "find-dark" | "find-reopen" => board_find(h, cx, stage).await,
        "board-dark" | "board-light" => {
            h.update(cx, |v, _, cx| {
                v.dark = Some(stage == "board-dark");
                cx.notify()
            })
            .unwrap();
            press(h, cx, "ctrl-shift-n");
            wait_for(h, cx, "new canvas", |v| v.preview.is_some()).await;
            draw(h, cx);
            board_ink(h, cx).await;
            board_sheets(h, cx).await;
            board_text(h, cx).await;
            wait_for(h, cx, "save canvas", |v| v.io.auto.saved()).await;
        }
        "board-reopen" => {
            h.update(cx, |v, w, cx| {
                v.act(Action::Browse(Browse::Note(0, 0)), w, cx)
            })
            .unwrap();
            wait_for(h, cx, "reopen canvas", |v| v.preview.is_some()).await;
            let doc = editor_doc(h, cx);
            assert_eq!(doc[0]["board"]["elements"][0]["cells"]["C1"], "=SUM(A1,B1)");
            assert_eq!(
                doc[0]["board"]["elements"][1]["body"][0]["taskState"],
                "done"
            );
            capture(h, cx, "canvas-reopen").await;
        }
        "tasks-canvas" => {
            active(h, cx, "Личное").await;
            h.update(cx, |v, w, cx| v.open_tasks(w, cx)).unwrap();
            draw(h, cx);
            h.update(cx, |v, _, _| assert_eq!(v.tasks.len(), 3))
                .unwrap();
            press(h, cx, "enter");
            wait_for(h, cx, "read canvas", |v| v.preview.is_some()).await;
            h.update(cx, |v, _, _| {
                assert_eq!(v.preview_id(), Some("canvas"));
                assert!(v.tasks.canvas.is_some());
            })
            .unwrap();
            capture(h, cx, "task-canvas").await;
            press(h, cx, "escape");
            h.update(cx, |v, _, _| assert!(v.tasks.open)).unwrap();
            press(h, cx, "down");
            press(h, cx, "enter");
            h.update(cx, |v, _, cx| {
                assert_eq!(v.preview_id(), Some("inline"));
                let ed = v.editors.current.as_ref().unwrap().read(cx);
                assert_eq!(ed.doc.caret.row, 1);
                assert!(ed.canvas_task(1).is_some());
            })
            .unwrap();
            capture(h, cx, "task-inline").await;
            press(h, cx, "escape");
            h.update(cx, |v, _, _| {
                assert!(v.tasks.open);
                assert_eq!(v.tasks.cursor, 1);
            })
            .unwrap();
            press(h, cx, "end");
            press(h, cx, "enter");
            wait_for(h, cx, "long canvas", |v| v.preview.is_some()).await;
            h.update(cx, |v, _, _| {
                assert_eq!(v.preview_id(), Some("long"));
                assert!(v.tasks.canvas.as_ref().unwrap().first >= 300);
            })
            .unwrap();
            capture(h, cx, "task-long").await;
        }
        "links-light" | "links-dark" | "links-return" => connections(h, cx, stage).await,
        "tabs-light" | "tabs-dark" => note_tabs(h, cx, stage).await,
        "editor-long-light" | "editor-long-dark" => long_editor(h, cx, stage).await,
        "editor-light" | "editor-dark" | "editor-return" => editor_test(h, cx, stage).await,
        "create" => {
            assert_eq!(active(h, cx, "Личное").await, "personal");
            h.update(cx, |v, _, _| {
                assert!(v.maps[FOLDERS].scene.nodes.is_empty());
                assert!(v.maps[FOLDERS].markers.is_empty());
            })
            .unwrap();
            capture(h, cx, "library-empty").await;
            click(h, cx, 1180., 28.);
            h.update(cx, |v, _, _| assert!(v.listing())).unwrap();
            click(h, cx, 1092., 28.);
            h.update(cx, |v, _, _| assert!(!v.listing())).unwrap();
            click_filter(h, cx, "quick-create-menu");
            click_filter(h, cx, "draft-note");
            h.update(cx, |v, _, _| assert!(v.library.body.is_some()))
                .unwrap();
            press(h, cx, "escape");
            press(h, cx, "ctrl-alt-shift-n");
            h.update(cx, |v, _, _| {
                assert!(v.explorer.naming.is_some() && v.library.body.is_none())
            })
            .unwrap();
            press(h, cx, "escape");
            click(h, cx, 193., 82.);
            h.update(cx, |v, _, _| {
                assert!(matches!(v.library.page, library_ui::Page::Create))
            })
            .unwrap();
            enter_name(h, cx, "Мастерская");
            capture(h, cx, "library-create").await;
            click(h, cx, 763., 533.);
            let id = active(h, cx, "Мастерская").await;

            menu(h, cx);
            catalog(h, cx, Catalog::Rename(id.clone()));
            enter_name(h, cx, "Работа");
            capture(h, cx, "library-rename").await;
            catalog(h, cx, Catalog::Submit);
            assert_eq!(active(h, cx, "Работа").await, id);

            // No Ctrl+S or delay. The switch must serialize with the writer.
            add_folder(h, cx, "Проекты");
            let offset = h.update(cx, |v, _, _| v.tab_height()).unwrap();
            click(h, cx, 77., 82. + offset);
            h.update(cx, |v, _, _| assert!(v.access.menu)).unwrap();
            click(h, cx, 77., 134. + offset);
            active(h, cx, "Личное").await;
            add_folder(h, cx, "Поездки");
            switch(h, cx, "Работа");
            active(h, cx, "Работа").await;
            check_folder(h, cx, "Проекты");

            h.update(cx, |v, w, cx| v.act(Action::Browse(Browse::Jump(1)), w, cx))
                .unwrap();
            press(h, cx, "ctrl-alt-n");
            enter_name(h, cx, "План");
            press(h, cx, "enter");
            h.update(cx, |v, w, cx| {
                let input = v.library.body.as_ref().unwrap();
                assert!(input.read(cx).focus_handle(cx).is_focused(w));
                input.update(cx, |field, cx| {
                    field.replace_text_in_range(
                        None,
                        "Встреча в понедельник.\nПодготовить отчёт.",
                        w,
                        cx,
                    )
                });
            })
            .unwrap();
            press(h, cx, "ctrl-enter");
            wait_for(h, cx, "create note in folder", |v| !v.access.menu).await;
            h.update(cx, |v, _, _| {
                assert_eq!(v.maps[v.idx].title, "Проекты");
                assert_eq!(v.scene().nodes.last().unwrap().title, "План");
            })
            .unwrap();
            menu(h, cx);
            catalog(h, cx, Catalog::Demo);
            assert_eq!(active(h, cx, "Пример карты").await, "demo");
            edit_title(h, cx, "Замысел проекта");
            wait_for(h, cx, "demo autosave", |v| v.io.auto.saved()).await;
            h.update(cx, |v, w, cx| {
                v.act(Action::Close, w, cx);
            })
            .unwrap();
            let offset = h.update(cx, |v, _, _| v.tab_height()).unwrap();
            click(h, cx, 77., 82. + offset);
            h.update(cx, |v, _, _| assert!(v.access.menu)).unwrap();
            capture(h, cx, "library-menu").await;
            h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
                .unwrap();
            capture(h, cx, "library-map").await;
            click(h, cx, 1178., 91. + offset);
            h.update(cx, |v, _, _| {
                assert_eq!(v.tools, Some(library_tools::ToolsMenu::View))
            })
            .unwrap();
            press(h, cx, "escape");
            click(h, cx, 356., 91. + offset);
            h.update(cx, |v, _, _| {
                assert_eq!(v.tools, Some(library_tools::ToolsMenu::Create))
            })
            .unwrap();
            press(h, cx, "escape");
            menu(h, cx);
            catalog(h, cx, Catalog::Manage);
            capture(h, cx, "library-manage").await;
            h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
                .unwrap();
            menu(h, cx);
            catalog(h, cx, Catalog::Security);
            capture(h, cx, "library-settings").await;
            h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
                .unwrap();
            search(h, cx).await;
            edit_title(h, cx, "Заметка в библиотеке");
            press(h, cx, "ctrl-shift-f");
            global_query(h, cx, "Заметка в библиотеке", &["brief"]).await;
            set_global_query(h, cx, "Пирс");
            switch(h, cx, "Работа");
            assert_eq!(active(h, cx, "Работа").await, id);
            assert!(h.read_with(cx, |v, _| v.search.check_clean()).unwrap());
            press(h, cx, "ctrl-k");
            global_query(h, cx, "Пирс", &[]).await;
            press(h, cx, "escape");
            check_folder(h, cx, "Проекты");
        }
        "delete" => {
            active(h, cx, "Работа").await;
            h.update(cx, |v, _, _| {
                let node = &v.maps[FOLDERS + 1].scene.nodes[0];
                assert_eq!(node.title, "План");
                assert!(node.plain.contains("Подготовить отчёт."));
            })
            .unwrap();
            check_folder(h, cx, "Проекты");
            menu(h, cx);
            catalog(h, cx, Catalog::Create);
            enter_name(h, cx, "Черновики");
            catalog(h, cx, Catalog::Submit);
            let id = active(h, cx, "Черновики").await;
            add_folder(h, cx, "Наброски");
            wait_for(h, cx, "folder autosave", |v| v.io.auto.saved()).await;
            menu(h, cx);
            catalog(h, cx, Catalog::Delete(id.clone()));
            capture(h, cx, "library-delete").await;
            catalog(h, cx, Catalog::Cancel);
            assert_eq!(active(h, cx, "Черновики").await, id);
            check_folder(h, cx, "Наброски");
            menu(h, cx);
            catalog(h, cx, Catalog::Delete(id));
            catalog(h, cx, Catalog::Submit);
            active(h, cx, "Личное").await;
            check_folder(h, cx, "Поездки");
        }
        "external" => {
            active(h, cx, "Личное").await;
            check_folder(h, cx, "Поездки");
            h.update(cx, |v, _, cx| v.switch_file(other, None, cx))
                .unwrap();
            wait_for(h, cx, "external project", |v| {
                v.io.store.as_ref().is_some_and(|s| !s.library())
            })
            .await;
            edit_title(h, cx, "Заметка в рабочей папке");
            wait_for(h, cx, "external autosave", |v| v.io.auto.saved()).await;
        }
        "missing" => {
            active(h, cx, "Личное").await;
            check_folder(h, cx, "Поездки");
            h.update(cx, |v, _, _| {
                let profile = v.library.profile.as_ref().unwrap();
                assert_ne!(profile.active(), profile.personal());
                assert!(!profile.active().exists());
            })
            .unwrap();
        }
        "return" => {
            h.update(cx, |v, _, cx| {
                let external = v.io.store.as_ref().unwrap();
                assert_eq!(
                    external.public_title("brief"),
                    Some("Заметка в рабочей папке")
                );
                let home = v.library.profile.as_ref().unwrap().personal().to_owned();
                v.switch_file(home, None, cx);
            })
            .unwrap();
            active(h, cx, "Личное").await;
            check_folder(h, cx, "Поездки");
            switch(h, cx, "Пример карты");
            active(h, cx, "Пример карты").await;
            h.update(cx, |v, _, _| {
                let home = v.io.store.as_ref().unwrap();
                assert_eq!(home.public_title("brief"), Some("Заметка в библиотеке"));
            })
            .unwrap();
            switch(h, cx, "Работа");
            active(h, cx, "Работа").await;
            check_folder(h, cx, "Проекты");
        }
        "protect" => {
            active(h, cx, "Работа").await;
            check_folder(h, cx, "Проекты");
            menu(h, cx);
            catalog(h, cx, Catalog::Create);
            enter_name(h, cx, "Защищённое");
            h.update(cx, |v, _, _| v.library.folder = true).unwrap();
            catalog(h, cx, Catalog::Protect);
            h.update(cx, |v, w, cx| {
                // Substitute only the OS folder picker. The ordinary form,
                // passphrase confirmation and writer still handle creation.
                v.library.directory = Some(vault);
                for input in v.library.passwords.as_ref().unwrap() {
                    input.update(cx, |field, cx| {
                        field.replace_text_in_range(None, TEMP_PASSWORD, w, cx);
                    });
                }
            })
            .unwrap();
            catalog(h, cx, Catalog::Submit);
            active(h, cx, "Защищённое").await;
            h.update(cx, |v, _, _| {
                assert!(v.io.store.as_ref().unwrap().encrypted())
            })
            .unwrap();
            add_folder(h, cx, "Отдельные черновики");
            wait_for(h, cx, "encrypted autosave", |v| v.io.auto.saved()).await;
            press(h, cx, "ctrl-alt-n");
            enter_name(h, cx, "Скрытый набросок");
            h.update(cx, |v, w, cx| {
                v.library.body.as_ref().unwrap().update(cx, |f, cx| {
                    f.replace_text_in_range(None, "До блокировки", w, cx)
                });
            })
            .unwrap();
            cx.update(|cx| session::lock_all(cx));
            wait_for(h, cx, "locked new note", |v| {
                v.access.frozen.is_some() && v.io.store.is_none()
            })
            .await;
            h.update(cx, |v, w, cx| {
                assert!(!v.access.menu && v.library.body.is_none() && v.library.name.is_none());
                assert!(v.library.paused.is_some());
                v.resume_session(w, cx);
            })
            .unwrap();
            draw(h, cx);
            h.update(cx, |v, w, cx| {
                let input = v.io.dialog.as_ref().unwrap().input.as_ref().unwrap();
                input.update(cx, |f, cx| {
                    f.replace_text_in_range(None, TEMP_PASSWORD, w, cx)
                });
            })
            .unwrap();
            press(h, cx, "enter");
            wait_for(h, cx, "restored new note", |v| v.library.body.is_some()).await;
            h.update(cx, |v, _, cx| {
                assert_eq!(
                    v.pending_note(cx).unwrap(),
                    ("Скрытый набросок".to_string(), "До блокировки".to_string())
                );
                assert!(v.library.paused.is_none());
            })
            .unwrap();
            press(h, cx, "ctrl-enter");
            wait_for(h, cx, "saved new note", |v| !v.access.menu).await;
        }
        "unlock" => {
            active(h, cx, "Защищённое").await;
            h.update(cx, |v, _, _| {
                assert_eq!(v.maps[FOLDERS].markers[0].title, "Отдельные черновики");
                assert!(v.maps[FOLDERS..].iter().any(|m| {
                    m.scene
                        .nodes
                        .iter()
                        .any(|n| n.title == "Скрытый набросок" && n.plain.contains("До блокировки"))
                }));
            })
            .unwrap();
            h.update(cx, |v, _, cx| {
                assert!(v.io.store.as_ref().unwrap().encrypted());
                let home = v.library.profile.as_ref().unwrap().personal().to_owned();
                v.switch_file(home, None, cx);
            })
            .unwrap();
            active(h, cx, "Работа").await;
            check_folder(h, cx, "Проекты");
        }
        _ => panic!("unexpected library stage"),
    }
}
fn editor_title(h: WindowRef, cx: &mut AsyncApp, s: &str) {
    h.update(cx, |v, w, cx| {
        let title = v.editors.current.as_ref().unwrap().read(cx).title.clone();
        title.read(cx).focus_handle(cx).focus(w, cx);
        title.update(cx, |f, cx| {
            f.replace_text_in_range(Some(0..usize::MAX), s, w, cx)
        });
    })
    .unwrap();
    press(h, cx, "enter");
}

fn editor_text(h: WindowRef, cx: &mut AsyncApp, s: &str) {
    h.update(cx, |v, w, cx| {
        let e = v.editors.current.as_ref().expect("native editor");
        e.update(cx, |editor, cx| {
            assert!(editor.focus.is_focused(w), "body focus");
            editor.replace_text_in_range(None, s, w, cx)
        });
    })
    .unwrap();
    draw(h, cx);
}
fn editor_doc(h: WindowRef, cx: &mut AsyncApp) -> Vec<serde_json::Value> {
    h.update(cx, |v, _, cx| {
        v.editors
            .current
            .as_ref()
            .expect("note still open")
            .read(cx)
            .doc
            .body
            .clone()
    })
    .unwrap()
}
/// Use measured tab positions. Their widths depend on the title and UI font.
fn tab_point(h: WindowRef, cx: &mut AsyncApp, index: usize) -> (f32, f32) {
    h.update(cx, |v, _, _| {
        let strip = &v.explorer.tab_scroll;
        let bounds = strip.bounds_for_item(index).expect("tab laid out");
        let point = bounds.center() + strip.offset();
        (
            f32::from(point.x - bounds.size.width * 0.15),
            f32::from(point.y),
        )
    })
    .unwrap()
}

fn expect_tabs(h: WindowRef, cx: &mut AsyncApp, names: &[&str], active: Option<&str>) {
    h.update(cx, |v, _, cx| {
        assert_eq!(v.explorer.tab_names, names);
        assert_eq!(v.preview_id(), active);
        assert_eq!(
            v.editors
                .current
                .as_ref()
                .map(|editor| editor.read(cx).id.as_str()),
            active
        );
    })
    .unwrap();
}

enum CopyTrial {
    Cancel,
    Drop,
    Locked,
}
async fn drag_between_notes(h: WindowRef, cx: &mut AsyncApp, trial: CopyTrial) {
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let prose = |cx: &mut AsyncApp| {
        h.update(cx, |v, _, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .prose_point(0, 4)
        })
        .unwrap()
    };
    let button = MouseButton::Left;
    let start = prose(cx);
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: start,
            ..Default::default()
        }),
    );
    send(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: start,
            click_count: 1,
            ..Default::default()
        }),
    );
    let (x, y) = tab_point(h, cx, 0);
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: Some(button),
            ..Default::default()
        }),
    );
    // Protected destinations must refuse immediately, without opening the tab.
    assert_eq!(
        h.update(cx, |v, _, _| v.explorer.transfer.over(0)).unwrap(),
        !matches!(trial, CopyTrial::Locked),
        "unexpected tab preview timer"
    );
    if matches!(trial, CopyTrial::Locked) {
        wait_for(h, cx, "locked tab rejects hover", |v| {
            v.notice.is_some_and(|s| s.contains("вручную"))
        })
        .await;
        h.update(cx, |v, _, _| {
            assert_eq!(v.active_index(), Some(1));
            assert!(v.io.private.is_none() && v.io.dialog.is_none());
        })
        .unwrap();
    }
    if !matches!(trial, CopyTrial::Drop) {
        press(h, cx, "escape");
        h.update(cx, |v, _, cx| {
            assert!(!v.explorer.transfer.active());
            assert_eq!(
                v.explorer.transfer.progress(0, std::time::Instant::now()),
                None
            );
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            assert!(!ed.dragging_text());
            assert!(ed.check_drag_position().3.is_none());
            assert!(!ed.check_drop_marker());
        })
        .unwrap();
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: point(px(x), px(y)),
                click_count: 1,
                ..Default::default()
            }),
        );
        return;
    }
    wait_for(h, cx, "copy on hover", |v| v.active_index() == Some(0)).await;
    draw(h, cx);
    let at = prose(cx);
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            pressed_button: Some(button),
            ..Default::default()
        }),
    );
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: at,
            click_count: 1,
            ..Default::default()
        }),
    );
}

async fn note_tabs(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    const A: &str = "Сборы";
    const B: &str = "Маршрут";
    const FOLDER: &str = "Поездка";
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage == "tabs-dark");
        cx.notify();
    })
    .unwrap();
    press(h, cx, "ctrl-n");
    wait_for(h, cx, "first tab", |v| v.preview_id().is_some()).await;
    let first = h
        .update(cx, |v, _, _| v.preview_id().unwrap().to_owned())
        .unwrap();
    editor_title(h, cx, A);
    editor_text(h, cx, "Забронировать билеты");
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-b");
    let bold = editor_doc(h, cx);
    assert_eq!(bold[0]["runs"][0]["bold"], true);

    // Open a second document during the first one's pending save. Keep an
    // independent selection and a different undo step in each editor.
    press(h, cx, "ctrl-n");
    wait_for(h, cx, "second tab", |v| {
        v.preview_id().is_some_and(|id| id != first)
    })
    .await;
    let second = h
        .update(cx, |v, _, _| v.preview_id().unwrap().to_owned())
        .unwrap();
    editor_title(h, cx, B);
    editor_text(h, cx, "Встреча на вокзале");
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-i");
    let italic = editor_doc(h, cx);
    assert_eq!(italic[0]["runs"][0]["italic"], true);
    expect_tabs(h, cx, &[A, B], Some(&second));
    press(h, cx, "ctrl-tab");
    expect_tabs(h, cx, &[A, B], Some(&first));
    assert_eq!(editor_doc(h, cx), bold);
    h.update(cx, |v, _, cx| {
        let editor = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(editor.doc.selected(), "Забронировать билеты");
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    let plain = editor_doc(h, cx);
    assert_ne!(plain[0]["runs"][0]["bold"], true);
    press(h, cx, "ctrl-shift-tab");
    expect_tabs(h, cx, &[A, B], Some(&second));
    assert_eq!(editor_doc(h, cx), italic);
    press(h, cx, "ctrl-z");
    assert_ne!(editor_doc(h, cx)[0]["runs"][0]["italic"], true);
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), italic);
    press(h, cx, "ctrl-w");
    expect_tabs(h, cx, &[A], Some(&first));
    assert_eq!(editor_doc(h, cx), plain);
    press(h, cx, "ctrl-shift-t");
    expect_tabs(h, cx, &[A, B], Some(&second));
    assert_eq!(editor_doc(h, cx), italic);

    press(h, cx, "ctrl-a");
    drag_between_notes(h, cx, CopyTrial::Cancel).await;
    expect_tabs(h, cx, &[A, B], Some(&second));
    assert_eq!(editor_doc(h, cx), italic);
    drag_between_notes(h, cx, CopyTrial::Drop).await;
    expect_tabs(h, cx, &[A, B], Some(&first));
    let copied = editor_doc(h, cx);
    assert_eq!(copied[0]["runs"][0]["text"], "За");
    assert_eq!(copied[0]["runs"][1]["text"], "Встреча на вокзале");
    assert_eq!(copied[0]["runs"][1]["italic"], true);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), plain);
    press(h, cx, "ctrl-tab");
    assert_eq!(editor_doc(h, cx), italic);
    let right = tab_point(h, cx, 1);
    let left = tab_point(h, cx, 0);
    drag(h, cx, right, left);
    expect_tabs(h, cx, &[B, A], Some(&second));
    let (x, y) = tab_point(h, cx, 1);
    click(h, cx, x, y);
    expect_tabs(h, cx, &[B, A], Some(&first));
    // Visit history follows the note's identity, independent of strip order.
    press(
        h,
        cx,
        if cfg!(target_os = "macos") {
            "cmd-["
        } else {
            "alt-left"
        },
    );
    expect_tabs(h, cx, &[B, A], Some(&second));
    press(
        h,
        cx,
        if cfg!(target_os = "macos") {
            "cmd-]"
        } else {
            "alt-right"
        },
    );
    expect_tabs(h, cx, &[B, A], Some(&first));
    assert_eq!(editor_doc(h, cx), plain);
    press(h, cx, "end");
    editor_text(h, cx, " на поезд");
    press(h, cx, "escape");
    expect_tabs(h, cx, &[B, A], None);
    add_folder(h, cx, FOLDER);
    expect_tabs(h, cx, &[B, A, FOLDER], None);
    // With three tabs the two cycling directions have different targets.
    press(h, cx, "ctrl-tab");
    expect_tabs(h, cx, &[B, A, FOLDER], Some(&second));
    press(h, cx, "ctrl-shift-tab");
    expect_tabs(h, cx, &[B, A, FOLDER], None);
    h.update(cx, |v, _, _| assert_eq!(v.maps[v.idx].title, FOLDER))
        .unwrap();
    let (x, y) = tab_point(h, cx, 0);
    click(h, cx, x, y);
    expect_tabs(h, cx, &[B, A, FOLDER], Some(&second));
    assert_eq!(editor_doc(h, cx), italic);
    press(h, cx, "end");
    press(h, cx, "enter");
    editor_text(h, cx, "В пятницу в 08:40 у главного входа. Поезд в 09:00.");
    press(h, cx, "enter");
    editor_text(h, cx, "[]");
    editor_text(h, cx, " ");
    editor_text(h, cx, "Отправить адрес встречи");
    press(h, cx, "ctrl-enter");
    press(h, cx, "enter");
    editor_text(h, cx, "Скачать карту района");
    let tasks = editor_doc(h, cx);
    assert_eq!(tasks[2]["taskState"], "done");
    assert_eq!(tasks[3]["listStyle"], "task");
    let counts = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| {
            v.editors.current.as_ref().unwrap().read(cx).task_counts()
        })
        .unwrap()
    };
    assert_eq!(counts(cx), [2, 1, 0]);
    press(h, cx, "f8");
    press(h, cx, "ctrl-enter");
    assert_eq!(counts(cx), [2, 2, 0]);
    press(h, cx, "f8");
    press(h, cx, "ctrl-z");
    assert_eq!(counts(cx), [2, 1, 0]);
    assert_eq!(editor_doc(h, cx), tasks);
    // The modifier must prevent the editor from treating Tab as indentation.
    press(h, cx, "ctrl-tab");
    expect_tabs(h, cx, &[B, A, FOLDER], Some(&first));
    press(h, cx, "ctrl-shift-tab");
    expect_tabs(h, cx, &[B, A, FOLDER], Some(&second));
    assert_eq!(editor_doc(h, cx), tasks);
    wait_for(h, cx, "tab autosave", |v| v.io.auto.saved()).await;
    if stage == "tabs-dark" {
        capture(h, cx, "editor-tabs").await;
    }
    // Move focus, not the editor, and close only the background tab.
    press(h, cx, "f6");
    press(h, cx, "right");
    press(h, cx, "delete");
    expect_tabs(h, cx, &[B, FOLDER], Some(&second));
    press(h, cx, "escape");
    assert_eq!(editor_doc(h, cx), tasks);
    press(h, cx, "ctrl-shift-t");
    expect_tabs(h, cx, &[B, A, FOLDER], Some(&first));
    press(h, cx, "f6");
    press(h, cx, "down");
    h.update(cx, |v, w, cx| {
        let input = v.explorer.picker.as_ref().unwrap().input.clone();
        input.update(cx, |f, cx| f.replace_text_in_range(None, "марш", w, cx));
    })
    .unwrap();
    draw(h, cx);
    press(h, cx, "enter");
    expect_tabs(h, cx, &[B, A, FOLDER], Some(&second));
    assert_eq!(editor_doc(h, cx), tasks);
}

async fn long_editor(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let dark = stage == "editor-long-dark";
    h.update(cx, |v, w, cx| {
        v.dark = Some(dark);
        v.act(Action::Browse(Browse::Note(0, 0)), w, cx);
    })
    .unwrap();
    wait_for(h, cx, "open long note", |v| v.preview.is_some()).await;
    let check = |cx: &mut AsyncApp, row: usize, end: bool| {
        // A reveal can adjust the scroll position during the previous paint.
        draw(h, cx);
        h.update(cx, |v, _, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            assert_eq!(ed.doc.caret.row, row);
            assert_eq!(
                ed.doc.caret.byte,
                if end { ed.doc.text(row).len() } else { 0 }
            );
            assert!(ed.visible_check(), "caret and layout budget at row {row}");
        })
        .unwrap();
    };
    check(cx, 0, false);
    // Scroll without moving the caret. Ctrl+Delete must remove only the first
    // word even when the first row no longer has a shaped line.
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            let size = w.viewport_size();
            let position = point(size.width * 0.6, size.height * 0.5);
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(px(0.), -size.height * 3.)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    draw(h, cx);
    h.update(cx, |v, _, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert!(ed.caret_unmeasured());
    })
    .unwrap();
    if !dark {
        capture(h, cx, "editor-long").await;
    }
    press(h, cx, "ctrl-delete");
    check(cx, 0, false);
    h.update(cx, |v, _, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(
            ed.doc.text(0),
            "Участок 0. ".repeat(32).strip_prefix("Участок").unwrap()
        );
        assert_eq!(ed.doc.body.len(), 2000);
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    h.update(cx, |v, _, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(ed.doc.text(0), "Участок 0. ".repeat(32));
        assert_eq!(ed.doc.selected(), "Участок");
        assert!(ed.visible_check());
    })
    .unwrap();
    press(h, cx, "ctrl-end");
    check(cx, 1999, true);
    h.update(cx, |v, _, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(ed.doc.body.len(), 2000);
        assert_eq!(ed.doc.text(1999), if dark { "Финиш!" } else { "Финиш" });
    })
    .unwrap();
    editor_text(h, cx, "!");
    press(h, cx, "enter");
    check(cx, 2000, false);
    press(h, cx, "ctrl-z");
    check(cx, 1999, true);
    press(h, cx, "ctrl-home");
    check(cx, 0, false);
    press(h, cx, "ctrl-shift-end");
    check(cx, 1999, true);
    h.update(cx, |v, _, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(ed.doc.anchor, editor_doc::Pos::default());
    })
    .unwrap();
    press(h, cx, "ctrl-home");

    // The match is below the first screen of an unmeasured, wrapped paragraph.
    press(h, cx, "ctrl-f");
    h.update(cx, |v, w, cx| {
        let [query, _] = v.editors.current.as_ref().unwrap().read(cx).check_find();
        query.update(cx, |field, cx| {
            field.replace_text_in_range(Some(0..usize::MAX), "ориентир", w, cx);
        });
    })
    .unwrap();
    press(h, cx, "enter");
    check(cx, 1000, true);
    press(h, cx, "escape");
    h.update(cx, |v, _, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(ed.doc.selected(), "Ориентир");
    })
    .unwrap();
    editor_text(h, cx, "Замена");
    check(cx, 1000, true);
    press(h, cx, "ctrl-z");
    check(cx, 1000, true);
    wait_for(h, cx, "save long note", |v| v.io.auto.saved()).await;
}

async fn editor_test(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    if stage == "editor-return" {
        for i in 0..2 {
            h.update(cx, |v, _, cx| {
                v.preview = Some(i);
                cx.notify()
            })
            .unwrap();
            draw(h, cx);
            let doc = editor_doc(h, cx);
            assert!(doc[0]["runs"][0]["bold"] == true);
            assert!(doc.iter().any(|b| b["type"] == "drawing"));
            press(h, cx, "escape");
        }
        h.update(cx, |v, _, cx| {
            v.preview = Some(0);
            cx.notify()
        })
        .unwrap();
        draw(h, cx);
        let pass = |action, cx: &mut AsyncApp| {
            h.update(cx, |v, w, cx| {
                v.act(action, w, cx);
                let d = v.io.dialog.as_ref().unwrap();
                for f in d.input.iter().chain(d.again.iter()) {
                    f.update(cx, |f, cx| {
                        f.replace_text_in_range(None, TEMP_PASSWORD, w, cx)
                    });
                }
                v.act(Action::DialogOk, w, cx);
            })
            .unwrap();
        };
        pass(Action::ProtectNote, cx);
        wait_for(h, cx, "protected editor", |v| {
            !v.io.blocked() && v.preview.is_some()
        })
        .await;
        pass(Action::UnlockNote, cx);
        wait_for(h, cx, "unlocked private editor", |v| v.io.private.is_some()).await;
        draw(h, cx);
        const PRIVATE_TITLE: &str = "editor-private-title-fixture";
        editor_title(h, cx, PRIVATE_TITLE);
        h.update(cx, |v, w, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .update(cx, |e, cx| e.insert_widget("credentials", w, cx))
        })
        .unwrap();
        draw(h, cx);
        for value in [
            "editor-credential-fixture",
            "login-fixture",
            "secret-fixture",
        ] {
            h.update(cx, |v, w, cx| {
                let f = v
                    .editors
                    .current
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .widget_input()
                    .unwrap();
                f.update(cx, |f, cx| f.replace_text_in_range(None, value, w, cx));
            })
            .unwrap();
            if value != "secret-fixture" {
                press(h, cx, "tab");
            }
        }
        draw(h, cx);
        assert!(
            editor_doc(h, cx)
                .iter()
                .any(|b| b["entries"][0]["password"] == "secret-fixture")
        );
        credential_drag(h, cx).await;
        let private = editor_doc(h, cx);
        assert!(
            private
                .iter()
                .any(|b| b["entries"][2]["password"] == "secret-fixture")
        );
        wait_for(h, cx, "private autosave", |v| v.io.auto.saved()).await;
        h.update(cx, |v, w, cx| v.act(Action::LockNote, w, cx))
            .unwrap();
        draw(h, cx);
        h.update(cx, |v, _, _| {
            assert!(v.editors.current.is_none());
            assert!(v.io.private.is_none());
            assert!(!v.scene().nodes[0].plain.contains("fixture"));
            // The picker and inactive tabs only use public labels.
            assert!(
                !v.explorer
                    .tab_names
                    .iter()
                    .any(|name| name.contains(PRIVATE_TITLE))
            );
        })
        .unwrap();
        pass(Action::UnlockNote, cx);
        wait_for(h, cx, "reopen protected editor", |v| v.io.private.is_some()).await;
        draw(h, cx);
        h.update(cx, |v, _, cx| {
            assert_eq!(
                v.editors.current.as_ref().unwrap().read(cx).name,
                PRIVATE_TITLE
            )
        })
        .unwrap();
        assert_eq!(editor_doc(h, cx), private);
        press(h, cx, "ctrl-tab");
        let before = editor_doc(h, cx);
        // This document contains a drawing. Ctrl+A selects a read-only
        // text projection, which must never delete the original blocks.
        press(h, cx, "ctrl-a");
        press(h, cx, "delete");
        assert_eq!(editor_doc(h, cx), before);

        // A real range can be dragged. Check the encrypted destination
        // rejects the transfer before starting a tab-switch timer.
        press(h, cx, "ctrl-home");
        press(h, cx, "shift-end");
        h.update(cx, |v, _, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            assert!(!ed.doc.selected().is_empty());
            assert_eq!(ed.doc.selected(), ed.doc.text(0));
        })
        .unwrap();
        drag_between_notes(h, cx, CopyTrial::Locked).await;
        assert_eq!(editor_doc(h, cx), before);
        return;
    }
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage == "editor-dark");
        cx.notify()
    })
    .unwrap();
    press(h, cx, "ctrl-n");
    wait_for(h, cx, "new ordinary note", |v| v.preview.is_some()).await;
    draw(h, cx);
    let offset = h.update(cx, |v, _, _| v.tab_height()).unwrap();
    editor_title(h, cx, "Встреча в студии");
    editor_text(h, cx, "Карта проекта");
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-b");
    assert_eq!(editor_doc(h, cx)[0]["runs"][0]["bold"], true);
    press(h, cx, "ctrl-i");
    assert_eq!(editor_doc(h, cx)[0]["runs"][0]["italic"], true);
    press(h, cx, "ctrl-z");
    assert_ne!(editor_doc(h, cx)[0]["runs"][0]["italic"], true);
    click(h, cx, 555., 79. + offset);
    press(h, cx, "home");
    press(h, cx, "down");
    press(h, cx, "enter");
    assert_eq!(editor_doc(h, cx)[0]["type"], "heading");
    press(h, cx, "right");
    press(h, cx, "enter");
    editor_text(
        h,
        cx,
        "Обсудить порядок съёмки и собрать материалы для презентации.",
    );
    press(h, cx, "home");
    press(h, cx, "ctrl-shift-right");
    press(h, cx, "ctrl-i");
    assert_eq!(editor_doc(h, cx)[1]["runs"][0]["italic"], true);
    press(h, cx, "end");
    press(h, cx, "enter");
    editor_text(h, cx, "-");
    editor_text(h, cx, " ");
    editor_text(h, cx, "Проверить освещение");
    assert_eq!(editor_doc(h, cx)[2]["listStyle"], "bullet");
    press(h, cx, "enter");
    press(h, cx, "enter");
    click(h, cx, 683., 79. + offset);
    editor_text(h, cx, "Забронировать студию");
    press(h, cx, "ctrl-enter");
    assert_eq!(editor_doc(h, cx)[3]["taskState"], "done");
    press(h, cx, "ctrl-z");
    assert_ne!(editor_doc(h, cx)[3]["taskState"], "done");
    press(h, cx, "ctrl-shift-z");
    press(h, cx, "end");
    press(h, cx, "enter");
    press(h, cx, "enter");
    crate::editor_widgets::sketch_check(h, cx);
    editor_gestures(h, cx, stage).await;
    let before = editor_doc(h, cx);
    click(h, cx, 467., 79. + offset);
    if stage == "editor-dark" {
        capture(h, cx, "editor-insert").await;
    }
    click(h, cx, 525., 185. + offset);
    draw(h, cx);
    h.update(cx, |v, w, cx| {
        let input = v
            .editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .widget_input()
            .expect("active A1");
        input.update(cx, |f, cx| f.replace_text_in_range(None, "Сцена", w, cx));
    })
    .unwrap();
    draw(h, cx);
    let doc = editor_doc(h, cx);
    assert!(doc.iter().any(|b| b.to_string().contains("Сцена")));
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert!(
        !editor_doc(h, cx)
            .iter()
            .any(|b| b.to_string().contains("Сцена"))
    );
    press(h, cx, "ctrl-shift-z");
    assert_eq!(editor_doc(h, cx), doc);
    press(h, cx, "ctrl-z");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    press(h, cx, "ctrl-y");
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), doc);
    press(h, cx, "ctrl-f");
    h.update(cx, |v, w, cx| {
        let e = v.editors.current.as_ref().unwrap().clone();
        let fields = e.read(cx).check_find();
        for (f, s) in fields.into_iter().zip(["студию", "площадку"]) {
            f.update(cx, |f, cx| {
                f.replace_text_in_range(Some(0..usize::MAX), s, w, cx)
            });
        }
    })
    .unwrap();
    press(h, cx, "enter");
    if stage == "editor-dark" {
        capture(h, cx, "editor-find-basic").await;
    }
    click_filter(h, cx, "find-replace");
    assert!(editor_doc(h, cx)[3].to_string().contains("площадку"));
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), doc);
    wait_for(h, cx, "native autosave", |v| v.io.auto.saved()).await;
    click(h, cx, 382., 175. + offset);
    if stage == "editor-dark" {
        capture(h, cx, "editor").await;
    }
    click(h, cx, 274., 31. + offset);
    h.update(cx, |v, _, _| {
        assert!(v.editors.current.is_none());
        assert!(
            v.scene()
                .nodes
                .last()
                .unwrap()
                .plain
                .contains("Карта проекта")
        );
    })
    .unwrap();
    h.update(cx, |v, _, cx| {
        v.preview = Some(v.scene().nodes.len() - 1);
        cx.notify()
    })
    .unwrap();
    draw(h, cx);
    press(h, cx, "ctrl-z");
    assert!(
        !editor_doc(h, cx)
            .iter()
            .any(|b| b.to_string().contains("Сцена"))
    );
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), doc);
    wait_for(h, cx, "after reopening and undo", |v| v.io.auto.saved()).await;
}
fn drag(h: WindowRef, cx: &mut AsyncApp, a: (f32, f32), b: (f32, f32)) {
    drag_modified(h, cx, a, b, Modifiers::default());
}
fn drag_modified(
    h: WindowRef,
    cx: &mut AsyncApp,
    a: (f32, f32),
    b: (f32, f32),
    modifiers: Modifiers,
) {
    let start = point(px(a.0), px(a.1));
    let end = point(px(b.0), px(b.1));
    let button = MouseButton::Left;
    for event in [
        PlatformInput::MouseMove(MouseMoveEvent {
            position: start,
            ..Default::default()
        }),
        PlatformInput::MouseDown(MouseDownEvent {
            position: start,
            click_count: 1,
            modifiers,
            button,
            ..Default::default()
        }),
        PlatformInput::MouseMove(MouseMoveEvent {
            position: end,
            pressed_button: Some(button),
            ..Default::default()
        }),
        PlatformInput::MouseUp(MouseUpEvent {
            position: end,
            click_count: 1,
            button,
            ..Default::default()
        }),
    ] {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    }
}
async fn editor_gestures(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let offset = h.update(cx, |v, _, _| v.tab_height()).unwrap();
    let before = editor_doc(h, cx);
    drag(h, cx, (255., 181. + offset), (260., 242. + offset));
    assert_eq!(editor_doc(h, cx)[3], before[1], "move paragraph by grip");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    drag(h, cx, (273., 141. + offset), (332., 184. + offset));
    click(h, cx, 793., 79. + offset);
    click(h, cx, 812., 185. + offset);
    let colored = editor_doc(h, cx);
    assert!(
        colored[0]["runs"][0]["color"].is_string() && colored[1]["runs"][0]["color"].is_string(),
        "colour across paragraphs"
    );
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    press(h, cx, "ctrl-end");
    h.update(cx, |v, w, cx| {
        let e = v.editors.current.as_ref().unwrap();
        e.update(cx, |e, cx| {
            e.paste(
                ClipboardItem::new_string("{\n  \"scene\": \"studio\",\n  \"take\": 3\n}".into()),
                w,
                cx,
            )
        });
    })
    .unwrap();
    draw(h, cx);
    assert!(
        editor_doc(h, cx)
            .iter()
            .any(|b| b["type"] == "code" && b["language"] == "json")
    );
    if stage == "editor-dark" {
        capture(h, cx, "editor-code").await;
    }
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    let paths = [
        std::path::Path::new("output").join(if stage == "editor-dark" {
            "editor-sketch-dark.png"
        } else {
            "editor-sketch-light.png"
        }),
        std::path::PathBuf::from("fixtures/legacy.space"),
    ];
    h.update(cx, |v, _, cx| {
        v.editors
            .current
            .as_ref()
            .unwrap()
            .update(cx, |e, cx| e.import_paths(&paths, 0, cx));
    })
    .unwrap();
    for _ in 0..250 {
        if editor_doc(h, cx)[0]["type"] == "image" {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    let blocks = editor_doc(h, cx);
    assert_eq!(blocks[0]["type"], "image");
    assert_eq!(blocks[1]["type"], "attachment");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    press(h, cx, "ctrl-end");
}

// Use the real native inputs and pointer hit-testing. No clipboard or personal data.
async fn connections(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage == "links-dark");
        cx.notify();
    })
    .unwrap();
    if stage == "links-return" {
        h.update(cx, |v, _, _| {
            assert_eq!(v.scene().nodes.len(), 4);
            assert_eq!(v.scene().links.iter().filter(|l| l.manual).count(), 2);
            assert_eq!(v.scene().links.iter().filter(|l| !l.manual).count(), 1);
        })
        .unwrap();
        click_filter(h, cx, "sidebar-tasks");
        h.update(cx, |v, _, _| {
            assert!(v.tasks.open);
            assert_eq!(v.tasks.len(), 2)
        })
        .unwrap();
        return;
    }
    let mut ids = Vec::new();
    for (name, body) in [
        ("Билеты", "Взять билеты #Поездка #маршрут"),
        ("Вокзал #поездка", "Схема зала #Маршрут"),
        ("Сборы", "Встреча в пятницу #поездка #редкий"),
    ] {
        press(h, cx, "ctrl-n");
        wait_for(h, cx, "new source", |v| {
            v.preview_id()
                .is_some_and(|id| !ids.iter().any(|s| s == id))
        })
        .await;
        ids.push(
            h.update(cx, |v, _, _| v.preview_id().unwrap().to_owned())
                .unwrap(),
        );
        editor_title(h, cx, name);
        editor_text(h, cx, body);
        if name == "Билеты" {
            press(h, cx, "enter");
            editor_text(h, cx, "[]");
            editor_text(h, cx, " ");
            editor_text(h, cx, "Купить билеты");
            press(h, cx, "enter");
            editor_text(h, cx, "Скачать расписание");
        }
    }
    let [a, b, c] = &ids[..] else { unreachable!() };
    h.update(cx, |v, _, _| {
        assert_eq!(v.scene().links.len(), 3);
        assert!(v.scene().links.iter().all(|l| !l.manual));
    })
    .unwrap();
    // Unique tag, then title tag and a multi-hit popup. Escape keeps the caret in the note.
    press(h, cx, "ctrl-enter");
    h.update(cx, |v, _, _| assert!(v.search.open, "empty tag popup"))
        .unwrap();
    press(h, cx, "escape");
    let pt = h
        .update(cx, |v, _, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .prose_point(0, "Встреча в пятницу #".len())
        })
        .unwrap();
    click(h, cx, pt.x.into(), pt.y.into());
    h.update(cx, |v, _, _| assert!(v.search.open, "tag click"))
        .unwrap();
    if stage == "links-dark" {
        capture(h, cx, "note-tags").await
    }
    press(h, cx, "end");
    press(h, cx, "enter");
    let pt = h
        .update(cx, |v, _, cx| {
            assert_eq!(v.preview_id(), Some(b.as_str()));
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .title
                .read(cx)
                .tag_point("поездка")
        })
        .unwrap();
    click(h, cx, pt.x.into(), pt.y.into());
    h.update(cx, |v, _, _| assert!(v.search.open, "title click"))
        .unwrap();
    press(h, cx, "escape");
    let pt = h
        .update(cx, |v, _, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .prose_point(0, "Схема зала #".len())
        })
        .unwrap();
    click(h, cx, pt.x.into(), pt.y.into());
    h.update(cx, |v, _, cx| {
        assert_eq!(v.preview_id(), Some(a.as_str()));
        assert_eq!(
            v.editors.current.as_ref().unwrap().read(cx).doc.caret.byte,
            "Взять билеты #Поездка ".len()
        );
    })
    .unwrap();
    // Reopen C. Use the actual panel and a filtered picker, then undo and redo in the editor.
    let pt = tab_point(h, cx, 2);
    click(h, cx, pt.0, pt.1);
    h.update(cx, |v, _, _| assert_eq!(v.preview_id(), Some(c.as_str())))
        .unwrap();
    click_filter(h, cx, "ed-links");
    h.update(cx, |v, _, _| assert!(v.links_panel, "links button"))
        .unwrap();
    if stage == "links-dark" {
        capture(h, cx, "note-links-empty").await
    }
    click_filter(h, cx, "add-note-link");
    h.update(cx, |v, w, cx| v.check_query("биле", &[a.as_str()], w, cx))
        .unwrap();
    press(h, cx, "enter");
    let check = |cx: &mut AsyncApp, from: &str, to: &str, enabled: bool| {
        h.update(cx, |v, _, _| {
            assert_eq!(
                v.io.store
                    .as_ref()
                    .unwrap()
                    .public_links(from)
                    .any(|s| s == to),
                enabled
            );
            assert_eq!(v.scene().links.len(), 3);
        })
        .unwrap();
    };
    check(cx, c, a, true);
    press(h, cx, "ctrl-z");
    check(cx, c, a, false);
    press(h, cx, "ctrl-shift-z");
    check(cx, c, a, true);
    if stage == "links-dark" {
        capture(h, cx, "note-links").await
    }
    click_filter(h, cx, "remove-link-1");
    check(cx, c, a, false);
    press(h, cx, "ctrl-z");
    check(cx, c, a, true);
    press(h, cx, "escape");
    press(h, cx, "escape");
    h.update(cx, |v, _, _| assert!(v.preview.is_none()))
        .unwrap();

    let node = |cx: &mut AsyncApp, id: &str| {
        h.update(cx, |v, w, _| {
            v.center(w)
                + v.scene()
                    .camera
                    .screen(v.scene().nodes.iter().find(|n| n.id == id).unwrap().pos)
        })
        .unwrap()
    };
    let at = node(cx, a);
    click(h, cx, at.x, at.y);
    press(h, cx, "l");
    let dest = node(cx, b);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(dest.x), px(dest.y)),
                    ..Default::default()
                }),
                cx,
            )
        })
        .unwrap();
    if stage == "links-dark" {
        capture(h, cx, "map-link-preview").await
    }
    click(h, cx, dest.x, dest.y);
    check(cx, a, b, true);
    press(h, cx, "ctrl-z");
    check(cx, a, b, false);
    press(h, cx, "ctrl-shift-z");
    check(cx, a, b, true);
    click(h, cx, dest.x, dest.y);
    press(h, cx, "l");
    click(h, cx, at.x, at.y);
    check(cx, b, a, false);
    press(h, cx, "l");
    press(h, cx, "escape");
    h.update(cx, |v, _, _| assert!(v.connect.is_none()))
        .unwrap();
    click_filter(h, cx, "sidebar-tasks");
    h.update(cx, |v, _, _| {
        assert!(v.tasks.open, "sidebar tasks");
        assert_eq!(v.tasks.len(), 2)
    })
    .unwrap();
    if stage == "links-dark" {
        capture(h, cx, "open-tasks").await
    }
    press(h, cx, "enter");
    h.update(cx, |v, _, cx| {
        assert_eq!(v.preview_id(), Some(a.as_str()));
        assert_eq!(
            v.editors.current.as_ref().unwrap().read(cx).doc.caret.row,
            1
        );
    })
    .unwrap();
    press(h, cx, "ctrl-enter");
    press(h, cx, "escape");
    h.update(cx, |v, _, _| {
        assert!(v.tasks.open);
        assert_eq!(v.tasks.len(), 1)
    })
    .unwrap();
    press(h, cx, "ctrl-n");
    wait_for(h, cx, "checklist", |v| {
        v.preview_id()
            .is_some_and(|id| !ids.iter().any(|s| s == id))
    })
    .await;
    assert_eq!(editor_doc(h, cx)[0]["listStyle"], "task");
    editor_text(h, cx, "Проверить время отправления");
    press(h, cx, "escape");
    h.update(cx, |v, _, _| {
        assert!(v.tasks.open);
        assert_eq!(v.tasks.len(), 2)
    })
    .unwrap();
    press(h, cx, "escape");
    wait_for(h, cx, "autosave relationships", |v| v.io.auto.saved()).await;
}
