// Appended to the disposable copy of src/checks.rs. Reproduce the displaced
// camera sweep from measure(), omitting unrelated workloads and idle periods.
pub(super) fn atlas_probe(handle: WindowHandle<MapView>, cx: &mut AsyncApp) {
    use gpui_renderer_d3d11::atlas_probe as probe;
    use std::time::{Duration, Instant};
    let runs = std::env::var("VD_ATLAS_RUNS").unwrap().parse::<usize>().unwrap();
    assert!((1..=30).contains(&runs));
    let any = AnyWindowHandle::from(handle);
    let redraw = |cx: &mut AsyncApp| {
        any.update(cx, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        })
        .unwrap();
    };
    let (camera, position) = handle
        .update(cx, |v, w, cx| {
            v.dark = Some(true);
            assert_eq!(viewport(w), p(1220., 736.));
            v.act(Action::Scene(1), w, cx);
            displace(v.scene_mut());
            v.links = true;
            v.grid = true;
            v.act(Action::Fit, w, cx);
            assert_eq!(v.scene().nodes.len(), 10_000);
            let center = v.center(w);
            (v.scene().camera, point(px(center.x), px(center.y)))
        })
        .unwrap();
    let mut trace = Vec::with_capacity(runs * 60);
    for pass in 1..=runs {
        handle.update(cx, |v, _, _| v.scene_mut().camera = camera).unwrap();
        redraw(cx);
        probe::take();
        let mut expected = camera;
        for i in 0..70 {
            let event = PlatformInput::Scroll(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(2.4))),
                ..Default::default()
            });
            crate::draw::begin_sample();
            let start = Instant::now();
            any.update(cx, |_, w, cx| w.dispatch_event(event, cx)).unwrap();
            redraw(cx);
            let elapsed = start.elapsed();
            let [_, _, _, _, raster, submit] = crate::draw::end_sample();
            let s = probe::take();
            expected.wheel(Pos::default(), p(0., -2.4), false);
            assert_eq!(handle.read_with(cx, |v, _| v.scene().camera).unwrap(), expected);
            if i >= 10 {
                assert!(s.submits > 0 && s.uploads == s.submits && s.bytes > 0);
                trace.push((pass, i - 9, elapsed, raster, submit, s));
            }
        }
    }
    let ms = |d: Duration| d.as_secs_f64() * 1000.;
    for (pass, frame, time, raster, submit, s) in trace {
        println!(
            "atlas,{pass},{frame},{:.6},{raster:.6},{submit:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{},{},{},{}",
            ms(time), ms(s.locks), ms(s.allocate), ms(s.create), ms(s.view), ms(s.upload),
            s.cycles, s.uploads, s.dedicated, s.bytes,
        );
    }
}
