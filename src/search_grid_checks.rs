// Enter through the actual filter menu from another folder. Scope IDs are
// looked up afresh because creating a note rebuilds the directory.
async fn search_grid_query(h: WindowRef, cx: &mut AsyncApp, title: &str, folder: &str) {
    use crate::search_scope::{Scope, choices};
    let row = h
        .read_with(cx, |v, _| {
            choices(&v.maps[FOLDERS..], &v.explorer.index)
                .iter()
                .position(|c| matches!(&c.scope, Scope::Grid { folder: id, .. } if id == folder))
                .unwrap()
        })
        .unwrap();
    press(h, cx, "ctrl-k");
    global_query(h, cx, title, &[]).await;
    click_filter(h, cx, "toggle");
    click_filter(h, cx, "scope");
    filtered(h, cx, &format!("scope-{row}"), &[]).await;
    click_filter(h, cx, "toggle");
}

async fn search_grid_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = if stage.ends_with("dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    let studio = h
        .update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            cx.notify();
            FOLDERS
                + v.maps[FOLDERS..]
                    .iter()
                    .position(|m| m.id == "studio")
                    .unwrap()
        })
        .unwrap();
    if stage.starts_with("search-grid-create-") {
        initial_grid_view(h, cx, theme);
        // Simulate a seat being taken between rendering and Enter. The
        // selected slot must not be silently replaced by the next free one.
        search_grid_query(h, cx, "Устаревший выбор", "studio").await;
        search_offer(h, cx, true);
        click_filter(h, cx, "cell-target-4");
        h.update(cx, |v, _, _| v.maps[studio].grids[0].slots.swap(2, 4))
            .unwrap();
        press(h, cx, "enter");
        h.update(cx, |v, _, cx| {
            assert!(v.search.open);
            assert_eq!(v.maps[studio].scene.nodes.len(), 2);
            v.maps[studio].grids[0].slots.swap(2, 4);
            cx.notify();
        })
        .unwrap();
        press(h, cx, "escape");

        search_grid_query(h, cx, "Макет", "studio").await;
        press(h, cx, "ctrl-enter");
        assert!(global_hits(h, cx).await.is_empty());
        click_filter(h, cx, "cell-target-4");
        // A name correction and a type filter must retain the user's cell.
        set_global_query(h, cx, "Макет об");
        global_query(h, cx, "Макет обложки", &[]).await;
        click_filter(h, cx, "toggle");
        filtered(h, cx, "type-text", &[]).await;
        filtered(h, cx, "type-all", &[]).await;
        click_filter(h, cx, "toggle");
        click_filter(h, cx, "cell-target-0"); // occupied, keep selection
        filter_snapshot(h, cx, &format!("search-grid-{theme}"));
        click_filter(h, cx, "search-create-note");
        type_in_search_note(h, cx, studio, "Макет обложки").await;
        camera_action(h, cx, Action::Close);

        // A type filter constrains the offer. Enter uses the first vacancy.
        search_grid_query(h, cx, "Эскиз", "studio").await;
        click_filter(h, cx, "toggle");
        filtered(h, cx, "type-canvas", &[]).await;
        search_offer(h, cx, true);
        FILTER_TARGETS
            .with(|buttons| assert!(!buttons.borrow().contains_key("search-create-data")));
        press(h, cx, "enter");
        created_in(h, cx, "studio", 4, "canvas").await;

        search_grid_query(h, cx, "Смета", "studio").await;
        click_filter(h, cx, "search-create-data");
        created_in(h, cx, "studio", 5, "data").await;
        search_grid_query(h, cx, "На встрече", "studio").await;
        press(h, cx, "up");
        press(h, cx, "enter");
        created_in(h, cx, "studio", 6, "quick").await;

        search_grid_query(h, cx, "Нет места", "studio").await;
        search_offer(h, cx, false);
        FILTER_TARGETS.with(|buttons| assert!(buttons.borrow().contains_key("search-grid-full")));
        filter_snapshot(h, cx, &format!("search-grid-full-{theme}"));
        press(h, cx, "enter");
        assert!(global_hits(h, cx).await.is_empty());
        press(h, cx, "escape");

        // A keyboard jump should reveal both the final row and column.
        search_grid_query(h, cx, "Финальная запись", "").await;
        click_filter(h, cx, "cell-columns-next");
        click_filter(h, cx, "cell-target-8");
        press(h, cx, "alt-end");
        search_offer(h, cx, true);
        filter_snapshot(h, cx, &format!("search-grid-large-{theme}"));
        FILTER_TARGETS.with(|buttons| assert!(buttons.borrow().contains_key("cell-target-9999")));
        h.update(cx, |_, w, _| w.resize(size(px(860.), px(480.))))
            .unwrap();
        for _ in 0..100 {
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
            if h.update(cx, |_, w, _| w.viewport_size().height <= px(481.))
                .unwrap()
            {
                break;
            }
        }
        h.update(cx, |_, w, _| {
            assert!(
                w.viewport_size().height <= px(481.),
                "{:?}",
                w.viewport_size()
            )
        })
        .unwrap();
        click_filter(h, cx, "toggle");
        search_offer(h, cx, true);
        filter_snapshot(h, cx, &format!("search-grid-short-{theme}"));
        FILTER_TARGETS.with(|buttons| assert!(buttons.borrow().contains_key("cell-target-9999")));
        let bottom =
            FILTER_TARGETS.with(|buttons| buttons.borrow()["search-create-quick"].bottom_right().y);
        h.update(cx, |_, w, _| assert!(bottom <= w.viewport_size().height))
            .unwrap();
        press(h, cx, "enter");
        created_in(h, cx, "", 2, "text").await;
        // Creation commits immediately and may install a fresh save queue.
        wait_for(h, cx, "save notes created in grids", |v| {
            !v.io.auto.dirty() && v.io.auto.error.is_none()
        })
        .await;
    }
    saved_grid_view(h, cx, theme, stage.starts_with("search-grid-reopen-")).await;
    h.read_with(cx, |v, _| {
        assert!(v.search.check_clean());
        for (page, occupied) in [(studio, 6), (FOLDERS, 2)] {
            let map = &v.maps[page];
            let grid = &map.grids[0];
            assert_eq!(map.scene.nodes.len(), occupied);
            assert_eq!(grid.slots.iter().flatten().count(), occupied);
            for (slot, id) in grid.slots.iter().enumerate() {
                if let Some(id) = id {
                    let node = map.scene.nodes.iter().find(|n| n.id == *id).unwrap();
                    assert_eq!(node.pos, grid.position(slot), "{}", node.title);
                }
            }
        }
    })
    .unwrap();
}
