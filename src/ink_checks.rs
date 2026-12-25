//! Hidden-window comparison of the actual map and note painters. This replaces
//! the root view, so it must run last or on its own (--smoke --ink-check).
use super::*;
use ::image::RgbaImage;
use serde_json::json;
use std::{fs, sync::Arc};
use videron_map::{
    Camera, canvas_model,
    ink::{Ink, InkShape, InkStyle},
    legacy_content::{Block, Document, Drawing},
};

const ZOOMS: [f32; 3] = [0.5, 1., 2.];
const WIDTHS: [f32; 3] = [1., 3., 7.];
const COLUMNS: [f32; 2] = [442., 956.];
const FIRST: f32 = 114.;
const STEP: f32 = 84.;

struct Row {
    map: Vec<Ink>,
    drawing: Arc<Drawing>,
}

fn sample(width: f32) -> Row {
    // Sparse corner, a densely sampled hand with loops spanning multiple
    // stroke index blocks, an unevenly sampled arc and a tap.
    let paths = [
        vec![p(-112., 0.), p(-99., 12.), p(-75., -13.)],
        (0..=384)
            .map(|i| {
                let t = i as f32 / 384.;
                let (s, c) = (t * std::f32::consts::TAU * 3.).sin_cos();
                p(-56. + 96. * t + 10. * s, 12. * c)
            })
            .collect(),
        vec![
            p(52., 11.),
            p(59., -5.),
            p(66., -11.),
            p(80., -12.),
            p(97., 7.),
        ],
        vec![p(112., 8.)],
    ];
    let mut elements = vec![];
    let mut map = vec![];
    for (i, points) in paths.into_iter().enumerate() {
        let mut el = canvas_model::new_element("pen", &points);
        assert_eq!(el["strokeProfile"], "freehand");
        el["lineWidth"] = width.into();
        el["seed"] = (i + 1).into();
        elements.push(el);
        map.push(Ink {
            id: i as u64 + 1,
            origin: Pos::default(),
            shape: InkShape::Pen(points.into()),
            style: InkStyle {
                width,
                ..Default::default()
            },
        });
    }
    let block = json!({"type":"drawing","board":{"elements":elements}});
    let mut doc = Document::live_drawing(&block, None).unwrap();
    let Some(Block::Drawing(drawing)) = doc.blocks.pop() else {
        panic!("missing drawing")
    };
    assert_eq!(drawing.items.len(), map.len());
    Row { map, drawing }
}

struct Comparison {
    rows: Rc<[Row; 3]>,
    pal: Palette,
}

impl Render for Comparison {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows.clone();
        let pal = self.pal;
        canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let rect = |x, y, width, height| {
                    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
                };
                let label = |s: &str, x: f32, y: f32, w: &mut Window, cx: &mut App| {
                    document_paint::text(
                        s,
                        rect(x - 75., y - 16., 150., 32.),
                        14.,
                        pal.text,
                        true,
                        TextAlign::Center,
                        w,
                        cx,
                    );
                };
                w.paint_quad(fill(bounds, rgb(pal.bg)));
                for (s, x) in [
                    ("Масштаб", 60.),
                    ("Толщина", 150.),
                    ("Карта", COLUMNS[0]),
                    ("Рисунок и холст", COLUMNS[1]),
                ] {
                    label(s, x, 38., w, cx);
                }
                let images = Arc::new(vec![]);
                let selection = Default::default();
                for (i, zoom) in ZOOMS.into_iter().enumerate() {
                    let top = FIRST + i as f32 * STEP * 3.;
                    w.paint_quad(fill(rect(18., top - STEP * 0.5, 1184., 1.), rgb(pal.line)));
                    label(&format!("{}%", zoom * 100.), 60., top + STEP, w, cx);
                    for (j, row) in rows.iter().enumerate() {
                        let y = top + j as f32 * STEP;
                        label(&format!("{} px", WIDTHS[j]), 150., y, w, cx);
                        let camera = Camera {
                            zoom,
                            ..Default::default()
                        };
                        ink_paint::paint(
                            &row.map,
                            &selection,
                            None,
                            camera,
                            rect(COLUMNS[0] - 244., y - 40., 488., 80.),
                            pal,
                            w,
                            cx,
                        );
                        for item in &row.drawing.items {
                            document_paint::draw_item(
                                item,
                                p(COLUMNS[1], y),
                                zoom,
                                &images,
                                pal,
                                w,
                                cx,
                            );
                        }
                    }
                }
            },
        )
        .size_full()
    }
}

// Check each region rather than pinning a full pixel hash to a GPU or a font.
fn coverage(image: &RgbaImage) -> Vec<usize> {
    let x = |v: f32| (v * image.width() as f32 / 1220.).round() as u32;
    let y = |v: f32| (v * image.height() as f32 / 840.).round() as u32;
    let mut counts = vec![];
    for i in 0..9 {
        let cy = FIRST + i as f32 * STEP;
        let z = ZOOMS[i / 3];
        for cx in COLUMNS {
            let bg = image.get_pixel(x(cx - 240.), y(cy));
            for (a, b) in [(-116., -70.), (-62., 46.), (48., 102.)] {
                let mut count = 0;
                for j in y(cy - 38.)..y(cy + 38.) {
                    for k in x(cx + a * z)..x(cx + b * z) {
                        count += usize::from(image.get_pixel(k, j) != bg);
                    }
                }
                assert!(count > 5, "missing ink in row {i} near {cx} at {a}");
                counts.push(count);
            }
        }
    }
    counts
}

pub(super) fn run(handle: WindowHandle<MapView>, cx: &mut AsyncApp, measure: bool) {
    let rows = Rc::new(WIDTHS.map(sample));
    let mut timings = json!({});
    fs::create_dir_all("output").unwrap();
    for (theme, pal) in [("light", LIGHT), ("dark", DARK)] {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                w.replace_root(cx, |_, _| Comparison {
                    rows: rows.clone(),
                    pal,
                });
                let mut draw = |w: &mut Window| {
                    w.refresh();
                    let start = Instant::now();
                    w.draw(cx).clear(cx);
                    start.elapsed().as_secs_f64() * 1000.
                };
                draw(w);
                let image = w.render_to_image().unwrap();
                image.save(format!("output/pen-{theme}.png")).unwrap();
                draw(w);
                let counts = coverage(&image);
                for pair in counts.chunks_exact(6) {
                    for i in 0..3 {
                        // Allow for subpixel differences from re-opening the
                        // normalized canvas samples under different DPI scales.
                        assert!(
                            pair[i].abs_diff(pair[i + 3]) <= 4 + pair[i] / 20,
                            "map and canvas disagree in {theme}: {pair:?}"
                        );
                    }
                }
                assert_eq!(
                    counts,
                    coverage(&w.render_to_image().unwrap()),
                    "unstable {theme} stroke"
                );
                if measure {
                    // Warm up, then measure GPUI frame construction only. No PNG
                    // conversion, waiting for presentation or driver completion.
                    for _ in 0..8 {
                        draw(w);
                    }
                    let mut ms = std::array::from_fn::<_, 100, _>(|_| draw(w));
                    ms.sort_unstable_by(f64::total_cmp);
                    timings[theme] = json!({"frames":ms.len(), "p50_ms":ms[49], "p95_ms":ms[94]});
                }
            })
            .unwrap();
    }
    if measure {
        fs::write(
            "output/pen-frame.json",
            serde_json::to_string_pretty(&timings).unwrap(),
        )
        .unwrap();
    }
}
