//! Search and task phases of --measure. Reuse the displaced, connected map in the
//! library shell. The popup starts with a completed query so debounce,
//! disk access and text matching cannot leak into the navigation timings.
use super::*;
use serde_json::json;
use videron_map::{profile::Profile, storage::Store};

mod tasks;

const QUERY: &str = "маяк";
const HITS: usize = 1_000;
const WARM: usize = 10;
const SAMPLES: usize = 60;

fn store_from_notes(profile: &Profile, notes: Vec<serde_json::Value>) -> Store {
    let mut library = json!({"version":3,"active":"main","spaces":{"main":{"areas":[]}}});
    library["spaces"]["main"]["notes"] = notes.into();
    std::fs::write(profile.personal(), serde_json::to_vec(&library).unwrap()).unwrap();
    drop(library);
    Store::open(profile.personal(), None).unwrap().store
}

fn fixture(view: &mut MapView, profile: Profile) -> Arc<Vec<Hit>> {
    assert_eq!(view.idx, FOLDERS);
    let scene = view.scene();
    assert_eq!((scene.nodes.len(), scene.links.len()), (10_000, 19_800));
    assert!(view.links && view.grid && view.preview.is_none());
    // Spread ten hits per row over the full map, including the outer rows
    // and columns. A cluster in the middle would fit at a different scale.
    let notes: Vec<_> = scene
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let marker = if (i % 100 + 3 * (i / 100)).is_multiple_of(10) {
                QUERY
            } else {
                ""
            };
            json!({"id":n.id, "title":n.title, "plain":format!("{} {marker}", n.plain)})
        })
        .collect();
    let store = store_from_notes(&profile, notes);
    let source = store.search_source();
    let records = scene
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (FOLDERS, i, source.public_note(&n.id).unwrap()));
    let hits = full_text::find(records, QUERY, &AtomicBool::new(false)).unwrap();
    assert_eq!(hits.len(), HITS);
    view.io.store = Some(store);
    view.library.profile = Some(profile);
    Arc::new(hits)
}

fn popup(
    view: &mut MapView,
    hits: &Arc<Vec<Hit>>,
    query: &str,
    w: &mut Window,
    cx: &mut Context<MapView>,
) {
    assert!(!view.search.open && view.map_search.is_none());
    let width = view.search_width(w) - 94.;
    let input = cx.new(|cx| {
        CaptionInput::single_line(query.into(), cx)
            .compact(width)
            .list_navigation()
    });
    input.read(cx).focus_handle(cx).focus(w, cx);
    view.search = Search {
        open: true,
        restore: Some(view.focus.clone()),
        input: Some(input),
        query: query.into(),
        matches: hits.clone(),
        ..Default::default()
    };
    cx.notify();
}

fn sample(
    handle: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    event: PlatformInput,
    draw: &impl Fn(&mut AsyncApp) -> f64,
) -> (f64, f64) {
    let before = handle.read_with(cx, |v, _| v.frames).unwrap();
    let any = AnyWindowHandle::from(handle);
    let start = Instant::now();
    any.update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
    let dispatch = start.elapsed().as_secs_f64() * 1000.;
    draw(cx);
    let total = start.elapsed().as_secs_f64() * 1000.;
    assert!(handle.read_with(cx, |v, _| v.frames).unwrap() > before);
    (dispatch, total)
}

fn key(name: &'static str) -> PlatformInput {
    PlatformInput::KeyDown(KeyDownEvent {
        keystroke: Keystroke::parse(name).unwrap(),
        is_held: false,
        prefer_character_input: false,
    })
}

fn report(section: &str, name: &str, values: &mut [f64]) {
    assert_eq!(values.len(), SAMPLES);
    values.sort_by(f64::total_cmp);
    let median = (values[29] + values[30]) * 0.5;
    println!(
        "{section} {name} ms p50 {median:.3} p95 {:.3} max {:.3}",
        values[56], values[59]
    );
}

fn zoom(
    handle: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp) -> f64,
    mut camera: Camera,
    marked: bool,
) {
    let position = handle
        .update(cx, |v, w, _| {
            assert_eq!(v.scene().camera, camera);
            assert_eq!(v.map_search.is_some(), marked);
            let at = v.center(w);
            point(px(at.x), px(at.y))
        })
        .unwrap();
    let mut samples = Vec::with_capacity(SAMPLES);
    for i in 0..WARM + SAMPLES {
        let dy = if i % 2 == 0 { 24. } else { -24. };
        let wheel = PlatformInput::Scroll(ScrollEvent {
            position,
            modifiers: Modifiers::control(),
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            ..Default::default()
        });
        let (_, total) = sample(handle, cx, wheel, draw);
        camera.wheel(Pos::default(), p(0., -dy), false);
        handle
            .update(cx, |v, w, _| {
                assert_eq!(v.scene().camera, camera);
                assert_eq!(v.map_search_count(), if marked { HITS } else { 0 });
                if i == WARM || i == WARM + 1 {
                    let size = v.extent(w);
                    let mut count = 0;
                    let mut highlighted = 0;
                    for (j, _, _) in v.scene().visible(size) {
                        count += 1;
                        highlighted += usize::from(v.map_search_match(v.idx, j));
                    }
                    assert_eq!(count, 10_000);
                    assert_eq!(highlighted, v.map_search_count());
                }
            })
            .unwrap();
        if i >= WARM {
            samples.push(total);
        }
    }
    report(
        "search map",
        if marked {
            "wheel marked"
        } else {
            "wheel plain"
        },
        &mut samples,
    );
}

impl MapView {
    pub(crate) fn measure_search_map(
        handle: WindowHandle<Self>,
        cx: &mut AsyncApp,
        draw: impl Fn(&mut AsyncApp) -> f64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let hits = handle.update(cx, |v, _, _| fixture(v, profile)).unwrap();
        let original = handle.read_with(cx, |v, _| v.scene().camera).unwrap();
        let mut times: [Vec<f64>; 4] = std::array::from_fn(|_| Vec::with_capacity(SAMPLES));
        println!(
            "search map 10000 nodes 19800 edges {HITS} marked; {WARM} warmups {SAMPLES} samples"
        );
        for i in 0..WARM + SAMPLES {
            handle
                .update(cx, |v, w, cx| popup(v, &hits, QUERY, w, cx))
                .unwrap();
            draw(cx);
            let (show, shown) = sample(handle, cx, key("ctrl-enter"), &draw);
            let fitted = handle
                .read_with(cx, |v, _| {
                    assert!(!v.search.open && v.map_search_count() == HITS);
                    // An overview that already contains every hit may stay
                    // unchanged. The wheel samples below verify visibility.
                    assert!(v.scene().camera.zoom <= original.zoom);
                    v.scene().camera
                })
                .unwrap();
            if i == 0 {
                zoom(handle, cx, &draw, fitted, true);
            }
            let (exit, restored) = sample(handle, cx, key("escape"), &draw);
            handle
                .read_with(cx, |v, _| {
                    assert!(!v.search.open && v.map_search.is_none());
                    assert_eq!(v.idx, FOLDERS);
                    assert_eq!(v.scene().camera, original);
                })
                .unwrap();
            if i == 0 {
                // Both wheel sequences use the exact same initial camera,
                // sidebar, viewport and links, down to the subpixel offset.
                handle
                    .update(cx, |v, _, _| v.scene_mut().camera = fitted)
                    .unwrap();
                draw(cx);
                zoom(handle, cx, &draw, fitted, false);
                handle
                    .update(cx, |v, _, _| v.scene_mut().camera = original)
                    .unwrap();
            }
            if i >= WARM {
                for (series, ms) in times.iter_mut().zip([show, shown, exit, restored]) {
                    series.push(ms);
                }
            }
        }
        for (name, series) in ["show", "show to draw", "escape", "escape to draw"]
            .into_iter()
            .zip(&mut times)
        {
            report("search map", name, series);
        }
        grid_picker_frames(handle, cx, &draw);
    }
}

// Time the completed empty query and the jump between two vacancies, with
// actual GPUI paint. No disk reads, query debounce or note creation here.
fn grid_picker_frames(
    h: WindowHandle<MapView>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp) -> f64,
) {
    use crate::search_scope::Scope;
    use videron_map::grid::Grid;
    let hits = Arc::new(Vec::new());
    h.update(cx, |v, w, cx| {
        let map = &mut v.maps[FOLDERS];
        let mut g = Grid::new(1, Pos::default(), 100, 100);
        for (seat, node) in g.slots[1..9999].iter_mut().zip(&map.scene.nodes) {
            *seat = Some(node.id.clone());
        }
        let scope = Scope::Grid {
            folder: map.id.clone(),
            id: g.id,
        };
        assert!(map.grids.is_empty());
        map.grids.push(g);
        popup(v, &hits, "New grid entry", w, cx);
        v.search.filters.scope = scope;
    })
    .unwrap();
    let mut times: [Vec<f64>; 4] = std::array::from_fn(|_| Vec::with_capacity(SAMPLES));
    for i in 0..WARM + SAMPLES {
        let (rows, prepare) = h
            .update(cx, |v, _, cx| {
                let start = Instant::now();
                let rows = search_scope::rows(
                    &v.maps[FOLDERS..],
                    &v.explorer.index,
                    &v.search.filters.scope,
                    false,
                )
                .unwrap();
                let elapsed = start.elapsed().as_secs_f64() * 1000.;
                assert_eq!(rows.len(), 9998);
                v.search.rows = Some(Arc::new(rows));
                let start = Instant::now();
                v.search.creation = v.offer_creation();
                let prepare = start.elapsed().as_secs_f64() * 1000.;
                assert_eq!(v.search.creation.as_ref().unwrap().selected_slot(), Some(0));
                cx.notify();
                (elapsed, prepare)
            })
            .unwrap();
        let start = Instant::now();
        draw(cx);
        let paint = start.elapsed().as_secs_f64() * 1000.;
        let (_, total) = sample(h, cx, key("alt-end"), draw);
        h.read_with(cx, |v, _| {
            assert_eq!(
                v.search.creation.as_ref().unwrap().selected_slot(),
                Some(9999)
            )
        })
        .unwrap();
        if i >= WARM {
            for (series, value) in times.iter_mut().zip([rows, prepare, paint, total]) {
                series.push(value);
            }
        }
    }
    for (name, series) in [
        "grid projection",
        "grid offer",
        "grid draw",
        "grid last to draw",
    ]
    .into_iter()
    .zip(&mut times)
    {
        report("search map", name, series);
    }
    h.update(cx, |v, w, cx| {
        v.close_search(w, cx);
        v.maps[FOLDERS].grids.pop();
    })
    .unwrap();
    draw(cx);
}
