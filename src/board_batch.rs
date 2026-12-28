//! A tree selection can span independent maps. A map selection can include
//! drawings. Plan against page metadata first, then commit the whole change
//! with one graph rebuild and undo step.
use super::{
    Board, Change, FolderMap, Outcome, Page, Projection, Result, STALE, Step,
    deletion::DeletedStyle,
};
use crate::{legacy_note, storage::Store};
use std::collections::{BTreeMap, HashMap, HashSet};

/// One root-first pass answers both ancestry questions, including the case
/// where a selected grandchild has a selected ancestor several levels up.
struct Branches {
    selected: Vec<bool>,
    covered: Vec<bool>,
    survivor: Vec<Option<usize>>,
}

impl Branches {
    fn new(maps: &[FolderMap], folders: &[usize]) -> Result<Self> {
        let mut selected = vec![false; maps.len()];
        for &i in folders {
            if i == 0 || std::mem::replace(selected.get_mut(i).ok_or(STALE)?, true) {
                return Err(STALE);
            }
        }
        let mut covered = vec![false; maps.len()];
        let mut survivor = vec![None; maps.len()];
        *survivor.first_mut().ok_or(STALE)? = Some(0);
        let mut pending = vec![0];
        while let Some(parent) = pending.pop() {
            for tile in &maps[parent].markers {
                let i = tile.target;
                if i >= maps.len() || survivor[i].is_some() {
                    return Err(STALE);
                }
                covered[i] = selected[i] || covered[parent];
                survivor[i] = if selected[i] {
                    survivor[parent]
                } else {
                    Some(i)
                };
                pending.push(i);
            }
        }
        if folders.iter().any(|&i| survivor[i].is_none()) {
            return Err(STALE);
        }
        Ok(Self {
            selected,
            covered,
            survivor,
        })
    }

    fn destination(&self, page: usize, target: Option<usize>) -> Result<usize> {
        let remaining = self.survivor.get(page).copied().flatten().ok_or(STALE)?;
        let Some(target) = target else {
            return Ok(remaining);
        };
        if self.survivor.get(target).copied().flatten().is_none() {
            return Err(STALE);
        }
        if self.covered[target] {
            return Err("Нельзя переместить папку в себя или в её подпапку");
        }
        Ok(target)
    }
}

pub(super) struct Batch {
    change: Change,
    // Preserve the actual rows the user chose, not every item in their groups.
    ids: Vec<String>,
    folders: Vec<usize>,
    // Nonempty only for a mixed map deletion, never a tree selection.
    ink_ids: Box<[u64]>,
    // Only deleted notes need a snapshot of their map appearance.
    // The Store owns the note records throughout, including protected ones.
    deleted: Option<HashMap<String, DeletedStyle>>,
}

impl Batch {
    fn plan(
        maps: &[FolderMap],
        page: usize,
        ids: &[String],
        folders: &[usize],
        target: Option<usize>,
        grid: Option<u64>,
        new_folder: bool,
    ) -> Result<Self> {
        let mut branches = Branches::new(maps, folders)?;
        if new_folder {
            // Reserve the detached last slot for this plan only. The tile and
            // all note moves are validated together before touching live maps.
            let child = target.ok_or(STALE)?;
            let map = maps.get(child).ok_or(STALE)?;
            if child + 1 != maps.len()
                || child == page
                || !folders.is_empty()
                || grid.is_some()
                || map.id.is_empty()
                || super::parent(maps, child).is_some()
                || !map.scene.nodes.is_empty()
                || !map.markers.is_empty()
                || !map.grids.is_empty()
                || !map.ink.is_empty()
                || !map.frames.is_empty()
            {
                return Err(STALE);
            }
            super::folder_name(&map.title)?;
            branches.survivor[child] = Some(child);
        }
        let after = branches.destination(page, target)?;
        let deleting = target.is_none();
        let mut styles = HashMap::new();
        let mut pending: HashSet<_> = ids.iter().map(String::as_str).collect();
        if pending.len() != ids.len() || (ids.is_empty() && folders.is_empty()) {
            return Err(STALE);
        }
        // Only snapshot maps whose membership can actually change. Selecting
        // a folder in a move carries its tree by moving just the outer tile.
        let mut from = Vec::new();
        for (i, map) in maps.iter().enumerate() {
            let mut selected = HashSet::new();
            for node in &map.scene.nodes {
                if pending.remove(node.id.as_str()) {
                    if branches.survivor[i].is_none() {
                        return Err(STALE);
                    }
                    if deleting {
                        styles.insert(node.id.clone(), DeletedStyle::capture(node));
                    }
                    selected.insert(node.id.clone());
                }
            }
            if !deleting && branches.covered[i] {
                continue;
            }
            if target != Some(i)
                && !(deleting && branches.selected[i])
                && selected.is_empty()
                && !map
                    .markers
                    .iter()
                    .any(|m| branches.selected.get(m.target) == Some(&true))
            {
                continue;
            }
            if map.scene.active() || map.scene.settling() || branches.survivor[i].is_none() {
                return Err(STALE);
            }
            let mut source = Page::read(maps, i);
            source.selected = selected;
            source.selected_ink.clear();
            if !deleting && !source.selected.is_empty() {
                source.ids(None)?;
            }
            from.push(source);
        }
        if !pending.is_empty() {
            return Err(STALE);
        }
        let parent = if new_folder {
            let mut owners = from
                .iter()
                .filter(|p| !p.selected.is_empty())
                .map(|p| p.index);
            let first = owners.next().ok_or(STALE)?;
            let parent = if owners.next().is_some() { 0 } else { first };
            if !from.iter().any(|p| p.index == parent) {
                if maps[parent].scene.active() || maps[parent].scene.settling() {
                    return Err(STALE);
                }
                let mut root = Page::read(maps, parent);
                root.selected.clear();
                root.selected_ink.clear();
                from.insert(0, root);
            }
            Some(parent)
        } else {
            None
        };
        let mut pages = BTreeMap::new();
        for old in &from {
            let mut next = old.clone();
            if deleting {
                next.markers.retain(|m| !branches.selected[m.target]);
                next.nodes.retain(|n| !next.selected.contains(&n.id));
                next.frames.retain_mut(|f| {
                    f.members.retain(|id| !next.selected.contains(id));
                    f.members.len() + f.ink.len() >= 2
                });
            }
            if target != Some(old.index) && !next.selected.is_empty() {
                for grid in &mut next.grids {
                    for slot in &mut grid.slots {
                        if slot.as_ref().is_some_and(|id| next.selected.contains(id)) {
                            *slot = None;
                        }
                    }
                }
            }
            pages.insert(next.index, next);
        }
        // Promote the contents of each dissolved folder directly to the
        // nearest surviving parent. Every note and stroke moves at most once.
        let mut bounds = HashMap::new();
        for old in &from {
            let i = old.index;
            let dest = target.or(branches.survivor[i]).ok_or(STALE)?;
            if i == dest {
                continue;
            }
            let mut source = pages.remove(&i).ok_or(STALE)?;
            let into = pages.get_mut(&dest).ok_or(STALE)?;
            let placement = bounds.entry(dest).or_insert_with(|| into.occupied(maps));
            source.append(maps, into, deleting, &branches.selected, placement);
            pages.insert(i, source);
        }
        for (&i, next) in &mut pages {
            if deleting {
                next.selected.clear();
                next.selected_ink.clear();
                if bounds.contains_key(&i) {
                    next.snap();
                }
            }
        }
        if let Some(parent) = parent {
            let page = pages.get_mut(&parent).ok_or(STALE)?;
            let pos = page.berth(maps, crate::p(-72., -56.), crate::p(72., 56.));
            page.markers.push(super::Tile {
                target: after,
                id: maps[after].id.clone(),
                pos,
                pinned: false,
            });
        }
        if let Some(id) = grid {
            if deleting || !folders.is_empty() || ids.is_empty() {
                return Err(STALE);
            }
            let dest = pages.get_mut(&after).ok_or(STALE)?;
            if !dest.assign_grid(None, ids, id, super::GridTarget::Vacant)? {
                return Err("Все выбранные заметки уже в этой сетке");
            }
        }
        let change = Change {
            before: Outcome::page(page),
            after: Outcome { page: after, grid },
            from,
            to: pages.into_values().collect(),
        };
        if !change.changed() {
            return Err("Всё выбранное уже находится в этой папке");
        }
        Ok(Self {
            change,
            ids: ids.to_vec(),
            folders: folders.to_vec(),
            ink_ids: Box::default(),
            deleted: deleting.then_some(styles),
        })
    }

    pub(super) fn deleted_ids(&self) -> Option<&[String]> {
        (self.deleted.is_some() && !self.ids.is_empty()).then_some(&self.ids)
    }

    pub(super) fn apply(
        &mut self,
        maps: &mut [FolderMap],
        graph: &mut Projection,
        store: Option<&mut Store>,
        forward: bool,
    ) -> Result<Outcome> {
        let outcome = if let Some(styles) = &self.deleted
            && !self.ids.is_empty()
        {
            let store = store.ok_or(STALE)?;
            if !self.ink_ids.is_empty() {
                // A single-page change does not otherwise check ancestry.
                // Do not put restored items on a detached or busy map.
                let page = self.change.before.page;
                let map = maps.get(page).ok_or(STALE)?;
                if map.scene.active()
                    || map.scene.settling()
                    || !super::attached(&super::owners(maps)?, page)
                {
                    return Err(STALE);
                }
                // Undo validates all restored IDs. Also reject an ambiguous
                // deletion if a target was duplicated on another page.
                if forward
                    && maps.iter().enumerate().any(|(i, m)| {
                        i != page
                            && (m.scene.nodes.iter().any(|n| styles.contains_key(&n.id))
                                || m.ink
                                    .iter()
                                    .any(|a| self.change.from[0].selected_ink.contains(&a.id)))
                    })
                {
                    return Err(STALE);
                }
            }
            let mut next = store.clone();
            next.set_deleted(&self.ids, forward)?;
            let projection = next.projection()?;
            let mut restored = Vec::new();
            if !forward {
                if maps
                    .iter()
                    .flat_map(|m| &m.scene.nodes)
                    .any(|n| styles.contains_key(&n.id))
                {
                    return Err(STALE);
                }
                for page in &self.change.to {
                    for (at, item) in page.nodes.iter().enumerate() {
                        if let Some(style) = styles.get(&item.id) {
                            let mut node = legacy_note::parse(next.note(&item.id)?, at)?;
                            style.restore(&mut node);
                            restored.push(node);
                        }
                    }
                }
            }
            let removed = if forward { self.ids.as_slice() } else { &[] };
            let outcome = self
                .change
                .apply_membership(maps, &projection, removed, restored)?;
            *store = next;
            *graph = projection;
            outcome
        } else {
            self.change.apply(maps, graph)?
        };
        self.change.swap();
        Ok(outcome)
    }
}

impl Board {
    pub fn move_batch(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        folders: &[usize],
        target: usize,
    ) -> Result<Outcome> {
        self.move_batch_view(maps, page, ids, folders, target, false)
    }

    /// Keep a folder open when filing tiles into its children. The history
    /// step stores the same view so redo never opens the destination either.
    pub fn move_batch_view(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        folders: &[usize],
        target: usize,
        stay: bool,
    ) -> Result<Outcome> {
        self.move_batch_to(maps, page, ids, folders, (target, None), stay)
    }

    /// Build a single reversible change, including the final assignment.
    /// No intermediate folder transfer reaches the graph or autosave.
    pub fn move_batch_to(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        folders: &[usize],
        target: (usize, Option<u64>),
        stay: bool,
    ) -> Result<Outcome> {
        self.finish(maps);
        let mut batch = Batch::plan(maps, page, ids, folders, Some(target.0), target.1, false)?;
        if stay {
            batch.change.after = batch.change.before;
        }
        let result = batch.apply(maps, &mut self.graph, None, true)?;
        self.push(Step::Batch(Box::new(batch)));
        Ok(result)
    }

    /// The map owns this selection. Undo should restore it on the canvas
    /// without switching to tree selection. None files into a fresh slot.
    pub fn move_map_notes(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        target: Option<(usize, Option<u64>)>,
    ) -> Result<Outcome> {
        self.finish(maps);
        let selected = &maps.get(page).ok_or(STALE)?.scene.nodes;
        let wanted: HashSet<_> = ids.iter().map(String::as_str).collect();
        if selected.iter().filter(|n| n.selected).count() != ids.len()
            || selected
                .iter()
                .any(|n| n.selected != wanted.contains(n.id.as_str()))
            || !maps[page].selected_ink.is_empty()
        {
            return Err(STALE);
        }
        let (folder, grid) = target.unwrap_or((maps.len() - 1, None));
        let mut change =
            Batch::plan(maps, page, ids, &[], Some(folder), grid, target.is_none())?.change;
        let result = change.apply(maps, &self.graph)?;
        change.swap();
        self.push(Step::Layout(change));
        Ok(result)
    }

    /// The caller appended one empty folder map. On failure it can discard
    /// the slot, since neither the parent tile nor any partial move was applied.
    pub fn new_folder_batch(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        stay: bool,
    ) -> Result<Outcome> {
        self.finish(maps);
        let child = maps.len().checked_sub(1).ok_or(STALE)?;
        let mut batch = Batch::plan(maps, page, ids, &[], Some(child), None, true)?;
        if stay {
            batch.change.after = batch.change.before;
        }
        let result = batch.apply(maps, &mut self.graph, None, true)?;
        self.push(Step::Batch(Box::new(batch)));
        Ok(result)
    }

    pub fn delete_batch(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        folders: &[usize],
        store: &mut Store,
    ) -> Result<Outcome> {
        if folders.is_empty() {
            return self.remove_notes(maps, page, ids, store, true);
        }
        self.finish(maps);
        let mut batch = Batch::plan(maps, page, ids, folders, None, None, false)?;
        self.legacy_seats.fill(&mut batch.change, folders);
        let result = batch.apply(maps, &mut self.graph, Some(store), true)?;
        self.push(Step::Batch(Box::new(batch)));
        Ok(result)
    }

    /// Delete exactly the notes and drawings confirmed on one map. Do not
    /// expand groups here: a changed selection invalidates the confirmation.
    pub fn delete_map_items(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        ids: &[String],
        ink_ids: &[u64],
        store: &mut Store,
    ) -> Result<Outcome> {
        if ids.is_empty() || ink_ids.is_empty() {
            return Err(STALE);
        }
        self.finish(maps);
        let map = maps.get(page).ok_or(STALE)?;
        let mut batch = Batch::plan(maps, page, ids, &[], None, None, false)?;
        let ([before], [after]) = (
            batch.change.from.as_mut_slice(),
            batch.change.to.as_mut_slice(),
        ) else {
            return Err(STALE);
        };
        before.selected_ink.extend(ink_ids);
        if before.index != page
            || before.selected_ink.len() != ink_ids.len()
            || before.selected_ink != map.selected_ink
            || map
                .scene
                .nodes
                .iter()
                .any(|n| n.selected != before.selected.contains(&n.id))
        {
            return Err(STALE);
        }
        before.delete_selected_ink(after, map)?;
        batch.ink_ids = ink_ids.into();
        let result = batch.apply(maps, &mut self.graph, Some(store), true)?;
        self.push(Step::Batch(Box::new(batch)));
        Ok(result)
    }

    pub fn history_deleted_ink_ids(&self, redo: bool) -> &[u64] {
        match self.pending_step(redo) {
            Some(Step::Batch(batch)) => &batch.ink_ids,
            _ => &[],
        }
    }

    pub fn history_batch(&self, redo: bool) -> Option<(&[String], &[usize], bool)> {
        match self.pending_step(redo)? {
            Step::Batch(batch) if batch.ink_ids.is_empty() => {
                Some((&batch.ids, &batch.folders, batch.deleted.is_some()))
            }
            Step::Pins(edit) => Some((&edit.ids, &[], false)),
            Step::Delete {
                deletion,
                batch: true,
            } => Some((&deletion.ids, &[], true)),
            _ => None,
        }
    }
}
