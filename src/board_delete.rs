//! A deletion changes both the public graph and the map. Record placements
//! and appearance here. Rebuild display text from the current store on undo.
use super::{
    Board, FolderMap, FrameGroup, Node, Outcome, Pos, Projection, Result, STALE, Step, owners,
    update_locks,
};
use crate::{Appearance, legacy_note, storage::Store};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) struct Deletion {
    page: usize,
    pub(super) ids: Vec<String>,
    pages: Vec<Removal>,
    // Parent first, one entry per distinct folder on an affected path.
    // No clone of the map, encrypted records or unrelated folder contents.
    ancestry: Vec<(usize, String, usize)>,
    deleted_count: usize,
}

#[derive(Clone, PartialEq)]
struct Removal {
    page: usize,
    folder: String,
    count: usize,
    nodes: Vec<Place>,
    // Only affected slots and groups. No snapshots of other notes, large
    // empty grids, canvas data, credentials or drawing point buffers.
    seats: Vec<Seat>,
    frames: Vec<(usize, FrameGroup)>,
}

#[derive(Clone, PartialEq)]
struct Place {
    id: usize,
    index: usize,
    point: Pos,
    pinned: bool,
    style: DeletedStyle,
}

// Parsing the stored note alone would lose unsaved map edits and area tint.
// Leave its automatic radius and protected state tied to the current record.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct DeletedStyle {
    color: usize,
    inherited_tint: Option<u32>,
    appearance: Appearance,
}

impl DeletedStyle {
    pub(super) fn capture(node: &Node) -> Self {
        Self {
            color: node.color,
            inherited_tint: node.inherited_tint,
            appearance: node.appearance,
        }
    }

    pub(super) fn restore(self, node: &mut Node) {
        node.inherited_tint = self.inherited_tint;
        node.set_appearance(self.appearance);
        node.color = self.color;
    }
}

#[derive(Clone, PartialEq)]
struct Seat {
    grid: usize,
    grid_id: u64,
    slot: usize,
    point: Pos,
    id: usize,
}

type Targets<'a> = HashMap<&'a str, usize>;

fn prune(frame: &mut FrameGroup, targets: &Targets<'_>) -> bool {
    frame
        .members
        .retain(|id| !targets.contains_key(id.as_str()));
    frame.members.len() + frame.ink.len() >= 2
}

impl Removal {
    fn capture(maps: &[FolderMap], targets: &Targets<'_>) -> Result<Vec<Self>> {
        let mut found = vec![None; targets.len()];
        let mut pages = Vec::new();
        for (page, map) in maps.iter().enumerate() {
            let mut nodes = Vec::new();
            for (index, n) in map.scene.nodes.iter().enumerate() {
                let Some(&id) = targets.get(n.id.as_str()) else {
                    continue;
                };
                if found[id].replace(page).is_some() {
                    return Err(STALE);
                }
                nodes.push(Place {
                    id,
                    index,
                    point: n.pos,
                    pinned: n.pinned,
                    style: DeletedStyle::capture(n),
                });
            }
            if nodes.is_empty() {
                continue;
            }
            if map.scene.active() || map.scene.settling() {
                return Err(STALE);
            }
            let mut seats = Vec::new();
            for (grid, g) in map.grids.iter().enumerate() {
                for (slot, occupant) in g.slots.iter().enumerate() {
                    if let Some(&id) = occupant.as_deref().and_then(|s| targets.get(s)) {
                        if found[id] != Some(page) {
                            return Err(STALE);
                        }
                        seats.push(Seat {
                            grid,
                            grid_id: g.id,
                            slot,
                            point: g.position(slot),
                            id,
                        });
                    }
                }
            }
            let frames = map
                .frames
                .iter()
                .enumerate()
                .filter(|(_, f)| f.members.iter().any(|id| targets.contains_key(id.as_str())))
                .map(|(index, f)| (index, f.clone()))
                .collect();
            pages.push(Self {
                page,
                folder: map.id.clone(),
                count: map.scene.nodes.len(),
                nodes,
                seats,
                frames,
            });
        }
        if found.contains(&None) {
            return Err(STALE);
        }
        Ok(pages)
    }

    fn remove(&self, map: &mut FolderMap, targets: &Targets<'_>) {
        map.scene
            .nodes
            .retain(|n| !targets.contains_key(n.id.as_str()));
        for seat in &self.seats {
            map.grids[seat.grid].slots[seat.slot] = None;
        }
        if !self.frames.is_empty() {
            map.frames.retain_mut(|f| prune(f, targets));
        }
    }

    // A vanished page has no paint order on its parent. Append the batch
    // without replacing any live items. A grid promoted with the page may
    // have moved, but only its original, still-empty slot is eligible.
    fn promote(
        &mut self,
        map: &FolderMap,
        old: &Self,
        targets: &Targets<'_>,
        grids: &HashMap<(usize, u64), usize>,
    ) -> Result<()> {
        let start = self.nodes.len();
        for place in &old.nodes {
            let mut item = place.clone();
            item.index = self.count;
            self.nodes.push(item);
            self.count += 1;
        }
        if !old.seats.is_empty() {
            let seats: HashMap<_, _> = old.seats.iter().map(|s| (s.id, s)).collect();
            for node in &mut self.nodes[start..] {
                let Some(seat) = seats.get(&node.id) else {
                    continue;
                };
                if let Some(&grid) = grids.get(&(self.page, seat.grid_id)) {
                    let g = &map.grids[grid];
                    if g.slots.get(seat.slot) != Some(&None) {
                        return Err(STALE);
                    }
                    node.point = g.position(seat.slot);
                    self.seats.push(Seat {
                        grid,
                        point: node.point,
                        ..(*seat).clone()
                    });
                }
            }
        }
        // Keep a self-contained frame together. Never reach into another
        // live group or claim its drawing after the original folder is gone.
        for (_, frame) in &old.frames {
            if frame.ink.is_empty()
                && frame
                    .members
                    .iter()
                    .all(|id| targets.contains_key(id.as_str()))
            {
                self.frames.push((usize::MAX, frame.clone()));
            }
        }
        Ok(())
    }

    fn prepare_restore(
        &self,
        map: &FolderMap,
        ids: &[String],
        targets: &Targets<'_>,
        store: &Store,
    ) -> Result<Restore> {
        if map.id != self.folder
            || map.scene.nodes.len() + self.nodes.len() != self.count
            || map.scene.active()
            || map.scene.settling()
        {
            return Err(STALE);
        }
        for seat in &self.seats {
            let g = map.grids.get(seat.grid).ok_or(STALE)?;
            if g.id != seat.grid_id
                || g.slots.get(seat.slot) != Some(&None)
                || g.position(seat.slot) != seat.point
            {
                return Err(STALE);
            }
        }

        let mut nodes = Vec::with_capacity(self.nodes.len());
        for place in &self.nodes {
            let mut node = legacy_note::parse(store.note(&ids[place.id])?, place.index)?;
            node.pos = place.point;
            node.pinned = place.pinned;
            place.style.restore(&mut node);
            node.selected = true;
            nodes.push((place.index, node));
        }

        // A group with one object left was dissolved when deleting. A larger
        // group still exists and must match its remaining members exactly.
        let mut frames = None;
        if !self.frames.is_empty() {
            let mut remaining = map.frames.iter();
            let mut output = Vec::with_capacity(map.frames.len() + self.frames.len());
            for (at, frame) in &self.frames {
                output.extend(remaining.by_ref().take(*at - output.len()).cloned());
                if output.len() != *at {
                    return Err(STALE);
                }
                let mut expected = frame.clone();
                if prune(&mut expected, targets) && remaining.next() != Some(&expected) {
                    return Err(STALE);
                }
                output.push(frame.clone());
            }
            output.extend(remaining.cloned());
            // A dissolved pair may now have lost its survivor, or the
            // survivor may already belong to a different group or grid.
            let mut available: HashSet<_> = map
                .scene
                .nodes
                .iter()
                .map(|n| n.id.as_str())
                .chain(nodes.iter().map(|(_, n)| n.id.as_str()))
                .collect();
            for id in map.grids.iter().flat_map(|g| g.slots.iter().flatten()) {
                available.remove(id.as_str());
            }
            let mut ink: HashSet<_> = map.ink.iter().map(|item| item.id).collect();
            let mut frame_ids = HashSet::new();
            for f in &output {
                if !frame_ids.insert(f.id)
                    || !f.members.iter().all(|id| available.remove(id.as_str()))
                    || !f.ink.iter().all(|id| ink.remove(id))
                {
                    return Err(STALE);
                }
            }
            frames = Some(output);
        }
        Ok(Restore { nodes, frames })
    }

    fn restore(&self, map: &mut FolderMap, ids: &[String], restore: Restore) {
        // Merge in the original paint order in linear time. Inserting each
        // note separately would repeatedly shift a large map's entire tail.
        let mut kept = std::mem::take(&mut map.scene.nodes).into_iter();
        let mut ordered = Vec::with_capacity(self.count);
        for (at, node) in restore.nodes {
            ordered.extend(kept.by_ref().take(at - ordered.len()));
            ordered.push(node);
        }
        ordered.extend(kept);
        map.scene.nodes = ordered;
        map.scene.tints_dirty = true;
        for seat in &self.seats {
            map.grids[seat.grid].slots[seat.slot] = Some(ids[seat.id].clone());
        }
        if let Some(frames) = restore.frames {
            map.frames = frames;
        }
    }
}

struct Restore {
    nodes: Vec<(usize, Node)>,
    frames: Option<Vec<FrameGroup>>,
}

impl Deletion {
    // Validate all affected branches once. A chain of nested folders with a
    // deleted note at each level must not walk back to its root N times.
    fn ancestry(&self, maps: &[FolderMap]) -> Result<Vec<(usize, String, usize)>> {
        let parents = owners(maps)?;
        let mut known = vec![false; maps.len()];
        *known.first_mut().ok_or(STALE)? = true;
        let mut tree = Vec::new();
        let mut path = Vec::new();
        for mut i in std::iter::once(self.page).chain(self.pages.iter().map(|p| p.page)) {
            while !*known.get(i).ok_or(STALE)? {
                if path.len() >= maps.len() {
                    return Err(STALE);
                }
                let parent = parents[i].ok_or(STALE)?;
                path.push((i, maps[i].id.clone(), parent));
                i = parent;
            }
            for branch in path.drain(..).rev() {
                known[branch.0] = true;
                tree.push(branch);
            }
        }
        Ok(tree)
    }

    // Only rebase an undo when a folder was genuinely dissolved or notes
    // were independently deleted. A cycle, reused map slot, orphan with
    // data, or mismatched store must never authorize a partial restore.
    fn restoration(
        &self,
        maps: &[FolderMap],
        store: &Store,
        targets: &Targets<'_>,
    ) -> Result<Option<(usize, Vec<Removal>)>> {
        let parents = owners(maps)?;
        if maps.first().is_none_or(|m| !m.id.is_empty())
            || !super::attached_batch(
                parents.clone(),
                self.ancestry
                    .iter()
                    .map(|x| x.0)
                    .filter(|&i| i < maps.len()),
                true,
            )
        {
            return Err(STALE);
        }
        let mut fallback = HashMap::new();
        for &(i, ref id, parent) in &self.ancestry {
            if let Some(map) = maps.get(i) {
                if map.id != *id {
                    return Err(STALE);
                }
                if parents[i].is_some() {
                    continue;
                }
                if !map.scene.nodes.is_empty()
                    || !map.markers.is_empty()
                    || !map.grids.is_empty()
                    || !map.frames.is_empty()
                    || !map.ink.is_empty()
                    || map.scene.active()
                    || map.scene.settling()
                {
                    return Err(STALE);
                }
            }
            fallback.insert(i, fallback.get(&parent).copied().unwrap_or(parent));
        }
        let missing = store.deleted_count().saturating_sub(self.deleted_count);
        let returned = self.deleted_count.saturating_sub(store.deleted_count());
        if fallback.is_empty() && missing == 0 && returned == 0 {
            return Ok(None);
        }
        let mut seen = HashSet::with_capacity(store.live_count());
        for n in maps.iter().flat_map(|m| &m.scene.nodes) {
            if !seen.insert(n.id.as_str()) || store.note(&n.id).is_err() {
                return Err(STALE);
            }
        }
        if seen.len() != store.live_count() {
            return Err(STALE);
        }
        let mut plan = BTreeMap::new();
        let destinations: HashSet<_> = fallback.values().copied().collect();
        let mut lost = 0;
        let mut added = 0;
        for old in &self.pages {
            if fallback.contains_key(&old.page) {
                continue;
            }
            let kept = maps[old.page].scene.nodes.len();
            let count = kept + old.nodes.len();
            if !destinations.contains(&old.page) {
                added += count.saturating_sub(old.count);
            }
            lost += old.count.saturating_sub(count);
            if added > returned || lost > missing {
                return Err(STALE);
            }
            let mut page = old.clone();
            page.count = count;
            for (offset, place) in page.nodes.iter_mut().enumerate() {
                place.index = place.index.min(kept + offset);
            }
            plan.insert(old.page, page);
        }
        let grids = destinations
            .iter()
            .flat_map(|&page| {
                maps[page]
                    .grids
                    .iter()
                    .enumerate()
                    .map(move |(i, g)| ((page, g.id), i))
            })
            .collect();
        for old in &self.pages {
            let Some(&page) = fallback.get(&old.page) else {
                continue;
            };
            let map = &maps[page];
            let dest = plan.entry(page).or_insert_with(|| Removal {
                page,
                folder: map.id.clone(),
                count: map.scene.nodes.len(),
                nodes: Vec::new(),
                frames: Vec::new(),
                seats: Vec::new(),
            });
            dest.promote(map, old, targets, &grids)?;
        }
        for page in plan.values_mut() {
            page.seats.sort_unstable_by_key(|s| (s.grid, s.slot));
            let mut end = maps[page.page].frames.len();
            for (at, frame) in &mut page.frames {
                if *at == usize::MAX {
                    *at = end;
                }
                let remaining = frame.ink.len()
                    + frame
                        .members
                        .iter()
                        .filter(|id| !targets.contains_key(id.as_str()))
                        .count();
                if remaining < 2 {
                    end += 1;
                }
            }
        }
        let page = fallback.get(&self.page).copied().unwrap_or(self.page);
        Ok(Some((page, plan.into_values().collect())))
    }

    pub(super) fn apply(
        &mut self,
        maps: &mut [FolderMap],
        graph: &mut Projection,
        store: &mut Store,
        deleting: bool,
    ) -> Result<Outcome> {
        let targets: Targets<'_> = self
            .ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        if self.ids.is_empty() || self.ids.len() != targets.len() {
            return Err(STALE);
        }
        if deleting {
            let pages = Removal::capture(maps, &targets)?;
            if !self.pages.is_empty() && pages != self.pages {
                return Err(STALE);
            }
            self.pages = pages;
        } else if maps
            .iter()
            .flat_map(|m| &m.scene.nodes)
            .any(|n| targets.contains_key(n.id.as_str()))
        {
            return Err(STALE);
        }
        let rebased = if deleting {
            self.ancestry = self.ancestry(maps)?;
            None
        } else {
            self.restoration(maps, store, &targets)?
        };

        // Nothing visible changes until every record and every destination
        // has passed validation, including slots in other folders.
        let mut next = store.clone();
        next.set_deleted(&self.ids, deleting)?;
        let projection = next.projection()?;
        if deleting {
            self.deleted_count = next.deleted_count();
            for p in &self.pages {
                let map = &mut maps[p.page];
                map.scene.select_all(false);
                p.remove(map, &targets);
            }
        } else {
            let pages = rebased.as_ref().map(|(_, p)| p).unwrap_or(&self.pages);
            let restores = pages
                .iter()
                .map(|p| p.prepare_restore(&maps[p.page], &self.ids, &targets, &next))
                .collect::<Result<Vec<_>>>()?;
            // Redo must remove exactly what this restore placed, at its
            // actual destination. Do not change the undo record on refusal.
            if let Some((page, pages)) = rebased {
                self.page = page;
                self.pages = pages;
            }
            for (p, restore) in self.pages.iter().zip(restores) {
                let map = &mut maps[p.page];
                map.scene.select_all(false);
                p.restore(map, &self.ids, restore);
            }
        }
        for p in &self.pages {
            let map = &mut maps[p.page];
            map.selected_ink.clear();
            update_locks(map);
        }
        projection.rebuild(maps);
        *graph = projection;
        *store = next;
        Ok(Outcome::page(self.page))
    }
}

impl Board {
    pub fn delete_notes(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        store: &mut Store,
    ) -> Result<Outcome> {
        self.remove_notes(maps, page, ids, store, false)
    }
    pub(super) fn remove_notes(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        store: &mut Store,
        batch: bool,
    ) -> Result<Outcome> {
        self.finish(maps);
        let mut deletion = Deletion {
            page,
            ids: ids.to_vec(),
            pages: Vec::new(),
            ancestry: Vec::new(),
            deleted_count: 0,
        };
        let result = deletion.apply(maps, &mut self.graph, store, true)?;
        self.push(Step::Delete { deletion, batch });
        Ok(result)
    }

    pub(super) fn pending_step(&self, redo: bool) -> Option<&Step> {
        if self.settling.is_some() {
            return None;
        }
        if redo {
            self.redo.last()
        } else {
            self.undo.back()
        }
    }

    pub fn history_deleted_ids(&self, redo: bool) -> Option<&[String]> {
        match self.pending_step(redo)? {
            Step::Delete { deletion, .. } => Some(&deletion.ids),
            Step::Batch(batch) => batch.deleted_ids(),
            _ => None,
        }
    }
}
