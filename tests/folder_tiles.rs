use serde_json::json;
use std::fs;
use tempfile::tempdir;
use videron_map::{
    folder_tiles::{count, rows},
    folders::FolderMap,
    legacy_workspace,
    storage::Store,
};

fn ids<'a>(
    maps: &'a [FolderMap],
    page: usize,
    store: Option<&Store>,
    by_date: bool,
) -> Vec<&'a str> {
    rows(maps, page, store, by_date)
        .into_iter()
        .map(|row| {
            assert_eq!(row.depth, 0);
            assert!(row.track.is_none() && row.column.is_none());
            match row.note {
                Some(i) => {
                    assert_eq!(row.page, page);
                    maps[page].scene.nodes[i].id.as_str()
                }
                None => maps[row.page].id.as_str(),
            }
        })
        .collect()
}

#[test]
fn direct_children_first_then_visible_natural_names_without_moving_notes() {
    let data = json!({
        "areas":[
            {"id":"parent"},
            {"id":"ten","name":"Папка 10","parentId":"parent"},
            {"id":"two","name":"папка 2","parentId":"parent"},
            {"id":"nested","parentId":"two"},
            {"id":"seat","parentId":"parent","grid":{"cols":1,"rows":1}}
        ],
        "notes":[
            {"id":"z","title":"Z","areaId":"parent"},
            {"id":"secret1","title":"Я","areaId":"parent"},
            {"id":"n10","title":"Ёлка 10","areaId":"seat","slot":0},
            {"id":"n2","title":"елка 2","areaId":"parent"},
            {"id":"n02","title":"ёЛКа 02","areaId":"parent"},
            {"id":"secret2","title":"А","areaId":"parent"},
            {"id":"inside","areaId":"two"},
            {"id":"other"}
        ]
    });
    let mut maps = legacy_workspace::read(&data.to_string()).unwrap().maps;
    for node in &mut maps[1].scene.nodes {
        node.locked = node.id.starts_with("secret");
    }
    let expected = ["two", "ten", "secret1", "secret2", "n2", "n02", "n10", "z"];
    assert_eq!(ids(&maps, 1, None, false), expected);
    assert_eq!(count(&maps[1]), expected.len());
    assert_eq!(count(&maps[3]), 2);
    assert_eq!(count(&maps[2]), 0);
    assert!(rows(&maps, 2, None, false).is_empty());
    assert!(rows(&maps, usize::MAX, None, false).is_empty());
    assert_eq!(maps[1].scene.nodes[0].id, "z");
    assert_eq!(maps[1].markers[0].target, 2);
    // Never use a locked title even if its underlying node still has one.
    maps[1].scene.nodes[1].title = "0".into();
    assert_eq!(ids(&maps, 1, None, true), expected);
}

#[test]
fn newest_direct_note_sets_folder_date_and_pending_edits_take_effect() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("tiles.json");
    let data = json!({
        "areas":[
            {"id":"a","name":"A"},
            {"id":"z","name":"Z"},
            {"id":"deep","parentId":"a"},
            {"id":"b","name":"B"}
        ],
        "notes":[
            {"id":"n10","title":"Note 10","modified":200},
            {"id":"n2","title":"Note 2","created":300,"modified":100},
            {"id":"n30","title":"Note 30","created":300},
            {"id":"n3","title":"Note 3","modified":200},
            {"id":"inside-a","areaId":"a","created":40,"body":[]},
            {"id":"inside-z","areaId":"z","modified":50},
            {"id":"older","areaId":"z","modified":10},
            {"id":"nested","areaId":"deep","modified":900}
        ]
    });
    fs::write(&path, data.to_string()).unwrap();
    let mut opened = Store::open(&path, None).unwrap();
    let maps = &opened.file.maps;
    assert_eq!(
        ids(maps, 0, Some(&opened.store), false),
        ["a", "b", "z", "n2", "n3", "n10", "n30"]
    );
    assert_eq!(
        ids(maps, 0, Some(&opened.store), true),
        ["z", "a", "b", "n30", "n3", "n10", "n2"]
    );
    opened.store.edit_note("inside-a", "Edited", &[]).unwrap();
    assert_eq!(ids(maps, 0, Some(&opened.store), true)[0], "a");
}

#[test]
fn ten_thousand_tiles_stay_bound_to_the_same_map_nodes() {
    // Multiplication by a number coprime to N gives every index exactly
    // once, without a random seed or an already sorted input.
    const N: usize = 10_000;
    let base = videron_map::Scene::demo().nodes.remove(0);
    let mut map = FolderMap::default();
    for index in 0..N {
        let rank = (index * 7919) % N;
        let mut node = base.clone();
        node.id = index.to_string();
        node.title = format!("Заметка {rank}");
        node.locked = false;
        node.pos = videron_map::p(index as f32, -(index as f32));
        map.scene.nodes.push(node);
    }
    let maps = [map];
    let order = rows(&maps, 0, None, false);
    assert_eq!(order.len(), N);
    for (rank, item) in order.into_iter().enumerate() {
        let index = item.note.unwrap();
        let original = &maps[0].scene.nodes[index];
        assert_eq!(original.id, index.to_string());
        assert_eq!(original.pos.x, index as f32);
        assert_eq!(original.title, format!("Заметка {rank}"));
    }
}
