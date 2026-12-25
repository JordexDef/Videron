// Feed the same absolute client coordinates that the Win32 hook hands off
// to the UI thread, then inspect the persisted board in another process.
async fn contact_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage == "contact-dark");
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    if stage != "contact-reopen" {
        map_pen(h, cx).await;
    }
    h.update(cx, |v, w, cx| {
        v.act(Action::Browse(Browse::Note(0, 0)), w, cx)
    })
    .unwrap();
    wait_for(h, cx, "contact board", |v| v.preview.is_some()).await;
    draw(h, cx);
    let elements = |cx: &mut AsyncApp| editor_doc(h, cx)[0]["board"]["elements"].clone();
    let check = |cx: &mut AsyncApp| {
        let result = elements(cx);
        assert_eq!(result.as_array().unwrap().len(), 2);
        assert_eq!(result[0]["type"], "pen");
        let p = result[0]["pressures"].as_array().unwrap();
        assert_eq!(p.len(), result[0]["points"].as_array().unwrap().len());
        assert_eq!(p.len(), 61);
        assert!(p[0].as_f64().unwrap() < 0.2 && p[30].as_f64().unwrap() > 0.9);
        assert_eq!(result[1]["type"], "pen");
        assert!(
            result[1].get("pressures").is_none(),
            "regular mouse keeps simulated width"
        );
    };
    if stage == "contact-reopen" {
        check(cx);
        return;
    }
    let project = |cx: &mut AsyncApp, x, y| {
        h.update(cx, |v, _, cx| {
            pos(v
                .editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_canvas_screen(p(x, y)))
        })
        .unwrap()
    };
    let center = project(cx, 0., 0.);
    let at = |x, y| (center.x + x, center.y + y);
    let input = |cx: &mut AsyncApp, id, phase, x, y, pressure| {
        crate::pen_input::inject(h, cx, id, phase, at(x, y), pressure);
        draw(h, cx);
    };
    let pinch = |cx: &mut AsyncApp, phase, delta| {
        let event = PlatformInput::Pinch(PinchEvent {
            position: point(px(center.x + 50.), px(center.y + 25.)),
            phase,
            delta,
            modifiers: Modifiers::default(),
        });
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let initial = elements(cx);
    press(h, cx, "p");
    input(cx, 7, "down", -100., -40., Some(0.125));
    input(cx, 7, "move", 10., 5., Some(0.625));
    input(cx, 7, "cancel", 10., 5., Some(0.625));
    input(cx, 7, "up", 10., 5., Some(0.));
    assert_eq!(elements(cx), initial, "lost capture");
    input(cx, 8, "down", -100., -36., Some(0.25));
    input(cx, 8, "move", -60., -24., Some(0.625));
    h.update(cx, crate::pen_input::abort).unwrap();
    input(cx, 8, "up", 50., 42., Some(0.));
    assert_eq!(
        elements(cx),
        initial,
        "inactive window must discard pending ink"
    );
    input(cx, 9, "down", -110., -25., None);
    input(cx, 9, "move", -50., 0., None);
    input(cx, 10, "down", 50., 0., None);
    input(cx, 10, "move", 150., 0., None);
    assert!((project(cx, 0., 0.) - center - p(50., 0.)).norm2() < 0.1);
    assert!((project(cx, 100., 0.) - center - p(250., 0.)).norm2() < 0.1);
    input(cx, 9, "up", -50., 0., None);
    input(cx, 10, "move", 200., 50., None);
    input(cx, 10, "up", 200., 50., None);
    assert_eq!(elements(cx), initial, "no ink from a pinch");
    let before = project(cx, 20., 10.);
    pinch(cx, TouchPhase::Started, 0.);
    pinch(cx, TouchPhase::Moved, 0.5);
    pinch(cx, TouchPhase::Ended, 0.);
    let anchor = center + p(50., 25.);
    assert!(
        (project(cx, 20., 10.) - anchor - (before - anchor) * 1.5).norm2() < 0.1,
        "trackpad pinch must keep the focus point"
    );
    press(h, cx, "f");
    press(h, cx, "p");
    for i in 0..=60 {
        let t = i as f32 / 60.;
        let x = 520. * t - 260.;
        let y = 60. * (t * std::f32::consts::TAU * 1.25).sin() - 36.;
        let force = 0.125 + 0.875 * (1. - (2. * t - 1.).abs());
        let phase = match i {
            0 => "down",
            60 => "up",
            _ => "move",
        };
        input(cx, 12, phase, x, y, Some(force));
        if i == 12 {
            input(cx, 15, "down", 30., 150., None);
            input(cx, 15, "move", 35., 170., None);
            input(cx, 15, "up", 40., 185., None);
        }
    }
    let written = elements(cx);
    assert_eq!(
        written.as_array().unwrap().len(),
        1,
        "one stroke despite palm contact"
    );
    press(h, cx, "ctrl-z");
    assert_eq!(elements(cx), initial);
    press(h, cx, "ctrl-y");
    assert_eq!(elements(cx), written);
    press(h, cx, "p");
    drag(h, cx, at(-220., 105.), at(220., 105.));
    check(cx);
    press(h, cx, "escape");
    if stage == "contact-light" {
        capture(h, cx, "canvas-pressure").await;
    }
    wait_for(h, cx, "pressure saved", |v| v.io.auto.saved()).await;
}
