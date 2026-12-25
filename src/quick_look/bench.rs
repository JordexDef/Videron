//! Isolate the order snapshot plus its drop, separately from the projection
//! of a large data note. No GPUI frame, disk IO or fixture setup is timed.
use super::{FolderMap, Order, Target, content};
use serde_json::json;
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "CPU timings, run separately without parallel builds"]
fn quick_look_large() {
    let mut map = FolderMap::default();
    let mut node = videron_map::Scene::demo().nodes.remove(0);
    map.scene.nodes = (0..10_000)
        .map(|i| {
            node.id = format!("aaaaaaaa-bbbb-cccc-dddd-{i:012}");
            node.clone()
        })
        .collect();
    let maps = &mut [map];
    let t = Target::new(maps, 0, 7_000).unwrap();
    let nodes = &maps[0].scene.nodes;
    let capture = || Order::capture(nodes, &t, 0..nodes.len()).unwrap();
    let csv = json!({
        "type":"data","dataLanguage":"csv",
        "dataText":"1,\"north\neast\",7,ok\r\n".repeat(1_000_000)
    });
    let mut samples: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::with_capacity(60));
    for pass in 0..70 {
        for j in 0..3 {
            let i = (pass + j) % 3;
            let start = Instant::now();
            match i {
                0 => {
                    // Previous implementation, including its initial lookup by ID.
                    let items: Vec<_> = nodes
                        .iter()
                        .enumerate()
                        .map(|(index, n)| Target {
                            page: t.page,
                            index,
                            id: n.id.clone(),
                        })
                        .collect();
                    assert_eq!(items.iter().position(|row| row.id == t.id), Some(t.index));
                    drop(black_box(items));
                }
                1 => {
                    let order = capture();
                    assert_eq!(order.current().id, t.id);
                    drop(black_box(order));
                }
                _ => content::check_csv_preview(black_box(&csv)),
            }
            if pass >= 10 {
                samples[i].push(start.elapsed().as_secs_f64() * 1000.);
            }
        }
    }
    let mut order = capture();
    for _ in 0..nodes.len() {
        let row = order.current();
        assert_eq!(row.node(maps).unwrap().id, nodes[order.index].id);
        order.step(true);
    }
    assert_eq!(order.current().id, t.id);
    let next = nodes[t.index + 1].id.clone();
    maps[0].scene.nodes.remove(t.index);
    maps[0].scene.nodes.reverse();
    assert!(order.rebase(maps, |_| true));
    assert_eq!(order.current().node(maps).unwrap().id, next);
    for (name, mut ms) in ["strings 10000", "packed 10000", "csv 1000000"]
        .into_iter()
        .zip(samples)
    {
        ms.sort_by(f64::total_cmp);
        println!(
            "quick look {name} ms p50 {:.5} p95 {:.5} max {:.5}",
            (ms[29] + ms[30]) * 0.5,
            ms[56],
            ms[59]
        );
    }
}
