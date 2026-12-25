//! The editable snapshot is intentionally smaller than a live folder.
//! A placement stores note IDs and geometry without duplicating document text.
use super::{Art, FolderMap, Grid, Item, Page, Pos, Result, STALE, Tile};
use std::collections::HashMap;
impl Page {
    pub(super) fn read(maps: &[FolderMap], index: usize) -> Self {
        let map = &maps[index];
        let nodes = &map.scene.nodes;
        let markers = map
            .markers
            .iter()
            .map(|m| Tile {
                target: m.target,
                pinned: m.pinned,
                id: maps
                    .get(m.target)
                    .map(|child| child.id.clone())
                    .unwrap_or_default(),
                pos: m.pos,
            })
            .collect();
        Self {
            index,
            id: map.id.clone(),
            nodes: nodes
                .iter()
                .map(|n| Item {
                    id: n.id.clone(),
                    pos: n.pos,
                    r: n.r,
                    pinned: n.pinned,
                })
                .collect(),
            selected: nodes
                .iter()
                .filter(|n| n.selected)
                .map(|n| n.id.clone())
                .collect(),
            markers,
            grids: map.grids.clone(),
            frames: map.frames.clone(),
            ink: map.ink.iter().map(Art::read).collect(),
            selected_ink: map.selected_ink.clone(),
        }
    }
    pub(super) fn same(&self, b: &Self) -> bool {
        self.id == b.id
            && self.index == b.index
            && self.nodes.len() == b.nodes.len()
            && self
                .nodes
                .iter()
                .zip(&b.nodes)
                .all(|(m, n)| m.id == n.id && m.pos == n.pos && m.pinned == n.pinned)
            && self.ink == b.ink
            && self.markers == b.markers
            && self.frames == b.frames
            && self.grids == b.grids
    }
    // Compare live geometry only. The stroke payload is retained just for
    // explicit ink edits and checked separately before replay.
    pub(super) fn matches_live(&self, maps: &[FolderMap]) -> bool {
        let Some(map) = maps.get(self.index) else {
            return false;
        };
        self.id == map.id
            && self.nodes.len() == map.scene.nodes.len()
            && self
                .nodes
                .iter()
                .zip(&map.scene.nodes)
                .all(|(item, n)| item.id == n.id && item.pos == n.pos && item.pinned == n.pinned)
            && self.ink.len() == map.ink.len()
            && self
                .ink
                .iter()
                .zip(&map.ink)
                .all(|(a, b)| a.id == b.id && a.origin == b.origin)
            && self.markers.len() == map.markers.len()
            && self.markers.iter().zip(&map.markers).all(|(a, b)| {
                a.target == b.target
                    && a.pos == b.pos
                    && a.pinned == b.pinned
                    && maps.get(b.target).is_some_and(|child| a.id == child.id)
            })
            && self.frames == map.frames
            && self.grids == map.grids
    }
    pub(super) fn grid(&mut self, id: u64) -> Result<&mut Grid> {
        self.grids.iter_mut().find(|g| g.id == id).ok_or(STALE)
    }
    pub(super) fn snap(&mut self) {
        if self.grids.is_empty() {
            return;
        }
        let mut points = HashMap::new();
        for g in &self.grids {
            for (i, id) in g.slots.iter().enumerate() {
                if let Some(id) = id {
                    points.insert(id, g.position(i));
                }
            }
        }
        for n in &mut self.nodes {
            if let Some(pos) = points.get(&n.id) {
                n.pos = *pos;
            }
        }
    }
    pub(super) fn translate(&mut self, delta: Pos) {
        for item in &mut self.ink {
            if self.selected_ink.contains(&item.id) {
                item.origin = item.origin + delta;
            }
        }
        for n in &mut self.nodes {
            if self.selected.contains(&n.id) {
                n.pos = n.pos + delta;
            }
        }
    }

    pub(super) fn ids(&mut self, leader: Option<&str>) -> Result<Vec<String>> {
        for f in &self.frames {
            if f.touches(&self.selected, &self.selected_ink) {
                self.selected.extend(f.members.iter().cloned());
                self.selected_ink.extend(&f.ink);
            }
        }
        let mut ids: Vec<_> = self
            .nodes
            .iter()
            .filter(|n| self.selected.contains(&n.id))
            .map(|n| n.id.clone())
            .collect();
        if (ids.is_empty() && self.selected_ink.is_empty())
            || ids.len() != self.selected.len()
            || self
                .ink
                .iter()
                .filter(|i| self.selected_ink.contains(&i.id))
                .count()
                != self.selected_ink.len()
        {
            return Err(STALE);
        }
        if let Some(leader) = leader {
            let i = ids.iter().position(|id| id == leader).ok_or(STALE)?;
            ids.swap(0, i);
        }
        Ok(ids)
    }
}
