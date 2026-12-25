//! Validate every affected page and the full object permutation before
//! mutating live maps. Post-validation operations must be infallible.
use super::{
    Change, FolderMap, Marker, Node, Outcome, Projection, Result, STALE, attached, attached_batch,
    owners, update_counts, update_locks,
};
use std::collections::{HashMap, HashSet};
// Moving a branch may only touch its two parent markers. Its nested pages
// therefore do not appear in the transaction snapshots. Check the live frame
// owners before moving a marker, including replay after a remote edit.
fn check_frame_owners(maps: &[FolderMap]) -> Result<()> {
    let mut groups = HashSet::new();
    for map in maps.iter().filter(|map| !map.frames.is_empty()) {
        let mut members = HashSet::new();
        let mut strokes = HashSet::new();
        for frame in &map.frames {
            if !groups.insert(frame.id)
                || frame.members.iter().any(|id| !members.insert(id.as_str()))
                || frame.ink.iter().any(|id| !strokes.insert(*id))
            {
                return Err(STALE);
            }
        }
        // Only index actual members. Unrelated documents and ink payloads
        // never need to be cloned or scanned for an ungrouped folder.
        if !members.is_empty() {
            for n in &map.scene.nodes {
                members.remove(n.id.as_str());
            }
        }
        if !strokes.is_empty() {
            for ink in &map.ink {
                strokes.remove(&ink.id);
            }
        }
        if !members.is_empty() || !strokes.is_empty() {
            return Err(STALE);
        }
    }
    Ok(())
}

impl Change {
    pub(super) fn changed(&self) -> bool {
        self.from.iter().zip(&self.to).any(|(a, b)| !a.same(b))
    }

    pub(super) fn swap(&mut self) {
        std::mem::swap(&mut self.from, &mut self.to);
        std::mem::swap(&mut self.before, &mut self.after);
    }
    // Validate both ends of a transfer, including when replaying it. Only
    // creation and unpacking can attach or detach an empty folder slot.
    fn check_folders(&self, maps: &[FolderMap]) -> Result<()> {
        let mut links = owners(maps)?;
        if !attached(&links, self.before.page) {
            return Err(STALE);
        }
        for page in &self.from {
            for tile in &page.markers {
                links[tile.target] = None;
            }
            if maps[page.index]
                .markers
                .iter()
                .any(|marker| marker.title != maps[marker.target].title)
            {
                return Err(STALE);
            }
        }
        for page in &self.to {
            for tile in &page.markers {
                if tile.target == 0
                    || maps.get(tile.target).ok_or(STALE)?.id != tile.id
                    || links[tile.target].replace(page.index).is_some()
                {
                    return Err(STALE);
                }
            }
        }
        let visible = attached(&links, self.after.page);
        if !attached_batch(links, self.to.iter().map(|p| p.index), true) {
            return Err("Нельзя вложить папку в саму себя");
        }
        if !visible {
            return Err(STALE);
        }
        Ok(())
    }
    // Validate the entire transfer before taking the first live node.
    // A changed member must not leave the frame straddling two maps.
    pub(super) fn apply(&self, maps: &mut [FolderMap], projection: &Projection) -> Result<Outcome> {
        self.apply_membership(maps, projection, &[], Vec::new())
    }

    // A mixed delete changes membership and dissolves folders together.
    // Validate the net difference before draining a single live object.
    pub(super) fn apply_membership(
        &self,
        maps: &mut [FolderMap],
        projection: &Projection,
        removed: &[String],
        restored: Vec<Node>,
    ) -> Result<Outcome> {
        if self.from.iter().any(|p| !p.matches_live(maps)) {
            return Err(STALE);
        }
        if self.from.len() > 1 {
            self.check_folders(maps)?;
        }
        crate::drop_trace::mark("validate_layout");
        // Moving a folder preserves all note indices. Only a change in note
        // membership requires rebuilding the link projection across maps.
        let notes_changed = !removed.is_empty()
            || !restored.is_empty()
            || self.from.iter().zip(&self.to).any(|(a, b)| {
                a.nodes
                    .iter()
                    .map(|n| &n.id)
                    .ne(b.nodes.iter().map(|n| &n.id))
            });
        let folders_changed = self.from.iter().zip(&self.to).any(|(a, b)| {
            a.markers
                .iter()
                .map(|m| m.target)
                .ne(b.markers.iter().map(|m| m.target))
        });
        if folders_changed {
            check_frame_owners(maps)?;
        }
        // Validate the permutation, then use its indices for the transfer.
        // Each live node is taken exactly once. No second hash table of
        // cloned note IDs and large Node values is needed during the move.
        let mut order = Vec::new();
        if notes_changed {
            let count = self.from.iter().map(|p| p.nodes.len()).sum::<usize>() + restored.len();
            let mut ids = HashMap::with_capacity(count);
            for (slot, id) in self
                .from
                .iter()
                .flat_map(|p| &p.nodes)
                .map(|n| &n.id)
                .chain(restored.iter().map(|n| &n.id))
                .enumerate()
            {
                if ids.insert(id, slot).is_some() {
                    return Err(STALE);
                }
            }
            order.reserve(count.saturating_sub(removed.len()));
            for item in self.to.iter().flat_map(|p| &p.nodes) {
                order.push(ids.remove(&item.id).ok_or(STALE)?);
            }
            for id in removed {
                ids.remove(id).ok_or(STALE)?;
            }
            if !ids.is_empty() {
                return Err(STALE);
            }
        }
        // Layout operations carry live geometry, captions and styling through
        // the move. An edit or deletion may replace only the exact old value.
        let mut live_ids = HashSet::new();
        for page in &self.from {
            for (art, live) in page.ink.iter().zip(&maps[page.index].ink) {
                if let Some(expected) = art.payload.as_deref() {
                    if expected != live {
                        return Err(STALE);
                    }
                } else if !live_ids.insert(art.id) {
                    return Err(STALE);
                }
            }
        }
        let mut output = HashSet::new();
        for art in self.to.iter().flat_map(|p| &p.ink) {
            if !output.insert(art.id)
                || !art.origin.x.is_finite()
                || !art.origin.y.is_finite()
                || (art.payload.is_none() && !live_ids.remove(&art.id))
            {
                return Err(STALE);
            }
        }
        if !live_ids.is_empty() {
            return Err(STALE);
        }
        if !output.is_empty() {
            let touched: HashSet<_> = self.from.iter().map(|p| p.index).collect();
            if maps.iter().enumerate().any(|(i, map)| {
                !map.ink.is_empty()
                    && !touched.contains(&i)
                    && map.ink.iter().any(|ink| output.contains(&ink.id))
            }) {
                return Err(STALE);
            }
        }
        crate::drop_trace::mark("validate_transfer");
        let mut art_pool = HashMap::new();
        let mut pool = Vec::with_capacity(order.len() + removed.len());
        for page in &self.from {
            let map = &mut maps[page.index];
            for item in map.ink.drain(..) {
                art_pool.insert(item.id, item);
            }
            if notes_changed {
                pool.extend(map.scene.nodes.drain(..).map(Some));
            }
        }
        pool.extend(restored.into_iter().map(Some));
        let mut order = order.into_iter();
        for page in &self.to {
            if folders_changed {
                maps[page.index].markers = page
                    .markers
                    .iter()
                    .map(|tile| Marker {
                        target: tile.target,
                        pos: tile.pos,
                        pinned: tile.pinned,
                        title: maps[tile.target].title.clone(),
                        count: 0,
                    })
                    .collect();
            }
            let m = &mut maps[page.index];
            if notes_changed {
                m.scene.nodes.extend(
                    order
                        .by_ref()
                        .take(page.nodes.len())
                        .map(|slot| pool[slot].take().expect("unique validated note slot")),
                );
            }
            if !folders_changed {
                for (marker, item) in m.markers.iter_mut().zip(&page.markers) {
                    marker.pos = item.pos;
                }
            }
            for (n, item) in m.scene.nodes.iter_mut().zip(&page.nodes) {
                n.pos = item.pos;
                n.selected = page.selected.contains(&n.id);
                n.pinned = item.pinned;
            }
            for art in &page.ink {
                let mut item = art
                    .payload
                    .as_deref()
                    .cloned()
                    .unwrap_or_else(|| art_pool.remove(&art.id).expect("validated ink ID"));
                item.origin = art.origin;
                m.ink.push(item);
            }
            m.selected_ink.clone_from(&page.selected_ink);
            // Editing a stroke does not need to reallocate every occupied seat
            // and frame membership on the map.
            m.scene.tints_dirty |= notes_changed;
            if m.grids != page.grids {
                m.scene.tints_dirty |= m
                    .grids
                    .iter()
                    .map(|g| (g.id, g.color, &g.slots))
                    .ne(page.grids.iter().map(|g| (g.id, g.color, &g.slots)));
                m.grids.clone_from(&page.grids);
            }
            if m.frames != page.frames {
                m.frames.clone_from(&page.frames);
            }
            update_locks(m);
        }
        debug_assert_eq!(order.len(), 0);
        crate::drop_trace::mark("apply");
        if notes_changed {
            projection.rebuild(maps);
        } else if folders_changed {
            update_counts(maps);
        }
        crate::drop_trace::mark("links");
        Ok(self.after)
    }
}
