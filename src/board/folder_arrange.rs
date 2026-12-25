//! A folder layout only owns the positions it changed. In particular, a
//! repair of two stacked notes must not snapshot every grid or stroke.
use super::{Board, FolderMap, Outcome, Page, Pos, Result, STALE, Step, attached, owners};
use crate::folder_layout::{self, Mode};
use std::collections::{HashMap, HashSet};

struct Shift {
    before: Pos,
    after: Pos,
}

pub(super) struct Arrangement {
    page: usize,
    folder: String,
    notes: HashMap<String, Shift>,
    markers: HashMap<String, Shift>,
}

// Resolve by ID, never by the old paint order. Check every moved object
// before changing the first one, allowing unrelated edits and insertions.
fn resolve<'a>(
    edits: &HashMap<String, Shift>,
    live: impl Iterator<Item = (&'a str, Pos, bool)>,
    redo: bool,
) -> Result<Vec<(usize, Pos)>> {
    if edits.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen = HashSet::with_capacity(edits.len());
    let mut targets = Vec::with_capacity(edits.len());
    for (i, (id, current, fixed)) in live.enumerate() {
        let Some(shift) = edits.get(id) else { continue };
        let (expected, next) = if redo {
            (shift.before, shift.after)
        } else {
            (shift.after, shift.before)
        };
        if fixed
            || current != expected
            || !seen.insert(id)
            || !next.x.is_finite()
            || !next.y.is_finite()
        {
            return Err(STALE);
        }
        targets.push((i, next));
    }
    if targets.len() != edits.len() {
        return Err(STALE);
    }
    Ok(targets)
}

impl Arrangement {
    // A restart of automatic layout can move both the arranged notes and
    // their neighbours. Only extend an uninterrupted local placement. A
    // peer's change before the restart must still fail the stale-undo check.
    pub(super) fn follow_physics(&mut self, before: &Page, after: &Page) -> bool {
        if self.page != before.index
            || self.folder != before.id
            || self.notes.is_empty()
            || resolve(
                &self.notes,
                before
                    .nodes
                    .iter()
                    .map(|n| (n.id.as_str(), n.pos, n.pinned)),
                false,
            )
            .is_err()
            || resolve(
                &self.markers,
                before
                    .markers
                    .iter()
                    .map(|m| (m.id.as_str(), m.pos, m.pinned)),
                false,
            )
            .is_err()
        {
            return false;
        }
        for (start, end) in before.nodes.iter().zip(&after.nodes) {
            if start.pos != end.pos {
                self.notes
                    .entry(start.id.clone())
                    .and_modify(|shift| shift.after = end.pos)
                    .or_insert(Shift {
                        before: start.pos,
                        after: end.pos,
                    });
            }
        }
        true
    }

    pub(super) fn apply(&self, maps: &mut [FolderMap], redo: bool) -> Result<Outcome> {
        let map = maps.get(self.page).ok_or(STALE)?;
        if map.id != self.folder
            || map.scene.active()
            || map.scene.settling()
            || !attached(&owners(maps)?, self.page)
        {
            return Err(STALE);
        }
        let fixed = folder_layout::fixed_ids(map);
        let notes = resolve(
            &self.notes,
            map.scene
                .nodes
                .iter()
                .map(|n| (n.id.as_str(), n.pos, fixed.contains(n.id.as_str()))),
            redo,
        )?;
        let markers = resolve(
            &self.markers,
            map.markers
                .iter()
                .map(|m| (maps[m.target].id.as_str(), m.pos, m.pinned)),
            redo,
        )?;
        let map = &mut maps[self.page];
        for (i, pos) in notes {
            map.scene.nodes[i].pos = pos;
        }
        for (i, pos) in markers {
            map.markers[i].pos = pos;
        }
        Ok(Outcome::page(self.page))
    }
}

impl Board {
    /// Organize the current map only. A no-op keeps the redo stack and
    /// does not interrupt an unrelated in-progress physics transaction.
    pub fn arrange_folder(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        mode: Mode,
    ) -> Result<bool> {
        let map = maps.get(page).ok_or(STALE)?;
        if map.scene.active() {
            return Err(STALE);
        }
        let plan = folder_layout::plan(map, mode);
        if plan.is_empty() {
            if page != 0 && !attached(&owners(maps)?, page) {
                return Err(STALE);
            }
            return Ok(false);
        }
        let mut edit = Arrangement {
            page,
            folder: map.id.clone(),
            notes: HashMap::with_capacity(plan.notes.len()),
            markers: HashMap::with_capacity(plan.markers.len()),
        };
        for (i, after) in plan.notes {
            let n = &map.scene.nodes[i];
            edit.notes.insert(
                n.id.clone(),
                Shift {
                    before: n.pos,
                    after,
                },
            );
        }
        for (i, after) in plan.markers {
            let m = &map.markers[i];
            let child = maps.get(m.target).ok_or(STALE)?;
            edit.markers.insert(
                child.id.clone(),
                Shift {
                    before: m.pos,
                    after,
                },
            );
        }
        // finish records the previous gesture at its last visible positions.
        // Don't wake physics again: its first tick would destroy the rows.
        self.finish(maps);
        edit.apply(maps, true)?;
        self.push(Step::Arrange(edit));
        Ok(true)
    }

    /// The one-time migration flag survives undo so reopening the folder
    /// respects a user's deliberate choice to restore the previous stack.
    pub fn prepare_folder(&mut self, maps: &mut [FolderMap], page: usize) -> Result<bool> {
        let map = maps.get(page).ok_or(STALE)?;
        if page == 0 || map.layout_prepared {
            return Ok(false);
        }
        let moved = self.arrange_folder(maps, page, Mode::Separate)?;
        if moved {
            maps[page].layout_prepared = true;
        }
        Ok(moved)
    }

    /// Only a layout history step needs to reframe potentially distant rows.
    pub fn history_arrangement(&self, redo: bool) -> bool {
        matches!(self.pending_step(redo), Some(Step::Arrange(_)))
    }
}
