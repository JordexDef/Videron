//! Route a user command to the smallest applicable edit. Layout commands
//! first modify the source and optional destination snapshots. Both pages
//! are committed together, including any selection or grid changes.
use super::{
    Art, Board, Change, Command, DropAt, FULL, FULL_STAGE, FolderMap, GROUP_GRID, GridTarget,
    MapItem, Outcome, Page, Pos, Result, STALE, Step, Tile, attached, folder_name, owners, p,
    parent,
};
use std::collections::{HashMap, HashSet};
// Renaming must not snapshot, validate or roll back the contents of a folder.
pub(super) struct Rename {
    src: usize,
    parent: usize,
    parent_id: String,
    child: usize,
    child_id: String,
    from: String,
    to: String,
    color: Option<(Option<u32>, Option<u32>)>,
}
impl Rename {
    pub(super) fn apply(&mut self, maps: &mut [FolderMap]) -> Result<Outcome> {
        let links = owners(maps)?;
        if !attached(&links, self.child)
            || links[self.child] != Some(self.parent)
            || maps[self.parent].id != self.parent_id
            || maps[self.child].id != self.child_id
            || maps[self.child].title != self.from
            || self
                .color
                .is_some_and(|(from, _)| maps[self.child].color != from)
        {
            return Err(STALE);
        }
        let marker = maps[self.parent]
            .markers
            .iter_mut()
            .find(|m| m.target == self.child && m.title == self.from)
            .ok_or(STALE)?;
        marker.title.clone_from(&self.to);
        maps[self.child].title.clone_from(&self.to);
        if let Some((from, to)) = &mut self.color {
            maps[self.child].color = *to;
            maps[self.child].scene.tints_dirty = true;
            std::mem::swap(from, to);
        }
        std::mem::swap(&mut self.from, &mut self.to);
        Ok(Outcome::page(self.src))
    }
}

impl Page {
    // Both an ink-only edit and a confirmed mixed deletion use the same
    // pruning rule. Only removed strokes need a payload for undo and redo.
    pub(super) fn delete_selected_ink(&mut self, next: &mut Page, map: &FolderMap) -> Result<()> {
        let mut pending = self.selected_ink.clone();
        for (art, live) in self.ink.iter_mut().zip(&map.ink) {
            if self.selected_ink.contains(&art.id) {
                if !pending.remove(&art.id) {
                    return Err(STALE);
                }
                *art = Art::edit(live.clone());
            }
        }
        if !pending.is_empty() {
            return Err(STALE);
        }
        next.ink.retain(|art| !self.selected_ink.contains(&art.id));
        next.frames.retain_mut(|f| {
            if f.ink.is_empty() {
                return true;
            }
            f.ink.retain(|id| !self.selected_ink.contains(id));
            !f.ink.is_empty() && f.ink.len() + f.members.len() >= 2
        });
        next.selected_ink.clear();
        Ok(())
    }

    fn nudge(&mut self, items: Vec<MapItem>, delta: Pos) -> Result<()> {
        if items.is_empty()
            || !self.grids.is_empty()
            || !delta.x.is_finite()
            || !delta.y.is_finite()
        {
            return Err(STALE);
        }
        let selected = std::mem::take(&mut self.selected);
        let selected_ink = std::mem::take(&mut self.selected_ink);
        let mut folders = HashSet::new();
        for item in items {
            match item {
                MapItem::Note(id) => {
                    self.selected.insert(id);
                }
                MapItem::Ink(id) => {
                    self.selected_ink.insert(id);
                }
                MapItem::Folder(target) => {
                    folders.insert(target);
                }
            }
        }
        if !self.selected.is_empty() || !self.selected_ink.is_empty() {
            self.ids(None)?;
            self.translate(delta);
        }
        for marker in &mut self.markers {
            if folders.remove(&marker.target) {
                marker.pos = marker.pos + delta;
            }
        }
        if !folders.is_empty() {
            return Err(STALE);
        }
        self.selected = selected;
        self.selected_ink = selected_ink;
        Ok(())
    }
}

impl Board {
    pub fn run(&mut self, maps: &mut [FolderMap], src: usize, cmd: Command) -> Result<Outcome> {
        // NaN coordinates would invalidate equality checks on the next undo.
        match &cmd {
            Command::Move {
                target: DropAt::Free(at),
                ..
            }
            | Command::MoveFolder(_, DropAt::Free(at))
            | Command::ShiftGrid(_, at)
            | Command::Folder(_, at)
                if !at.x.is_finite() || !at.y.is_finite() =>
            {
                return Err(STALE);
            }
            _ => {}
        }
        self.finish(maps);
        if let Command::Rename(child, ref raw) | Command::EditFolder(child, ref raw, _) = cmd {
            let parent = parent(maps, child).ok_or(STALE)?;
            if child == 0 || (src != child && src != parent) {
                return Err(STALE);
            }
            let map = maps.get(child).ok_or(STALE)?;
            let mut rename = Rename {
                src,
                parent,
                child,
                parent_id: maps[parent].id.clone(),
                child_id: map.id.clone(),
                from: map.title.clone(),
                to: folder_name(raw)?,
                color: match cmd {
                    Command::EditFolder(_, _, c) if c > 0xffffff => return Err(STALE),
                    Command::EditFolder(_, _, c) if map.color != Some(c) => {
                        Some((map.color, Some(c)))
                    }
                    _ => None,
                },
            };
            let result = rename.apply(maps)?;
            if rename.from != rename.to || rename.color.is_some() {
                self.push(Step::Rename(rename));
            }
            return Ok(result);
        }
        let mut before = Outcome::page(src);
        let mut after = before;
        let dst = match cmd {
            Command::SetStage { page, .. } | Command::PlaceNote { page, .. } if page != src => {
                Some(page)
            }
            Command::Move {
                target: DropAt::Folder(j),
                ..
            }
            | Command::MoveFolder(_, DropAt::Folder(j))
            | Command::Unpack(j)
            | Command::Folder(j, _) => Some(j),
            _ => None,
        };
        if src >= maps.len() || dst.is_some_and(|j| j >= maps.len() || j == src) {
            return Err(STALE);
        }
        if (src != 0 && parent(maps, src).is_none())
            || (!matches!(cmd, Command::Folder(..))
                && dst.is_some_and(|j| j != 0 && parent(maps, j).is_none()))
        {
            return Err(STALE);
        }

        if let Some(outcome) = self.edit_stage(maps, src, &cmd)? {
            return Ok(outcome);
        }
        crate::drop_trace::mark("gesture");
        let mut from = vec![Page::read(maps, src)];
        if let Some(j) = dst {
            from.push(Page::read(maps, j));
        }
        let mut to = from.clone();
        let (page, other) = to.split_first_mut().unwrap();
        crate::drop_trace::mark("snapshot");
        let mut placement = None;
        let unpack = match &cmd {
            Command::Unpack(child) => Some(*child),
            _ => None,
        };
        let local_move = matches!(
            cmd,
            Command::Move {
                target: DropAt::Free(_),
                ..
            }
        );
        match cmd {
            Command::Rename(..)
            | Command::EditFolder(..)
            | Command::RenameStage(..)
            | Command::MoveStage(..)
            | Command::InsertStage(..)
            | Command::DeleteStage(..) => unreachable!(),
            Command::Draw(mut item) => {
                item.id = self.allocate();
                while maps
                    .iter()
                    .any(|map| map.ink.iter().any(|ink| ink.id == item.id))
                {
                    item.id = self.allocate();
                }
                page.selected.clear();
                page.selected_ink = HashSet::from([item.id]);
                page.ink.push(Art::edit(item));
            }
            Command::ReplaceInk(items) => {
                let mut slots: HashMap<_, _> = maps[src]
                    .ink
                    .iter()
                    .enumerate()
                    .map(|(i, art)| (art.id, i))
                    .collect();
                for item in items {
                    let i = slots.remove(&item.id).ok_or(STALE)?;
                    from[0].ink[i] = Art::edit(maps[src].ink[i].clone());
                    page.ink[i] = Art::edit(item);
                }
            }
            Command::DeleteInk => {
                if page.selected_ink.is_empty() {
                    return Ok(after);
                }
                from[0].delete_selected_ink(page, &maps[src])?;
            }

            Command::Group | Command::Ungroup => {
                if !self.set_group(page, matches!(cmd, Command::Group))? {
                    return Ok(after);
                }
            }
            Command::PlaceNote {
                id,
                page: target,
                seat,
            } => {
                if !page.place_note(maps, other.first_mut(), &id, seat)? {
                    return Ok(after);
                }
                after.page = target;
                placement = Some(id);
            }
            Command::SetStage {
                notes,
                page: target,
                grid,
                column,
            } => {
                if !page.assign_grid(other.first_mut(), &notes, grid, GridTarget::Column(column))? {
                    return Ok(after);
                }
                after.page = target;
            }

            Command::Nudge(items, delta) => page.nudge(items, delta)?,
            Command::Move { target, leader } => {
                let ids = page.ids(leader.as_deref())?;
                match target {
                    DropAt::Slot(grid, slot) => {
                        if !page.selected_ink.is_empty()
                            || page
                                .frames
                                .iter()
                                .any(|f| f.members.iter().any(|id| page.selected.contains(id)))
                        {
                            return Err(GROUP_GRID);
                        }
                        let dest = page.grid(grid)?;
                        if !dest.place(&ids, slot) {
                            return Err(if dest.stages.is_empty() {
                                FULL
                            } else {
                                FULL_STAGE
                            });
                        }
                        for g in &mut page.grids {
                            if g.id != grid {
                                g.remove(&ids);
                            }
                        }
                        page.snap();
                    }
                    DropAt::Free(delta) => {
                        for g in &mut page.grids {
                            g.remove(&ids);
                        }
                        page.translate(delta);
                    }
                    DropAt::Folder(j) => {
                        for g in &mut page.grids {
                            g.remove(&ids);
                        }
                        page.transfer(maps, &mut other[0], false);
                        after.page = j;
                    }
                }
            }
            Command::Grid { .. } | Command::Track { .. } | Command::CreateGrid(..) => {
                after.grid = Some(self.add_grid(maps, page, cmd)?);
            }
            Command::ConfigureGrid(id, _)
            | Command::Resize(id, _, _)
            | Command::RenameGrid(id, _)
            | Command::Spacing(id, _)
            | Command::ShiftGrid(id, _)
            | Command::RemoveGrid(id) => {
                before.grid = Some(id);

                after.grid = Some(id);
                if !page.edit_grid(id, cmd, &mut after)? {
                    return Ok(after);
                }
            }
            Command::Folder(child, at) => {
                if child == 0
                    || parent(maps, child).is_some()
                    || !other[0].markers.is_empty()
                    || !other[0].nodes.is_empty()
                    || !other[0].grids.is_empty()
                    || !other[0].ink.is_empty()
                {
                    return Err(STALE);
                }
                page.markers.push(Tile {
                    target: child,
                    id: maps[child].id.clone(),
                    pos: at,
                    pinned: false,
                });
                page.selected.clear();
                page.selected_ink.clear();
            }
            Command::Unpack(child) => {
                if parent(maps, child) != Some(src) {
                    return Err(STALE);
                }
                page.markers.retain(|m| m.target != child);
                other[0].transfer(maps, page, true);
                before.page = child;
            }
            Command::MoveFolder(child, target) => {
                let k = page
                    .markers
                    .iter()
                    .position(|m| m.target == child)
                    .ok_or(STALE)?;
                match target {
                    DropAt::Free(delta) => page.markers[k].pos = page.markers[k].pos + delta,
                    DropAt::Slot(..) => return Err("Папку нельзя поставить в ячейку"),
                    DropAt::Folder(j) => {
                        let mut marker = page.markers.remove(k);
                        marker.pos = other[0].berth(maps, p(-64., -60.), p(64., 60.));
                        other[0].markers.push(marker);
                        after.page = j;
                    }
                }
            }
        }
        let mut change = Change {
            from,
            to,
            before,
            after,
        };
        if let Some(child) = unpack {
            self.legacy_seats.fill(&mut change, &[child]);
        }
        crate::drop_trace::mark("plan");
        let result = change.apply(maps, &self.graph)?;
        if local_move && maps[src].scene.automatic() && maps[src].scene.count() > 0 {
            maps[src].scene.commit_action(Default::default());
            self.settle(maps, change);
        } else if change.changed() {
            change.swap();
            self.push(match placement {
                Some(id) => Step::placement(id, change),
                None => Step::Layout(change),
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_drop_keeps_group_history_replayable() {
        let mut board = Board::default();
        let mut maps = [FolderMap {
            scene: crate::Scene::stress(2),
            ..Default::default()
        }];
        for n in &mut maps[0].scene.nodes {
            n.selected = true;
        }
        board.run(&mut maps, 0, Command::Group).unwrap();
        let revision = board.revision();
        assert!(
            board
                .run(
                    &mut maps,
                    0,
                    Command::Move {
                        target: DropAt::Free(p(f32::NAN, 0.)),
                        leader: None
                    }
                )
                .is_err()
        );
        assert_eq!(board.revision(), revision);
        assert!(maps[0].scene.nodes.iter().all(|n| n.pos.x.is_finite()));
        board.history(&mut maps, false).unwrap();
        assert!(maps[0].frames.is_empty());
    }
}
