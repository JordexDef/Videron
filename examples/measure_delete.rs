//! cargo run --release --locked --no-default-features --example measure_delete
//! Measure one batched map operation and its inverse. Each pair starts in
//! the original state. Excludes parsing the library, painting and disk I/O.
use serde_json::json;
use std::{fs, time::Instant};
use videron_map::storage::Store;

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    for count in [200, 2000, 5000] {
        let notes: Vec<_> = (0..count)
            .map(|i| {
                json!({
                    "id":i.to_string(),"title":format!("Note {i}"),
                    "links":[((i+1)%count).to_string()],
                    "tags":[format!("topic{}",i%13)],
                    "areaId":if i%3==0 { "archive" } else { "" },
                    "body":[{"type":"paragraph","runs":[{"text":"x".repeat(1024)}]}]
                })
            })
            .collect();
        let data = json!({"areas":[{"id":"archive","name":"Archive"}],"notes":notes});
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        let mut f = Store::open(&path, None).unwrap();
        let ids: Vec<_> = (0..count).step_by(2).map(|id| id.to_string()).collect();
        let mut remove = [0.; 15];
        let mut restore = [0.; 15];
        for i in 0..=remove.len() {
            let start = Instant::now();
            f.file
                .board
                .delete_notes(&mut f.file.maps, 0, &ids, &mut f.store)
                .unwrap();
            let deleted = start.elapsed();
            assert_eq!(f.store.public_notes().count(), count / 2);
            let start = Instant::now();
            f.file
                .board
                .history_with_store(&mut f.file.maps, false, &mut f.store)
                .unwrap();
            let restored = start.elapsed();
            assert_eq!(f.store.public_notes().count(), count);
            assert_eq!(f.store.public_links("1").next(), Some("2"));
            if i > 0 {
                remove[i - 1] = deleted.as_secs_f64() * 1000.;
                restore[i - 1] = restored.as_secs_f64() * 1000.;
            }
        }
        remove.sort_by(f64::total_cmp);
        restore.sort_by(f64::total_cmp);
        println!(
            "{} of {count} notes, median delete {:.2} ms, undo {:.2} ms",
            count / 2,
            remove[7],
            restore[7]
        );
    }
}
