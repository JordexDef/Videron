async fn export_checks(h: WindowRef, cx: &mut AsyncApp, dir: &std::path::Path) {
    use export_ui::Action as Op;
    use std::{fs, io::Cursor};
    use videron_map::{
        note_export::Format,
        note_import::{Batch, Mode},
        save_layout::Layout,
        storage::Store,
    };
    let vault = dir.join("Путешествие");
    let chapter = vault.join("Север/День 1");
    fs::create_dir_all(&chapter).unwrap();
    let mut image = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(360, 120, |x, y| {
        if y > 76 {
            image::Rgb([39, 103 + x as u8 / 4, 156])
        } else if (x as i32 - 270).pow(2) + (y as i32 - 53).pow(2) < 16 * 16 {
            image::Rgb([255, 226, 147])
        } else {
            image::Rgb([65 + y as u8, 154 + y as u8 / 2, 212])
        }
    }))
    .write_to(&mut image, image::ImageFormat::Png)
    .unwrap();
    fs::write(vault.join("Берег.png"), image.into_inner()).unwrap();
    fs::write(vault.join("Билет.pdf"), b"%PDF-1.6\n%%EOF").unwrap();
    fs::write(vault.join("Маршрут.md"),"# На побережье\n\n[[Север/День 1/Белый маяк|День у маяка]]\n\n- [x] Билеты куплены\n\n![[Берег.png]]\n\n![[Билет.pdf]]").unwrap();
    fs::write(
        chapter.join("Белый маяк.md"),
        "У пристани в **10:00**.\n\n[Обратно](../../Маршрут.md)",
    )
    .unwrap();
    catalog(h, cx, Catalog::Import(import_ui::Action::Open));
    h.update(cx, |v, _, cx| {
        v.read_import(vec![vault], Some(Mode::Folder), FOLDERS, cx)
    })
    .unwrap();
    wait_for(h, cx, "prepare vault", |v| {
        v.library
            .importing
            .as_ref()
            .is_some_and(|p| p.batch.is_some())
    })
    .await;
    press(h, cx, "enter");
    wait_for(h, cx, "open folder", |v| {
        v.maps[v.idx].title == "Импорт · Путешествие" && !v.io.blocked()
    })
    .await;
    let copy = dir.join("Protected.json");
    h.read_with(cx, |v, _| {
        v.io.store
            .as_ref()
            .unwrap()
            .encrypted_copy(
                &Layout::capture(&v.maps[FOLDERS..]),
                &copy,
                Some("demo-password"),
            )
            .unwrap()
    })
    .unwrap();
    let protected = Store::open(&copy, Some("demo-password")).unwrap().store;
    for theme in ["light", "dark"] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            cx.notify()
        })
        .unwrap();
        catalog(h, cx, Catalog::Export(Op::Open));
        let index = h
            .read_with(cx, |v, _| {
                let p = v.library.exporting.as_ref().unwrap();
                assert!(p.index > 0);
                assert_eq!((p.summary().notes, p.summary().folders), (2, 2));
                p.index
            })
            .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(220))
            .await;
        filter_snapshot(h, cx, &format!("export-{theme}"));
        catalog(h, cx, Catalog::Export(Op::Scope));
        filter_snapshot(h, cx, &format!("export-tree-{theme}"));
        catalog(h, cx, Catalog::Export(Op::Select(0)));
        catalog(h, cx, Catalog::Export(Op::Select(index)));
        press(h, cx, "escape");
        h.read_with(cx, |v, _| assert!(v.library.exporting.is_none()))
            .unwrap();

        // Test a real encrypted snapshot while keeping the disposable profile active.
        catalog(h, cx, Catalog::Export(Op::Open));
        let dest = dir.join(theme);
        fs::create_dir_all(&dest).unwrap();
        h.update(cx, |v, _, cx| {
            let p = v.library.exporting.as_mut().unwrap();
            p.source = std::sync::Arc::new(
                protected
                    .export_source(&Layout::capture(&v.maps[FOLDERS..]))
                    .unwrap(),
            );
            assert!(!p.enabled());
            v.write_export(dest.clone(), Format::Folder, cx);
            assert!(!v.library.exporting.as_ref().unwrap().busy);
        })
        .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(220))
            .await;
        filter_snapshot(h, cx, &format!("export-protected-{theme}"));
        catalog(h, cx, Catalog::Export(Op::Confirm));
        catalog(h, cx, Catalog::Export(Op::Select(0)));
        h.read_with(cx, |v, _| {
            assert!(!v.library.exporting.as_ref().unwrap().enabled())
        })
        .unwrap();
        catalog(h, cx, Catalog::Export(Op::Select(index)));
        catalog(h, cx, Catalog::Export(Op::Confirm));
        for format in [Format::Folder, Format::Zip] {
            let path = if format == Format::Zip {
                catalog(h, cx, Catalog::Export(Op::Open));
                dest.join("Архив.zip")
            } else {
                dest.clone()
            };
            h.update(cx, |v, _, cx| v.write_export(path, format, cx))
                .unwrap();
            wait_for(h, cx, "write export", |v| {
                v.library.exporting.as_ref().is_some_and(|p| !p.busy)
            })
            .await;
            let file = h
                .read_with(cx, |v, _| {
                    let p = v.library.exporting.as_ref().unwrap();
                    let (path, kind, s) = p
                        .done
                        .as_ref()
                        .unwrap_or_else(|| panic!("export: {:?}", v.io.error));
                    assert_eq!(*kind, format);
                    assert_eq!((s.notes, s.links, s.images, s.attachments), (2, 2, 1, 1));
                    path.clone()
                })
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            filter_snapshot(h, cx, &format!("export-done-{format:?}-{theme}"));
            let mode = if format == Format::Zip {
                Mode::Zip
            } else {
                Mode::Folder
            };
            let batch = Batch::read(&[file], mode, p(0., 0.), &|| false).unwrap();
            let b = batch.preview();
            assert_eq!(
                (
                    b.notes,
                    b.folders,
                    b.images,
                    b.attachments,
                    b.links,
                    b.unresolved
                ),
                (2, 2, 1, 1, 2, 0)
            );
            press(h, cx, "enter");
            h.read_with(cx, |v, _| assert!(v.library.exporting.is_none()))
                .unwrap();
        }
    }
}
