//! Task commands on the connected 100 × 100 map. Only fixture setup opens
//! the file. The inbox and its return path both collect real task rows.
use super::*;

const ALL: usize = 10_000;
const NOTES: usize = 8_000;
const MARKED: usize = 4_000;

fn group(i: usize) -> usize {
    (i % 100 + 3 * (i / 100)) % 5
}

fn task_store(v: &MapView, profile: &Profile) -> Store {
    assert_eq!(v.idx, FOLDERS);
    let scene = v.scene();
    assert_eq!((scene.nodes.len(), scene.links.len()), (10_000, 19_800));
    assert!(v.links && v.grid && !v.listing() && v.preview.is_none());
    let item = |text: &str| json!({"type":"paragraph","listStyle":"task","runs":[{"text":text}]});
    let checklist = json!([item("Сверить координаты"), item("Проверить маршрут")]);
    let canvas = json!([{"type":"drawing","board":{"elements":[
        {"id":"frame","type":"text","body":[item("Обновить схему")]}
    ]}}]);
    let mut done = item("Выбрать точку");
    done["taskState"] = "done".into();
    let completed = json!([done]);
    let notes: Vec<_> = scene
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let body = match group(i) {
                0 | 1 => &checklist,
                2 => &canvas,
                _ => &completed,
            };
            json!({"id":n.id,"title":n.title,"body":body})
        })
        .collect();
    store_from_notes(profile, notes)
}

impl MapView {
    pub(crate) fn measure_task_map(
        handle: WindowHandle<Self>,
        cx: &mut AsyncApp,
        draw: impl Fn(&mut AsyncApp) -> f64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let (store, profile, tasks, camera) = handle
            .update(cx, |v, w, cx| {
                assert!(!v.tasks.open && !v.search.open && v.map_search.is_none());
                let fixture = task_store(v, &profile);
                v.focus.focus(w, cx);
                (
                    v.io.store.replace(fixture),
                    v.library.profile.replace(profile),
                    std::mem::take(&mut v.tasks),
                    v.scene().camera,
                )
            })
            .unwrap();
        draw(cx);
        let press = |cx: &mut AsyncApp, name| sample(handle, cx, key(name), &draw);
        let inbox = |cx: &AsyncApp, count, cursor| {
            handle
                .read_with(cx, |v, _| {
                    assert!(v.tasks.open && v.map_search.is_none());
                    assert_eq!((v.tasks.len(), v.tasks.cursor), (count, cursor));
                    assert_eq!((v.idx, v.scene().camera), (FOLDERS, camera));
                })
                .unwrap();
        };
        let mut times: [Vec<f64>; 8] = std::array::from_fn(|_| Vec::with_capacity(SAMPLES));
        println!(
            "tasks 10000 nodes 19800 edges {ALL} open {NOTES} filtered {MARKED} marked; {WARM} warmups {SAMPLES} samples"
        );
        for i in 0..WARM + SAMPLES {
            let (open, opened) = press(cx, "ctrl-shift-k");
            inbox(cx, ALL, 0);
            let (filter, filtered) = press(cx, "right");
            inbox(cx, NOTES, 0);
            // Return to a scrolled list and resolve the last row's bookmark.
            press(cx, "end");
            inbox(cx, NOTES, NOTES - 1);
            let (map, shown) = press(cx, "ctrl-enter");
            handle
                .read_with(cx, |v, _| {
                    assert!(v.task_map_active() && v.map_returns_to_tasks());
                    assert!(!v.tasks.open && v.tasks.len() == 0);
                    assert_eq!(v.map_search_count(), MARKED);
                    assert!(v.scene().camera.zoom <= camera.zoom);
                    if i == WARM {
                        for j in 0..v.scene().nodes.len() {
                            assert_eq!(v.map_search_match(FOLDERS, j), group(j) < 2);
                        }
                    }
                })
                .unwrap();
            let (back, restored) = press(cx, "escape");
            inbox(cx, NOTES, NOTES - 1);
            // Reset the source and dismiss the inbox outside the timings.
            press(cx, "left");
            inbox(cx, ALL, 0);
            press(cx, "escape");
            if i >= WARM {
                for (series, ms) in times
                    .iter_mut()
                    .zip([open, opened, filter, filtered, map, shown, back, restored])
                {
                    series.push(ms);
                }
            }
        }
        handle
            .update(cx, |v, _, _| {
                assert!(!v.tasks.open && v.map_search.is_none());
                v.io.store = store;
                v.library.profile = profile;
                v.tasks = tasks;
            })
            .unwrap();
        for (name, series) in [
            "open",
            "open to draw",
            "filter",
            "filter to draw",
            "map",
            "map to draw",
            "return",
            "return to draw",
        ]
        .into_iter()
        .zip(&mut times)
        {
            report("tasks", name, series);
        }
    }
}
