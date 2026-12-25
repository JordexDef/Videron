//! Explicit placement from the editor, tree, and list. Work on the regular
//! layout snapshots so a cross-folder grid assignment is a single step.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

impl Step {
    pub(super) fn next_placement_serial() -> u64 {
        // Editor timelines may outlive a workspace switch. A page index or
        // a per-board revision can recur after a reload or an undo branch.
        static SERIAL: AtomicU64 = AtomicU64::new(1);
        SERIAL.fetch_add(1, Ordering::Relaxed)
    }

    pub(super) fn placement(id: String, change: Change) -> Self {
        Self::Placement {
            id,
            serial: Self::next_placement_serial(),
            change,
        }
    }
}

impl Board {
    /// Identify only an editor placement at the top of the requested stack.
    /// The same token follows the operation through every undo and redo.
    pub fn history_placement(&self, redo: bool) -> Option<(&str, u64)> {
        match self.pending_step(redo)? {
            Step::Placement { id, serial, .. } => Some((id, *serial)),
            Step::Pins(edit) => Some((edit.ids.first()?.as_str(), edit.editor_serial?)),
            _ => None,
        }
    }
}

pub(super) enum GridTarget {
    Column(usize),
    Exact(usize),
    Vacant,
}

impl Page {
    pub(super) fn place_note(
        &mut self,
        maps: &[FolderMap],
        dest: Option<&mut Page>,
        id: &String,
        seat: Option<(u64, usize)>,
    ) -> Result<bool> {
        if id.is_empty() {
            return Err(STALE);
        }
        // Only a frame containing this note may expand the transfer.
        self.selected.clear();
        self.selected_ink.clear();
        if let Some((grid, slot)) = seat {
            return self.assign_grid(
                dest,
                std::slice::from_ref(id),
                grid,
                GridTarget::Exact(slot),
            );
        }
        self.selected.insert(id.clone());
        let ids = self.ids(Some(id))?;
        let occupied = self.check_sources(dest.as_deref(), &ids.iter().collect())?;
        if occupied == 0 && dest.is_none() {
            return Ok(false);
        }
        if occupied > 0 && (ids.len() > 1 || !self.selected_ink.is_empty()) {
            return Err(GROUP_GRID);
        }
        for g in &mut self.grids {
            g.remove(&ids);
        }
        if let Some(other) = dest {
            self.transfer(maps, other, false);
        } else {
            // Releasing a note from a grid must leave its old cell usable.
            let i = self.nodes.iter().position(|n| n.id == *id).ok_or(STALE)?;
            let r = self.nodes[i].r;
            self.nodes[i].pos = self.berth(maps, p(-r - 34., -r - 22.), p(r + 34., r + 40.));
        }
        Ok(true)
    }

    fn check_sources(&self, dest: Option<&Page>, wanted: &HashSet<&String>) -> Result<usize> {
        // Every requested ID must describe exactly one source note, with
        // at most one old seat. Never "repair" conflicting assignments here.
        let mut found = HashSet::new();
        for n in &self.nodes {
            if wanted.contains(&n.id) && !found.insert(&n.id) {
                return Err(STALE);
            }
        }
        if found.len() != wanted.len() {
            return Err(STALE);
        }
        for id in self.grids.iter().flat_map(|g| g.slots.iter().flatten()) {
            if wanted.contains(id) && !found.remove(id) {
                return Err(STALE);
            }
        }
        if let Some(target) = dest
            && (target.nodes.iter().any(|n| wanted.contains(&n.id))
                || target
                    .grids
                    .iter()
                    .flat_map(|g| g.slots.iter().flatten())
                    .any(|id| wanted.contains(id)))
        {
            return Err(STALE);
        }
        Ok(wanted.len() - found.len())
    }

    pub(super) fn assign_grid(
        &mut self,
        dest: Option<&mut Page>,
        notes: &[String],
        grid: u64,
        goal: GridTarget,
    ) -> Result<bool> {
        let target = dest.as_deref().unwrap_or(self);
        let mut matches = target.grids.iter().filter(|g| g.id == grid);
        let track = matches.next().ok_or(STALE)?;
        if matches.next().is_some() {
            return Err(STALE);
        }
        let wanted: HashSet<_> = notes.iter().collect();
        if wanted.is_empty() || wanted.len() != notes.len() || notes.iter().any(String::is_empty) {
            return Err(STALE);
        }
        if self
            .frames
            .iter()
            .any(|f| f.members.iter().any(|id| wanted.contains(id)))
            || (!self.selected_ink.is_empty() && self.selected.iter().any(|id| wanted.contains(id)))
        {
            return Err(GROUP_GRID);
        }

        self.check_sources(dest.as_deref(), &wanted)?;
        let plan = match goal {
            GridTarget::Vacant => {
                if !(1..=100).contains(&track.cols)
                    || !(1..=100).contains(&track.rows)
                    || track.slots.len() != track.rows * track.cols
                    || (!track.stages.is_empty() && !track.is_track())
                {
                    return Err(STALE);
                }
                // Preserve both unselected occupants and the positions of notes
                // already in this grid. Fill remaining holes in row-major order.
                let mut existing = HashMap::new();
                for (i, id) in track.slots.iter().enumerate() {
                    if let Some(id) = id
                        && wanted.contains(id)
                    {
                        existing.insert(id, i);
                    }
                }
                let mut free = track
                    .slots
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| v.is_none().then_some(i));
                notes
                    .iter()
                    .map(|id| {
                        let i = existing
                            .get(id)
                            .copied()
                            .or_else(|| free.next())
                            .ok_or(FULL)?;
                        Ok((i, id.clone()))
                    })
                    .collect::<Result<Vec<_>>>()?
            }
            GridTarget::Column(column) => {
                if !track.is_track() || column >= track.cols {
                    return Err(STALE);
                }
                stage_plan(track, column, notes).ok_or(FULL_STAGE)?
            }
            GridTarget::Exact(slot) => {
                let [id] = notes else { return Err(STALE) };
                if !(1..=100).contains(&track.cols)
                    || !(1..=100).contains(&track.rows)
                    || track.slots.len() != track.rows * track.cols
                    || (!track.stages.is_empty() && !track.is_track())
                {
                    return Err(STALE);
                }
                if let Some(other) = track.slots.get(slot).ok_or(STALE)? {
                    return if other == id && dest.is_none() {
                        Ok(false)
                    } else {
                        Err("Эта ячейка уже занята. Выберите свободную")
                    };
                }
                vec![(slot, id.clone())]
            }
        };
        if dest.is_none()
            && plan
                .iter()
                .all(|(seat, id)| track.slots[*seat].as_ref() == Some(id))
        {
            return Ok(false);
        }
        let positions: HashMap<_, _> = plan
            .iter()
            .map(|(seat, id)| (id, track.position(*seat)))
            .collect();
        self.selected = notes.iter().cloned().collect();
        self.selected_ink.clear();
        for g in &mut self.grids {
            g.remove(notes);
        }
        let target = if let Some(other) = dest {
            self.transfer_notes(other, Pos::default());
            other.selected = std::mem::take(&mut self.selected);
            other.selected_ink.clear();
            other
        } else {
            self
        };
        for node in &mut target.nodes {
            if let Some(&pos) = positions.get(&node.id) {
                node.pos = pos;
            }
        }
        let track = target.grid(grid)?;
        for (seat, id) in plan {
            track.slots[seat] = Some(id);
        }
        Ok(true)
    }
}
