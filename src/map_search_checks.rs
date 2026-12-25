// Repaint before checking absence. FILTER_TARGETS otherwise still contains
// controls from the previous query, including the previous creation offer.
fn search_offer(h: WindowRef, cx: &mut AsyncApp, expected: bool) {
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    h.update(cx, |_, _, cx| cx.notify()).unwrap();
    draw(h, cx);
    FILTER_TARGETS.with(|buttons| {
        assert_eq!(
            buttons.borrow().contains_key("search-create-note"),
            expected,
            "unexpected creation offer"
        );
    });
}

async fn search_creation_guards(h: WindowRef, cx: &mut AsyncApp) {
    press(h, cx, "ctrl-k");
    global_query(h, cx, "маяк", &["beacon", "route", "journal"]).await;
    search_offer(h, cx, false);
    global_query(h, cx, "#НочнаяСтоянка", &[]).await;
    search_offer(h, cx, false);
    global_query(h, cx, "Ночная стоянка", &[]).await;
    search_offer(h, cx, true);
    // The map shortcut must not turn a miss into a new note.
    press(h, cx, "ctrl-enter");
    assert!(global_hits(h, cx).await.is_empty());
    click_filter(h, cx, "toggle");
    for (on, off) in [
        ("field-body", "field-all"),
        ("pinned", "pinned"),
        ("regex", "regex"),
    ] {
        filtered(h, cx, on, &[]).await;
        search_offer(h, cx, false);
        filtered(h, cx, off, &[]).await;
        search_offer(h, cx, true);
    }
    // A canvas filter narrows creation to a canvas only. An existing text
    // note with exactly this title must still prevent a duplicate.
    filtered(h, cx, "type-canvas", &[]).await;
    search_offer(h, cx, true);
    FILTER_TARGETS.with(|buttons| assert!(!buttons.borrow().contains_key("search-create-data")));
    global_query(h, cx, "Маяк на мысе", &[]).await;
    search_offer(h, cx, false);
    global_query(h, cx, "Ночная стоянка", &[]).await;
    filtered(h, cx, "type-all", &[]).await;
    // A case-sensitive miss still has a case-insensitive title collision.
    filtered(h, cx, "case", &[]).await;
    global_query(h, cx, "маяк на мысе", &[]).await;
    search_offer(h, cx, false);
    press(h, cx, "enter");
    assert!(global_hits(h, cx).await.is_empty());
    press(h, cx, "escape");
}

// Check the projected hits on the live scene. A node outside the viewport
// or a folder still showing tiles would make a correct result set unusable.
async fn highlighted_map(h: WindowRef, cx: &mut AsyncApp, page: usize, total: usize) {
    wait_for(h, cx, "show search results on map", |v| {
        v.map_search.is_some() && !v.search.open
    })
    .await;
    h.read_with(cx, |v, _| {
        assert_eq!(v.idx, page);
        assert_eq!(v.map_search_count(), total);
        assert!(!v.show_tiles() && !v.listing() && v.preview.is_none());
    })
    .unwrap();
}

fn visible_map_hits(h: WindowRef, cx: &mut AsyncApp, expected: &[(&str, bool)]) {
    h.update(cx, |v, w, _| {
        let half = v.extent(w) * 0.5;
        let scene = v.scene();
        for &(id, matched) in expected {
            let i = scene.nodes.iter().position(|n| n.id == id).unwrap();
            assert_eq!(v.map_search_match(v.idx, i), matched, "match on {id}");
            let pos = scene.camera.screen(scene.nodes[i].pos);
            assert!(
                pos.x.abs() < half.x && pos.y.abs() < half.y,
                "{id} outside map: {pos:?}"
            );
        }
    })
    .unwrap();
}

async fn map_search_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = stage.strip_prefix("map-search-").unwrap();
    active(h, cx, "Личное").await;
    let [atlas, shores] = h
        .update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            cx.notify();
            ["atlas", "shores"]
                .map(|id| FOLDERS + v.maps[FOLDERS..].iter().position(|m| m.id == id).unwrap())
        })
        .unwrap();

    search_creation_guards(h, cx).await;
    folder_camera_checks(h, cx, theme, atlas, shores).await;
    // Submit before the debounce timer fires, starting from the list.
    check_map_camera(h, cx, 0, false, false, true);
    camera_action(h, cx, Action::Browse(Browse::List(true)));
    press(h, cx, "ctrl-k");
    set_global_query(h, cx, "маяк");
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 3).await;
    visible_map_hits(
        h,
        cx,
        &[("beacon", true), ("weather", false), ("route", true)],
    );
    h.read_with(cx, |v, _| {
        assert!(v.map_search_folder(atlas) && v.map_search_folder(shores));
    })
    .unwrap();
    filter_snapshot(h, cx, stage);

    // Observe the painted rows, including the marker on a folded ancestor.
    let tree_hits = |cx: &mut AsyncApp| {
        FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
        h.update(cx, |_, _, cx| cx.notify()).unwrap();
        draw(h, cx);
        FILTER_TARGETS.with(|buttons| {
            ["atlas", "shores", "journal"]
                .map(|id| buttons.borrow().contains_key(&format!("tree-hit-{id}")))
        })
    };
    for page in [atlas, shores] {
        let local = page - FOLDERS;
        if h.read_with(cx, |v, _| v.explorer.collapsed.contains(&local))
            .unwrap()
        {
            camera_action(h, cx, Action::Browse(Browse::Fold(local)));
        }
    }
    assert_eq!(tree_hits(cx), [true, true, true]);
    camera_action(h, cx, Action::Browse(Browse::Fold(atlas - FOLDERS)));
    assert_eq!(tree_hits(cx), [true, false, false]);
    camera_action(h, cx, Action::Browse(Browse::Fold(atlas - FOLDERS)));
    assert_eq!(tree_hits(cx), [true, true, true]);

    // Overview → last hit in the nested folder → first hit at the root.
    click_filter(h, cx, "map-prev");
    highlighted_map(h, cx, shores, 3).await;
    click_filter(h, cx, "map-next");
    highlighted_map(h, cx, FOLDERS, 3).await;

    // Dismiss the results and the map separately. A temporary zoom must
    // not become the workspace camera.
    click_filter(h, cx, "map-results");
    assert_eq!(global_hits(h, cx).await, ["beacon", "route", "journal"]);
    filter_snapshot(h, cx, &format!("map-search-results-{theme}"));
    click_filter(h, cx, "toggle");
    filtered(h, cx, "field-title", &["beacon"]).await;
    click_filter(h, cx, "map-all");
    highlighted_map(h, cx, FOLDERS, 1).await;
    click_filter(h, cx, "map-results");
    assert_eq!(global_hits(h, cx).await, ["beacon"]);
    press(h, cx, "escape");
    highlighted_map(h, cx, FOLDERS, 1).await;
    camera_action(h, cx, Action::Zoom(1.25));
    press(h, cx, "escape");
    h.read_with(cx, |v, _| {
        assert!(v.listing() && v.map_search.is_none() && v.search.check_clean());
    })
    .unwrap();
    camera_action(h, cx, Action::Browse(Browse::List(false)));
    check_map_camera(h, cx, 0, false, false, false);

    // Respect a manually collapsed current folder when restoring the tree.
    camera_action(h, cx, Action::EnterFolder(atlas));
    camera_action(h, cx, Action::Browse(Browse::Fold(atlas - FOLDERS)));
    assert!(
        h.read_with(cx, |v, _| v.explorer.pane.open && v.show_tiles())
            .unwrap()
    );
    press(h, cx, "ctrl-k");
    global_query(h, cx, "маяк", &["beacon", "route", "journal"]).await;
    click_filter(h, cx, "map-all");
    highlighted_map(h, cx, FOLDERS, 3).await;
    click_filter(h, cx, "map-end");
    h.read_with(cx, |v, _| {
        assert_eq!(v.idx, atlas);
        assert!(v.explorer.collapsed.contains(&(atlas - FOLDERS)));
        assert!(v.explorer.pane.open && v.show_tiles() && v.map_search.is_none());
    })
    .unwrap();

    // Locate the second occurrence in a child folder. Enter on the map
    // should open this exact occurrence, not the first one in the same note.
    press(h, cx, "ctrl-k");
    global_query(h, cx, "остров", &["journal"]).await;
    click_filter(h, cx, "occurrences");
    wait_for(h, cx, "nested occurrences", |v| {
        v.search.check_occurrences() == Some((2, 0))
    })
    .await;
    press(h, cx, "alt-right");
    click_filter(h, cx, "map-locate");
    highlighted_map(h, cx, shores, 1).await;
    visible_map_hits(h, cx, &[("journal", true), ("coast", false)]);
    filter_snapshot(h, cx, &format!("map-search-folder-{theme}"));
    press(h, cx, "enter");
    wait_for(h, cx, "open located match", |v| {
        !v.search.open && v.preview_id() == Some("journal")
    })
    .await;
    draw(h, cx);
    draw(h, cx);
    h.read_with(cx, |v, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        let location = ed.check_search_location().expect("highlight missing");
        assert_eq!(location.field, videron_map::full_text::Target::Block(1));
        assert_eq!(&ed.doc.text(1)[location.range], "остров");
        assert!(ed.check_search_visible());
    })
    .unwrap();

    // A project switch (same journal id) and a session lock both clear
    // the active map search and its return target.
    press(h, cx, "ctrl-shift-f");
    wait_for(h, cx, "restore map occurrence", |v| {
        v.search.check_occurrences() == Some((2, 1))
    })
    .await;
    click_filter(h, cx, "map-locate");
    highlighted_map(h, cx, shores, 1).await;
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    h.read_with(cx, |v, _| {
        assert!(v.search.check_clean() && v.map_search.is_none());
    })
    .unwrap();
    press(h, cx, "ctrl-k");
    global_query(h, cx, "План", &["journal"]).await;
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 1).await;
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "map search on lock", |v| v.access.frozen.is_some()).await;
    h.read_with(cx, |v, _| {
        assert!(v.search.check_clean() && v.map_search.is_none());
    })
    .unwrap();
}

// The edits and reopen stages share a disposable library. Exercise the
// current folder, the workspace root and an explicit folder override.
const SEARCH_NOTES: [(&str, usize, &str, &str); 2] = [
    ("light", 1, "Черновик маршрута", "Точки на карте"),
    ("dark", 0, "Расписание поездки", "Время отправления"),
];

async fn type_in_search_note(h: WindowRef, cx: &mut AsyncApp, page: usize, title: &str) {
    wait_for(h, cx, "open note created from search", |v| {
        v.search.check_clean()
            && v.preview_id().is_some_and(|id| {
                v.io.store.as_ref().and_then(|store| store.public_title(id)) == Some(title)
            })
    })
    .await;
    draw(h, cx);
    h.read_with(cx, |v, cx| {
        assert_eq!(v.idx, page, "wrong folder for {title}");
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(ed.name, title);
        assert_eq!(ed.title.read(cx).as_str(), title);
        assert!(v.map_search.is_none());
    })
    .unwrap();
    // editor_text asserts the body already has focus, without a click.
    editor_text(h, cx, &format!("Запись. {title}"));
}

const EXTRA_SEARCH_NOTES: [&str; 3] = ["canvas", "data", "quick"];

async fn create_search_types(h: WindowRef, cx: &mut AsyncApp, theme: &str, page: usize) {
    for kind in EXTRA_SEARCH_NOTES {
        let title = format!("Черновик {kind} · {theme}");
        press(h, cx, "ctrl-k");
        global_query(h, cx, &title, &[]).await;
        match kind {
            "canvas" => {
                click_filter(h, cx, "toggle");
                filtered(h, cx, "type-canvas", &[]).await;
                press(h, cx, "enter");
            }
            "data" => click_filter(h, cx, "search-create-data"),
            _ => {
                press(h, cx, "up");
                press(h, cx, "enter");
            }
        }
        wait_for(h, cx, "create a typed search result", |v| {
            v.search.check_clean() && v.scene().nodes.iter().any(|n| n.title == title)
        })
        .await;
        h.read_with(cx, |v, _| {
            assert_eq!(v.idx, page, "wrong folder for {title}");
            let node = v.scene().nodes.iter().find(|n| n.title == title).unwrap();
            let note = v.io.store.as_ref().unwrap().public_note(&node.id).unwrap();
            assert_eq!(note["type"], kind);
            if kind == "quick" {
                assert!(v.quick.open());
            } else {
                assert_eq!(v.preview_id(), Some(node.id.as_str()));
            }
        })
        .unwrap();
        if kind == "quick" {
            press(h, cx, "escape");
        } else {
            camera_action(h, cx, Action::Close);
        }
    }
}

async fn create_search_notes(h: WindowRef, cx: &mut AsyncApp) {
    std::fs::create_dir_all("output").unwrap();
    camera_action(h, cx, Action::Close);
    add_folder(h, cx, "Маршруты");
    for (theme, source, keyboard, mouse) in SEARCH_NOTES {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            cx.notify();
        })
        .unwrap();
        camera_action(h, cx, Action::Browse(Browse::Jump(source)));
        press(h, cx, "ctrl-k");
        // Confirm immediately while the new query may still be debounced.
        set_global_query(h, cx, &format!("  {keyboard}  "));
        press(h, cx, "enter");
        type_in_search_note(h, cx, FOLDERS + source, keyboard).await;

        // Start the next search from the open note, before an explicit save.
        // Scope rows in this fixture are workspace, root and Маршруты.
        let destination = 1 - source;
        let zoom = if destination == 0 { 0.91 } else { 1.27 };
        h.update(cx, |v, _, _| {
            v.maps[FOLDERS + destination].scene.camera.zoom = zoom;
        })
        .unwrap();
        press(h, cx, "ctrl-shift-f");
        global_query(h, cx, mouse, &[]).await;
        click_filter(h, cx, "toggle");
        click_filter(h, cx, "scope");
        filtered(h, cx, &format!("scope-{}", destination + 1), &[]).await;
        click_filter(h, cx, "toggle");
        filter_snapshot(h, cx, &format!("search-create-{theme}"));
        click_filter(h, cx, "search-create-note");
        type_in_search_note(h, cx, FOLDERS + destination, mouse).await;
        h.read_with(cx, |v, _| {
            assert!(
                (v.scene().camera.zoom - zoom).abs() < 0.001,
                "lost destination zoom"
            );
        })
        .unwrap();
        camera_action(h, cx, Action::Close);
        camera_action(h, cx, Action::Browse(Browse::Jump(destination)));
        create_search_types(h, cx, theme, FOLDERS + destination).await;
    }
    camera_action(h, cx, Action::Browse(Browse::Jump(0)));
    // Creation already commits the file and installs a clean queue.
    // The following process reads and verifies the actual persisted entries.
    wait_for(h, cx, "save search-created notes", |v| {
        !v.io.auto.dirty() && v.io.auto.error.is_none()
    })
    .await;
}

async fn map_search_edits(h: WindowRef, cx: &mut AsyncApp) {
    active(h, cx, "Личное").await;
    camera_action(h, cx, Action::Browse(Browse::List(true)));
    h.update(cx, |v, _, cx| {
        let row = v.explorer.entries[42];
        v.choose_row(row, false, false, false);
        v.explorer
            .list_scroll
            .scroll_to_item(42, ScrollStrategy::Bottom);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    draw(h, cx);
    let list_y = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            v.explorer.list_scroll.0.borrow().base_handle.offset().y
        })
        .unwrap()
    };
    let offset = list_y(cx);
    assert!(offset < px(-300.));
    press(h, cx, "ctrl-k");
    global_query(h, cx, "ворота", &["target", "second"]).await;
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 2).await;
    press(h, cx, "escape");
    draw(h, cx);
    draw(h, cx);
    assert_eq!(list_y(cx), offset);
    let list_focus = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            v.explorer
                .selection
                .tile_cursor(&v.explorer.entries, &v.maps[FOLDERS..])
        })
        .unwrap()
    };
    assert_eq!(list_focus(cx), Some(42));
    press(h, cx, "up");
    assert_eq!(list_focus(cx), Some(41));
    press(h, cx, "escape");
    camera_action(h, cx, Action::Browse(Browse::List(false)));
    visit_undo_note(h, cx, "original");
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "ворота", &["target", "second"]).await;
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 2).await;
    // Leave the map to edit one match, then verify both removal and undo
    // without re-running the query by hand.
    write_history_text(h, cx, "target", "Здесь мост");
    camera_action(h, cx, Action::Close);
    wait_for(h, cx, "refresh after edit", |v| v.map_search_count() == 1).await;
    h.update(cx, |v, _, _| assert_eq!(v.map_search_scanned(), Some(1)))
        .unwrap();
    visit_undo_note(h, cx, "target");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Здесь ворота");
    camera_action(h, cx, Action::Close);
    wait_for(h, cx, "refresh after undo", |v| v.map_search_count() == 2).await;
    // The original note didn't match at submission time. Its new text must
    // survive returning to the editor, and the result set must be able to grow.
    write_history_text(h, cx, "original", "Старт через ворота");
    camera_action(h, cx, Action::Close);
    wait_for(h, cx, "new match after edit", |v| v.map_search_count() == 3).await;
    visible_map_hits(
        h,
        cx,
        &[("original", true), ("target", true), ("second", true)],
    );
    press(h, cx, "escape");
    draw(h, cx);
    history_text(h, cx, "Старт через ворота");
    h.read_with(cx, |v, _| {
        assert!(v.map_search.is_none() && v.search.check_clean());
        assert_eq!(v.preview_id(), Some("original"));
    })
    .unwrap();
    // Keep the original persistence check independent of creation's own save.
    wait_for(h, cx, "save after returning from map search", |v| {
        v.io.auto.saved()
    })
    .await;
    create_search_notes(h, cx).await;
}

async fn map_search_reopen(h: WindowRef, cx: &mut AsyncApp) {
    active(h, cx, "Личное").await;
    h.read_with(cx, |v, _| {
        assert!(v.map_search.is_none() && v.search.check_clean());
        assert_eq!(v.maps[FOLDERS + 1].title, "Маршруты");
        for (theme, source, keyboard, mouse) in SEARCH_NOTES {
            for kind in EXTRA_SEARCH_NOTES {
                let title = format!("Черновик {kind} · {theme}");
                let mut found = v.maps[FOLDERS + 1 - source]
                    .scene
                    .nodes
                    .iter()
                    .filter(|n| n.title == title);
                let node = found.next().expect("typed search note missing on disk");
                assert!(found.next().is_none(), "created {title} twice");
                assert_eq!(
                    v.io.store.as_ref().unwrap().public_note(&node.id).unwrap()["type"],
                    kind
                );
            }
            for (page, title) in [(source, keyboard), (1 - source, mouse)] {
                let mut matches = v.maps[FOLDERS..]
                    .iter()
                    .enumerate()
                    .flat_map(|(i, m)| m.scene.nodes.iter().map(move |n| (i, n)))
                    .filter(|(_, n)| n.title == title);
                let (actual, note) = matches.next().expect("search note missing on disk");
                assert_eq!(actual, page, "wrong folder after restart");
                assert!(matches.next().is_none(), "created {title} twice");
                assert_eq!(note.plain, format!("Запись. {title}"));
            }
        }
    })
    .unwrap();
    press(h, cx, "ctrl-k");
    set_global_query(h, cx, "ворота");
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 3).await;
    visible_map_hits(
        h,
        cx,
        &[("original", true), ("target", true), ("second", true)],
    );
    press(h, cx, "escape");
    visit_undo_note(h, cx, "original");
    history_text(h, cx, "Старт через ворота");
}
