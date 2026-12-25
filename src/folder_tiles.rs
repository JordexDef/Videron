//! A flat view of one live folder. Tiles refer to the original indices so
//! changing the sort never affects map order, group membership or selection.
use crate::{
    directory::{Item, Row},
    folder_layout::{natural, sort_name},
    folders::FolderMap,
    storage::Store,
};
use std::collections::HashSet;

/// Count the items a user will see on opening this folder. Grid seats and
/// frames already have their notes in the scene and are not separate pages.
pub fn count(map: &FolderMap) -> usize {
    map.markers.len() + map.scene.nodes.len()
}

pub fn modified(store: &Store, id: &str) -> u64 {
    let Ok(record) = store.note(id) else {
        return 0;
    };
    record["modified"]
        .as_u64()
        .or_else(|| record["created"].as_u64())
        .unwrap_or_default()
}

pub fn rows(maps: &[FolderMap], page: usize, store: Option<&Store>, by_date: bool) -> Vec<Item> {
    let Some(map) = maps.get(page) else {
        return Vec::new();
    };
    let dates = store.filter(|_| by_date);
    let mut tiles = Vec::with_capacity(count(map));
    let mut seen = HashSet::with_capacity(map.markers.len());
    for marker in &map.markers {
        let target = marker.target;
        let Some(child) = maps.get(target) else {
            continue;
        };
        if target == 0 || target == page || !seen.insert(target) {
            continue;
        }
        // As in the Go client, use the newest direct note in a subfolder.
        // Read each record at most once and never descend into grandchildren.
        let date = dates.map_or(0, |store| {
            child
                .scene
                .nodes
                .iter()
                .map(|n| modified(store, &n.id))
                .max()
                .unwrap_or_default()
        });
        let row = Row {
            page: target,
            note: None,
            depth: 0,
        };
        tiles.push((row, sort_name(&child.title), date));
    }
    for (index, node) in map.scene.nodes.iter().enumerate() {
        let date = dates.map_or(0, |store| modified(store, &node.id));
        let name = if node.locked {
            String::new()
        } else {
            sort_name(&node.title)
        };
        let row = Row {
            page,
            note: Some(index),
            depth: 0,
        };
        tiles.push((row, name, date));
    }
    // Stable for equal dates and names, including masked titles.
    tiles.sort_by(|(a, name_a, date_a), (b, name_b, date_b)| {
        a.note
            .is_some()
            .cmp(&b.note.is_some())
            .then_with(|| date_b.cmp(date_a))
            .then_with(|| natural(name_a, name_b))
    });
    tiles.into_iter().map(|(row, _, _)| row.into()).collect()
}
