//! Run the same synthetic library and gesture path as the instrumented Wails
//! build. Times end at submission to GPUI, not presentation by the compositor.
use super::*;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use videron_map::{drop_trace, save_layout::Layout};

fn report(root: &Path, name: &str, data: Value) {
    let tmp = root.join("report.tmp");
    fs::write(&tmp, serde_json::to_vec(&data).unwrap()).unwrap();
    fs::rename(tmp, root.join(name)).unwrap();
}

async fn wait(cx: &mut AsyncApp, mut ready: impl FnMut(&mut AsyncApp) -> bool) {
    let start = Instant::now();
    while !ready(cx) {
        assert!(
            start.elapsed() < Duration::from_secs(90),
            "desktop benchmark timeout"
        );
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
}

// Match the Wails probe. No repeated file probes or timer during idle.
#[cfg(windows)]
async fn gate(cx: &mut AsyncApp, name: &'static str) {
    cx.background_spawn(async move {
        use windows_sys::Win32::{
            Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
            Storage::FileSystem::{
                FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification,
                FindFirstChangeNotificationW, FindNextChangeNotification,
            },
            System::Threading::WaitForSingleObject,
        };
        let start = Instant::now();
        // SAFETY: "." is a terminated UTF-16 literal. Only this worker owns
        // the change notification and it always closes it before returning.
        unsafe {
            let watch = FindFirstChangeNotificationW(
                windows::core::w!(".").as_ptr(),
                0,
                FILE_NOTIFY_CHANGE_FILE_NAME,
            );
            assert_ne!(watch, INVALID_HANDLE_VALUE);
            while !Path::new(name).exists() {
                let ms = 90_000u128.saturating_sub(start.elapsed().as_millis());
                if ms == 0
                    || WaitForSingleObject(watch, ms as u32) != WAIT_OBJECT_0
                    || FindNextChangeNotification(watch) == 0
                {
                    break;
                }
            }
            FindCloseChangeNotification(watch);
        }
        assert!(
            Path::new(name).is_file(),
            "desktop benchmark timeout: {name}"
        );
    })
    .await;
}
#[cfg(not(windows))]
async fn gate(cx: &mut AsyncApp, name: &'static str) {
    wait(cx, |_| Path::new(name).is_file()).await;
}

fn batch(id: &str) -> bool {
    let i: usize = id.strip_prefix('n').unwrap().parse().unwrap();
    (45..55).contains(&(i / 100)) && (45..55).contains(&(i % 100))
}

pub(super) async fn run(h: WindowHandle<MapView>, cx: &mut AsyncApp) {
    let dir = PathBuf::from(std::env::var_os("VIDERON_BENCH_DIR").unwrap());
    assert!(
        dir.is_absolute()
            && dir
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("vd-desktop-")
            && dir.join("library.json").is_file()
            && dir.canonicalize().unwrap()
                == std::env::current_dir().unwrap().canonicalize().unwrap()
    );
    h.update(cx, |v, _, cx| v.start_library(Some(dir.clone()), cx))
        .unwrap();
    wait(cx, |cx| {
        h.read_with(cx, |v, _| v.io.store.is_some() && v.io.busy.is_none())
            .unwrap()
    })
    .await;
    let any = AnyWindowHandle::from(h);
    let redraw = |cx: &mut AsyncApp| {
        any.update(cx, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        })
        .unwrap()
    };
    let send = |cx: &mut AsyncApp, event| {
        any.update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap()
    };
    let timed = |cx: &mut AsyncApp, event| {
        let start = Instant::now();
        send(cx, event);
        redraw(cx);
        start.elapsed().as_secs_f64() * 1000.
    };
    let point_at = |pos: Pos| point(px(pos.x), px(pos.y));
    let frames = |cx: &AsyncApp| h.read_with(cx, |v, _| v.frames).unwrap();
    let mixed = std::env::args().any(|arg| arg == "--mixed-map");
    let dark = !std::env::args().any(|arg| arg == "--light-map");
    let (position, archive, initial) = h
        .update(cx, |v, w, _| {
            v.dark = Some(dark);
            v.links = true;
            v.grid = true;
            v.explorer.tree = true;
            v.explorer.collapsed.clear();
            v.navigate(FOLDERS, None);
            v.seen[FOLDERS] = true;
            let archive = v.maps[FOLDERS..]
                .iter()
                .position(|m| m.id == "archive")
                .unwrap();
            let initial = videron_map::Camera {
                center: p(4950., 4950.),
                zoom: 0.055,
            };
            v.scene_mut().camera = initial;
            assert_eq!(v.scene().nodes.len(), 10_000);
            assert_eq!(v.scene().links.len(), 19_800);
            if mixed {
                assert_eq!(v.maps[FOLDERS].frames.len(), 81);
                assert_eq!(v.maps[FOLDERS].ink.len(), 243);
                assert!(v.scene().nodes.iter().all(|n| n.appearance.icon.is_some()
                    && n.appearance.left_icon.is_some()
                    && n.appearance.right_icon.is_some()));
            }
            (point_at(v.center(w)), archive, initial)
        })
        .unwrap();
    redraw(cx);
    redraw(cx);
    let (width, height, extent, dpr) = h
        .update(cx, |v, w, _| {
            (
                f32::from(w.viewport_size().width),
                f32::from(w.viewport_size().height),
                v.extent(w),
                w.scale_factor(),
            )
        })
        .unwrap();
    #[cfg(feature = "screenshots")]
    let snapshot = |cx: &mut AsyncApp, name: &str| {
        if mixed && std::env::var_os("VIDERON_MIXED_IMAGES").is_some() {
            any.update(cx, |_, w, _| {
                w.render_to_image()
                    .unwrap()
                    .save(dir.join(format!("{name}.png")))
                    .unwrap()
            })
            .unwrap();
        }
    };
    #[cfg(feature = "screenshots")]
    snapshot(cx, "overview");
    let before = frames(cx);
    report(
        &dir,
        "ready.json",
        json!({"engine":"GPUI","nodes":10000,"edges":19800,"zoom":initial.zoom,"width":width,"height":height,"map_width":extent.x,"map_height":extent.y,"dpr":dpr,"theme": if dark {"dark"} else {"light"}, "mixed":mixed}),
    );
    gate(cx, "run.flag").await;
    let idle = frames(cx) - before;
    let mut zoom = Vec::with_capacity(60);
    for i in 0..70 {
        let t = timed(
            cx,
            PlatformInput::Scroll(ScrollEvent {
                position,
                modifiers: Modifiers::control(),
                delta: ScrollDelta::Pixels(point(px(0.), px(2.4))),
                ..Default::default()
            }),
        );
        if i >= 10 {
            zoom.push(t);
        }
    }
    let zoom_end = h.read_with(cx, |v, _| v.scene().camera.zoom).unwrap();
    let mut detail = vec![];
    if mixed {
        h.update(cx, |v, _, _| v.scene_mut().camera.zoom = 0.35)
            .unwrap();
        for i in 0..70 {
            let t = timed(
                cx,
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    modifiers: Modifiers::control(),
                    delta: ScrollDelta::Pixels(point(px(0.), px(2.4))),
                    ..Default::default()
                }),
            );
            if i >= 10 {
                detail.push(t);
            }
        }
    }
    let (start, end) = h
        .update(cx, |v, w, _| {
            assert!((zoom_end - initial.zoom * (70_f32 * 0.00165 * 2.4).exp()).abs() < 0.00001);
            v.scene_mut().set_automatic(false);
            v.links = false;
            v.scene_mut().camera = videron_map::Camera {
                zoom: 0.4,
                ..initial
            };
            for n in &mut v.scene_mut().nodes {
                n.selected = !mixed && batch(&n.id);
            }
            assert_eq!(v.scene().count(), if mixed { 0 } else { 100 });
            let grab = v.scene().nodes.iter().find(|n| n.id == "n5050").unwrap();
            let start = v.center(w) + v.scene().camera.screen(grab.pos);
            let row = v
                .explorer
                .rows
                .iter()
                .position(|r| r.is_folder() && r.page == archive)
                .unwrap();
            let end = p(
                v.sidebar(w) * 0.5,
                v.tree_origin() + explorer::TREE_PAD + (row as f32 + 0.5) * explorer::TREE_ROW,
            );
            assert_eq!(
                v.explorer
                    .target_row(end.y - v.tree_origin(), v.tree_height(w)),
                Some(archive)
            );
            (start, end)
        })
        .unwrap();
    let original = h
        .read_with(cx, |v, _| Layout::capture(&v.maps[FOLDERS..]))
        .unwrap();
    redraw(cx);
    #[cfg(feature = "screenshots")]
    snapshot(cx, "detail");
    let press = Instant::now();
    send(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: point_at(start),
            click_count: 1,
            ..Default::default()
        }),
    );
    let press_ms = press.elapsed().as_secs_f64() * 1000.;
    h.read_with(cx, |v, _| {
        assert_eq!(v.scene().count(), 100);
        assert_eq!(
            v.maps[FOLDERS].selected_ink.len(),
            if mixed { 3 } else { 0 }
        );
    })
    .unwrap();
    let mut drag = Vec::with_capacity(60);
    for i in 1..=60 {
        let position = point_at(start + (end - start) * (i as f32 / 60.));
        drag.push(timed(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                pressed_button: Some(MouseButton::Left),
                position,
                ..Default::default()
            }),
        ));
    }
    assert_eq!(
        h.read_with(cx, |v, _| v.drop_folder()).unwrap(),
        Some(archive)
    );
    drop_trace::begin();
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point_at(end),
            click_count: 1,
            ..Default::default()
        }),
    );
    drop_trace::mark("finish_event");
    redraw(cx);
    drop_trace::mark("frame");
    let stages = drop_trace::end();
    #[cfg(feature = "screenshots")]
    snapshot(cx, "archive");
    let drop_ms: f64 = stages.iter().map(|(_, ms)| ms).sum();
    let (after, capture_ms) = h
        .update(cx, |v, w, _| {
            let start = Instant::now();
            let layout = Layout::capture(&v.maps[FOLDERS..]);
            let ms = start.elapsed().as_secs_f64() * 1000.;
            let target = &v.maps[FOLDERS + archive];
            assert_eq!(v.idx, FOLDERS + archive);
            if mixed {
                assert!(!v.show_tiles());
                assert_eq!(target.frames.len(), 1);
                assert_eq!(target.frames[0].members.len(), 100);
                assert_eq!(target.ink.len(), 3);
                assert_eq!(target.frames[0].ink.len(), 3);
                let (lo, hi) = target.ink[0].bounds();
                let cam = target.scene.camera;
                let half = v.extent(w).y * 0.5;
                assert!(cam.screen(lo).y + half >= 140_f32.min(half * 0.8) - 1.);
                assert!(half - cam.screen(hi).y >= 92_f32.min(half * 0.44) - 1.);
                assert_eq!(v.maps[FOLDERS].frames.len(), 80);
                assert_eq!(v.maps[FOLDERS].ink.len(), 240);
            }
            assert_eq!(v.maps[FOLDERS].scene.links.len(), 19580);
            assert_eq!(target.scene.links.len(), 180);
            assert_eq!(target.outgoing.len(), 20);
            assert_eq!(v.maps[FOLDERS].outgoing.len(), 20);
            let moved = &v.maps[FOLDERS + archive].scene.nodes;
            assert_eq!(moved.len(), 100);
            assert!(moved.iter().all(|n| batch(&n.id)));
            assert_eq!(v.maps[FOLDERS].scene.nodes.len(), 9900);
            (layout, ms)
        })
        .unwrap();
    report(
        &dir,
        "result.json",
        json!({"zoom_ms":zoom,"detail_ms":detail,"drag_ms":drag,"drop_ms":drop_ms,
        "moved":100,"zoom_end":zoom_end,"idle_frames":idle,"stages":stages,"capture_ms":capture_ms,"press_ms":press_ms}),
    );
    gate(cx, "stop.flag").await;
    h.update(cx, |v, w, cx| {
        v.map_history(false, w, cx);
        assert!(v.maps[FOLDERS + archive].scene.nodes.is_empty());
        assert_eq!(v.maps[FOLDERS].scene.nodes.len(), 10000);
        assert_eq!(v.maps[FOLDERS].scene.links.len(), 19800);
        assert!(original == Layout::capture(&v.maps[FOLDERS..]));
        v.map_history(true, w, cx);
        assert!(after == Layout::capture(&v.maps[FOLDERS..]));
    })
    .unwrap();
}
