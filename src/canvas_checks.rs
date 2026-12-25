// Real pointer and keyboard input against a freshly opened, empty canvas.
// Coordinates are relative to the live viewport, independent of the tab strip.
async fn board_ink(h: WindowRef, cx: &mut AsyncApp) {
    use videron_map::canvas_model::group_members;
    draw(h, cx);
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
    let at = |x: f32, y: f32| (f32::from(center.x) + x, f32::from(center.y) + y);
    let snapshot = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"].clone();
    assert_eq!(snapshot(cx)["elements"].as_array().unwrap().len(), 0);

    press(h, cx, "r");
    drag(h, cx, at(-260., -36.), at(-180., 24.));
    let before = snapshot(cx);
    drag_modified(h,cx,at(-220.,0.),at(-110.,40.),Modifiers{alt:true,..Default::default()});
    let copied=snapshot(cx);
    assert_eq!(copied["elements"].as_array().unwrap().len(),2);
    assert_eq!(copied["elements"][0],before["elements"][0]);
    press(h,cx,"ctrl-z");
    assert_eq!(snapshot(cx),before);
    drag(h,cx,at(-210.,0.),at(-210.,0.));
    assert_eq!(before["elements"][0]["type"], "rect");
    drag(h, cx, at(-180., 24.), at(-160., 36.));
    let resized = snapshot(cx);
    assert_eq!(resized["elements"][0]["w"].as_f64(), Some(100.));
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), before, "one-step resize undo");
    press(h, cx, "ctrl-y");
    assert_eq!(snapshot(cx), resized);
    drag(h, cx, at(-210., 0.), at(-210., 0.));
    drag(h, cx, at(-210., -61.), at(-149., 0.));
    let angle = snapshot(cx)["elements"][0]["angle"].as_f64().unwrap();
    assert!((angle - 90.).abs() < 0.1, "rotation gesture: {angle}");
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), resized);

    for (key, kind, a, b) in [
        ("d", "diamond", at(-55., -55.), at(55., 55.)),
        ("o", "ellipse", at(160., -36.), at(260., 36.)),
        ("a", "arrow", at(55., 0.), at(160., 0.)),
        ("l", "line", at(-160., 0.), at(-55., 0.)),
    ] {
        press(h, cx, key);
        drag(h, cx, a, b);
        let doc = snapshot(cx);
        assert_eq!(
            doc["elements"].as_array().unwrap().last().unwrap()["type"],
            kind
        );
    }
    let straight = snapshot(cx);
    drag(h, cx, at(-107.5, 0.), at(-107.5, -42.));
    let curved = snapshot(cx);
    assert_eq!(
        curved["elements"][4]["smoothPoints"],
        serde_json::json!([1])
    );
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), straight, "undo the entire bend");
    press(h, cx, "ctrl-y");
    assert_eq!(snapshot(cx), curved);
    press(h, cx, "p");
    drag(h, cx, at(-46., 93.), at(46., 89.));
    let original = snapshot(cx);
    assert_eq!(original["elements"][5]["type"], "pen");
    press(h, cx, "v");
    // All the shapes but the last stroke are inside this rectangle.
    drag(h, cx, at(-290., -90.), at(290., 73.));
    press(h, cx, "ctrl-g");
    let grouped = snapshot(cx);
    assert_eq!(group_members(&grouped, 0), vec![0, 1, 2, 3, 4]);
    drag(h, cx, at(-210., 0.), at(-184., -25.));
    let moved = snapshot(cx);
    for i in 0..5 {
        let start = &grouped["elements"][i];
        let end = &moved["elements"][i];
        assert!((end["x"].as_f64().unwrap() - start["x"].as_f64().unwrap() - 26.).abs() < 0.01);
        assert!((end["y"].as_f64().unwrap() - start["y"].as_f64().unwrap() + 25.).abs() < 0.01);
    }
    assert_eq!(moved["elements"][5], grouped["elements"][5]);
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), grouped, "group move was a single edit");
    press(h, cx, "ctrl-y");
    assert_eq!(snapshot(cx), moved);
    press(h, cx, "ctrl-z");
    drag(h, cx, at(-210., 0.), at(-210., 0.));
    capture(h, cx, "canvas-drawing").await;
    press(h, cx, "ctrl-shift-g");
    assert_eq!(snapshot(cx), original, "ungroup without geometry loss");
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-d");
    let doubled = snapshot(cx);
    assert_eq!(doubled["elements"].as_array().unwrap().len(), 12);
    press(h, cx, "delete");
    assert_eq!(snapshot(cx), original, "only copies deleted");
    press(h, cx, "ctrl-z");
    assert_eq!(snapshot(cx), doubled);
    press(h, cx, "ctrl-y");
    assert_eq!(snapshot(cx), original);
    press(h, cx, "ctrl-a");
    press(h, cx, "delete");
    assert!(snapshot(cx)["elements"].as_array().unwrap().is_empty());
    press(h,cx,"a");
    for (x,y) in [at(-130.,-40.),at(40.,-40.),at(40.,90.)]{click(h,cx,x,y);}
    press(h,cx,"enter");
    assert_eq!(snapshot(cx)["elements"][0]["points"].as_array().unwrap().len(),3);
    press(h,cx,"ctrl-z");
    assert!(snapshot(cx)["elements"].as_array().unwrap().is_empty());
}
