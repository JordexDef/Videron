// Exercise the real session listener and GPUI windows without sleeping
// the host computer. Waiting for the epoch also covers an already locked view.
async fn system_event(h: WindowRef, cx: &mut AsyncApp, event: windows_session::Event) {
    let before = cx.update(|cx| session::epoch(cx));
    for _ in 0..300 {
        if cx.update(|cx| session::simulate_event(cx, event)) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    for _ in 0..500 {
        if cx.update(|cx| session::epoch(cx) != before && !session::pending(cx)) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    assert!(
        cx.update(|cx| session::epoch(cx) != before && !session::pending(cx)),
        "{event:?}"
    );
    wait_for(h, cx, "sleep shield", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|s| s.pending.is_none() && s.error.is_none())
    })
    .await;
    h.update(cx, |v, w, cx| {
        assert!(v.io.store.is_none() && v.io.private.is_none() && !v.io.blocked());
        assert!(v.access.recent.is_empty() && v.access.leases.is_empty());
        assert!(v.editors.current.is_none() && v.editors.recent.is_empty());
        assert!(v.explorer.tabs.is_empty() && v.explorer.tab_names.is_empty());
        assert!(v.focus.is_focused(w));
        assert!(v.library.help.is_none() && v.library.return_focus.is_none());
        assert!(v.maps[FOLDERS].scene.nodes.is_empty());
        assert!(v.tab_return.is_none() && !v.tab_focus.is_focused(w));
        assert!(!session::pending(cx));
    })
    .unwrap();
}

fn held_enter(h: WindowRef, cx: &mut AsyncApp) {
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke::parse("enter").unwrap(),
                    is_held: true,
                    prefer_character_input: false,
                }),
                cx,
            )
        })
        .unwrap();
    draw(h, cx);
    h.update(cx, |v, _, _| assert!(v.shielded() && !v.io.blocked()))
        .unwrap();
}

async fn power_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str, dir: &std::path::Path) {
    use windows_session::Event::*;
    let name = if stage.starts_with("power-vault-") {
        "Северный берег"
    } else {
        "Личное"
    };
    active(h, cx, name).await;
    let theme = stage.rsplit('-').next().unwrap();
    h.update(cx, |v, w, _| assert_eq!(v.dark(w), theme == "dark"))
        .unwrap();
    if stage.starts_with("power-vault-") {
        authenticate_undo_note(h, cx).await;
        press(h, cx, "home");
        editor_text(h, cx, "Перед сном. ");
        let changed = editor_doc(h, cx);
        assert!(changed[0].to_string().contains("Перед сном"));
        system_event(h, cx, Suspend).await;
        system_event(h, cx, Resume).await;
        filter_snapshot(h, cx, &format!("power-vault-{theme}"));
        held_enter(h, cx);
        press(h, cx, "enter");
        h.update(cx, |v, w, cx| {
            let input = v.io.dialog.as_ref().unwrap().input.as_ref().unwrap();
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
        })
        .unwrap();
        fill_protection(h, cx, &["workspace-fixture-only"]);
        press(h, cx, "enter");
        active(h, cx, name).await;
        h.update(cx, |v, w, _| {
            assert_eq!(v.preview_id(), Some("log"));
            assert!(v.io.private.is_none() && v.editors.current.is_none() && v.focus.is_focused(w));
            assert!(!v.reader.sources.contains_key("log"));
        })
        .unwrap();
        press(h, cx, "enter");
        fill_protection(h, cx, &["document-fixture-only"]);
        press(h, cx, "enter");
        wait_for(h, cx, "private note after wake", |v| v.io.private.is_some()).await;
        assert!(editor_doc(h, cx) == changed);
        press(h, cx, "ctrl-z");
        assert!(editor_doc(h, cx) != changed);
        press(h, cx, "ctrl-y");
        assert!(editor_doc(h, cx) == changed);
        wait_for(h, cx, "private redo saved", |v| v.io.auto.saved()).await;
        return;
    }

    visit_undo_note(h, cx, "read");
    visit_undo_note(h, cx, "plan");
    press(h, cx, "end");
    editor_text(h, cx, " поездки");
    press(h, cx, "left");
    let selection = reading_selection(h, cx);
    let tabs = h.update(cx, |v, _, _| v.explorer.tabs.clone()).unwrap();
    system_event(h, cx, Lock).await;
    system_event(h, cx, Unlock).await;
    held_enter(h, cx);
    press(h, cx, "ctrl-enter");
    h.update(cx, |v, _, _| assert!(v.shielded() && !v.io.blocked()))
        .unwrap();
    filter_snapshot(h, cx, &format!("power-session-{theme}"));
    press(h, cx, "enter");
    active(h, cx, name).await;
    h.update(cx, |v, _, _| assert_eq!(v.explorer.tabs, tabs))
        .unwrap();
    assert_eq!(reading_selection(h, cx), selection);
    history_text(h, cx, "План поездки");
    editor_text(h, cx, "!");
    history_text(h, cx, "План поездк!и");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "План поездки");
    filter_snapshot(h, cx, &format!("power-return-{theme}"));

    // A missed suspend must not leave the editor accessible on wake.
    h.update(cx, |v, w, cx| {
        let title = v.editors.current.as_ref().unwrap().read(cx).title.clone();
        title.read(cx).focus_handle(cx).focus(w, cx);
        title.update(cx, |field, cx| {
            field.replace_text_in_range(Some(0..usize::MAX), "Маршрут", w, cx)
        });
    })
    .unwrap();
    press(h, cx, "left");
    system_event(h, cx, Resume).await;
    press(h, cx, "enter");
    active(h, cx, name).await;
    h.update(cx, |v, w, cx| {
        let title = v.editors.current.as_ref().unwrap().read(cx).title.clone();
        assert!(title.read(cx).focus_handle(cx).is_focused(w));
        title.update(cx, |field, cx| {
            field.replace_text_in_range(None, "!", w, cx);
            assert_eq!(field.as_str(), "Маршру!т");
        });
    })
    .unwrap();
    press(h, cx, "enter");
    press(h, cx, "f1");
    system_event(h, cx, Suspend).await;
    let path = dir.join("library.json");
    let mut library: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let space = &mut library["spaces"]["personal"];
    space["areas"] = serde_json::json!([{"id":"peer","name":"Планы"}]);
    let plan = space["notes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|n| n["id"] == "plan")
        .unwrap();
    assert_eq!(plan["title"], "Маршру!т");
    plan["areaId"] = "peer".into();
    std::fs::write(&path, library.to_string()).unwrap();
    system_event(h, cx, Resume).await;
    press(h, cx, "enter");
    active(h, cx, name).await;
    h.update(cx, |v, w, cx| {
        assert_eq!(v.maps[v.idx].id, "peer");
        assert_eq!(v.preview_id(), Some("plan"));
        assert!(
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .focus
                .is_focused(w)
        );
    })
    .unwrap();

    // Repeat from the folder list with the tree hidden. A removed tab
    // must not select the unrelated item now occupying the same index.
    h.update(cx, |v, w, cx| {
        v.act(Action::Browse(Browse::List(true)), w, cx);
        v.act(Action::Browse(Browse::ToggleTree), w, cx);
    })
    .unwrap();
    draw(h, cx);
    system_event(h, cx, Lock).await;
    library["spaces"]["personal"]["notes"]
        .as_array_mut()
        .unwrap()
        .retain(|n| n["id"] != "read");
    std::fs::write(&path, library.to_string()).unwrap();
    system_event(h, cx, Unlock).await;
    press(h, cx, "enter");
    active(h, cx, name).await;
    h.update(cx, |v, w, _| {
        assert!(v.listing() && !v.explorer.tree && v.preview.is_none() && v.focus.is_focused(w));
        assert_eq!(v.maps[v.idx].id, "peer");
        assert!(!v.explorer.tabs.contains(&Tab::Note("read".into())));
    })
    .unwrap();
    h.update(cx, |v, w, cx| {
        v.act(Action::Browse(Browse::Note(v.idx - FOLDERS, 0)), w, cx);
        assert_eq!(v.preview_id(), Some("plan"));
    })
    .unwrap();
    draw(h, cx);

    // Do not revive the same note ID from a different active project.
    system_event(h, cx, Lock).await;
    library["active"] = "other".into();
    std::fs::write(path, library.to_string()).unwrap();
    system_event(h, cx, Unlock).await;
    press(h, cx, "enter");
    active(h, cx, "Студия").await;
    h.update(cx, |v, w, _| {
        assert!(v.preview.is_none() && v.explorer.tabs.is_empty());
        assert!(v.focus.is_focused(w));
    })
    .unwrap();
}
