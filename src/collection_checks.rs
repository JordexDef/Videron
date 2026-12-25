// Click actual controls and read live row bounds after every filter change.
async fn collection_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::collection::Scope;
    let theme = if stage.ends_with("dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let list = |cx: &mut AsyncApp, scope: Scope, pins: usize, expected: &[&str]| {
        draw(h, cx);
        h.update(cx, |v, _, _| {
            assert!(v.listing() && v.preview.is_none());
            assert_eq!(v.explorer.scope, scope);
            assert_eq!(v.explorer.counts.all, 5);
            assert_eq!(v.explorer.counts.pinned, pins);
            let actual = v
                .explorer
                .entries
                .iter()
                .map(|r| {
                    v.maps[FOLDERS + r.page].scene.nodes[r.note.unwrap()]
                        .id
                        .as_str()
                })
                .collect::<Vec<_>>();
            assert_eq!(actual, expected);
        })
        .unwrap();
    };
    let sidebar = |cx: &mut AsyncApp, pinned: bool| {
        let y = h
            .update(cx, |v, _, _| {
                v.tab_height() + 130. + if pinned { 34. } else { 0. }
            })
            .unwrap();
        click(h, cx, 85., y);
        draw(h, cx);
    };
    let row_click = |cx: &mut AsyncApp, id: &str, part: &str| {
        let (x, y) = batch_row(h, cx, id, true);
        let x = match part {
            "check" => x - 88.,
            "menu" => h
                .update(cx, |v, _, _| {
                    f32::from(
                        v.explorer
                            .list_scroll
                            .0
                            .borrow()
                            .base_handle
                            .bounds()
                            .right(),
                    ) - 24.
                })
                .unwrap(),
            _ => x,
        };
        click(h, cx, x, y);
        draw(h, cx);
    };
    let pins = ["a", "map", "brief", "seat"];
    sidebar(cx, true);
    if stage.starts_with("collections-reopen-") {
        list(cx, Scope::Pinned, 4, &pins);
        return;
    }
    list(cx, Scope::Pinned, 2, &["brief", "seat"]);
    // The tree is independent of the filtered rows. Pin from the root with a keyboard menu.
    let (x, y) = batch_row(h, cx, "home", false);
    drag_modified(
        h,
        cx,
        (x, y),
        (x, y),
        Modifiers {
            control: true,
            ..Default::default()
        },
    );
    batch_selected(h, cx, &["home"], &[]);
    press(h, cx, "shift-f10");
    click_filter(h, cx, "Закрепить");
    list(cx, Scope::Pinned, 3, &["brief", "seat", "home"]);
    press(h, cx, "ctrl-z");
    list(cx, Scope::Pinned, 2, &["brief", "seat"]);
    batch_selected(h, cx, &[], &[]);
    row_click(cx, "seat", "menu");
    click_filter(h, cx, "Извлечь из сетки");
    list(cx, Scope::Pinned, 1, &["brief"]);
    batch_selected(h, cx, &[], &[]);
    press(h, cx, "ctrl-z");
    list(cx, Scope::Pinned, 2, &["brief", "seat"]);
    batch_selected(h, cx, &["seat"], &[]);
    sidebar(cx, false);
    list(cx, Scope::All, 2, &["a", "map", "brief", "seat", "home"]);
    row_click(cx, "a", "check");
    row_click(cx, "map", "check");
    press(h, cx, if theme == "dark" { "з" } else { "p" });
    press(h, cx, "ctrl-4");
    list(cx, Scope::Pinned, 4, &pins);
    // Undoing a pin from within the filtered list must leave no hidden selection.
    press(h, cx, "ctrl-z");
    list(cx, Scope::Pinned, 2, &["brief", "seat"]);
    batch_selected(h, cx, &[], &[]);
    press(h, cx, "ctrl-3");
    list(cx, Scope::All, 2, &["a", "map", "brief", "seat", "home"]);
    // Shift replaces a discontinuous selection. Ctrl+Shift extends it.
    row_click(cx, "home", "check");
    row_click(cx, "a", "check");
    let (x, y) = batch_row(h, cx, "map", true);
    drag_modified(
        h,
        cx,
        (x - 88., y),
        (x - 88., y),
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    batch_selected(h, cx, &["a", "map"], &[]);
    press(h, cx, "escape");
    row_click(cx, "a", "check");
    row_click(cx, "map", "open");
    batch_selected(h, cx, &["a", "map"], &[]);
    press(h, cx, "shift-f10");
    h.update(cx, |v, _, _| assert!(v.explorer.row_menu.is_some()))
        .unwrap();
    press(h, cx, "escape");
    batch_selected(h, cx, &["a", "map"], &[]);
    row_click(cx, "a", "menu");
    filter_snapshot(h, cx, &format!("collections-menu-{theme}"));
    click_filter(h, cx, "Закрепить");
    sidebar(cx, true);
    list(cx, Scope::Pinned, 4, &pins);
    filter_snapshot(h, cx, &format!("collections-pinned-{theme}"));
    row_click(cx, "a", "menu");
    click_filter(h, cx, "Быстрый просмотр");
    press(h, cx, "right");
    h.update(cx, |v, _, _| {
        assert_eq!(v.explorer.look.selected(), Some(("map", 1, 4)))
    })
    .unwrap();
    press(h, cx, "escape");
    row_click(cx, "brief", "check");
    row_click(cx, "a", "menu");
    click_filter(h, cx, "Открепить");
    list(cx, Scope::Pinned, 3, &["map", "brief", "seat"]);
    batch_selected(h, cx, &[], &[]);
    press(h, cx, "delete");
    h.update(cx, |v, _, _| assert!(!v.io.blocked())).unwrap();
    press(h, cx, "ctrl-z");
    list(cx, Scope::Pinned, 4, &pins);
    batch_selected(h, cx, &["a"], &[]);
    press(h, cx, "ctrl-y");
    list(cx, Scope::Pinned, 3, &["map", "brief", "seat"]);
    press(h, cx, "ctrl-z");
    press(h, cx, "escape");
    row_click(cx, "map", "open");
    h.update(cx, |v, _, _| assert_eq!(v.preview_id(), Some("map")))
        .unwrap();
    press(h, cx, "escape");
    list(cx, Scope::Pinned, 4, &pins);
    row_click(cx, "a", "check");
    row_click(cx, "map", "check");
    row_click(cx, "map", "menu");
    click_filter(h, cx, "Удалить…");
    press(h, cx, "enter");
    h.update(cx, |v, _, _| {
        assert_eq!((v.explorer.counts.all, v.explorer.counts.pinned), (3, 2))
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    list(cx, Scope::Pinned, 4, &pins);
    batch_selected(h, cx, &["a", "map"], &[]);
    wait_for(h, cx, "pinned notes saved", |v| v.io.auto.saved()).await;
}
