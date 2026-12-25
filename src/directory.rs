//! Navigation over folder maps. A page may still exist in the undo journal
//! after it has left the tree, so only markers reachable from page 0 count.
use crate::folders::FolderMap;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// For a folder, the page it opens. For a note, the page that owns it.
    pub page: usize,
    pub depth: usize,
    /// Position in the owner's live node array, never the sorted list position.
    pub note: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TrackKey {
    pub page: usize,
    pub grid: u64,
}

/// Labels can repeat, so columns are identified by their position on a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StageKey {
    pub track: TrackKey,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub page: usize,
    pub depth: usize,
    /// Index in the live scene, also for notes displayed under a stage.
    pub note: Option<usize>,
    pub track: Option<TrackKey>,
    pub column: Option<usize>,
}

impl Item {
    pub fn is_folder(self) -> bool {
        self.note.is_none() && self.track.is_none()
    }

    pub fn stage(self) -> Option<StageKey> {
        Some(StageKey {
            track: self.track?,
            column: self.column?,
        })
    }
}

impl From<Row> for Item {
    fn from(row: Row) -> Self {
        Self {
            page: row.page,
            depth: row.depth,
            note: row.note,
            track: None,
            column: None,
        }
    }
}

/// Mark the alphabetical rows in place and optionally emit the hierarchy in
/// seat order. A folded stage must still claim its notes. Removing the lookup
/// entry on first use also prevents a repeated seat from duplicating a note.
fn visit_tracks(
    map: &FolderMap,
    page: usize,
    depth: usize,
    items: &mut [Item],
    mut emit: impl FnMut(Item),
) {
    if !map.grids.iter().any(|g| !g.stages.is_empty()) {
        return;
    }
    let mut notes: HashMap<_, _> = items
        .iter_mut()
        .filter_map(|item| {
            let id = map.scene.nodes[item.note?].id.as_str();
            Some((id, item))
        })
        .collect();
    let mut seen = HashSet::new();
    for grid in &map.grids {
        if grid.stages.is_empty() || grid.stages.len() != grid.cols || !seen.insert(grid.id) {
            continue;
        }
        let track = Item {
            page,
            depth,
            note: None,
            track: Some(TrackKey {
                page,
                grid: grid.id,
            }),
            column: None,
        };
        emit(track);
        for column in 0..grid.cols {
            let stage = Item {
                depth: depth + 1,
                column: Some(column),
                ..track
            };
            emit(stage);
            for id in grid
                .slots
                .iter()
                .skip(column)
                .step_by(grid.cols)
                .take(grid.rows)
                .flatten()
            {
                if let Some(note) = notes.remove(id.as_str()) {
                    note.track = stage.track;
                    note.column = stage.column;
                    emit(Item {
                        depth: depth + 2,
                        ..*note
                    });
                }
            }
        }
    }
}

/// Rebuild after a structural folder change. Note positions, names and
/// membership are read from the live maps when the UI requests rows.
#[derive(Default, Debug)]
pub struct Directory {
    parents: Vec<Option<usize>>,
}

impl Directory {
    pub fn new(maps: &[FolderMap]) -> Self {
        let mut parents = vec![None; maps.len()];
        if !maps.is_empty() {
            // Reserve the root before descending. Assign each page just once,
            // even with repeated markers, a back edge or a malformed target.
            parents[0] = Some(0);
            let mut pending = vec![0];
            while let Some(page) = pending.pop() {
                for marker in &maps[page].markers {
                    if let Some(parent) = parents.get_mut(marker.target)
                        && parent.is_none()
                    {
                        *parent = Some(page);
                        pending.push(marker.target);
                    }
                }
            }
        }
        Self { parents }
    }

    pub fn contains(&self, page: usize) -> bool {
        self.parents.get(page).is_some_and(Option::is_some)
    }

    /// Walk from the page itself to the root, without allocating a path.
    pub fn ancestors(&self, page: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.contains(page).then_some(page), |&p| {
            if p == 0 { None } else { self.parents[p] }
        })
    }

    pub fn path(&self, page: usize) -> Vec<usize> {
        let mut path: Vec<_> = self.ancestors(page).collect();
        path.reverse();
        path
    }

    pub fn can_move_folder(&self, child: usize, dest: usize) -> bool {
        child != 0
            && self.contains(child)
            && self.contains(dest)
            && self.parents[child] != Some(dest)
            && !self.ancestors(dest).any(|p| p == child)
    }

    /// Visible preorder, including the root. Collapsing a folder keeps its row.
    pub fn rows(&self, maps: &[FolderMap], collapsed: &HashSet<usize>) -> Vec<Row> {
        if maps.is_empty() || !self.contains(0) {
            return Vec::new();
        }
        let mut rows = Vec::new();
        let mut pending = vec![Row {
            page: 0,
            depth: 0,
            note: None,
        }];
        while let Some(row) = pending.pop() {
            rows.push(row);
            if row.note.is_none() && !collapsed.contains(&row.page) {
                let start = pending.len();
                self.append_children(maps, row.page, row.depth + 1, &mut pending);
                pending[start..].reverse();
            }
        }
        rows
    }

    /// Flat view of the current level. The current folder is not its own child.
    pub fn list(&self, maps: &[FolderMap], page: usize) -> Vec<Row> {
        let mut rows = Vec::new();
        if self.contains(page) && page < maps.len() {
            self.append_children(maps, page, 0, &mut rows)
        }
        rows
    }

    /// Preserve the order and depth of the flat view, adding only stage metadata.
    pub fn list_items(&self, maps: &[FolderMap], page: usize) -> Vec<Item> {
        let mut items: Vec<_> = self.list(maps, page).into_iter().map(Item::from).collect();
        if !items.is_empty() {
            visit_tracks(&maps[page], page, 0, &mut items, |_| {});
        }
        items
    }

    /// Expand each visible folder into subfolders, tracks and remaining notes.
    /// As in rows(), the explicit stack handles deeply nested imported folders.
    pub fn tree_items(
        &self,
        maps: &[FolderMap],
        collapsed: &HashSet<usize>,
        closed_tracks: &HashSet<TrackKey>,
        closed_stages: &HashSet<StageKey>,
    ) -> Vec<Item> {
        if maps.is_empty() || !self.contains(0) {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut pending = vec![Item::from(Row {
            page: 0,
            depth: 0,
            note: None,
        })];
        while let Some(item) = pending.pop() {
            out.push(item);
            if !item.is_folder() || collapsed.contains(&item.page) {
                continue;
            }
            let depth = item.depth + 1;
            let start = pending.len();
            let mut rows = Vec::new();
            self.append_children(maps, item.page, depth, &mut rows);
            let folders = rows.partition_point(|r| r.note.is_none());
            pending.extend(rows.drain(..folders).map(Item::from));
            let mut notes: Vec<_> = rows.into_iter().map(Item::from).collect();
            visit_tracks(&maps[item.page], item.page, depth, &mut notes, |row| {
                if row.column.is_some() && row.track.is_some_and(|k| closed_tracks.contains(&k))
                    || row.note.is_some() && row.stage().is_some_and(|k| closed_stages.contains(&k))
                {
                    return;
                }
                pending.push(row);
            });
            pending.extend(notes.into_iter().filter(|n| n.track.is_none()));
            pending[start..].reverse();
        }
        out
    }

    fn append_children(&self, maps: &[FolderMap], page: usize, depth: usize, out: &mut Vec<Row>) {
        let map = &maps[page];
        let mut order: Vec<_> = map
            .markers
            .iter()
            .map(|m| m.target)
            .filter(|&p| p != 0 && p < maps.len() && self.parents.get(p) == Some(&Some(page)))
            .collect();
        sort_titles(&mut order, |i| &maps[i].title);
        // A duplicate marker should never repeat the whole branch.
        order.dedup();
        out.extend(order.drain(..).map(|child| Row {
            page: child,
            depth,
            note: None,
        }));

        let nodes = &map.scene.nodes;
        order.extend(0..nodes.len());
        sort_titles(&mut order, |i| &nodes[i].title);
        out.extend(order.into_iter().map(|i| Row {
            page,
            depth,
            note: Some(i),
        }));
    }
}

// Normalize each visible prefix once, instead of re-running Unicode case
// folding at every comparison. The ordering is still the exact old one:
// continue with the full comparator on prefix collisions and break ties by
// live index. Bound the scratch space even for very long imported titles.
fn sort_titles<'a>(order: &mut [usize], title: impl Fn(usize) -> &'a str) {
    const PREFIX: usize = 32;
    let compare = |a, b| name(title(a)).cmp(name(title(b))).then(a.cmp(&b));
    if order.len() < 32 {
        order.sort_unstable_by(|&a, &b| compare(a, b));
        return;
    }
    let mut keys = Vec::with_capacity(order.len() * 12);
    let mut rows = Vec::with_capacity(order.len());
    for &i in order.iter() {
        let start = keys.len();
        // Pack the secondary ё weight into the low bit. Unlike lowercasing
        // a whole string, the per-character rule preserves Greek sigma.
        keys.extend(
            name(title(i))
                .take(PREFIX)
                .map(|(c, yo)| ((c as u32) << 1) | u32::from(yo)),
        );
        rows.push((i, start..keys.len()));
    }
    rows.sort_unstable_by(|(a, x), (b, y)| {
        keys[x.clone()].cmp(&keys[y.clone()]).then_with(|| {
            if x.len() == PREFIX {
                compare(*a, *b)
            } else {
                a.cmp(b)
            }
        })
    });
    for (out, (i, _)) in order.iter_mut().zip(rows) {
        *out = i;
    }
}

// Compare titles without allocating strings or touching note bodies. Ё sits
// between Е and Ж rather than after Я, where Unicode code point order puts it.
fn name(title: &str) -> impl Iterator<Item = (char, bool)> + '_ {
    title
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'ё' { ('е', true) } else { (c, false) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_prefixes_keep_unicode_order_ties_and_repeated_markers() {
        let mut titles: Vec<String> = [
            "",
            "Note",
            "note",
            "е",
            "ё",
            "ж",
            "ЕЁ",
            "ёж",
            "её",
            "Ёж",
            "жизнь",
            "İ",
            "i",
            "Σ",
            "Ος",
            "ΟΣ",
            "слово",
            "😊",
            "\0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for i in 0..128 {
            titles.push(format!("{}{}", "Общий".repeat(12), i % 13));
        }
        titles.extend(["а".repeat(32), "а".repeat(33)]);
        for size in [0, 20, 32, titles.len()] {
            let mut rows: Vec<_> = (0..size).rev().chain((0..size).step_by(7)).collect();
            let mut expected = rows.clone();
            expected
                .sort_unstable_by(|&a, &b| name(&titles[a]).cmp(name(&titles[b])).then(a.cmp(&b)));
            sort_titles(&mut rows, |i| &titles[i]);
            assert_eq!(rows, expected);
        }
    }
}
