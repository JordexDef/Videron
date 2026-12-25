include!("map_file_drop_cases.rs");

// Use the same drag state, hit testing and mouse-up routing as a desktop drop.
fn map_drop_event(h: WindowRef, cx: &mut AsyncApp, event: FileDropEvent) {
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(PlatformInput::FileDrop(event), cx)
        })
        .unwrap();
    draw(h, cx);
}

fn map_drop_hover(
    h: WindowRef,
    cx: &mut AsyncApp,
    position: Point<Pixels>,
    paths: &[std::path::PathBuf],
) {
    let paths = ExternalPaths(paths.iter().cloned().collect());
    map_drop_event(h, cx, FileDropEvent::Entered { position, paths });
    map_drop_event(h, cx, FileDropEvent::Pending { position });
}

fn map_drop_marker(h: WindowRef, cx: &mut AsyncApp, folder: &str) -> Point<Pixels> {
    h.update(cx, |v, _, cx| {
        assert_eq!(v.idx, FOLDERS);
        v.seen[FOLDERS] = true;
        v.scene_mut().camera = Default::default();
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    h.update(cx, |v, w, _| {
        let map = &v.maps[FOLDERS];
        let marker = map
            .markers
            .iter()
            .find(|m| v.maps[FOLDERS + m.target].id == folder)
            .unwrap();
        if folder == "port" {
            assert_eq!(
                marker.pos,
                p(MAP_DROP_ANCHOR.0 as f32, MAP_DROP_ANCHOR.1 as f32)
            );
        }
        let at = v.center(w) + map.scene.camera.screen(marker.pos);
        point(px(at.x), px(at.y))
    })
    .unwrap()
}

fn map_drop_body(h: WindowRef, cx: &mut AsyncApp) -> Point<Pixels> {
    h.update(cx, |v, w, cx| {
        assert!(v.explorer.pane.open && v.maps[v.idx].id == "port");
        v.choose_folder_layout(false, w, cx);
        assert!(!v.show_tiles() && !v.listing());
        v.seen[v.idx] = true;
        // A non-default zoom and centre catch both pixel/world confusion
        // and using the main map's centre for a floating folder.
        let camera = &mut v.scene_mut().camera;
        camera.center = p(-36., -20.);
        camera.zoom = 0.8;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    h.update(cx, |v, w, _| {
        let world = p(MAP_DROP_POINT.0 as f32, MAP_DROP_POINT.1 as f32);
        let at = v.center(w) + v.scene().camera.screen(world);
        point(px(at.x), px(at.y))
    })
    .unwrap()
}

async fn map_drop_confirm(h: WindowRef, cx: &mut AsyncApp, before: usize, count: usize) {
    wait_for(h, cx, "file drop preview", |v| {
        v.library
            .importing
            .as_ref()
            .is_some_and(|panel| panel.batch.is_some())
    })
    .await;
    h.read_with(cx, |v, _| {
        let panel = v.library.importing.as_ref().unwrap();
        let batch = panel.batch.as_ref().unwrap();
        assert_eq!(batch.destination(), "port");
        assert_eq!(batch.preview().notes, count);
        assert_eq!(batch.preview().folders, 0);
        assert_eq!(v.io.store.as_ref().unwrap().current_space().notes, before);
        assert_eq!(v.check_file_drop_target(), None);
    })
    .unwrap();
    press(h, cx, "enter");
    wait_for(h, cx, "all files committed to the chosen folder", |v| {
        !v.access.menu
            && v.io
                .store
                .as_ref()
                .is_some_and(|store| store.current_space().notes == before + count)
    })
    .await;
    h.read_with(cx, |v, _| {
        assert_eq!(v.maps[v.idx].id, "port");
        assert_eq!(v.scene().nodes.len(), before + count - 1);
        assert!(v.explorer.pane.open && v.can_undo_import());
    })
    .unwrap();
}

async fn map_drop_rejected(
    h: WindowRef,
    cx: &mut AsyncApp,
    position: Point<Pixels>,
    paths: &[std::path::PathBuf],
) -> &'static str {
    let before = h
        .read_with(cx, |v, _| v.io.store.as_ref().unwrap().current_space())
        .unwrap();
    map_drop_hover(h, cx, position, paths);
    map_drop_event(h, cx, FileDropEvent::Submit { position });
    // wait_for treats an error as a test failure. Here rejection is required.
    for _ in 0..500 {
        if h.read_with(cx, |v, _| v.io.error.is_some()).unwrap() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    let reason = h
        .read_with(cx, |v, _| {
            assert!(v.access.menu);
            assert_eq!(v.check_file_drop_target(), None);
            assert!(
                v.library
                    .importing
                    .as_ref()
                    .is_some_and(|p| !p.busy && p.batch.is_none())
            );
            assert_eq!(v.io.store.as_ref().unwrap().current_space(), before);
            v.io.error.expect("the entire batch must be rejected")
        })
        .unwrap();
    press(h, cx, "escape");
    reason
}

async fn map_file_drop_checks(h: WindowRef, cx: &mut AsyncApp, dir: &std::path::Path, stage: &str) {
    let theme = if stage.ends_with("dark") {
        "dark"
    } else {
        "light"
    };
    assert_eq!(active(h, cx, "Личное").await, "personal");
    h.update(cx, |v, w, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        v.focus.focus(w, cx);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let [port, office] = h
        .read_with(cx, |v, _| {
            ["port", "office"]
                .map(|id| FOLDERS + v.maps[FOLDERS..].iter().position(|m| m.id == id).unwrap())
        })
        .unwrap();
    if stage.starts_with("map-file-drop-reopen-") {
        // Originals have been removed from the temporary directory.
        // Opening the Python source exercises the editor only, never Run.
        for (name, language, text) in MAP_DROP_FILES {
            let (index, id) = h
                .read_with(cx, |v, _| {
                    let nodes = &v.maps[port].scene.nodes;
                    let index = nodes.iter().position(|n| n.title == name).unwrap();
                    (index, nodes[index].id.clone())
                })
                .unwrap();
            camera_action(h, cx, Action::Browse(Browse::Note(port - FOLDERS, index)));
            wait_for(h, cx, "data editor after restart", |v| {
                v.preview_id() == Some(id.as_str()) && v.editors.current.is_some()
            })
            .await;
            let pane = data_pane(h, cx);
            h.read_with(cx, |_, cx| {
                let editor = pane.read(cx);
                assert_eq!(editor.language, language);
                assert_eq!(editor.buffer.text(), text);
            })
            .unwrap();
            if language == "python" {
                filter_snapshot(h, cx, &format!("map-file-drop-python-{theme}"));
            }
            camera_action(h, cx, Action::Close);
        }
        camera_action(h, cx, Action::Scene(FOLDERS));
        let project = [dir.join("Проект.json")];
        let position = map_drop_marker(h, cx, "port");
        // A genuine Videron library cannot be imported as a loose JSON note.
        assert_eq!(
            map_drop_rejected(h, cx, position, &project).await,
            "Файл пространства нельзя добавить в папку"
        );
        let position = h
            .update(cx, |v, w, _| {
                let at = v.center(w) + v.scene().camera.screen(Pos::default());
                point(px(at.x), px(at.y))
            })
            .unwrap();
        // On the main map a regular JSON document is still a note, but a
        // damaged project must never fall back to displaying its contents.
        map_drop_hover(h, cx, position, &[dir.join("Контакты.json")]);
        map_drop_event(h, cx, FileDropEvent::Submit { position });
        wait_for(h, cx, "JSON document on the main map", |v| {
            v.library
                .importing
                .as_ref()
                .is_some_and(|p| p.batch.is_some())
        })
        .await;
        h.read_with(cx, |v, _| {
            let batch = v
                .library
                .importing
                .as_ref()
                .unwrap()
                .batch
                .as_ref()
                .unwrap();
            assert_eq!(batch.destination(), "");
            assert_eq!(batch.preview().notes, 1);
            assert_eq!(batch.preview().folders, 0);
            assert_eq!(v.io.store.as_ref().unwrap().active(), Some("personal"));
        })
        .unwrap();
        press(h, cx, "escape");
        assert_eq!(
            map_drop_rejected(h, cx, position, &[dir.join("Сбой.json")]).await,
            "Нужен JSON пространства Videron или библиотеки версий 1–3"
        );
        map_drop_hover(h, cx, position, &project);
        map_drop_event(h, cx, FileDropEvent::Submit { position });
        wait_for(h, cx, "project dropped on the main map", |v| {
            v.io.store
                .as_ref()
                .is_some_and(|s| s.active() == Some("travel"))
        })
        .await;
        h.read_with(cx, |v, _| {
            assert_eq!(
                v.io.store.as_ref().unwrap().path().canonicalize().unwrap(),
                project[0].canonicalize().unwrap()
            );
        })
        .unwrap();
        return;
    }

    let paths = MAP_DROP_FILES.map(|(name, _, _)| dir.join(name));
    let marker = map_drop_marker(h, cx, "port");
    let other = map_drop_marker(h, cx, "office");
    let highlighted =
        |cx: &mut AsyncApp| h.read_with(cx, |v, _| v.check_file_drop_target()).unwrap();
    map_drop_hover(h, cx, other, &paths[..1]);
    assert_eq!(highlighted(cx), Some(office));
    map_drop_event(h, cx, FileDropEvent::Pending { position: marker });
    assert_eq!(highlighted(cx), Some(port));
    filter_snapshot(h, cx, &format!("map-file-drop-marker-{theme}"));
    map_drop_event(h, cx, FileDropEvent::Exited);
    assert_eq!(highlighted(cx), None);
    map_drop_hover(h, cx, marker, &paths[..1]);
    map_drop_event(h, cx, FileDropEvent::Submit { position: marker });
    map_drop_confirm(h, cx, 1, 1).await;

    // Close the destination before yielding to the reader's completion.
    // Reopen a different folder in the same turn to catch redirection.
    let position = map_drop_body(h, cx);
    map_drop_hover(h, cx, position, &paths[1..3]);
    assert_eq!(highlighted(cx), Some(port));
    map_drop_event(h, cx, FileDropEvent::Submit { position });
    let closed = h
        .update(cx, |v, w, cx| {
            let panel = v.library.importing.as_ref().unwrap();
            assert!(panel.busy);
            let worker = panel.check_worker();
            v.browse(Browse::Dismiss, w, cx);
            assert_eq!(v.idx, FOLDERS);
            assert!(!v.access.menu && v.library.importing.is_none());
            v.act(Action::EnterFolder(office), w, cx);
            worker
        })
        .unwrap();
    draw(h, cx);
    wait_for(h, cx, "file reader after folder close", |_| {
        closed.upgrade().is_none()
    })
    .await;
    h.read_with(cx, |v, _| {
        assert_eq!(v.maps[v.idx].id, "office");
        assert!(v.library.importing.is_none() && v.io.error.is_none());
        assert_eq!(v.scene().nodes.len(), 1);
        assert_eq!(v.scene().nodes[0].id, "keep");
    })
    .unwrap();
    camera_action(h, cx, Action::Browse(Browse::Dismiss));
    camera_action(h, cx, Action::EnterFolder(port));
    let position = map_drop_body(h, cx);
    // Failure to read the second file must not insert the first.
    let missing = [paths[0].clone(), dir.join("Удалённый.txt")];
    map_drop_rejected(h, cx, position, &missing).await;
    map_drop_hover(h, cx, position, &paths);
    assert_eq!(highlighted(cx), Some(port));
    filter_snapshot(h, cx, &format!("map-file-drop-folder-{theme}"));
    map_drop_event(h, cx, FileDropEvent::Submit { position });
    map_drop_confirm(h, cx, 2, paths.len()).await;
    filter_snapshot(h, cx, &format!("map-file-drop-result-{theme}"));

    // This signal locks only the disposable GPUI session.
    let position = map_drop_body(h, cx);
    map_drop_hover(h, cx, position, &paths);
    map_drop_event(h, cx, FileDropEvent::Submit { position });
    let locked = h
        .update(cx, |v, _, cx| {
            let panel = v.library.importing.as_ref().unwrap();
            assert!(panel.busy);
            let worker = panel.check_worker();
            session::lock_all(cx);
            worker
        })
        .unwrap();
    wait_for(h, cx, "lock during file read", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|f| f.pending.is_none())
            && v.io.store.is_none()
            && locked.upgrade().is_none()
    })
    .await;
    h.update(cx, |v, w, cx| {
        assert!(v.library.importing.is_none() && v.check_file_drop_target().is_none());
        v.resume_session(w, cx);
    })
    .unwrap();
    active(h, cx, "Личное").await;
    h.read_with(cx, |v, _| {
        assert!(v.library.importing.is_none());
        assert_eq!(
            v.io.store.as_ref().unwrap().current_space().notes,
            2 + paths.len()
        );
    })
    .unwrap();
}
