//! Keyboard phase of --measure. Send input only to the hidden GPUI window.
use super::*;
use std::time::Instant;
use videron_map::save_layout::Layout;

pub(super) fn run(
    h: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    redraw: impl Fn(&mut AsyncApp) -> f64,
) {
    let any = AnyWindowHandle::from(h);
    let press = |key: &'static str, cx: &mut AsyncApp| {
        let event = PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke::parse(key).unwrap(),
            is_held: false,
            prefer_character_input: false,
        });
        let start = Instant::now();
        any.update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        let input = start.elapsed().as_secs_f64() * 1000.;
        redraw(cx);
        [input, start.elapsed().as_secs_f64() * 1000.]
    };
    h.update(cx, |v, w, cx| {
        assert_eq!(v.scene().nodes.len(), 10_000);
        assert!(v.explorer.rows.len() >= 10_000);
        v.focus.focus(w, cx);
    })
    .unwrap();
    redraw(cx);
    let mut samples: [Vec<f64>; 15] = std::array::from_fn(|_| Vec::with_capacity(60));
    for pass in 0..70 {
        for i in 0..2 {
            let times = press("f1", cx);
            h.read_with(cx, |v, _| {
                assert_eq!(v.library.help.is_some(), i == 0);
                assert_eq!(v.access.menu, i == 0);
            })
            .unwrap();
            if pass >= 10 {
                samples[2 * i].push(times[0]);
                samples[2 * i + 1].push(times[1]);
            }
        }
    }

    press("ctrl-shift-e", cx);
    press("home", cx);
    for pass in 0..70 {
        let [input, total] = press("down", cx);
        h.read_with(cx, |v, _| assert!(v.explorer.tree_focused(pass + 1)))
            .unwrap();
        if pass >= 10 {
            samples[4].push(input);
            samples[5].push(total);
        }
    }
    press("escape", cx);
    h.read_with(cx, |v, cx| {
        assert!(v.explorer.tree_cursor.is_none());
        // The same session guard runs for keyboard and pointer input.
        // Batch tiny samples to avoid reading the timer for each call.
        for pass in 0..70 {
            let start = Instant::now();
            for _ in 0..10_000 {
                assert!(crate::session::user_activity(cx));
            }
            if pass >= 10 {
                samples[6].push(start.elapsed().as_secs_f64() * 1000.);
            }
        }
        // The layout snapshot and full unchanged comparison in freeze() run
        // on the UI thread. Keep these separate from disk and OS latency.
        let maps = &v.maps[FOLDERS..];
        let saved = Layout::capture(maps);
        for pass in 0..70 {
            let start = Instant::now();
            let current = Layout::capture(maps);
            let capture = start.elapsed().as_secs_f64() * 1000.;
            let start = Instant::now();
            assert!(current == saved);
            if pass >= 10 {
                samples[7].push(capture);
                samples[8].push(start.elapsed().as_secs_f64() * 1000.);
            }
        }
    })
    .unwrap();
    // Keep this last: status and grid memberships belong to the synthetic map.
    h.update(cx, |v, w, cx| {
        for (i, n) in v.maps[FOLDERS].scene.nodes.iter_mut().enumerate() {
            n.pinned = i % 5 == 0;
        }
        v.sync_explorer(true);
        v.focus.focus(w, cx);
    })
    .unwrap();
    redraw(cx);
    for pass in 0..70 {
        for (slot, key) in ["ctrl-3", "ctrl-4", "ctrl-1"].into_iter().enumerate() {
            let [input, total] = press(key, cx);
            h.read_with(cx, |v, _| {
                assert_eq!(v.listing(), slot != 2);
                if slot != 2 {
                    assert_eq!(
                        v.explorer.entries.len(),
                        if slot == 0 { 10_000 } else { 2_000 }
                    );
                }
            })
            .unwrap();
            if pass >= 10 {
                samples[9 + slot * 2].push(input);
                samples[10 + slot * 2].push(total);
            }
        }
    }
    for (name, mut times) in [
        "keyboard help open",
        "keyboard help open to draw",
        "keyboard help close",
        "keyboard help close to draw",
        "keyboard tree down",
        "keyboard tree down to draw",
        "session input guard 10000",
        "session layout capture",
        "session layout compare",
        "collection all",
        "collection all to draw",
        "collection pinned",
        "collection pinned to draw",
        "collection map",
        "collection map to draw",
    ]
    .into_iter()
    .zip(samples)
    {
        times.sort_by(f64::total_cmp);
        println!(
            "{name} ms p50 {:.5} p95 {:.5} max {:.5}",
            (times[29] + times[30]) * 0.5,
            times[56],
            times[59]
        );
    }
}
