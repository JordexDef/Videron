//! Manual pins and grid seats share a list filter, but are independent in
//! the file. Keep only the touched flags or placements in board history.
use super::{
    Board, FolderMap, Outcome, Pos, Result, STALE, Step, attached_batch, owners, update_locks,
};
use crate::folder_layout;
use std::collections::{HashMap, HashSet};

pub(super) struct PinEdit {
    page: usize,
    pub(super) ids: Vec<String>,
    pub(super) editor_serial: Option<u64>,
    changes: Vec<Changes>,
}

struct Changes {
    page: usize,
    folder: String,
    items: Vec<(usize, Action)>,
}

enum Action {
    Pin(bool),
    Release {
        grid: usize,
        grid_id: u64,
        slot: usize,
        from: Pos,
        to: Pos,
    },
}

// Resolve by stable ID on each replay. Unrelated notes may have been
// inserted, reordered or edited since the command was issued.
fn resolve(maps: &[FolderMap], page: usize, ids: &[String]) -> Result<Vec<(usize, usize)>> {
    let targets: HashMap<_, _> = ids
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    if page >= maps.len()
        || ids.is_empty()
        || targets.len() != ids.len()
        || targets.contains_key("")
    {
        return Err(STALE);
    }
    let mut found = vec![None; ids.len()];
    for (p, map) in maps.iter().enumerate() {
        for (i, node) in map.scene.nodes.iter().enumerate() {
            if let Some(&id) = targets.get(node.id.as_str())
                && found[id].replace((p, i)).is_some()
            {
                return Err(STALE);
            }
        }
    }
    let found: Vec<_> = found.into_iter().collect::<Option<_>>().ok_or(STALE)?;
    let pages = std::iter::once(page).chain(found.iter().map(|&(p, _)| p));
    if !attached_batch(owners(maps)?, pages, false) {
        return Err(STALE);
    }
    Ok(found)
}

fn release(map: &FolderMap, selected: &[(usize, usize)]) -> Result<Vec<(usize, Action)>> {
    let indices: HashSet<_> = selected.iter().map(|&(_, i)| i).collect();
    let mut free: HashMap<_, _> = folder_layout::release(map, &indices)
        .notes
        .into_iter()
        .collect();
    // Keep the lookup proportional to the selection, even on a full grid.
    let mut slots: HashMap<_, _> = selected
        .iter()
        .map(|&(_, i)| (map.scene.nodes[i].id.as_str(), None))
        .collect();
    for (grid, g) in map.grids.iter().enumerate() {
        for (slot, occupant) in g.slots.iter().enumerate() {
            if let Some(place) = occupant.as_deref().and_then(|id| slots.get_mut(id))
                && place.replace((grid, slot)).is_some()
            {
                return Err(STALE);
            }
        }
    }
    let mut items = Vec::with_capacity(selected.len());
    for &(id, i) in selected {
        let n = &map.scene.nodes[i];
        let (grid, slot) = slots.remove(n.id.as_str()).flatten().ok_or(STALE)?;
        items.push((
            id,
            Action::Release {
                grid,
                grid_id: map.grids[grid].id,
                slot,
                from: n.pos,
                to: free.remove(&i).ok_or(STALE)?,
            },
        ));
    }
    Ok(items)
}

impl PinEdit {
    pub(super) fn apply(&self, maps: &mut [FolderMap], redo: bool) -> Result<Outcome> {
        let found = resolve(maps, self.page, &self.ids)?;
        self.commit(maps, &found, redo)
    }

    fn commit(
        &self,
        maps: &mut [FolderMap],
        found: &[(usize, usize)],
        redo: bool,
    ) -> Result<Outcome> {
        // Check all branches first. If a seat is taken, undo must not
        // change another branch or displace its new occupant.
        for change in &self.changes {
            let map = maps.get(change.page).ok_or(STALE)?;
            if map.id != change.folder || map.scene.active() || map.scene.settling() {
                return Err(STALE);
            }
            for &(id, ref action) in &change.items {
                let (p, index) = found[id];
                if p != change.page {
                    return Err(STALE);
                }
                let n = &map.scene.nodes[index];
                match *action {
                    Action::Pin(value) => {
                        let expected = if redo { !value } else { value };
                        if map.scene.seated(n) || n.pinned != expected {
                            return Err(STALE);
                        }
                    }
                    Action::Release {
                        grid,
                        grid_id,
                        slot,
                        from,
                        to,
                    } => {
                        let g = map.grids.get(grid).ok_or(STALE)?;
                        if g.id != grid_id
                            || g.slots.get(slot).ok_or(STALE)?.as_ref() != redo.then_some(&n.id)
                            || g.position(slot) != from
                            || n.pos != if redo { from } else { to }
                            || map.scene.seated(n) != redo
                        {
                            return Err(STALE);
                        }
                    }
                }
            }
        }
        for change in &self.changes {
            let map = &mut maps[change.page];
            for &(id, ref action) in &change.items {
                let n = &mut map.scene.nodes[found[id].1];
                match *action {
                    Action::Pin(_) => n.pinned = !n.pinned,
                    Action::Release {
                        grid,
                        slot,
                        from,
                        to,
                        ..
                    } => {
                        n.pos = if redo { to } else { from };
                        map.grids[grid].slots[slot] = (!redo).then(|| n.id.clone());
                    }
                }
            }
            if matches!(change.items[0].1, Action::Release { .. }) {
                map.scene.tints_dirty = true;
                update_locks(map);
            }
        }
        Ok(Outcome::page(self.page))
    }
}

impl Board {
    /// Set explicit pins only. Notes held by grids keep their previous
    /// manual preference even in a mixed selection.
    pub fn set_pins(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        pinned: bool,
    ) -> Result<bool> {
        self.edit_pins(maps, page, ids, Some(pinned), None)
    }

    /// Join the editor undo timeline only for a pin made from that editor.
    pub fn set_editor_pin(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        id: &String,
        pinned: bool,
    ) -> Result<bool> {
        self.edit_pins(
            maps,
            page,
            std::slice::from_ref(id),
            Some(pinned),
            Some(Step::next_placement_serial()),
        )
    }

    /// Keep notes on their existing folder maps, freeing only their seats.
    pub fn take_out_of_grid(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
    ) -> Result<bool> {
        self.edit_pins(maps, page, ids, None, None)
    }

    fn edit_pins(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        pin: Option<bool>,
        editor_serial: Option<u64>,
    ) -> Result<bool> {
        let found = resolve(maps, page, ids)?;
        let mut by_page = HashMap::<usize, Vec<_>>::new();
        for (id, &(p, i)) in found.iter().enumerate() {
            let scene = &maps[p].scene;
            let n = &scene.nodes[i];
            let change = match pin {
                Some(value) => n.pinned != value && !scene.seated(n),
                None => scene.seated(n),
            };
            if change {
                by_page.entry(p).or_default().push((id, i));
            }
        }
        if by_page.is_empty() {
            return Ok(false);
        }
        let mut changes = Vec::with_capacity(by_page.len());
        for (p, selected) in by_page {
            let map = &maps[p];
            let items = match pin {
                Some(value) => selected
                    .into_iter()
                    .map(|(id, _)| (id, Action::Pin(value)))
                    .collect(),
                None => release(map, &selected)?,
            };
            changes.push(Changes {
                page: p,
                folder: map.id.clone(),
                items,
            });
        }
        let edit = PinEdit {
            page,
            ids: ids.to_owned(),
            editor_serial,
            changes,
        };
        self.finish(maps);
        edit.commit(maps, &found, true)?;
        self.push(Step::Pins(edit));
        Ok(true)
    }
}
