// Compiled into checks.rs only in the temporary profiling build.
pub(super) async fn display_probe(handle: WindowHandle<MapView>, cx: &mut AsyncApp) {
    use gpui_renderer_d3d11::display_probe as probe;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::time::Duration;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_TOP, IsWindowVisible, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
    };
    let any = AnyWindowHandle::from(handle);
    let redraw = |cx: &mut AsyncApp| {
        any.update(cx, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        })
        .unwrap();
    };
    let prepare = |cx: &mut AsyncApp, large: bool| {
        handle
            .update(cx, |v, w, cx| {
                v.dark = Some(true);
                v.act(Action::Scene(usize::from(large)), w, cx);
                if large {
                    displace(v.scene_mut());
                }
                v.links = true;
                v.grid = true;
                v.act(Action::Fit, w, cx);
                let scene = v.scene();
                let center = v.center(w);
                (scene.nodes.len(), point(px(center.x), px(center.y)))
            })
            .unwrap()
    };
    prepare(cx, false);
    redraw(cx);
    handle
        .update(cx, |_, w, _| {
            let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(w).unwrap().as_raw()
            else {
                panic!("requires Win32")
            };
            // One non-activating temporary test window. No capture, other windows
            // or real user input. Do not change global display settings.
            let hwnd = raw.hwnd.get() as windows_sys::Win32::Foundation::HWND;
            unsafe {
                assert_ne!(
                    SetWindowPos(
                        hwnd,
                        HWND_TOP,
                        50,
                        50,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW
                    ),
                    0
                );
                assert_ne!(IsWindowVisible(hwnd), 0);
            }
        })
        .unwrap();
    let hz = probe::frequency();
    let mut measurements = vec![];
    for large in [false, true] {
        let (nodes, position) = prepare(cx, large);
        redraw(cx);
        cx.background_executor()
            .timer(Duration::from_millis(180))
            .await;
        for i in 0..34 {
            let zoom = handle.read_with(cx, |v, _| v.scene().camera.zoom).unwrap();
            let event = PlatformInput::Scroll(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(2.4))),
                ..Default::default()
            });
            let before = probe::now();
            any.update(cx, |_, w, cx| w.dispatch_event(event, cx))
                .unwrap();
            redraw(cx);
            let drawn = probe::now();
            let end_zoom = handle.read_with(cx, |v, _| v.scene().camera.zoom).unwrap();
            assert!(end_zoom > zoom, "scroll did not update camera");
            probe::arm();
            let sample = loop {
                cx.background_executor()
                    .timer(Duration::from_millis(2))
                    .await;
                if let Some(s) = probe::poll(probe::now() - drawn > hz / 6) {
                    break s;
                }
            };
            let unsupported = sample.error != 0 || sample.id == 0;
            measurements.push((nodes, i, before, drawn, sample));
            if i >= 3 && unsupported {
                break;
            }
        }
    }
    for (nodes, i, before, drawn, s) in measurements {
        println!(
            "display,{nodes},{i},{hz},{before},{drawn},{},{},{},{},{},{},{},{},{},{}",
            s.before,
            s.after,
            s.id,
            s.status,
            s.count,
            s.refresh,
            s.sync_refresh,
            s.sync,
            s.observed,
            s.error
        );
    }
}
