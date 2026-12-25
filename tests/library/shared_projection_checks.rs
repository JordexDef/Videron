// Use the native input and its actual selection. A freshly created input
// with the same text would lose composition, caret and query undo.
fn select_shared_query(h: WindowRef, cx: &mut AsyncApp) -> EntityId {
    press(h, cx, "ctrl-a");
    h.read_with(cx, |v, _| v.search.check_input().entity_id())
        .unwrap()
}

fn assert_shared_query(h: WindowRef, cx: &mut AsyncApp, id: EntityId, text: &str) {
    h.update(cx, |v, w, cx| {
        assert!(v.search.open && !v.access.menu && v.io.dialog.is_none());
        let input = v.search.check_input();
        assert_eq!(input.entity_id(), id);
        let field = input.read(cx);
        assert!(field.focus_handle(cx).is_focused(w));
        assert_eq!(field.as_str(), text);
        assert_eq!(field.selection_bytes(), 0..text.len());
        assert_eq!(v.search.check_error(), None);
    })
    .unwrap();
}

// Each writer opens the shared space independently, publishing normal
// history records. The window has to discover and reconcile those records.
fn peer_update(
    path: &std::path::Path,
    deleted: Option<&str>,
    edit: impl FnOnce(&mut videron_map::storage::Store),
) {
    use videron_map::{save_layout::Layout, storage::Store};
    let mut peer = Store::open(path, None).unwrap();
    if let Some(id) = deleted {
        peer.file
            .board
            .delete_notes(&mut peer.file.maps, 0, &[id.to_owned()], &mut peer.store)
            .unwrap();
    }
    edit(&mut peer.store);
    peer.store.save(&Layout::capture(&peer.file.maps)).unwrap();
}

async fn receive_shared_change(
    h: WindowRef,
    cx: &mut AsyncApp,
    ready: impl Fn(&videron_map::storage::Store) -> bool,
) {
    h.update(cx, |v, _, cx| v.check_folder(false, None, cx))
        .unwrap();
    wait_for(h, cx, "automatic shared revision", |v| {
        assert_eq!(v.io.shared.error, None);
        assert!(v.io.shared.conflict.is_none());
        v.io.shared.ready && ready(v.io.store.as_ref().unwrap())
    })
    .await;
}

async fn shared_search_checks(
    h: WindowRef,
    cx: &mut AsyncApp,
    stage: &str,
    path: &std::path::Path,
) {
    h.update(cx, |v, w, cx| v.open_target("end", w, cx))
        .unwrap();
    draw(h, cx);
    let original = editor_doc(h, cx);
    editor_text(h, cx, "Запись. ");
    let edited = editor_doc(h, cx);
    assert_ne!(original, edited);
    wait_for(h, cx, "save before search", |v| v.io.auto.saved()).await;
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "Альбом", &["other"]).await;
    global_query(h, cx, "Маяк", &["start", "middle", "end"]).await;
    click_filter(h, cx, "toggle");
    filtered(h, cx, "field-title", &["start", "middle"]).await;
    press(h, cx, "down");
    let input = select_shared_query(h, cx);
    assert_shared_query(h, cx, input, "Маяк");
    // Both the highlighted row and the underlying map node move from 1 to 0.
    peer_update(path, Some("start"), |s| {
        s.rename("other", None, "Новый маяк").unwrap()
    });
    receive_shared_change(h, cx, |s| s.public_note("start").is_none()).await;
    assert_eq!(global_hits(h, cx).await, ["middle", "other"]);
    assert_shared_query(h, cx, input, "Маяк");
    h.read_with(cx, |v, _| {
        assert_eq!(v.search.check_selected(), Some("middle"));
        assert_eq!(v.preview_id(), Some("end"));
        assert_eq!(v.scene().nodes[0].id, "middle");
    })
    .unwrap();
    assert_eq!(editor_doc(h, cx), edited);
    // Move the selection back down with an exact title match. Merely
    // resetting the cursor to the first result must fail this check.
    peer_update(path, None, |s| s.rename("other", None, "Маяк").unwrap());
    receive_shared_change(h, cx, |s| s.public_title("other") == Some("Маяк")).await;
    assert_eq!(global_hits(h, cx).await, ["other", "middle"]);
    assert_shared_query(h, cx, input, "Маяк");
    h.read_with(cx, |v, _| {
        assert_eq!(v.search.check_selected(), Some("middle"))
    })
    .unwrap();
    filter_snapshot(h, cx, stage);
    press(h, cx, "ctrl-z");
    assert!(global_hits(h, cx).await.is_empty());
    h.read_with(cx, |v, cx| {
        assert_eq!(v.search.check_input().read(cx).as_str(), "Альбом");
    })
    .unwrap();
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert_eq!(
        editor_doc(h, cx),
        original,
        "lost the underlying editor history"
    );
    wait_for(h, cx, "publish editor undo", |v| v.io.auto.saved()).await;

    // A temporary map must re-run the query on the replacement store and
    // still return to the original note after the peer removes a match.
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "Маяк", &["other", "middle", "end"]).await;
    click_filter(h, cx, "toggle");
    filtered(h, cx, "field-title", &["other", "middle"]).await;
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 2).await;
    for (title, matched, sliced) in [
        ("Снимки", false, false),
        ("Маяк на скале", true, true),
        ("Фотографии", false, true),
    ] {
        if sliced {
            h.update(cx, |v, _, _| v.check_map_without_worker())
                .unwrap();
        }
        peer_update(path, None, |s| s.rename("other", None, title).unwrap());
        receive_shared_change(h, cx, |s| s.public_title("other") == Some(title)).await;
        wait_for(h, cx, "remote refresh of map highlights", |v| {
            v.map_search_count() == 1 + usize::from(matched) && v.map_search_match(FOLDERS, 0)
        })
        .await;
        h.read_with(cx, |v, _| {
            // The middle hit and the end miss stayed public and unchanged. Only
            // the renamed record needs to be searched again on the new store.
            assert_eq!(v.map_search_scanned(), Some(1), "peer title: {title}");
            let other = v
                .scene()
                .nodes
                .iter()
                .position(|node| node.id == "other")
                .unwrap();
            assert_eq!(v.map_search_match(FOLDERS, other), matched);
            if sliced {
                assert!(v.check_map_yields() >= 3, "did not yield between map rows");
            }
        })
        .unwrap();
    }
    press(h, cx, "escape");
    assert_eq!(editor_doc(h, cx), original);

    // Type a competing local title before the next timer tick. Wait for
    // automatic comparison with the popup still active, then choose locally.
    peer_update(path, None, |s| {
        s.rename("end", None, "Общий дневник").unwrap()
    });
    let disk = std::fs::read(path).unwrap();
    editor_title(h, cx, "Мой дневник");
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "Мой дневник", &["end"]).await;
    let input = select_shared_query(h, cx);
    wait_for(h, cx, "pending comparison behind search", |v| {
        assert!(v.search.open && !v.access.menu);
        v.io.shared
            .conflict
            .as_ref()
            .is_some_and(|c| c.key == "note:end")
    })
    .await;
    assert_shared_query(h, cx, input, "Мой дневник");
    assert_eq!(std::fs::read(path).unwrap(), disk);
    filter_snapshot(h, cx, &format!("{stage}-conflict"));
    press(h, cx, "escape");
    menu(h, cx);
    catalog(h, cx, Catalog::Sync);
    catalog(h, cx, Catalog::SyncChoose(false));
    wait_for(h, cx, "explicit local choice after search", |v| {
        !v.access.menu && v.io.shared.ready && v.io.shared.conflict.is_none()
    })
    .await;
}

async fn shared_routes_checks(
    h: WindowRef,
    cx: &mut AsyncApp,
    stage: &str,
    path: &std::path::Path,
) {
    use crate::map_routes::Cmd;
    let original = h
        .update(cx, |v, w, cx| {
            v.scene_mut().camera = videron_map::Camera {
                center: p(-12., 22.),
                zoom: 1.08,
            };
            v.route_cmd(Cmd::List, w, cx);
            let camera = v.scene().camera;
            v.route_cmd(Cmd::Play(1), w, cx);
            camera
        })
        .unwrap();
    route_arrival(h, cx, 0, 3, "start", 0).await;
    press(h, cx, "right");
    route_arrival(h, cx, 1, 3, "middle", 0).await;
    // The catalog index changes too. The next raw position points at a
    // missing note and must be skipped before displaying the next card.
    peer_update(path, Some("middle"), |s| s.delete_route("short").unwrap());
    receive_shared_change(h, cx, |s| s.public_note("middle").is_none()).await;
    route_arrival(h, cx, 3, 2, "end", 0).await;
    filter_snapshot(h, cx, stage);
    peer_update(path, Some("end"), |_| {});
    receive_shared_change(h, cx, |s| s.public_note("end").is_none()).await;
    route_arrival(h, cx, 0, 1, "start", 0).await;
    peer_update(path, Some("start"), |_| {});
    receive_shared_change(h, cx, |s| s.public_note("start").is_none()).await;
    route_return(h, cx, original).await;
}

async fn begin_live_search(h: WindowRef, cx: &mut AsyncApp, query: &str) -> EntityId {
    press(h, cx, "ctrl-k");
    global_query(h, cx, query, &[]).await;
    select_shared_query(h, cx)
}

async fn verify_live_search(h: WindowRef, cx: &mut AsyncApp, input: EntityId, query: &str) {
    let note = h
        .read_with(cx, |v, _| v.maps[FOLDERS].scene.nodes[0].id.clone())
        .unwrap();
    assert_eq!(global_hits(h, cx).await, [note]);
    assert_shared_query(h, cx, input, query);
    press(h, cx, "escape");
}
