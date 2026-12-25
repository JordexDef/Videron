// The same tab and edited document must survive a change of map and node index.
fn check_open_location(
    h: WindowRef,
    cx: &mut AsyncApp,
    folder: &str,
    slot: Option<usize>,
    expected_text: &str,
) {
    history_text(h, cx, expected_text);
    h.read_with(cx, |v, cx| {
        assert_eq!(v.preview_id(), Some("draft"));
        assert_eq!(v.editors.current.as_ref().unwrap().read(cx).id, "draft");
        assert_eq!(v.maps[v.idx].id, folder);
        let id = SharedString::from("draft");
        assert_eq!(
            v.explorer.locations.get(&id),
            Some(&(v.idx - FOLDERS, v.preview.unwrap())),
            "tab still points to an old index"
        );
        assert_eq!(
            v.explorer
                .tabs
                .iter()
                .filter(|tab| matches!(tab, Tab::Note(n) if n == &id))
                .count(),
            1
        );
        let maps = &v.maps[FOLDERS..];
        assert_eq!(
            maps.iter()
                .flat_map(|m| &m.scene.nodes)
                .filter(|n| n.id == "draft")
                .count(),
            1,
            "a move must neither duplicate nor lose the note"
        );
        let grid = &maps.iter().find(|m| m.id == "portfolio").unwrap().grids[0];
        assert_eq!(grid.slots[0].as_deref(), Some("keep"));
        assert_eq!(
            grid.slots.iter().flatten().count(),
            1 + usize::from(slot.is_some())
        );
        if let Some(i) = slot {
            assert_eq!(grid.slots[i].as_deref(), Some("draft"));
            assert_eq!(v.scene().nodes[v.preview.unwrap()].pos, grid.position(i));
        }
        let store = v.io.store.as_ref().unwrap();
        assert!(store.public_links("draft").eq(["keep"]));
        assert!(store.public_links("keep").eq(["draft"]));
    })
    .unwrap();
}

async fn location_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    const DRAFT: &str = "Проверить поля перед печатью";
    const FINAL: &str = "Проверить поля перед печатью.";
    let theme = if stage.ends_with("dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    let (parent, child) = h
        .update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            cx.notify();
            let page = |id| v.maps[FOLDERS..].iter().position(|m| m.id == id).unwrap();
            (page("studio"), page("portfolio"))
        })
        .unwrap();
    if stage.starts_with("editor-location-reopen-") {
        h.update(cx, |v, w, cx| {
            let i = v.maps[child + FOLDERS]
                .scene
                .nodes
                .iter()
                .position(|n| n.id == "draft")
                .unwrap();
            v.act(Action::Browse(Browse::Note(child, i)), w, cx);
        })
        .unwrap();
        draw(h, cx);
        check_open_location(h, cx, "portfolio", Some(4), FINAL);
        return;
    }

    // Open the panel immediately after typing. Do not wait for autosave.
    write_history_text(h, cx, "draft", DRAFT);
    click_filter(h, cx, "ed-links");
    let pinned = |cx: &mut AsyncApp| h.read_with(cx, |v, _| v.scene().nodes[v.preview.unwrap()].pinned).unwrap();
    let original_pin = pinned(cx);
    click_filter(h, cx, "editor-pin");
    assert_ne!(pinned(cx),original_pin);
    check_open_location(h, cx, "", None, DRAFT);
    press(h, cx, "ctrl-z");
    assert_eq!(pinned(cx), original_pin);
    press(h, cx, "ctrl-y");
    assert_ne!(pinned(cx), original_pin);
    click_filter(h, cx, "editor-pin");
    assert_eq!(pinned(cx), original_pin);
    check_open_location(h, cx, "", None, DRAFT);
    click_filter(h, cx, "editor-move-note");
    let folder = format!("folder-target-{parent}");
    let grid = format!("grid-target-{child}-0");
    click_filter(h, cx, &folder);
    press(h, cx, "escape");
    assert!(h.read_with(cx, |v, _| v.links_panel).unwrap());
    check_open_location(h, cx, "", None, DRAFT);

    click_filter(h, cx, "editor-move-note");
    filter_snapshot(h, cx, &format!("editor-location-folders-{theme}"));
    press(h, cx, "end");
    press(h, cx, "enter");
    press(h, cx, "home");
    press(h, cx, "down");
    press(h, cx, "enter");
    check_open_location(h, cx, "portfolio", Some(4), DRAFT);
    press(h, cx, "ctrl-z");
    check_open_location(h, cx, "", None, DRAFT);

    click_filter(h, cx, "editor-move-note");
    click_filter(h, cx, &grid);
    click_filter(h, cx, "location-back");
    click_filter(h, cx, &grid);
    click_filter(h, cx, "cell-target-0");
    check_open_location(h, cx, "", None, DRAFT);
    click_filter(h, cx, "cell-target-4");
    filter_snapshot(h, cx, &format!("editor-location-choose-{theme}"));
    click_filter(h, cx, "location-apply");
    check_open_location(h, cx, "portfolio", Some(4), DRAFT);
    assert!(h.read_with(cx, |v, _| v.links_panel).unwrap());
    filter_snapshot(h, cx, &format!("editor-location-moved-{theme}"));

    press(h, cx, "ctrl-z");
    check_open_location(h, cx, "", None, DRAFT);
    press(h, cx, "ctrl-y");
    check_open_location(h, cx, "portfolio", Some(4), DRAFT);
    press(h, cx, "escape");
    h.update(cx, |v, w, cx| {
        assert!(!v.links_panel);
        let editor = v.editors.current.as_ref().unwrap().read(cx);
        assert!(editor.focus.is_focused(w));
        assert_eq!(editor.doc.selected(), "");
        assert_eq!(editor.doc.caret.byte, DRAFT.len());
    })
    .unwrap();

    click_filter(h, cx, "undo");
    check_open_location(h, cx, "", None, DRAFT);
    click_filter(h, cx, "redo");
    check_open_location(h, cx, "portfolio", Some(4), DRAFT);

    // Undo must respect chronological order when edits surround the move.
    editor_text(h, cx, ".");
    check_open_location(h, cx, "portfolio", Some(4), FINAL);
    press(h, cx, "ctrl-z");
    check_open_location(h, cx, "portfolio", Some(4), DRAFT);
    press(h, cx, "ctrl-z");
    check_open_location(h, cx, "", None, DRAFT);
    press(h, cx, "ctrl-y");
    check_open_location(h, cx, "portfolio", Some(4), DRAFT);
    press(h, cx, "ctrl-y");
    check_open_location(h, cx, "portfolio", Some(4), FINAL);

    // Move out of the grid into its parent folder, persist, then undo outside
    // the panel. The next process must see the restored seat and both links.
    click_filter(h, cx, "ed-links");
    click_filter(h, cx, "editor-move-note");
    click_filter(h, cx, &folder);
    click_filter(h, cx, "location-apply");
    check_open_location(h, cx, "studio", None, FINAL);
    wait_for(h, cx, "save moved note outside grid", |v| v.io.auto.saved()).await;
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    check_open_location(h, cx, "portfolio", Some(4), FINAL);
    wait_for(h, cx, "save restored note location", |v| v.io.auto.saved()).await;
}

// Exercise a live editor on either side of the placement boundary. We
// deliberately keep the original entity ID, not another handle to the note.
fn location_roundtrip(h: WindowRef, cx: &mut AsyncApp, id: &str, slot: usize) {
    let editor = h
        .read_with(cx, |v, _| v.editors.current.as_ref().unwrap().entity_id())
        .unwrap();
    let check = |cx: &mut AsyncApp, moved: bool| {
        h.read_with(cx, |v, _| {
            assert_eq!(v.preview_id(), Some(id));
            assert_eq!(v.editors.current.as_ref().unwrap().entity_id(), editor);
            assert_eq!(v.maps[v.idx].id, if moved { "shelf" } else { "" }, "{id}");
            assert_eq!(
                v.maps[FOLDERS + 1].grids[0].slots[slot].as_deref(),
                moved.then_some(id)
            );
            if id == "log" {
                assert_eq!(v.io.private.as_ref().unwrap().id(), id);
            }
        })
        .unwrap();
    };
    click_filter(h, cx, "ed-links");
    click_filter(h, cx, "editor-move-note");
    click_filter(h, cx, "grid-target-1-0");
    if slot == 9 {
        click_filter(h, cx, "cell-columns-next");
    }
    click_filter(h, cx, &format!("cell-target-{slot}"));
    press(h, cx, "enter");
    check(cx, true);
    press(h, cx, "ctrl-z");
    check(cx, false);
    press(h, cx, "ctrl-y");
    check(cx, true);
    press(h, cx, "escape");
    h.read_with(cx, |v, _| {
        assert!(!v.links_panel, "details still cover the {id} editor");
        assert_eq!(v.preview_id(), Some(id));
        assert!(!v.library.profile.as_ref().unwrap().note_details_open());
    }).unwrap();
}

async fn private_location_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    assert!(cx.update(|cx| session::device(cx).is_none()));
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        cx.notify();
    })
    .unwrap();
    authenticate_undo_note(h, cx).await;
    let check = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            assert_eq!(v.maps[v.idx].id, "shelf");
            assert_eq!(v.maps[v.idx].grids[0].slots[1].as_deref(), Some("log"));
        })
        .unwrap();
        assert!(editor_doc(h, cx)[0].to_string().contains("Секрет переноса"));
    };
    if stage.starts_with("editor-location-private-reopen-") {
        check(cx);
        return;
    }
    press(h, cx, "home");
    editor_text(h, cx, "Секрет переноса. ");
    let expected = editor_doc(h, cx);
    location_roundtrip(h, cx, "log", 1);
    check(cx);
    // This is a local signal to the disposable test app, never an OS lock.
    // Do not wait for autosave before the lock.
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "lock after moving a private note", |v| {
        v.access.frozen.is_some() && v.io.store.is_none()
    })
    .await;
    h.update(cx, |v, w, cx| {
        assert!(v.io.private.is_none() && v.editors.current.is_none());
        assert!(v.access.leases.is_empty() && v.location.is_none());
        v.resume_session(w, cx);
    })
    .unwrap();
    active(h, cx, "Личное").await;
    authenticate_undo_note(h, cx).await;
    check(cx);
    assert!(editor_doc(h, cx) == expected);
}

async fn other_location_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();

    visit_undo_note(h, cx, "board");
    let center = h
        .read_with(cx, |v, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_surface()
                .center()
        })
        .unwrap();
    let (x, y) = (f32::from(center.x), f32::from(center.y));
    press(h, cx, "r");
    drag(h, cx, (x - 90., y - 45.), (x + 90., y + 45.));
    let rect = editor_doc(h, cx)[0]["board"]["elements"].clone();
    assert_eq!(rect[0]["type"], "rect");
    location_roundtrip(h, cx, "board", 0);
    assert_eq!(editor_doc(h, cx)[0]["board"]["elements"], rect);
    click_filter(h, cx, "ed-links");
    click_filter(h, cx, "editor-links-close");
    assert!(!h.read_with(cx, |v, _| v.library.profile.as_ref().unwrap().note_details_open()).unwrap());

    visit_undo_note(h, cx, "quick");
    assert!(!h.read_with(cx, |v, _| v.links_panel).unwrap());
    click_filter(h, cx, "entry-first");
    capture_text(h, cx, "", "Первая запись");
    press(h, cx, "ctrl-enter");
    let entry = editor_doc(h, cx);
    location_roundtrip(h, cx, "quick", 1);
    assert_eq!(editor_doc(h, cx), entry);

    visit_undo_note(h, cx, "data");
    press(h, cx, "ctrl-a");
    data_type(h, cx, None, "Новый адрес");
    assert_eq!(data_text(h, cx), "Новый адрес");
    location_roundtrip(h, cx, "data", 9);
    assert_eq!(data_text(h, cx), "Новый адрес");
    wait_for(h, cx, "save moved canvas, quick and data notes", |v| {
        v.io.auto.saved()
    })
    .await;
}
