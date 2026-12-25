// Test launches share only the disposable library and its local profile.
async fn project_view_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::{collection::Scope, display::Display};
    #[cfg(windows)]
    use windows_session::Event;

    let theme = stage.rsplit('-').next().unwrap();
    let reopen = stage.starts_with("project-view-reopen-");
    let missing = stage.starts_with("project-view-missing-");
    let scope = if theme == "dark" {
        Scope::Pinned
    } else {
        Scope::All
    };
    active(
        h,
        cx,
        if reopen {
            "Работа"
        } else {
            "Личное"
        },
    )
    .await;
    h.update(cx, |v, w, cx| {
        v.dark = Some(theme == "dark");
        v.focus.focus(w, cx);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);

    let root = |cx: &mut AsyncApp, width| {
        h.update(cx, |v, w, _| {
            assert_eq!(v.idx, FOLDERS);
            assert!(!v.show_tiles() && !v.listing() && !v.explorer.pane.open);
            assert!(v.explorer.tabs.is_empty() && v.preview.is_none());
            assert_eq!(v.sidebar(w), width);
        })
        .unwrap();
    };
    let browse = |cx: &mut AsyncApp, action| camera_action(h, cx, Action::Browse(action));
    let open_nested = |cx: &mut AsyncApp, keys: &[&'static str]| {
        root(cx, 224.);
        press(h, cx, "ctrl-shift-e");
        press(h, cx, "tab");
        for key in keys {
            press(h, cx, key);
        }
        press(h, cx, "escape");
        press(h, cx, "escape");
        let page = h
            .read_with(cx, |v, _| {
                v.maps[FOLDERS..]
                    .iter()
                    .position(|m| m.id == "coast")
                    .unwrap()
            })
            .unwrap();
        browse(cx, Browse::Float(page));
        browse(cx, Browse::Dock(page, 0));
        h.read_with(cx, |v, _| {
            assert!(v.show_tiles() && !v.explorer.pane.open);
            assert_eq!(v.explorer.tiles.view.unwrap().size, 1);
        })
        .unwrap();
    };
    let folder = |cx: &mut AsyncApp, tiles, width| {
        h.update(cx, |v, w, _| {
            assert_eq!(v.maps[v.idx].id, "coast");
            let page = v.idx - FOLDERS;
            assert!(v.explorer.tabs.contains(&Tab::Folder(page)));
            assert!(
                v.explorer
                    .rows
                    .iter()
                    .any(|r| r.is_folder() && r.page == page)
            );
            assert!(v.preview.is_none() && !v.listing() && !v.explorer.pane.open);
            assert_eq!(v.sidebar(w), width);
            assert_eq!(v.show_tiles(), tiles);
            if tiles {
                assert_eq!(v.explorer.tiles.view.unwrap().size, 2);
                assert_eq!(v.explorer.entries.len(), 6);
            }
            assert!(!v.io.auto.dirty());
        })
        .unwrap();
    };
    let list = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, _| {
            assert_eq!(v.maps[v.idx].id, "coast");
            assert!(v.listing() && !v.show_tiles() && !v.explorer.tree);
            assert_eq!(v.sidebar(w), 0.);
            assert_eq!(v.explorer.width, 480.);
            assert_eq!(v.explorer.scope, scope);
            assert_eq!(
                v.explorer.entries.len(),
                if scope == Scope::Pinned { 1 } else { 7 }
            );
            assert!(!v.io.auto.dirty());
        })
        .unwrap();
    };

    if missing {
        root(cx, 320.);
        switch(h, cx, "Работа");
        active(h, cx, "Работа").await;
        folder(cx, false, 480.);
        // Unlike the global collections, a folder's own list can float.
        let page = h.read_with(cx, |v, _| v.idx - FOLDERS).unwrap();
        browse(cx, Browse::Float(page));
        browse(cx, Browse::List(true));
        switch(h, cx, "Личное");
        active(h, cx, "Личное").await;
        root(cx, 320.);
        switch(h, cx, "Работа");
        active(h, cx, "Работа").await;
        h.read_with(cx, |v, _| {
            assert_eq!(v.maps[v.idx].id, "coast");
            assert!(v.explorer.pane.open && v.listing());
            assert!(v.explorer.tabs.is_empty());
            assert_eq!(v.explorer.scope, Scope::Folder);
            assert_eq!(v.explorer.entries.len(), 6);
            assert!(!v.io.auto.dirty());
        })
        .unwrap();
        browse(cx, Browse::List(false));
        h.read_with(cx, |v, _| {
            assert!(v.explorer.pane.open && !v.show_tiles() && !v.listing());
        })
        .unwrap();
    } else if reopen {
        list(cx);
        #[cfg(windows)]
        {
            system_event(h, cx, Event::Lock).await;
            system_event(h, cx, Event::Unlock).await;
        }
        #[cfg(not(windows))]
        {
            cx.update(|cx| session::lock_all(cx));
            wait_for(h, cx, "lock project", |v| {
                v.access.frozen.is_some() && v.io.store.is_none()
            })
            .await;
        }
        press(h, cx, "enter");
        active(h, cx, "Работа").await;
        list(cx);
        browse(cx, Browse::ToggleTree);
        browse(cx, Browse::List(false));
        folder(cx, false, 480.);

        // Monitor DPI preserves logical units. App zoom narrows the viewport
        // and must limit the visible panel without overwriting its preference.
        #[cfg(windows)]
        check_dpi_change(h, cx, |cx, _| folder(cx, false, 480.)).await;
        let zoom = |cx: &mut AsyncApp, percent| {
            h.update(cx, |v, w, cx| {
                let mut options = Display::options(cx);
                options.percent = percent;
                v.adjust_display(options, w, cx);
            })
            .unwrap();
            draw(h, cx);
        };
        zoom(cx, 150);
        h.update(cx, |v, w, _| {
            assert_eq!(v.explorer.width, 480.);
            assert!(v.sidebar(w) < 480.);
            assert_eq!(v.sidebar(w), MapView::max_tree(w));
        })
        .unwrap();
        // Save while clamped and verify the full width in the next process.
        switch(h, cx, "Личное");
        active(h, cx, "Личное").await;
        zoom(cx, 100);
        folder(cx, true, 320.);
        for _ in 0..=6 {
            wait_for(h, cx, "tile covers", |v| v.explorer.tile_previews.idle()).await;
        }
        // A hidden window may not repaint until filter_snapshot requests it.
        if let Some(start) = h.read_with(cx, |v, _| v.library.reveal).unwrap()
            && let Some(delay) = Duration::from_millis(150).checked_sub(start.elapsed())
        {
            cx.background_executor().timer(delay).await;
        }
        filter_snapshot(h, cx, &format!("project-view-{theme}"));
    } else {
        open_nested(cx, &["shift-right", "shift-right"]);
        tile_control(h, cx, -91., 30.);
        folder(cx, true, 320.);
        switch(h, cx, "Работа");
        active(h, cx, "Работа").await;
        open_nested(cx, &["end"]);
        click_filter(h, cx, "mode-list");
        draw(h, cx);
        h.read_with(cx, |v, _| {
            assert!(v.listing() && v.explorer.scope == Scope::Folder);
            assert_eq!(v.explorer.entries.len(), 6);
        })
        .unwrap();
        click_filter(h, cx, "mode-map");
        draw(h, cx);
        folder(cx, false, 480.);
        browse(cx, Browse::Collection(scope));
    }

    // The smoke harness exits via cx.quit(). Use the real close guard here
    // and don't let a final paint or the idle timer save the toggle for us.
    h.update(cx, |v, w, cx| {
        if !reopen && !missing {
            v.act(Action::Browse(Browse::ToggleTree), w, cx);
            assert!(!v.explorer.tree && v.listing());
        }
        assert!(v.request_close(w, cx));
    })
    .unwrap();
}
