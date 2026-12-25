// Pan and zoom without editing anything. The camera must outlive the 12-view
// cache even when a parked document has neither an undo nor a redo step.
async fn canvas_navigation(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        cx.notify();
    })
    .unwrap();
    let camera = |cx: &mut AsyncApp| {
        draw(h, cx);
        h.update(cx, |v, _, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            assert!(ed.is_canvas());
            assert!(!ed.doc.can_undo(false) && !ed.doc.can_undo(true));
            ed.canvas_position()
                .expect("canvas has completed its first paint")
        })
        .unwrap()
    };
    visit_undo_note(h, cx, "board");
    let before = editor_doc(h, cx);
    let initial = camera(cx);
    let center = h
        .update(cx, |v, _, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_surface()
                .center()
        })
        .unwrap();
    let (x, y) = (f32::from(center.x), f32::from(center.y));
    press(h, cx, "ctrl-=");
    press(h, cx, "h");
    drag(h, cx, (x, y), (x + 71., y - 53.));
    press(h, cx, "v");
    let manual = camera(cx);
    assert!(manual[2] > initial[2]);
    assert!(manual[0] < initial[0] && manual[1] > initial[1]);
    visit_undo_note(h, cx, "extra-0");
    visit_undo_note(h, cx, "board");
    assert_eq!(camera(cx), manual);
    for i in 0..13 {
        visit_undo_note(h, cx, &format!("extra-{i}"));
    }
    visit_undo_note(h, cx, "board");
    assert_eq!(camera(cx), manual, "uncached canvas was fit again");
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    if h.update(cx, |v, _, _| {
        v.maps[FOLDERS].scene.nodes.iter().any(|n| n.id == "board")
    })
    .unwrap()
    {
        visit_undo_note(h, cx, "board");
        assert_ne!(
            camera(cx),
            manual,
            "same ID in another project inherited the camera"
        );
        press(h, cx, "ctrl-=");
    }
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    visit_undo_note(h, cx, "board");
    assert_eq!(
        camera(cx),
        manual,
        "camera changed after switching workspaces"
    );
    press(h, cx, "f");
    assert_eq!(
        camera(cx),
        initial,
        "explicit fit should override the restored position"
    );
    assert_eq!(editor_doc(h, cx), before);
}
