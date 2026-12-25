// GPUI runs only against the temporary data profile in tests/library_restart.rs.
fn grid_state(
    h: WindowRef,
    cx: &mut AsyncApp,
) -> (usize, usize, usize, Vec<usize>, Option<(usize, bool)>) {
    let pane = data_pane(h, cx);
    h.read_with(cx, |_, cx| pane.read(cx).table_state())
        .unwrap()
}
fn grid_type(h: WindowRef, cx: &mut AsyncApp, s: &str) {
    let pane = data_pane(h, cx);
    h.update(cx, |_, w, cx| {
        let input = pane.read(cx).grid_input();
        input.update(cx, |f, cx| {
            assert!(f.focus_handle(cx).is_focused(w));
            f.replace_text_in_range(None, s, w, cx)
        });
    })
    .unwrap();
    draw(h, cx);
}
async fn grid_undo(h: WindowRef, cx: &mut AsyncApp) {
    press(h, cx, "ctrl-z");
    data_idle(h, cx).await;
}
async fn delimited_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    visit_undo_note(h, cx, "d");
    let original = data_text(h, cx);
    click_filter(h, cx, "grid-table");
    data_idle(h, cx).await;
    draw(h, cx);
    if stage.contains("reopen") {
        assert_eq!(grid_state(h, cx).0, 8);
        click_filter(h, cx, "grid-header");
        assert_eq!(grid_state(h, cx).0, 7);
        grid_undo(h, cx).await;
        assert_eq!(grid_state(h, cx).0, 8);
        press(h, cx, "ctrl-y");
        assert_eq!(grid_state(h, cx).0, 7);
        click_filter(h, cx, "grid-text");
        press(h, cx, "ctrl-a");
        data_type(h, cx, None, "a,b\n1,\"bad");
        click_filter(h, cx, "grid-table");
        data_idle(h, cx).await;
        click_filter(h, cx, "grid-fix");
        assert_eq!(data_text(h, cx), "a,b\n1,\"bad");
        press(h, cx, "ctrl-z");
        assert_eq!(data_text(h, cx), original);
        wait_for(h, cx, "csv saved", |v| !v.io.auto.dirty()).await;
        return;
    }
    if stage.contains("million") {
        let sep = if stage.contains("-csv-") { ',' } else { '\t' };
        assert_eq!(grid_state(h, cx).0, 1_000_000);
        press(h, cx, "ctrl-end");
        assert_eq!(grid_state(h, cx).1, 1_000_000);
        press(h, cx, "f2");
        grid_type(h, cx, "42");
        press(h, cx, "enter");
        assert!(data_text(h, cx).ends_with(&format!("1{sep}1{sep}42\n")));
        filter_snapshot(h, cx, stage);
        grid_undo(h, cx).await;
        assert!(data_text(h, cx) == original);
        press(h, cx, "ctrl-home");
        click_filter(h, cx, "grid-sort-0");
        data_idle(h, cx).await;
        assert_eq!(grid_state(h, cx).4, Some((0, false)));
        let sorted = data_text(h, cx);
        assert!(
            sorted.lines().skip(1).enumerate().all(|(i, s)| s
                .split(sep)
                .next()
                .unwrap()
                .parse::<usize>()
                == Ok(i + 1))
        );
        assert_eq!(sorted.len(), original.len());
        click_filter(h, cx, "grid-key-1");
        click_filter(h, cx, "grid-key-2");
        click_filter(h, cx, "grid-unique");
        click_filter(h, cx, "grid-apply");
        data_idle(h, cx).await;
        assert_eq!(grid_state(h, cx).0, 110);
        let reduced = data_text(h, cx);
        assert_eq!(
            reduced,
            sorted.split_inclusive('\n').take(111).collect::<String>()
        );
        grid_undo(h, cx).await;
        assert_eq!(grid_state(h, cx).0, 1_000_000);
        assert_eq!(grid_state(h, cx).3, vec![1, 2]);
        assert!(data_text(h, cx) == sorted);
        grid_undo(h, cx).await;
        assert!(data_text(h, cx) == original);
        press(h, cx, "ctrl-y");
        data_idle(h, cx).await;
        assert!(data_text(h, cx) == sorted);
        grid_undo(h, cx).await;
        assert!(data_text(h, cx) == original);
        wait_for(h, cx, "million rows saved", |v| !v.io.auto.dirty()).await;
        return;
    }
    let theme = if stage.ends_with("dark") {
        "dark"
    } else {
        "light"
    };
    assert_eq!(grid_state(h, cx).0, 7);
    click_filter(h, cx, "grid-cell-2-3");
    let pane = data_pane(h, cx);
    h.update(cx, |_, w, cx| {
        pane.update(cx, |v, cx| {
            v.paste(
                ClipboardItem::new_string("текст, в одной ячейке".into()),
                w,
                cx,
            )
        })
    })
    .unwrap();
    assert!(data_text(h, cx).contains("\"текст, в одной ячейке\""));
    grid_undo(h, cx).await;
    assert_eq!(data_text(h, cx), original);
    press(h, cx, "f2");
    grid_type(h, cx, "Смена проекта");
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    visit_undo_note(h, cx, "d");
    data_idle(h, cx).await;
    assert!(data_text(h, cx).contains("Смена проекта"));
    grid_undo(h, cx).await;
    assert_eq!(data_text(h, cx), original);
    click_filter(h, cx, "grid-table");
    data_idle(h, cx).await;
    click_filter(h, cx, "grid-cell-2-3");
    press(h, cx, "f2");
    grid_type(h, cx, "В пути, груз");
    press(h, cx, "shift-enter");
    grid_type(h, cx, "склад \"А\"");
    filter_snapshot(h, cx, &format!("grid-edit-{theme}"));
    press(h, cx, "tab");
    assert_eq!(grid_state(h, cx).2, 4);
    assert!(data_text(h, cx).contains("\"В пути, груз\r\nсклад \"\"А\"\"\""));
    press(h, cx, "shift-tab");
    assert_eq!(grid_state(h, cx).2, 3);
    press(h, cx, "enter");
    grid_type(h, cx, "не сохранять");
    press(h, cx, "escape");
    assert!(!data_text(h, cx).contains("не сохранять"));
    click_filter(h, cx, "grid-source");
    let pane = data_pane(h, cx);
    h.read_with(cx, |_, cx| {
        let p = pane.read(cx);
        assert_eq!(
            p.buffer.slice(p.check_position().0),
            "\"В пути, груз\r\nсклад \"\"А\"\"\""
        );
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), original);
    click_filter(h, cx, "grid-table");
    data_idle(h, cx).await;
    click_filter(h, cx, "grid-sort-0");
    data_idle(h, cx).await;
    assert_eq!(grid_state(h, cx).4, Some((0, false)));
    assert!(data_text(h, cx).lines().nth(1).unwrap().starts_with("2,"));
    press(h, cx, "enter");
    data_idle(h, cx).await;
    assert_eq!(grid_state(h, cx).4, Some((0, true)));
    assert!(data_text(h, cx).lines().nth(1).unwrap().starts_with("10,"));
    // The entire first row wins, including unselected fields.
    let descending = data_text(h, cx);
    click_filter(h, cx, "grid-key-1");
    click_filter(h, cx, "grid-key-2");
    click_filter(h, cx, "grid-unique");
    click_filter(h, cx, "grid-apply");
    data_idle(h, cx).await;
    assert!(data_text(h, cx).contains("10,Атлас,Омск,\"Рейс, утро\",Готово"));
    assert!(!data_text(h, cx).contains("3,Атлас,Омск"));
    grid_undo(h, cx).await;
    assert_eq!(data_text(h, cx), descending);
    grid_undo(h, cx).await;
    assert_eq!(grid_state(h, cx).4, Some((0, false)));
    let at = filter_target_center(h, cx, "grid-cell-1-3");
    creation_pointer(h, cx, p(at.x.into(), at.y.into()), MouseButton::Left, 2);
    draw(h, cx);
    let pane = data_pane(h, cx);
    h.read_with(cx, |_, cx| {
        let p = pane.read(cx);
        assert_eq!(p.buffer.slice(p.check_position().0), "\"этаж 1\r\nэтаж 2\"");
    }).unwrap();
    click_filter(h, cx, "grid-table");
    data_idle(h, cx).await;
    for k in grid_state(h,cx).3 {
        click_filter(h, cx, &format!("grid-key-{k}"));
    }
    click_filter(h, cx, "grid-key-1");
    click_filter(h, cx, "grid-key-2");
    click_filter(h, cx, "grid-unique");
    filter_snapshot(h, cx, &format!("grid-compare-{theme}"));
    click_filter(h, cx, "grid-apply");
    data_idle(h, cx).await;
    assert_eq!(grid_state(h, cx).0, 5);
    assert!(!data_text(h, cx).contains("10,Атлас"));
    filter_snapshot(h, cx, stage);
    grid_undo(h, cx).await;
    grid_undo(h, cx).await;
    assert_eq!(data_text(h, cx), original);
    press(h, cx, "ctrl-f");
    data_type(h, cx, Some(false), "Омск");
    data_idle(h, cx).await;
    click_filter(h, cx, "data-find-close");
    click_filter(h, cx, "grid-table");
    data_idle(h, cx).await;
    assert_eq!(grid_state(h, cx).2, 2);
    click_filter(h, cx, "grid-header");
    assert_eq!(grid_state(h, cx).0, 8);
    wait_for(h, cx, "header saved", |v| !v.io.auto.dirty()).await;
}
