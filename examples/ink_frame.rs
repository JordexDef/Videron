//! cargo run --release --locked --example ink_frame
//! Elapsed time of the CPU work from visible, local-space pen samples through
//! GPUI's PathBuilder::build. Excludes parsing, culling, glow, window
//! submission and GPU work. These are geometry costs, not total frame times.

use gpui::{LineCap, LineJoin, PathBuilder, PathStyle, StrokeOptions, point, px};
use std::{f32::consts::TAU, hint::black_box, time::Instant};
use videron_map::{Pos, p, stroke};

const STROKES: usize = 12;
const SAMPLES: usize = 41;
const WARMUP: usize = 3;

#[derive(Clone, Copy)]
enum Method {
    OldMap,
    OldCanvas,
    Shared,
}

// Two columns and six rows. All twelve paths fit in 1920x1080 at 300%.
fn fixture(count: usize, jitter: f32) -> Vec<Vec<Pos>> {
    (0..STROKES)
        .map(|row| {
            let phase = row as f32 * 0.41;
            (0..count)
                .map(|i| {
                    let t = i as f32 / (count - 1) as f32;
                    let y = 13. * (t * TAU * 2. + phase).sin()
                        + 6. * (t * TAU * 3.5 - phase).cos()
                        + jitter * (i as f32 * 1.73 + phase).sin();
                    p(t * 280., y)
                })
                .collect()
        })
        .collect()
}

fn old_path(points: &[Pos], width: f32, origin: Pos, zoom: f32, map: bool) -> gpui::Path {
    let pt = |v: Pos| point(px(v.x), px(v.y));
    let project = |v: Pos| origin + v * zoom;
    let width = (width * zoom).max(0.65);
    let mut path = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }));
    if map {
        // Frozen pre-1.2 ink_paint::stroke for one fully visible run.
        let toward = |d: Pos| d * 0.5f32.min(3. / d.norm2().sqrt().max(0.001));
        path.move_to(pt(project(points[0])));
        for triple in points.windows(3) {
            let v = project(triple[1]);
            let before = project(triple[0]) - v;
            let after = project(triple[2]) - v;
            if before.norm2() > 36. {
                path.line_to(pt(v + toward(before)));
            }
            path.curve_to(pt(v + toward(after)), pt(v));
        }
        path.line_to(pt(project(*points.last().unwrap())));
    } else {
        // Frozen document_paint::draw_item projection and document_ink::line.
        let pts: Vec<_> = points.iter().copied().map(project).collect();
        path.move_to(pt(pts[0]));
        for j in 1..pts.len() - 1 {
            path.curve_to(pt((pts[j] + pts[j + 1]) * 0.5), pt(pts[j]));
        }
        path.line_to(pt(*pts.last().unwrap()));
    }
    path.build().expect("finite pen geometry")
}

fn frame(method: Method, strokes: &[Vec<Pos>], zoom: f32) {
    for (i, points) in strokes.iter().enumerate() {
        let origin = p(20. + (i % 2) as f32 * 312., 31. + (i / 2) as f32 * 57.) * zoom;
        let width = [1.5, 3., 6.][i % 3];
        let path = match method {
            Method::OldMap => old_path(points, width, origin, zoom, true),
            Method::OldCanvas => old_path(points, width, origin, zoom, false),
            Method::Shared => {
                stroke::brush_path(points, &stroke::Profile::Freehand, width, origin, zoom)
                    .expect("finite freehand geometry")
            }
        };
        black_box(path);
    }
}

fn main() {
    let methods = [Method::OldMap, Method::OldCanvas, Method::Shared];
    println!("{STROKES} strokes/frame, widths 1.5/3/6, {SAMPLES} frames per method");
    println!("Median/p95 in us per frame for GPUI path preparation");
    println!("input    zoom   samples      old map   old canvas     freehand");
    for (label, count, jitter) in [("dense", 385, 0.25), ("smooth", 97, 0.), ("sparse", 13, 0.)] {
        let strokes = fixture(count, jitter);
        for zoom in [0.4, 1., 3.] {
            let mut times = [[0.; SAMPLES]; 3];
            for n in 0..SAMPLES + WARMUP {
                // Rotate the order so no one method always runs first.
                for offset in 0..methods.len() {
                    let index = (n + offset) % methods.len();
                    let start = Instant::now();
                    frame(methods[index], black_box(&strokes), zoom);
                    let us = start.elapsed().as_secs_f64() * 1e6;
                    if n >= WARMUP {
                        times[index][n - WARMUP] = us;
                    }
                }
            }
            print!("{label:<7} {:>5.0}% {count:>4} pts", zoom * 100.);
            for mut samples in times {
                samples.sort_unstable_by(f64::total_cmp);
                print!(
                    "  {:>5.0}/{:<5.0}",
                    samples[SAMPLES / 2],
                    samples[(95 * SAMPLES).div_ceil(100) - 1]
                );
            }
            println!();
        }
    }
}
