//! Stage edits use a live track and an inverse action instead of rolling
//! back the entire page. Changing a title must not undo new occupants.
use super::{
    Board, Command, FolderMap, Grid, Outcome, Pos, Result, STALE, Step, half_grid, p, stage_name,
    update_locks,
};
use std::collections::{HashMap, HashSet};

/// Assign explicit IDs to a stage without shuffling its existing occupants.
/// The result follows the caller's order, even when some notes already belong
/// to the target column. Only seats in the same track have meaningful rows.
pub fn stage_plan(grid: &Grid, column: usize, notes: &[String]) -> Option<Vec<(usize, String)>> {
    if !grid.is_track() || column >= grid.cols || notes.is_empty() || notes.len() > grid.rows {
        return None;
    }
    let mut prior = HashMap::with_capacity(notes.len());
    for id in notes {
        if id.is_empty() || prior.insert(id.as_str(), None).is_some() {
            return None;
        }
    }
    for (slot, occupant) in grid.slots.iter().enumerate() {
        if let Some(id) = occupant
            && let Some(place) = prior.get_mut(id.as_str())
            && place.replace(slot).is_some()
        {
            return None;
        }
    }
    let mut available: Vec<_> = grid.slots[column..]
        .iter()
        .step_by(grid.cols)
        .map(Option::is_none)
        .collect();
    let mut plan = vec![None; notes.len()];
    // First reserve every matching row, then fill collisions and new arrivals.
    for (place, id) in plan.iter_mut().zip(notes) {
        if let Some(old) = prior[id.as_str()] {
            let row = old / grid.cols;
            if old % grid.cols == column || available[row] {
                available[row] = false;
                *place = Some(row * grid.cols + column);
            }
        }
    }
    let mut free = available
        .iter()
        .enumerate()
        .filter_map(|(r, &empty)| empty.then_some(r * grid.cols + column));
    plan.into_iter()
        .zip(notes)
        .map(|(slot, id)| Some((slot.or_else(|| free.next())?, id.clone())))
        .collect()
}

fn release_stage_notes(map: &mut FolderMap, grid: &Grid, released: Vec<(usize, String)>) {
    let right = grid.center.x + half_grid(grid).x;
    let pitch = grid.step.y.max(164.);
    let Some((first, _)) = released.first() else {
        return;
    };
    let first = *first;
    let top = grid.position(0).y + first as f32 * grid.step.y;
    let rows: HashMap<_, _> = released
        .iter()
        .map(|(row, id)| (id, (row - first) as f32))
        .collect();
    let bottom = top + rows.values().copied().fold(0., f32::max) * pitch;

    // Keep the relative row gaps. Find a single free vertical strip
    // just to the right, skipping any intervening notes or grids.
    let mut left = right + 28.;
    let mut blocked = Vec::new();
    let mut avoid = |lo: Pos, hi: Pos| {
        if lo.y < bottom + pitch * 0.5 + 28. && hi.y > top - pitch * 0.5 - 28. && hi.x + 28. > left
        {
            blocked.push((lo.x - 28., hi.x + 28.));
        }
    };
    for g in &map.grids {
        let half = half_grid(g);
        avoid(g.center - half, g.center + half);
    }
    for note in &map.scene.nodes {
        if !rows.contains_key(&note.id) {
            let half = p(note.r, note.r + 24.);
            avoid(note.pos - half, note.pos + half);
        }
    }
    for tile in &map.markers {
        let half = p(64., 60.);
        avoid(tile.pos - half, tile.pos + half);
    }
    for ink in &map.ink {
        let (lo, hi) = ink.bounds();
        avoid(lo, hi);
    }
    blocked.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for (start, end) in blocked {
        if start >= left + pitch {
            break;
        }
        left = left.max(end);
    }
    for note in &mut map.scene.nodes {
        if let Some(row) = rows.get(&note.id) {
            note.pos = p(left + pitch * 0.5, top + row * pitch);
        }
    }
}

// Stage actions operate on the live column, so editing note contents or
// moving the track between commands does not invalidate its history.
pub(super) struct StageEdit {
    page: usize,
    map_id: String,
    id: u64,
    expected: Vec<String>,
    action: StageAction,
    anchor: Option<StageAnchor>,
}

// Changing the stride recalculates the centre from the first seat. Even a
// subpixel f32 round trip could invalidate a preceding layout snapshot.
// Restore the exact bits only if the track has not moved or grown since.
struct StageAnchor {
    before: Pos,
    after: Pos,
    step: Pos,
    before_rows: usize,
    after_rows: usize,
}

enum StageAction {
    Rename(usize, String),
    Move(usize, usize),
    Insert(usize, String, Option<Removed>),
    Delete(usize, Option<usize>),
}

// Each returning note is identified by its original row and the seat
// it moved to. None for the seat means the note was released to the map.
struct Removed {
    rows: usize,
    to: Option<usize>,
    notes: Vec<(String, usize, Option<usize>)>,
}

impl Removed {
    fn restore(&self, map: &FolderMap, g: &mut Grid, col: usize, name: String) -> Result<()> {
        let released = self.to.is_none();
        let live: HashSet<_> = map.scene.nodes.iter().map(|n| &n.id).collect();
        let mut occupied = HashSet::new();
        if released {
            occupied.extend(
                map.grids
                    .iter()
                    .flat_map(|grid| grid.slots.iter().flatten()),
            );
            occupied.extend(map.frames.iter().flat_map(|frame| &frame.members));
        }
        for (id, _, slot) in &self.notes {
            if !live.contains(id) {
                return Err(STALE);
            }
            if let Some(i) = slot {
                if g.slots.get(*i).and_then(Option::as_ref) != Some(id) {
                    return Err(STALE);
                }
                g.slots[*i] = None;
            } else if occupied.contains(id) {
                return Err(STALE);
            }
        }
        // Keep additional rows that later arrivals still occupy.
        let needed = g
            .slots
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |i| i / g.cols + 1);
        if !g.resize(g.cols, self.rows.max(needed)) {
            return Err(STALE);
        }
        g.insert_stage(col, name)?;
        for (id, row, _) in &self.notes {
            g.slots[row * g.cols + col] = Some(id.clone());
        }
        Ok(())
    }
}

impl StageEdit {
    pub(super) fn apply(&mut self, maps: &mut [FolderMap]) -> Result<(Outcome, bool)> {
        let map = maps
            .get_mut(self.page)
            .filter(|m| m.id == self.map_id)
            .ok_or(STALE)?;
        let index = map
            .grids
            .iter()
            .position(|g| g.id == self.id && g.stages == self.expected)
            .ok_or(STALE)?;
        let original = &map.grids[index];
        let mut grid = original.clone();
        let mut released = Vec::new();
        let inverse = match &self.action {
            StageAction::Rename(col, name) => {
                let old = grid.stages.get_mut(*col).ok_or("Выберите этап дорожки")?;
                StageAction::Rename(*col, std::mem::replace(old, name.clone()))
            }
            StageAction::Move(from, to) => {
                if !grid.move_stage(*from, *to) {
                    return Err("Выберите этап дорожки");
                }
                StageAction::Move(*to, *from)
            }
            StageAction::Insert(col, name, prior) => {
                if let Some(prior) = prior {
                    prior.restore(map, &mut grid, *col, name.clone())?;
                } else {
                    grid.insert_stage(*col, name.clone())?;
                }
                StageAction::Delete(*col, prior.as_ref().and_then(|p| p.to))
            }
            StageAction::Delete(col, to) => {
                released = grid.delete_stage(*col, *to)?;
                let seats: HashMap<_, _> = grid
                    .slots
                    .iter()
                    .enumerate()
                    .filter_map(|(i, id)| id.as_ref().map(|id| (id, i)))
                    .collect();
                let notes = original.slots[*col..]
                    .iter()
                    .step_by(original.cols)
                    .enumerate()
                    .filter_map(|(r, id)| {
                        id.as_ref()
                            .map(|id| (id.clone(), r, seats.get(id).copied()))
                    })
                    .collect();
                let prior = Removed {
                    rows: original.rows,
                    to: *to,
                    notes,
                };
                StageAction::Insert(*col, original.stages[*col].clone(), Some(prior))
            }
        };
        let outcome = Outcome {
            page: self.page,
            grid: Some(self.id),
        };
        if let Some(a) = &self.anchor
            && original.center == a.after
            && original.step == a.step
            && original.rows == a.after_rows
            && grid.rows == a.before_rows
        {
            grid.center = a.before;
        }
        if *original == grid {
            return Ok((outcome, false));
        }
        self.anchor = Some(StageAnchor {
            before: original.center,
            after: grid.center,
            step: original.step,
            before_rows: original.rows,
            after_rows: grid.rows,
        });
        map.scene.tints_dirty |= !released.is_empty()
            || matches!(&self.action, StageAction::Insert(_, _, Some(prior))
                if prior.to.is_none() && !prior.notes.is_empty());
        self.action = inverse;
        self.expected.clone_from(&grid.stages);
        grid.align(&mut map.scene.nodes);
        let original = std::mem::replace(&mut map.grids[index], grid);
        if !released.is_empty() {
            release_stage_notes(map, &original, released);
        }
        map.scene.select_all(false);
        map.selected_ink.clear();
        update_locks(map);
        Ok((outcome, true))
    }
}

impl Board {
    pub(super) fn edit_stage(
        &mut self,
        maps: &mut [FolderMap],
        src: usize,
        cmd: &Command,
    ) -> Result<Option<Outcome>> {
        let edit = match cmd {
            Command::RenameStage(id, col, raw) => {
                Some((*id, StageAction::Rename(*col, stage_name(raw)?)))
            }
            Command::MoveStage(id, from, to) => Some((*id, StageAction::Move(*from, *to))),
            Command::InsertStage(id, gap, raw) => {
                Some((*id, StageAction::Insert(*gap, stage_name(raw)?, None)))
            }
            Command::DeleteStage(id, col, to) => Some((*id, StageAction::Delete(*col, *to))),
            _ => None,
        };
        if let Some((id, action)) = edit {
            let map = &maps[src];
            let grid = map.grids.iter().find(|grid| grid.id == id).ok_or(STALE)?;
            let mut edit = StageEdit {
                page: src,
                map_id: map.id.clone(),
                id,
                expected: grid.stages.clone(),
                action,
                anchor: None,
            };
            let (outcome, changed) = edit.apply(maps)?;
            if changed {
                self.push(Step::Stage(edit));
            }
            return Ok(Some(outcome));
        }

        Ok(None)
    }
}
