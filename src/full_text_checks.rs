// Go through the same input observer and background search as typing in GPUI.
// In particular, do not call the filter or advance a timer by hand.
fn set_global_query(h: WindowRef, cx: &mut AsyncApp, query: &str) {
    h.update(cx, |v, w, cx| {
        assert!(v.search.open);
        let input = v.search.check_input();
        assert!(input.read(cx).focus_handle(cx).is_focused(w));
        input.update(cx, |field, cx| {
            field.replace_text_in_range(Some(0..usize::MAX), query, w, cx);
        });
    })
    .unwrap();
}

async fn global_hits(h: WindowRef, cx: &mut AsyncApp) -> Vec<String> {
    wait_for(h, cx, "global search", |v| {
        assert!(v.search.open);
        v.search.check_hits().is_some()
    })
    .await;
    h.read_with(cx, |v, _| v.search.check_hits().unwrap())
        .unwrap()
}

async fn global_query(h: WindowRef, cx: &mut AsyncApp, query: &str, expected: &[&str]) {
    set_global_query(h, cx, query);
    assert_eq!(global_hits(h, cx).await, expected, "query {query:?}");
}

async fn full_text_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        assert!(v.search.check_clean(), "restored a previous search");
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        let diary = v
            .maps
            .iter()
            .flat_map(|m| &m.scene.nodes)
            .find(|n| n.id == "diary")
            .unwrap();
        assert!(
            !diary.plain.contains("шкипер"),
            "fixture must exceed the map preview"
        );
        assert!(v.io.store.as_ref().unwrap().protected("log"));
        cx.notify();
    })
    .unwrap();
    draw(h, cx);

    // Keep an explicit unlock lease alive. Neither the real title nor the
    // protected placeholder should be discoverable through global search.
    open_locked_batch(h, cx, false).await;
    h.update(cx, |v, w, cx| {
        v.act(Action::Close, w, cx);
        assert!(v.access.leases.contains_key("log"));
    })
    .unwrap();
    press(h, cx, "ctrl-k");
    let recent = global_hits(h, cx).await;
    assert_eq!(recent.len(), 6);
    press(h, cx, "end");
    press(h, cx, "pageup");
    press(h, cx, "pagedown");
    press(h, cx, "home");
    for query in ["Полевой журнал", "Зашифрованная заметка", "private-fixture"]
    {
        global_query(h, cx, query, &[]).await;
    }
    global_query(h, cx, "ШКИПЕР", &["diary"]).await;
    click(h, cx, 961., 127.);
    assert_eq!(global_hits(h, cx).await, recent);
    global_query(h, cx, "port_name", &["script"]).await;
    global_query(h, cx, "#экспедиция", &["beacon"]).await;
    global_query(h, cx, "метеостанция", &["sheet"]).await;
    global_query(h, cx, "парусник", &["data"]).await;
    global_query(h, cx, "позвонить в порт", &["accounts"]).await;
    press(h, cx, "escape");
    h.update(cx, |v, _, _| {
        assert!(v.search.check_clean());
        assert!(v.preview_id().is_none());
    })
    .unwrap();

    // Start several requests without waiting for any of the earlier ones.
    // Exact titles must still win, duplicate body hits must stay on one row.
    press(h, cx, "ctrl-k");
    for query in ["Шкипер", "port_name", "парусник", "ма", "мая", "Маяк"] {
        set_global_query(h, cx, query);
    }
    let hits = global_hits(h, cx).await;
    assert_eq!(hits.first().map(String::as_str), Some("beacon"));
    let mut sorted = hits.clone();
    sorted.sort();
    assert_eq!(sorted, ["beacon", "data", "diary", "script", "sheet"]);
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    draw(h, cx);
    assert_eq!(
        global_hits(h, cx).await,
        hits,
        "late response replaced results"
    );
    AnyWindowHandle::from(h)
        .update(cx, |_, w, _| {
            w.render_to_image()
                .unwrap()
                .save(format!("output/{stage}.png"))
                .unwrap()
        })
        .unwrap();

    press(h, cx, "enter");
    h.update(cx, |v, _, cx| {
        assert!(v.search.check_clean());
        assert_eq!(v.preview_id(), Some("beacon"));
        assert_eq!(v.editors.current.as_ref().unwrap().read(cx).id, "beacon");
    })
    .unwrap();
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "Шкипер", &["diary"]).await;
    press(h, cx, "escape");
    h.update(cx, |v, _, _| {
        assert!(v.search.check_clean());
        assert_eq!(v.preview_id(), Some("beacon"));
    })
    .unwrap();

    h.update(cx, |v, w, cx| {
        v.editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .focus
            .clone()
            .focus(w, cx)
    })
    .unwrap();
    press(h, cx, "ctrl-k");
    h.update(cx, |v, _, cx| {
        assert!(!v.search.open);
        assert!(
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_link_open()
        );
    })
    .unwrap();
    press(h, cx, "escape");
    press(h, cx, "ctrl-shift-f");
    set_global_query(h, cx, "метеостанция");
    press(h, cx, "enter");
    wait_for(h, cx, "enter before results", |v| {
        v.preview_id() == Some("sheet") && !v.search.open
    })
    .await;

    draw(h, cx);
    draw(h, cx);
    h.read_with(cx, |v, cx| {
        let target = v
            .editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .check_search_location()
            .expect("table match");
        assert!(matches!(
            target.field,
            videron_map::full_text::Target::Canvas {
                cell: Some((1, 0)),
                ..
            }
        ));
    })
    .unwrap();
    let theme = if stage.ends_with("-dark") {
        "dark"
    } else {
        "light"
    };
    filter_snapshot(h, cx, &format!("search-cell-{theme}"));

    // Exercise the real session boundary with a pending query and a previous
    // result. A delayed worker must not resurrect the input or excerpts.
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "метеостанция", &["sheet"]).await;
    set_global_query(h, cx, "Шкипер");
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "search on lock", |v| v.access.frozen.is_some()).await;
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    h.update(cx, |v, _, _| {
        assert!(v.search.check_clean());
        assert!(v.access.leases.is_empty());
        assert_eq!(v.search_return.check_line(), None);
    })
    .unwrap();
}
