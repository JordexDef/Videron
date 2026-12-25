async fn demo_language_editor(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    const ID: &str = "e82d3c4c-e956-4697-8bee-ae96dbd4121d";
    let select = |cx: &mut AsyncApp, locale: &str| {
        h.update(cx, |v, _, cx| {
            let previous = crate::tr("Без названия");
            v.library.language.select(locale.to_owned(), &[]);
            v.refresh_language(&previous);
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
    };
    let check = |cx: &mut AsyncApp, title: &str, body: &str| {
        h.read_with(cx, |v, cx| {
            assert_eq!(v.preview_id(), Some(ID));
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            assert_eq!(ed.title.read(cx).value(), title);
            let node = v.scene().nodes.iter().find(|n| n.id == ID).unwrap();
            assert_eq!(node.title, title);
            let source = v.io.store.as_ref().unwrap().search_source();
            let note = source.public_note(ID).unwrap();
            assert_eq!(note["title"], title);
            assert_eq!(note["plain"], body);
        })
        .unwrap();
        history_text(h, cx, body);
    };
    const EN: &str = "Open space on the map makes groups easier to find.";
    const RU: &str = "Свободное место на карте помогает находить группы.";
    visit_undo_note(h, cx, ID);
    check(cx, "На полях", RU);
    select(cx, "en");
    check(cx, "In the margins", EN);
    filter_snapshot(h, cx, &format!("language-demo-{theme}"));
    // Ctrl+K inside prose edits links. Use the workspace search chord.
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "In the margins", &[ID]).await;
    global_query(h, cx, "groups easier to find", &[ID]).await;
    select(cx, "ru");
    assert!(global_hits(h, cx).await.is_empty());
    global_query(h, cx, "помогает находить группы", &[ID]).await;
    press(h, cx, "escape");
    check(cx, "На полях", RU);
    select(cx, "en");
    check(cx, "In the margins", EN);
    h.read_with(cx, |v, _| {
        let store = v.io.store.as_ref().unwrap();
        assert_eq!(store.public_title(ID), Some("На полях"));
        assert!(!store.changed(&videron_map::save_layout::Layout::capture(
            &v.maps[FOLDERS..]
        )));
    })
    .unwrap();
    editor_title(h, cx, "Моя заметка");
    select(cx, "ru");
    check(cx, "Моя заметка", EN);
    wait_for(h, cx, "edited demo saved", |v| v.io.auto.saved()).await;
}

async fn language_checks(h: WindowRef, cx: &mut AsyncApp, dir: &std::path::Path, stage: &str) {
    if let Some(theme) = stage.strip_prefix("language-demo-") {
        return demo_language_editor(h, cx, theme).await;
    }
    use crate::extension_ui::Screen;
    use videron_map::extensions::{ENGLISH_TEMPLATE, InstalledFile};
    async fn loaded(h: WindowRef, cx: &mut AsyncApp) {
        wait_for(h, cx, "catalogue ready", |v| {
            v.library
                .extensions
                .as_ref()
                .is_some_and(|p| !p.loading && p.unavailable.is_none())
                && !v.io.auto.running
        })
        .await;
    }
    fn check(h: WindowRef, cx: &mut AsyncApp, locale: &str, title: &str) {
        h.read_with(cx, |v, _| {
            assert_eq!(v.library.language.locale(), locale);
            assert_eq!(crate::tr("Карта").as_ref(), title);
            assert_eq!(
                v.io.store.as_ref().unwrap().public_title("plan"),
                Some("Карта")
            );
        })
        .unwrap();
    }
    if stage == "language-vault" || stage == "language-return" {
        wait_for(h, cx, "restored translation", |v| {
            v.library.language.locale() == "fr"
        })
        .await;
        if stage == "language-vault" {
            h.update(cx, |v, w, cx| {
                assert_eq!(crate::tr("Карта").as_ref(), "Carte");
                v.lock_session(w, cx);
                assert_eq!(v.library.language.locale(), "en");
                assert_eq!(crate::tr("Карта").as_ref(), "Map");
                assert!(v.library.extensions.is_none());
            })
            .unwrap();
            wait_for(h, cx, "protected language locked", |v| v.shielded()).await;
        } else {
            check(h, cx, "fr", "Carte")
        }
        return;
    }
    if stage == "language-removal" {
        wait_for(h, cx, "translation before removal", |v| {
            v.library.language.locale() == "fr"
        })
        .await;
        h.update(cx, |v, _, cx| v.open_catalog(cx)).unwrap();
        catalog(h, cx, Catalog::Settings(settings::Section::General));
        click_filter(h, cx, "language-settings");
        loaded(h, cx).await;
        click_filter(h, cx, "lang-pack-0");
        click_filter(h, cx, "lang-remove");
        click_filter(h, cx, "ext-confirm");
        loaded(h, cx).await;
        check(h, cx, "en", "Map");
        return;
    }
    if stage == "language-english" {
        check(h, cx, "en", "Map");
        return;
    }
    let path = dir.join("translated.json");
    for theme in ["light", "dark"] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            v.open_catalog(cx);
        })
        .unwrap();
        catalog(h, cx, Catalog::Settings(settings::Section::General));
        if theme == "light" {
            click_filter(h, cx, "language-settings")
        } else {
            click_filter(h, cx, "ext-open");
            loaded(h, cx).await;
            click_filter(h, cx, "ext-languages-0");
        }
        loaded(h, cx).await;
        click_filter(h, cx, "lang-builtin-0");
        check(h, cx, "ru", "Карта");
        // Supply just the file selection in place of each OS modal.
        h.update(cx, |v, _, cx| {
            v.library
                .extensions
                .as_mut()
                .unwrap()
                .review(InstalledFile::from_path(&path).unwrap())
                .unwrap();
            cx.notify()
        })
        .unwrap();
        click_filter(h, cx, "ext-confirm");
        loaded(h, cx).await;
        check(h, cx, "ru", "Карта");
        filter_snapshot(h, cx, &format!("language-details-{theme}"));
        click_filter(h, cx, "lang-use");
        check(h, cx, "fr", "Carte");
        assert_eq!(crate::tr("Тема").as_ref(), "Theme");
        filter_snapshot(h, cx, &format!("languages-{theme}"));
        let dest = dir.join(format!("template-{theme}.json"));
        h.update(cx, |v, _, cx| v.export_language(Some(dest.clone()), cx))
            .unwrap();
        loaded(h, cx).await;
        assert_eq!(std::fs::read_to_string(dest).unwrap(), ENGLISH_TEMPLATE);
        click_filter(h, cx, "lang-pack-0");
        h.update(cx, |v, _, cx| {
            let p = v.library.extensions.as_mut().unwrap();
            assert!(
                p.review(InstalledFile::from_path(&dir.join("other.json")).unwrap())
                    .is_err()
            );
            assert!(matches!(p.screen, Screen::Language(0)));
            p.review(InstalledFile::from_path(&dir.join("update.json")).unwrap())
                .unwrap();
            cx.notify();
        })
        .unwrap();
        click_filter(h, cx, "ext-confirm");
        loaded(h, cx).await;
        check(h, cx, "fr", "Ma carte");
        click_filter(h, cx, "lang-remove");
        press(h, cx, "escape");
        check(h, cx, "fr", "Ma carte");
        click_filter(h, cx, "lang-remove");
        click_filter(h, cx, "ext-confirm");
        loaded(h, cx).await;
        check(h, cx, "en", "Map");
        filter_snapshot(h, cx, &format!("language-english-{theme}"));
    }
    if stage == "language-windows" {
        h.update(cx, |v, _, cx| {
            v.library
                .extensions
                .as_mut()
                .unwrap()
                .review(InstalledFile::from_path(&path).unwrap())
                .unwrap();
            cx.notify()
        })
        .unwrap();
        click_filter(h, cx, "ext-confirm");
        loaded(h, cx).await;
        click_filter(h, cx, "lang-use");
        check(h, cx, "fr", "Carte");
        press(h, cx, "escape");
        filter_snapshot(h, cx, "language-manager-dark");
    }
}
