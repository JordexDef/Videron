// GPUI integration. The launch fixture has a CSV and an ordinary note.
// Jumping between passages must neither choose a version nor publish it.
async fn compare_details(h: WindowRef, cx: &mut AsyncApp, theme: &str, path: &std::path::Path) {
    use serde_json::json;
    use videron_map::{save_layout::Layout, storage::Store};
    let modify = |s: &mut Store, remote: bool| {
        let amount = if remote { "840" } else { "720" };
        let mut text = String::from("name,cost\n");
        for i in 1..=8 {
            text.push_str(&format!("Печать {i},{amount}\n"));
            text.push_str(&"Бумага,105\n".repeat(900));
        }
        s.edit_data_with_header("p", None, "Смета", "csv", text, remote)
            .unwrap();
        let card = json!({"id":"card","type":"rect","x":0,"y":0,"w":216,"h":105,
            "fill":"#8ca9d9","stroke":"#365c94","rounded":true,"label":"Макет"});
        let circle = json!({"id":"circle","type":"ellipse","x":145,"y":35,"w":129,"h":129,
            "fill":"#f2b485","stroke":"#bd7338","label":"Печать"});
        let mut objects = vec![card, circle];
        if remote {
            objects.reverse();
        }
        objects.push(
            json!({"id":"sheet","type":"table","name":"Смета","x":310,"y":0,
            "w":205,"h":160,"rows":3,"cols":2,"cells":{"A1":"Тираж","B1":amount}}),
        );
        s.edit_note(
            "q",
            "Слои печатного макета",
            &[json!({"type":"drawing",
            "board":{"version":2,"elements":objects}})],
        )
        .unwrap();
    };
    let mut peer = Store::open(path, None).unwrap();
    modify(&mut peer.store, true);
    peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
    let disk = std::fs::read(path).unwrap();
    h.update(cx, |v, _, cx| {
        modify(v.io.store.as_mut().unwrap(), false);
        v.check_folder(true, None, cx)
    })
    .unwrap();
    wait_for(h, cx, "public data conflict", |v| {
        assert_eq!(v.io.shared.error, None);
        v.io.shared
            .conflict
            .as_ref()
            .is_some_and(|c| c.key == "note:p" && c.count == 2)
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    cx.background_executor()
        .timer(Duration::from_millis(220))
        .await;
    let check = |cx: &mut AsyncApp, index: usize| {
        draw(h, cx);
        h.read_with(cx, |v, _| {
            let state = &v.io.shared;
            let c = state.conflict.as_ref().unwrap();
            assert_eq!(c.selected(), None);
            assert_eq!(c.position(), 0);
            let d = &c.comparison;
            assert_eq!(d.cursor, index);
            assert_eq!(d.rows.len(), 9, "{d:?}");
            assert_eq!(d.rows[8].label, "Первая строка — заголовки");
            if index < 8 {
                assert_eq!(d.rows[index].at, format!("#{}", 2 + 901 * index));
            }
            if index == 8 {
                assert!(state.comparison_scroll.offset().y < px(0.));
            }
            if index == 0 {
                assert_eq!(state.comparison_scroll.offset().y, px(0.));
            }
        })
        .unwrap();
    };
    check(cx, 0);
    click_filter(h, cx, "sync-diff-next");
    check(cx, 1);
    click_filter(h, cx, "sync-diff-prev");
    check(cx, 0);
    click_filter(h, cx, "sync-diff-prev");
    check(cx, 8);
    filter_snapshot(h, cx, &format!("shared-details-data-{theme}"));
    click_filter(h, cx, "sync-diff-next");
    check(cx, 0);
    assert_eq!(std::fs::read(path).unwrap(), disk);
    click_filter(h, cx, "sync-local");
    click_filter(h, cx, "sync-confirm");
    wait_for(h, cx, "paired layer previews", |v| {
        v.io.shared
            .conflict
            .as_ref()
            .is_some_and(|c| c.key == "note:q" && c.position() == 1)
    })
    .await;
    filter_snapshot(h, cx, &format!("shared-details-board-{theme}"));
    h.read_with(cx, |v, _| {
        let state = &v.io.shared;
        let c = state.conflict.as_ref().unwrap();
        let d = &c.comparison;
        assert_eq!(d.cursor, 0);
        assert_eq!(d.rows[0].label, "Порядок слоёв изменён");
        assert!(d.rows.iter().any(|r| r.at.ends_with("B1")));
        assert!(d.previews[0].drawings.iter().all(Option::is_some));
        assert_eq!(state.comparison_scroll.offset().y, px(0.));
        assert_eq!(c.selected(), None);
    })
    .unwrap();
    click_filter(h, cx, "sync-later");
    assert_eq!(std::fs::read(path).unwrap(), disk);
}
