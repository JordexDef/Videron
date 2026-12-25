//! Transition phase of --measure. Reuse the displaced scene, now inside the real
//! library shell. Only the note being opened needs a document on disk.
use super::*;
#[path = "keyboard_bench.rs"]
mod keyboard_bench;
use serde_json::json;
use videron_map::{profile::Profile, storage::Store};

pub(super) async fn run(
    handle: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    redraw: impl Fn(&mut AsyncApp) -> f64,
) {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile::load_in(dir.path()).unwrap();
    let target = handle
        .update(cx, |v, w, _| {
            assert_eq!(v.idx, 1);
            assert!(v.io.store.is_none() && v.library.profile.is_none());
            assert_eq!(
                (v.scene().nodes.len(), v.scene().links.len()),
                (10_000, 19_800)
            );
            let i = 5050; // Middle of the 100 x 100 stress scene.
            let node = &v.scene().nodes[i];
            let block = json!({"type":"paragraph","runs":[{"text":node.plain}]});
            let library = json!({"version":3,"active":"main","spaces":{"main":{
                "areas":[],"notes":[{"id":node.id,"title":node.title,"body":vec![block; 12]}]
            }}});
            std::fs::write(profile.personal(), library.to_string()).unwrap();
            v.io.store = Some(Store::open(profile.personal(), None).unwrap().store);
            v.library.profile = Some(profile);
            v.maps.truncate(FOLDERS + 1);
            v.maps.swap(1, FOLDERS);
            v.board = Board::default();
            v.explorer = Explorer::new(&v.maps[FOLDERS..]);
            v.explorer.tree = true;
            v.navigate(FOLDERS, None);
            v.links = true;
            v.grid = true;
            let size = v.extent(w);
            v.maps[FOLDERS].fit(size);
            v.seen[FOLDERS] = true;
            i
        })
        .unwrap();
    let camera = handle.read_with(cx, |v, _| v.scene().camera).unwrap();
    let draw = |cx: &mut AsyncApp, phase: &str| {
        let ms = redraw(cx);
        handle
            .read_with(cx, |v, _| {
                assert_eq!(v.transition.phase_name(), phase);
                assert_eq!(v.scene().camera, camera);
            })
            .unwrap();
        ms
    };
    // Warm up one complete visit (including the first tab). Each measured
    // visit includes editor attach and detach on its first respective draw.
    let mut samples: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::with_capacity(60));
    for pass in 0..=6 {
        for (slot, phase) in ["opening", "closing", "idle"].into_iter().enumerate() {
            for frame in 0..10 {
                handle
                    .update(cx, |v, w, cx| {
                        if frame == 0 {
                            match slot {
                                0 => {
                                    v.preview = Some(target);
                                    v.start_map_visit(target);
                                }
                                1 => v.act(Action::Close, w, cx),
                                _ => v.transition.unfreeze(),
                            }
                        }
                        if slot < 2 {
                            v.transition.freeze_sample(slot == 0, frame, 10);
                        }
                        cx.notify();
                    })
                    .unwrap();
                let ms = draw(cx, phase);
                if pass != 0 {
                    samples[slot].push(ms);
                }
            }
            if slot < 2 {
                // Finish each phase outside the timing window.
                handle
                    .update(cx, |v, _, _| v.transition.freeze(1000))
                    .unwrap();
                draw(cx, "idle");
            }
        }
    }
    for (name, times) in ["open", "close", "map"].into_iter().zip(samples) {
        report(name, times);
    }
    display_frames(handle, cx, target, draw).await;
    focus_frames(handle, cx, target, &redraw);
    MapView::measure_search_map(handle, cx, &redraw);
    settings_frames(handle, cx, &redraw);
    keyboard_bench::run(handle, cx, &redraw);
    MapView::measure_task_map(handle, cx, &redraw);
    crate::editor::Editor::measure_find(handle, cx, target, redraw).await;
}

// Include key dispatch, editor reflow and the first prepared GPUI frame.
// Never include opening a note or loading its data in a toggle.
fn focus_frames(
    h: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    target: usize,
    draw: impl Fn(&mut AsyncApp) -> f64,
) {
    h.update(cx, |v, w, cx| {
        v.preview = Some(target);
        v.focus.focus(w, cx);
        cx.notify();
    })
    .unwrap();
    draw(cx);
    let editor = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    let mut samples: [Vec<f64>; 2] = std::array::from_fn(|_| Vec::with_capacity(60));
    for pass in 0..70 {
        for (i, key) in ["f8", "escape"].into_iter().enumerate() {
            let k = Keystroke::parse(key).unwrap();
            let start = Instant::now();
            AnyWindowHandle::from(h)
                .update(cx, |_, w, cx| w.dispatch_keystroke(k, cx))
                .unwrap();
            draw(cx);
            let ms = start.elapsed().as_secs_f64() * 1000.;
            h.read_with(cx, |v, cx| {
                assert!(v.editors.current.as_ref() == Some(&editor));
                assert_eq!(editor.read(cx).chrome.active(), i == 0);
            })
            .unwrap();
            if pass >= 10 {
                samples[i].push(ms)
            }
        }
    }
    for (name, times) in ["focus F8 to draw", "focus Escape to draw"]
        .into_iter()
        .zip(samples)
    {
        report(name, times);
    }
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(cx);
}

fn report(name: &str, mut times: Vec<f64>) {
    assert_eq!(times.len(), 60);
    times.sort_by(f64::total_cmp);
    println!(
        "transition {name} ms p50 {:.3} p95 {:.3} max {:.3}",
        (times[29] + times[30]) * 0.5,
        times[56],
        times[59]
    );
}

// Keep the window, map camera, note and editor identical across all four
// cases. Sample one frame per action, including editor attachment/detachment.
// The hidden window uses the same fixed animation clock as the sweep above.
async fn display_frames(
    h: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    target: usize,
    draw: impl Fn(&mut AsyncApp, &str) -> f64,
) {
    use crate::display::Display;
    use std::time::{Duration, Instant};
    use videron_map::profile::DisplayOptions;

    let (saved, scale) = h
        .update(cx, |_, w, cx| (Display::options(cx), w.scale_factor()))
        .unwrap();
    assert_eq!(saved, DisplayOptions::default());
    // Apply the in-memory preference directly. No simulated settings clicks
    // or profile writes should contribute to the cost of the new layout.
    let install = |cx: &mut AsyncApp, options: DisplayOptions| {
        h.update(cx, |v, w, cx| {
            Display::install(options, w, cx);
            assert_eq!(v.display.percent(), options.percent);
            assert!((scale * options.percent as f32 / 100. - w.scale_factor()).abs() < 0.001);
            cx.notify();
        })
        .unwrap();
    };
    for percent in [100, 120] {
        for reduce_motion in [false, true] {
            install(
                cx,
                DisplayOptions {
                    percent,
                    reduce_motion,
                },
            );
            let mode = if reduce_motion { "reduced" } else { "animated" };
            let phases = if reduce_motion {
                ["idle", "cue"]
            } else {
                ["opening", "closing"]
            };
            let mut times: [Vec<f64>; 2] = std::array::from_fn(|_| Vec::with_capacity(60));
            for pass in 0..70 {
                for (i, phase) in phases.into_iter().enumerate() {
                    h.update(cx, |v, w, cx| {
                        if i == 0 {
                            v.preview = Some(target);
                            v.start_map_visit(target);
                        } else {
                            v.act(Action::Close, w, cx);
                        }
                        v.transition.freeze_sample(i == 0, 1, 2);
                        cx.notify();
                    })
                    .unwrap();
                    let ms = draw(cx, phase);
                    if pass >= 10 {
                        times[i].push(ms);
                    }
                    h.update(cx, |v, _, _| v.transition.freeze(1000)).unwrap();
                    draw(cx, "idle");
                }
            }
            for (name, series) in ["open", "close"].into_iter().zip(times) {
                report(&format!("{percent}% {mode} {name}"), series);
            }
            h.update(cx, |v, _, _| v.transition.unfreeze()).unwrap();
            draw(cx, "idle");
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let frames = |cx: &AsyncApp| h.read_with(cx, |v, _| v.frames).unwrap();
            let before = frames(cx);
            cx.background_executor().timer(Duration::from_secs(2)).await;
            println!(
                "display {percent}% {mode} idle frames in 2s {}",
                frames(cx) - before
            );
        }
    }

    // Start at 120%. Every sample below really changes the layout and ends
    // after drawing the first frame with the new scale.
    let mut resize: [Vec<f64>; 2] = std::array::from_fn(|_| Vec::with_capacity(60));
    for pass in 0..70 {
        for (i, percent) in [100, 120].into_iter().enumerate() {
            let start = Instant::now();
            install(cx, DisplayOptions { percent, ..saved });
            let apply = start.elapsed().as_secs_f64() * 1000.;
            let frame = draw(cx, "idle");
            if pass >= 10 {
                resize[i].push(apply + frame);
            }
        }
    }
    for (percent, series) in [100, 120].into_iter().zip(resize) {
        report(&format!("scale to {percent}%"), series);
    }
    install(cx, saved);
    draw(cx, "idle");
}

// Search installs matching records for all 10k nodes. Keep the same viewport,
// edge density and settings page for both built-in languages. Profile I/O is
// deliberately excluded here. The language picker saves separately.
fn settings_frames(
    h: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp) -> f64,
) {
    use crate::settings::Section;
    use std::time::Instant;
    h.update(cx, |v, w, cx| {
        assert_eq!(v.scene().nodes.len(), 10_000);
        v.enter_settings(Section::General, w, cx);
        assert_eq!(v.library.settings, Some(Section::General));
        v.library.opened = None;
    })
    .unwrap();
    let mut samples: [Vec<f64>; 5] = std::array::from_fn(|_| Vec::with_capacity(60));
    for pass in 0..70 {
        for (i, locale) in ["en", "ru"].into_iter().enumerate() {
            let switch = h
                .update(cx, |v, _, cx| {
                    let previous = crate::tr("Без названия");
                    let started = Instant::now();
                    v.library.language.select(locale.to_owned(), &[]);
                    v.refresh_language(&previous);
                    cx.notify();
                    started.elapsed().as_secs_f64() * 1000.
                })
                .unwrap();
            let frame = draw(cx);
            if pass >= 10 {
                samples[i].push(switch);
                samples[2 + i].push(frame);
            }
        }
        let full = h
            .read_with(cx, |v, _| {
                let store = v.io.store.as_ref().unwrap();
                let start = Instant::now();
                let count = v
                    .scene()
                    .nodes
                    .iter()
                    .filter(|n| store.public_title(&n.id).unwrap().trim().is_empty())
                    .count();
                let elapsed = start.elapsed().as_secs_f64() * 1000.;
                assert_eq!(count, 0);
                elapsed
            })
            .unwrap();
        if pass >= 10 {
            samples[4].push(full);
        }
    }
    for (name, mut times) in [
        "switch en",
        "switch ru",
        "draw en",
        "draw ru",
        "check every name",
    ]
    .into_iter()
    .zip(samples)
    {
        times.sort_by(f64::total_cmp);
        println!(
            "settings {name} ms p50 {:.4} p95 {:.4} max {:.4}",
            (times[29] + times[30]) * 0.5,
            times[56],
            times[59]
        );
    }
    h.update(cx, |v, w, cx| v.dismiss_session_menu(w, cx))
        .unwrap();
}
