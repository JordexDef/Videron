async fn import_checks(h: WindowRef, cx: &mut AsyncApp, dir: &std::path::Path) {
    use std::{fs, io::Cursor};
    use videron_map::note_import::Mode;
    let vault = dir.join("Путешествие");
    let chapter = vault.join("Планы/Север");
    fs::create_dir_all(&chapter).unwrap();
    let mut image = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(160, 70, |x, y| {
        image::Rgb([28 + x as u8 / 2, 115 + y as u8, 181])
    }))
    .write_to(&mut image, image::ImageFormat::Png)
    .unwrap();
    fs::write(vault.join("Берег.png"), image.into_inner()).unwrap();
    fs::write(vault.join("Билет.pdf"), b"%PDF-1.6\n%%EOF").unwrap();
    fs::write(
        vault.join("Маршрут.md"),
        "[[Планы/Север/Маяк|День у маяка]]\n\n![[Берег.png]]\n\n![[Билет.pdf]]",
    )
    .unwrap();
    fs::write(chapter.join("Маяк.md"), "[Обратно](../../Маршрут.md)").unwrap();
    fs::write(chapter.join("Расходы.csv"), "Пункт,Сумма\nПроезд,800\n").unwrap();
    let start = h
        .read_with(cx, |v, _| {
            v.io.store.as_ref().unwrap().current_space().notes
        })
        .unwrap();
    for theme in ["light", "dark"] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            cx.notify()
        })
        .unwrap();
        for cancel in [true, false] {
            catalog(h, cx, Catalog::Import(import_ui::Action::Open));
            if cancel {
                cx.background_executor()
                    .timer(Duration::from_millis(220))
                    .await;
                filter_snapshot(h, cx, &format!("import-start-{theme}"));
            }
            h.update(cx, |v, _, cx| {
                v.read_import(vec![vault.clone()], Some(Mode::Folder), FOLDERS, cx)
            })
            .unwrap();
            wait_for(h, cx, "preview", |v| {
                v.library
                    .importing
                    .as_ref()
                    .is_some_and(|p| p.batch.is_some())
            })
            .await;
            h.read_with(cx, |v, _| {
                let b = v
                    .library
                    .importing
                    .as_ref()
                    .unwrap()
                    .batch
                    .as_ref()
                    .unwrap()
                    .preview();
                assert_eq!(
                    (
                        b.notes,
                        b.folders,
                        b.images,
                        b.links,
                        b.unresolved,
                        b.attachments
                    ),
                    (3, 2, 1, 2, 0, 1)
                );
                assert_eq!(v.io.store.as_ref().unwrap().current_space().notes, start);
            })
            .unwrap();
            if cancel {
                press(h, cx, "escape");
                h.read_with(cx, |v, _| assert!(v.library.importing.is_none()))
                    .unwrap();
            } else {
                cx.background_executor()
                    .timer(Duration::from_millis(220))
                    .await;
                filter_snapshot(h, cx, &format!("import-{theme}"));
                press(h, cx, "enter");
            }
        }
        wait_for(h, cx, "import", |v| {
            v.io.store.as_ref().unwrap().current_space().notes == start + 3
        })
        .await;
        h.read_with(cx, |v, _| {
            assert_eq!(v.maps[v.idx].title, "Импорт · Путешествие");
            assert!(v.explorer.pane.open);
            let root = &v.maps[v.idx];
            let sub = &v.maps[FOLDERS + root.markers[0].target];
            let deep = &v.maps[FOLDERS + sub.markers[0].target];
            assert_eq!(sub.title, "Планы");
            assert_eq!(deep.title, "Север");
            let id = &root.scene.nodes[0].id;
            let target = &deep
                .scene
                .nodes
                .iter()
                .find(|n| n.title == "Маяк")
                .unwrap()
                .id;
            assert!(
                root.outgoing
                    .iter()
                    .any(|e| &e.from == id && &e.to == target)
            );
            assert!(
                deep.outgoing
                    .iter()
                    .any(|e| &e.from == target && &e.to == id)
            );
            let note = v.io.store.as_ref().unwrap().editor_note(id).unwrap();
            assert!(note["body"].to_string().contains("data:image/png;base64,"));
            assert!(v.can_undo_import());
        })
        .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        filter_snapshot(h, cx, &format!("import-folder-{theme}"));
        h.update(cx, |v, w, cx| {
            v.act(Action::Browse(Browse::Note(v.idx - FOLDERS, 0)), w, cx)
        })
        .unwrap();
        wait_for(h, cx, "imported editor", |v| v.preview.is_some()).await;
        draw(h, cx);
        let doc = editor_doc(h, cx);
        assert!(
            doc.iter()
                .any(|b| b["type"] == "attachment" && b["name"] == "Билет.pdf")
        );
        assert!(doc.iter().any(|b| b["type"] == "image"));
        cx.background_executor()
            .timer(Duration::from_millis(330))
            .await;
        filter_snapshot(h, cx, &format!("import-note-{theme}"));
        press(h, cx, "escape");
        wait_for(h, cx, "back to map", |v| v.preview.is_none()).await;
        // Exercise the refusal with a private copy of the pending store and
        // discard it synchronously, before any autosave can be scheduled.
        h.update(cx, |v, w, cx| {
            let original = v.io.store.as_ref().unwrap().clone();
            let id = v.maps[v.idx].scene.nodes[0].id.clone();
            assert!(v.can_undo_import() && !v.board.can_undo());
            v.io.store.as_mut().unwrap().rename(&id, None, "Edited after import").unwrap();
            assert!(!v.can_undo_import());
            v.map_history(false, w, cx);
            assert_eq!(v.notice, Some(note_delete::STALE_IMPORT));
            let current = v.io.store.as_ref().unwrap();
            assert_eq!(current.public_title(&id), Some("Edited after import"));
            assert_eq!(current.current_space().notes, start + 3);
            assert!(v.io.busy.is_none());
            v.io.store = Some(original);
        })
        .unwrap();
        press(h, cx, "ctrl-z");
        wait_for(h, cx, "undo package", |v| {
            v.io.store.as_ref().unwrap().current_space().notes == start
        })
        .await;
        h.read_with(cx, |v, _| {
            assert!(!v.maps.iter().any(|m| m.title == "Импорт · Путешествие"));
            assert!(chapter.join("Маяк.md").exists());
            assert!(v.explorer.tabs.is_empty());
        })
        .unwrap();
    }
}
