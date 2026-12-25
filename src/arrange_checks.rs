fn arrangement_snapshot(v: &MapView) -> Vec<Pos> {
    let map = &v.maps[v.idx];
    assert_eq!(map.id, "shoot");
    map.scene
        .nodes
        .iter()
        .map(|n| n.pos)
        .chain(map.markers.iter().map(|m| m.pos))
        .collect()
}

async fn arrange_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::folder_layout::{self, Mode};
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    let at = h
        .update(cx, |v, w, _| {
            let map = &v.maps[FOLDERS];
            let pos = v.center(w) + map.scene.camera.screen(map.markers[0].pos);
            (pos.x, pos.y)
        })
        .unwrap();
    let snapshot = |cx: &mut AsyncApp| h.update(cx, |v, _, _| arrangement_snapshot(v)).unwrap();
    let button = |cx: &mut AsyncApp| {
        draw(h, cx);
        let at = h
            .update(cx, |v, w, _| {
                let half = v.extent(w) * 0.5;
                v.center(w) + p(half.x - 212., 86. - half.y)
            })
            .unwrap();
        click(h, cx, at.x, at.y);
        draw(h, cx);
    };
    if stage.starts_with("arrange-reopen-") {
        let row = batch_row(h, cx, "shoot", false);
        click(h, cx, row.0, row.1);
        draw(h, cx);
        h.update(cx, |v, _, _| {
            assert!(!v.board.can_undo());
            assert!(v.maps[v.idx].layout_prepared);
            assert!(folder_layout::plan(&v.maps[v.idx], Mode::Arrange).is_empty());
        })
        .unwrap();
        return;
    }
    click(h, cx, at.0, at.1);
    draw(h, cx);
    let before=snapshot(cx);
    let at=h.update(cx,|v,w,_|{
        assert!(v.show_tiles() && !v.board.can_undo());
        assert_eq!(before[0],before[1],"tiles must never repair stacks");
        v.center(w)-v.extent(w)*0.5+p(123.,30.)
    }).unwrap();
    click(h,cx,at.x,at.y);
    draw(h,cx);
    let separated = snapshot(cx);
    assert_ne!(separated[0], separated[1]);
    assert_ne!(separated[1], separated[2]);
    assert_eq!(separated[3], p(-380., 25.));
    press(h, cx, "ctrl-z");
    let original = snapshot(cx);
    assert_eq!(original[0], original[1]);
    assert_eq!(original[0], original[2]);
    h.update(cx, |v, _, _| {
        assert!(v.explorer.pane.open && v.maps[v.idx].layout_prepared);
        assert!(!v.board.can_undo());
    })
    .unwrap();
    if dark {
        capture(h, cx, "folder-stack").await;
    }
    button(cx);
    assert_eq!(snapshot(cx), separated, "manual separation");
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), original);
    press(h, cx, "ctrl-y");
    assert_eq!(snapshot(cx), separated);
    button(cx);
    let rows = snapshot(cx);
    assert_ne!(rows, separated, "arrange button");
    let reading_order = |i: usize, j: usize| (rows[i].y, rows[i].x) < (rows[j].y, rows[j].x);
    assert!(
        reading_order(7, 6) && reading_order(6, 1) && reading_order(1, 0),
        "{rows:?}"
    );
    if dark {
        capture(h, cx, "folder-rows").await;
    }
    // A competing edit must be explained without moving the other items,
    // consuming the undo step, or reporting that the layout was restored.
    h.update(cx, |v, w, cx| {
        let changed = (0..v.maps[v.idx].scene.nodes.len())
            .find(|&i| rows[i] != separated[i]).unwrap();
        let revision = v.board.revision();
        v.maps[v.idx].scene.nodes[changed].pos.x += 13.;
        let competing = arrangement_snapshot(v);
        v.map_history(false, w, cx);
        assert_eq!(v.notice, Some(note_delete::STALE_UNDO));
        assert_eq!(arrangement_snapshot(v), competing);
        assert!(v.board.undo_conflict().is_some() && v.board.can_undo());
        assert_eq!(v.board.revision(), revision);
        v.maps[v.idx].scene.nodes[changed].pos = rows[changed];
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    assert_eq!(
        snapshot(cx),
        separated,
        "folder markers and notes undo together"
    );
    press(h, cx, "ctrl-y");
    assert_eq!(snapshot(cx), rows);
    h.update(cx, |v, w, cx| {
        v.act(Action::Browse(Browse::Dock(v.idx - FOLDERS, 0)), w, cx);
        assert!(!v.explorer.pane.open);
    })
    .unwrap();
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), separated);
    button(cx);
    assert_eq!(snapshot(cx), rows, "arrange from tab");
    let rev = h.update(cx, |v, _, _| v.board.revision()).unwrap();
    button(cx);
    h.update(cx, |v, _, _| {
        assert_eq!(v.board.revision(), rev, "repeat is a no-op")
    })
    .unwrap();
    if dark {
        capture(h, cx, "folder-arranged-tab").await;
    }
    wait_for(h, cx, "saved folder arrangement", |v| v.io.auto.saved()).await;
}
