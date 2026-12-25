//! A single grid edit or a single-page ink insertion/removal can be replayed
//! against the live objects. Transfers and changes to groups still validate
//! the complete layout before touching either end.
use super::*;

impl Change {
    pub(super) fn replay(&mut self, maps: &mut [FolderMap], graph: &Projection) -> Result<Outcome> {
        let ([from], [to]) = (self.from.as_mut_slice(), self.to.as_mut_slice()) else {
            return self.apply(maps, graph);
        };
        // Only grid metadata edits select the same grid at both ends.
        let grid = self.before.grid.filter(|id| self.after.grid == Some(*id));
        if grid.is_none() && (from.ink.len() == to.ink.len() || from.frames != to.frames) {
            return self.apply(maps, graph);
        }
        let map = maps.get(from.index).ok_or(STALE)?;
        if map.id != from.id
            || map.scene.active()
            || map.scene.settling()
            || (from.index != 0 && !attached(&owners(maps)?, from.index))
        {
            return Err(STALE);
        }
        if let Some(id) = grid {
            replay_grid(&mut maps[from.index], from.grid(id)?, to.grid(id)?)?;
        } else {
            replay_ink(maps, from, to)?;
        }
        let map = &mut maps[from.index];
        for node in &mut map.scene.nodes {
            node.selected = to.selected.contains(&node.id);
        }
        map.selected_ink = map
            .ink
            .iter()
            .map(|art| art.id)
            .filter(|id| to.selected_ink.contains(id))
            .collect();
        Ok(self.after)
    }
}

fn replay_grid(map: &mut FolderMap, from: &mut Grid, to: &mut Grid) -> Result<()> {
    let mut grids = map
        .grids
        .iter()
        .enumerate()
        .filter(|(_, g)| g.id == from.id);
    let (index, live) = grids.next().ok_or(STALE)?;
    if grids.next().is_some() {
        return Err(STALE);
    }
    let mut next = live.clone();
    if from.title != to.title {
        if live.title != from.title {
            return Err(STALE);
        }
        next.title.clone_from(&to.title);
    }
    if from.color != to.color {
        if live.color != from.color {
            return Err(STALE);
        }
        next.color = to.color;
    }
    let resized = (from.cols, from.rows) != (to.cols, to.rows);
    let spaced = from.step != to.step;
    if resized || spaced || from.center != to.center {
        if live.cols != from.cols
            || live.rows != from.rows
            || live.stages != from.stages
            || live.step != from.step
            || live.slots.len() != from.slots.len()
        {
            return Err(STALE);
        }
        // Never snap a missing, duplicated, regrouped or independently moved
        // note back onto a grid just because a stale slot still names it.
        let mut seats = HashMap::new();
        for (i, slot) in live.slots.iter().enumerate() {
            if let Some(id) = slot
                && seats.insert(id, live.position(i)).is_some()
            {
                return Err(STALE);
            }
        }
        if map
            .frames
            .iter()
            .flat_map(|f| &f.members)
            .any(|id| seats.contains_key(id))
            || map
                .grids
                .iter()
                .filter(|g| g.id != live.id)
                .flat_map(|g| g.slots.iter().flatten())
                .any(|id| seats.contains_key(id))
        {
            return Err(STALE);
        }
        let mut found = HashSet::new();
        for n in &map.scene.nodes {
            if let Some(pos) = seats.get(&n.id)
                && (*pos != n.pos || !found.insert(&n.id))
            {
                return Err(STALE);
            }
        }
        if found.len() != seats.len() {
            return Err(STALE);
        }
        if resized {
            restore_dimensions(&mut next, from, to)?;
        }
        if (spaced && !next.set_step(to.step))
            || (!resized && !spaced && live.center != from.center)
        {
            return Err(STALE);
        }
        // Preserve the live first seat for a resize or spacing change. If
        // nothing moved, restore the exact centre to avoid f32 round trips.
        if live.center == from.center {
            next.center = to.center;
        }
        next.align(&mut map.scene.nodes);
    }
    map.scene.tints_dirty |= next.slots != live.slots || next.color != live.color;
    // Include later arrivals when reversing the operation again. No older
    // snapshot of the rest of the map is written back.
    *from = std::mem::replace(&mut map.grids[index], next.clone());
    *to = next;
    update_locks(map);
    Ok(())
}

fn restore_dimensions(next: &mut Grid, from: &Grid, to: &Grid) -> Result<()> {
    let old: HashMap<_, _> = from
        .slots
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.as_ref().map(|id| (id, i)))
        .collect();
    let mut moved = Vec::new();
    for (dest, slot) in to.slots.iter().enumerate() {
        let Some(id) = slot else { continue };
        let src = *old.get(id).ok_or(STALE)?;
        let (row, col) = (dest / to.cols, dest % to.cols);
        if (src / from.cols, src % from.cols) != (row, col) {
            if next.slots[src].as_ref() != Some(id) {
                return Err(STALE);
            }
            next.slots[src] = None;
            moved.push((row, col, id));
        }
    }
    // Reserve destinations in the overlapping rectangle before resize
    // compacts later arrivals. An occupied return seat is a real conflict.
    for &(row, col, id) in &moved {
        if row < from.rows
            && col < from.cols
            && next.slots[row * from.cols + col]
                .replace(id.clone())
                .is_some()
        {
            return Err(STALE);
        }
    }
    if !next.resize(to.cols, to.rows) {
        return Err(STALE);
    }
    for (row, col, id) in moved {
        if (row >= from.rows || col >= from.cols)
            && next.slots[row * to.cols + col]
                .replace(id.clone())
                .is_some()
        {
            return Err(STALE);
        }
    }
    Ok(())
}

fn replay_ink(maps: &mut [FolderMap], from: &Page, to: &Page) -> Result<()> {
    let inserting = from.ink.len() < to.ink.len();
    let (full, short) = if inserting { (to, from) } else { (from, to) };
    let changed: HashMap<_, _> = full
        .ink
        .iter()
        .filter_map(|a| a.payload.as_deref().map(|item| (a.id, item)))
        .collect();
    if changed.len() != full.ink.len() - short.ink.len()
        || maps
            .iter()
            .flat_map(|m| &m.frames)
            .flat_map(|f| &f.ink)
            .any(|id| changed.contains_key(id))
    {
        return Err(STALE);
    }
    let mut indexes = HashMap::new();
    for (page, map) in maps.iter().enumerate() {
        for (i, item) in map.ink.iter().enumerate() {
            if let Some(expected) = changed.get(&item.id)
                && (inserting || page != from.index || *expected != item)
            {
                return Err(STALE);
            }
            if page == from.index && indexes.insert(item.id, i).is_some() {
                return Err(STALE);
            }
        }
    }
    let ink = &mut maps[from.index].ink;
    if !inserting {
        if changed.keys().any(|id| !indexes.contains_key(id)) {
            return Err(STALE);
        }
        ink.retain(|item| !changed.contains_key(&item.id));
        return Ok(());
    }
    // Each run returns before its surviving next neighbour, or just after
    // its previous neighbour. New strokes retain their order and content.
    let mut insertions = HashMap::<usize, Vec<Ink>>::new();
    let mut at = 0usize;
    for art in &full.ink {
        let Some(item) = art.payload.as_deref() else {
            at += 1;
            continue;
        };
        let index = short
            .ink
            .get(at)
            .and_then(|a| indexes.get(&a.id).copied())
            .or_else(|| {
                at.checked_sub(1)
                    .and_then(|i| indexes.get(&short.ink[i].id))
                    .map(|i| i + 1)
            })
            .unwrap_or(at.min(ink.len()));
        insertions.entry(index).or_default().push(item.clone());
    }
    let mut restored = Vec::with_capacity(ink.len() + changed.len());
    for (i, item) in ink.drain(..).enumerate() {
        if let Some(run) = insertions.remove(&i) {
            restored.extend(run);
        }
        restored.push(item);
    }
    if let Some(run) = insertions.remove(&indexes.len()) {
        restored.extend(run);
    }
    *ink = restored;
    Ok(())
}
