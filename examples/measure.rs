//! A deterministic CPU workload for the map model. No window or storage.
use std::{hint::black_box, time::Instant};
use videron_map::{Pos, Scene, p};

const VIEW: Pos = p(1280., 720.);
const SAMPLES: usize = 51;
const BATCH: usize = 128;

fn measure(label: &str, mut work: impl FnMut(usize)) {
    let mut batch = || {
        let start = Instant::now();
        for i in 0..BATCH {
            work(black_box(i));
        }
        start.elapsed().as_secs_f64() * 1_000_000. / BATCH as f64
    };
    for _ in 0..4 {
        batch();
    }
    let mut times = [0.; SAMPLES];
    for t in &mut times {
        *t = batch();
    }
    times.sort_unstable_by(f64::total_cmp);
    println!(
        "{label:<24} {:>10.3} {:>10.3}",
        times[SAMPLES / 2],
        times[(95 * SAMPLES).div_ceil(100) - 1]
    );
}

fn run(side: usize) {
    let count = side * side;
    let mut scene = Scene::stress(count);
    println!(
        "\n{count} nodes, {} edges, {} visible at 100%",
        scene.links.len(),
        scene.visible(VIEW).count()
    );
    println!("{:<24} {:>10} {:>10}", "us/op", "median", "p95");
    measure("visible at 100%", |_| {
        black_box(black_box(&scene).visible(VIEW).count());
    });
    scene.fit(VIEW);
    assert_eq!(scene.visible(VIEW).count(), count);
    let camera = scene.camera;
    measure("hit at fit", |i| {
        let point = camera.screen(scene.nodes[i * 137 % count].pos);
        black_box(scene.hit(black_box(point)));
    });
    measure("wheel + visible", |i| {
        scene.camera = camera;
        scene.camera.wheel(
            p(80., -60.),
            p(0., if i % 2 == 0 { 120. } else { -120. }),
            false,
        );
        black_box(scene.visible(VIEW).count());
    });
    scene.camera = camera;

    // The top tenth of the grid. The start must clear the screen-space hit slop.
    let top_left = scene.nodes[0].pos;
    let bottom_right = scene.nodes[count / 10 - 1].pos;
    let from = camera.screen(top_left - p(145., 45.));
    let to = camera.screen(bottom_right + p(45., 45.));
    assert_eq!(scene.hit(from), None);
    measure("marquee", |_| {
        scene.press(from, false, false);
        scene.release(to);
        black_box(&scene);
    });
    assert_eq!(scene.count(), count / 10);
    let grab = camera.screen(top_left);
    let offset = p(28., 15.);
    scene.press(grab, false, false);
    measure("drag update", |i| {
        scene.drag(grab + offset + p((i % 32) as f32, 0.));
        black_box(&scene);
    });
    scene.cancel();
    measure("move + undo", |_| {
        scene.press(grab, false, false);
        scene.release(grab + offset);
        black_box(&scene);
        scene.history(false);
    });
    assert!(scene.can_redo() && !scene.can_undo());
    assert_eq!(scene.nodes[0].pos, top_left);
    assert_eq!(scene.count(), count / 10);
}

fn main() {
    println!("Headless Scene CPU workloads, {SAMPLES} batches of {BATCH} operations");
    for side in [10, 50, 100] {
        run(side);
    }
}
