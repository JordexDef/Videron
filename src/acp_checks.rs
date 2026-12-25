// The only executable used here is the local Python test adapter. It calls
// the stdio MCP server supplied during ACP negotiation in a temporary profile.
async fn acp_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str, dir: &std::path::Path) {
    use crate::acp_ui::Profile;
    use videron_map::acp::Status;
    let dark = stage.ends_with("-dark");
    let theme = if dark { "dark" } else { "light" };
    let working = dir.join("Рабочая папка");
    std::fs::create_dir_all(&working).unwrap();
    let python = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .find_map(|dir| {
            let exe = dir.join(if cfg!(windows) {
                "python.exe"
            } else {
                "python3"
            });
            (exe.is_absolute() && exe.is_file() && !dir.ends_with("Microsoft/WindowsApps"))
                .then(|| exe.to_string_lossy().to_string())
        })
        .expect("Python 3 for the local fixture");
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/acp_agent.py");
    let root = h
        .update(cx, |v, _, cx| {
            v.dark = Some(dark);
            assert!(v.io.store.as_ref().unwrap().encrypted());
            let mut id = None;
            for n in &mut v.scene_mut().nodes {
                n.selected = n.title == "План поездки";
                if n.selected {
                    id = Some(n.id.clone());
                }
            }
            cx.notify();
            id.unwrap()
        })
        .unwrap();
    click_filter(h, cx, "map-mcp");
    wait_for(h, cx, "agent registry", |v| {
        v.library.agents.as_ref().is_some_and(|p| !p.busy)
    })
    .await;
    click_filter(h, cx, "acp-open");
    for id in ["acp-opencode", "acp-qwen", "acp-claude", "acp-codex"] {
        click_filter(h, cx, id);
    }
    h.update(cx, |v, w, cx| {
        let form = v.library.agents.as_mut().unwrap().launch.as_mut().unwrap();
        assert!(form.profile == Profile::Codex && !form.tasks);
        form.prompt.update(cx, |field, cx| {
            field.replace_text_in_range(None, "Составь план поездки и уточни даты.", w, cx)
        });
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("acp-start-{theme}"));
    click_filter(h, cx, "acp-custom");
    // Make a typo in the path. Editing must recover the prompt and must not
    // relaunch or retain the temporary grant.
    h.update(cx, |v, w, cx| {
        let form = v.library.agents.as_mut().unwrap().launch.as_mut().unwrap();
        form.command.update(cx, |field, cx| {
            field.replace_text_in_range(
                None,
                &dir.join("missing-agent.exe").to_string_lossy(),
                w,
                cx,
            );
        });
    })
    .unwrap();
    click_filter(h, cx, "acp-start");
    wait_for(h, cx, "failed launch", |v| {
        v.library.shared_note.as_ref().is_some_and(|a| {
            a.grant.is_none() && a.acp.as_ref().is_some_and(|s| s.status() == Status::Failed)
        })
    })
    .await;
    click_filter(h, cx, "acp-edit");
    h.read_with(cx, |v, cx| {
        assert!(v.library.shared_note.is_none());
        let form = v.library.agents.as_ref().unwrap().launch.as_ref().unwrap();
        assert_eq!(
            form.prompt.read(cx).value(),
            "Составь план поездки и уточни даты."
        );
        assert!(form.command.read(cx).value().ends_with("missing-agent.exe"));
    })
    .unwrap();
    for (i, (tasks, decision)) in [
        (false, "yes"),
        (true, "no"),
        (false, "close"),
        (false, "stop"),
        (true, "working"),
        (true, "lock"),
    ]
    .into_iter()
    .enumerate()
    {
        if i != 0 {
            click_filter(h, cx, "acp-new");
        }
        h.update(cx, |v, w, cx| {
            let form = v.library.agents.as_mut().unwrap().launch.as_mut().unwrap();
            assert!(form.profile == Profile::Custom && !form.tasks);
            form.cwd = Some(working.clone());
            let mode = if decision == "working" {
                "working"
            } else {
                "integrated"
            };
            let args = format!("-I\n-B\n{script}\n--mode\n{mode}");
            for (field, text) in [
                (&form.command, python.as_str()),
                (&form.args, args.as_str()),
                (&form.prompt, "Проверь маршрут поездки."),
            ] {
                field.update(cx, |field, cx| {
                    field.replace_text_in_range(Some(0..usize::MAX), text, w, cx)
                });
            }
            cx.notify();
        })
        .unwrap();
        if i == 0 {
            click_filter(h, cx, "acp-clear-folder");
        }
        if tasks {
            click_filter(h, cx, "acp-tasks");
        }
        click_filter(h, cx, "acp-start");
        let running = decision == "working";
        wait_for(h, cx, "agent task or permission", |v| {
            let Some(a) = v.library.shared_note.as_ref() else {
                return false;
            };
            let s = a.acp.as_ref().unwrap();
            assert_ne!(
                s.status(),
                Status::Failed,
                "adapter failed: {:?}",
                s.error_message()
            );
            s.status()
                == if running {
                    Status::Working
                } else {
                    Status::Permission
                }
        })
        .await;
        h.read_with(cx, |v, cx| {
            let access = v.library.shared_note.as_ref().unwrap();
            assert_eq!(access.root, root);
            assert!(access.grant.is_some());
            // A read-only session must not animate stale working records.
            if !tasks {
                assert!(v.live_agent_root(cx).is_none());
            }
            let state = access.acp.as_ref().unwrap().state.as_ref().unwrap();
            if running {
                assert!(state.permission.is_none());
            } else {
                let pending = state.permission.as_ref().unwrap();
                assert_eq!(pending.options.len(), 2);
                assert!(pending.options.iter().all(|o| o.kind.ends_with("_once")));
            }
            assert!(
                state
                    .text
                    .contains(if tasks { "MCP tasks" } else { "MCP read" })
            );
            assert_eq!(
                v.io.store.as_ref().unwrap().mcp_tasks(&root).unwrap().len(),
                if i > 0 { 2 } else { 0 }
            );
        })
        .unwrap();
        if tasks && i == 1 {
            filter_snapshot(h, cx, &format!("acp-permission-{theme}"));
        }
        match decision {
            "yes" => click_filter(h, cx, "acp-option-0"),
            "no" => click_filter(h, cx, "acp-option-1"),
            "close" => press(h, cx, "escape"),
            "stop" => click_filter(h, cx, "acp-stop"),
            "working" => {
                // Esc hides only the panel while an adapter is working.
                press(h, cx, "escape");
                h.update(cx, |v, _, cx| {
                    assert!(!v.access.menu);
                    assert_eq!(v.live_agent_root(cx), Some(root.as_str()));
                    let scene = v.scene_mut();
                    scene.camera.center = scene.nodes.iter().find(|n| n.id == root).unwrap().pos;
                    scene.camera.zoom = 1.65;
                    for n in &mut scene.nodes {
                        n.selected = false;
                    }
                    cx.notify();
                })
                .unwrap();
                filter_snapshot(h, cx, &format!("agent-map-{theme}"));
                h.update(cx, |v, w, cx| {
                    assert_eq!(v.agent_task_ratio(&root), Some(0.75));
                    assert_eq!(v.visible_agent_pulses(w, cx), 1);
                    v.scene_mut().camera.zoom = 0.20;
                    cx.notify();
                })
                .unwrap();
                draw(h, cx);
                h.update(cx, |v, w, cx| {
                    assert_eq!(v.visible_agent_pulses(w, cx), 0);
                    v.scene_mut().camera.zoom = 1.65;
                    cx.notify();
                })
                .unwrap();
                click_filter(h, cx, "agent-access");
                wait_for(h, cx, "reopen running agent", |v| {
                    v.library.agents.as_ref().is_some_and(|p| !p.busy)
                })
                .await;
                click_filter(h, cx, "acp-stop");
            }
            _ => {
                h.read_with(cx, |v, _| assert_eq!(v.agent_task_ratio(&root), Some(0.25)))
                    .unwrap();
                #[cfg(windows)]
                assert!(cx.update(|cx| session::simulate_lock(cx)));
                #[cfg(not(windows))]
                cx.update(|cx| session::lock_all(cx));
                wait_for(h, cx, "lock revokes ACP", |v| {
                    v.shielded()
                        && v.library.shared_note.is_none()
                        && v.library.agents.is_none()
                        && v.io.store.is_none()
                })
                .await;
                assert!(!dir.join("mcp/active.json").exists());
                h.update(cx, |v, w, cx| {
                    assert!(v.live_agent_root(cx).is_none());
                    assert_eq!(v.visible_agent_pulses(w, cx), 0);
                    assert_eq!(v.agent_task_ratio(&root), None);
                })
                .unwrap();
                return;
            }
        }
        wait_for(h, cx, "agent finished", |v| {
            v.library
                .shared_note
                .as_ref()
                .is_some_and(|a| a.grant.is_none() && a.acp.as_ref().unwrap().finished())
        })
        .await;
        assert!(!dir.join("mcp/active.json").exists());
        h.read_with(cx, |v, _| {
            let s = v
                .library
                .shared_note
                .as_ref()
                .unwrap()
                .acp
                .as_ref()
                .unwrap();
            assert!(s.resume_id().is_none(), "custom commands cannot resume");
            if decision == "stop" || running {
                assert_eq!(s.status(), Status::Stopped);
                return;
            }
            assert_eq!(s.status(), Status::Completed);
            assert!(s.state.as_ref().unwrap().text.contains(match decision {
                "yes" => "Разрешено",
                "no" => "Отклонено",
                _ => "Отменено",
            }));
        })
        .unwrap();
        if running {
            press(h, cx, "escape");
            h.update(cx, |v, w, cx| {
                assert!(v.live_agent_root(cx).is_none());
                assert_eq!(v.visible_agent_pulses(w, cx), 0);
                // Stopping the process alone must not rewrite persisted task states.
                assert_eq!(v.agent_task_ratio(&root), Some(0.75));
            })
            .unwrap();
            idea_panel_checks(h, cx, &root, theme).await;
        }
        if decision == "close" || running {
            click_filter(h, cx, "agent-access");
            wait_for(h, cx, "agent status", |v| {
                v.library.agents.as_ref().is_some_and(|p| !p.busy)
            })
            .await;
        } else if decision == "yes" || decision == "stop" {
            filter_snapshot(h, cx, &format!("acp-{decision}-{theme}"));
        }
    }
}

// Edit by clicking the rendered panel while no process has a grant. The
// next agent run and the reopened encrypted file must observe these edits.
async fn idea_panel_checks(h: WindowRef, cx: &mut AsyncApp, root: &str, theme: &str) {
    let child = h
        .read_with(cx, |v, _| {
            let rows = v.io.store.as_ref().unwrap().mcp_tasks(root).unwrap();
            let route = rows.iter().find(|r| r["key"] == "route").unwrap();
            assert_eq!(route["status"], "working");
            assert_eq!(route["result"], "На пересадку остаётся 45 минут.");
            route["id"].as_str().unwrap().to_owned()
        })
        .unwrap();
    let verify = |cx: &mut AsyncApp, expected: &str| {
        h.read_with(cx, |v, cx| {
            assert!(v.live_agent_root(cx).is_none());
            let rows = v.io.store.as_ref().unwrap().mcp_tasks(root).unwrap();
            let route = rows.iter().find(|r| r["key"] == "route").unwrap();
            assert_eq!(route["status"], expected);
            assert_eq!(route["result"], "На пересадку остаётся 45 минут.");
            assert_eq!(
                rows.iter().find(|r| r["key"] == "hotel").unwrap()["status"],
                "done"
            );
        })
        .unwrap();
    };
    visit_undo_note(h, cx, root);
    click_filter(h, cx, "idea-toggle");
    click_filter(h, cx, "idea-toggle");
    click_filter(h, cx, "idea-closed");
    filter_snapshot(h, cx, &format!("agent-plan-{theme}"));
    click_filter(h, cx, "idea-open-0");
    h.read_with(cx, |v, _| assert_eq!(v.preview_id(), Some(child.as_str())))
        .unwrap();
    click_filter(h, cx, "idea-result");
    click_filter(h, cx, "idea-result");
    filter_snapshot(h, cx, &format!("agent-result-{theme}"));
    click_filter(h, cx, "idea-status");
    click_filter(h, cx, "idea-option-2");
    verify(cx, "blocked");
    click_filter(h, cx, "idea-status");
    click_filter(h, cx, "idea-option-4");
    verify(cx, "cancelled");
    click_filter(h, cx, "idea-parent");
    h.read_with(cx, |v, _| assert_eq!(v.preview_id(), Some(root)))
        .unwrap();
    // Both rows are now closed. A cancelled row sorts after the done row.
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    h.update(cx, |_, _, cx| cx.notify()).unwrap();
    draw(h, cx);
    if !FILTER_TARGETS.with(|buttons| buttons.borrow().contains_key("idea-check-1")) {
        click_filter(h, cx, "idea-closed");
    }
    click_filter(h, cx, "idea-check-1");
    verify(cx, "pending");
    click_filter(h, cx, "idea-check-0");
    verify(cx, "done");
    wait_for(h, cx, "save edited agent tasks", |v| {
        v.io.auto.saved() && !v.io.auto.dirty() && !v.io.blocked()
    })
    .await;
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(h, cx);
    h.update(cx, |v, w, cx| {
        assert!(v.preview_id().is_none());
        assert_eq!(v.agent_task_ratio(root), Some(1.));
        assert_eq!(v.visible_agent_pulses(w, cx), 0);
    })
    .unwrap();
}
