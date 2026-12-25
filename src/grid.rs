//! Seat geometry and atomic drop planning for map grids and stage tracks.
//! The caller owns the gesture, the undo record and the notes themselves.
use crate::{Node, Pos, p};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

const MAX_SIDE: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub id: u64,
    pub title: String,
    pub color: Option<u32>,
    /// One label per column for stage tracks, empty for an ordinary grid.
    pub stages: Vec<String>,
    pub center: Pos,
    pub cols: usize,
    pub rows: usize,
    pub step: Pos,
    /// Row-major note IDs, independent of the order of nodes on a map.
    pub slots: Vec<Option<String>>,
}

impl Grid {
    /// Clamp initial dimensions to the supported range before allocating.
    pub fn new(id: u64, center: Pos, cols: usize, rows: usize) -> Self {
        let cols = cols.clamp(1, MAX_SIDE);
        let rows = rows.clamp(1, MAX_SIDE);
        Self {
            id,
            title: String::new(),
            color: None,
            stages: Vec::new(),
            center,
            cols,
            rows,
            step: p(96., 96.),
            slots: vec![None; cols * rows],
        }
    }

    fn half_span(&self) -> Pos {
        p(
            (self.cols - 1) as f32 * self.step.x * 0.5,
            (self.rows - 1) as f32 * self.step.y * 0.5,
        )
    }

    pub fn radius_limit(&self) -> f32 {
        self.step.x.min(self.step.y) * 0.38
    }

    pub fn position(&self, index: usize) -> Pos {
        self.center - self.half_span()
            + p(
                (index % self.cols) as f32 * self.step.x,
                (index / self.cols) as f32 * self.step.y,
            )
    }

    /// The left and top boundaries belong to a cell, the right and bottom
    /// boundaries belong to its neighbours, matching the original slotAt.
    pub fn nearest(&self, point: Pos) -> Option<usize> {
        let delta = point - self.position(0);
        let col = (delta.x / self.step.x + 0.5).floor();
        let row = (delta.y / self.step.y + 0.5).floor();
        if (0.0..self.cols as f32).contains(&col) && (0.0..self.rows as f32).contains(&row) {
            Some(row as usize * self.cols + col as usize)
        } else {
            None
        }
    }

    pub fn is_track(&self) -> bool {
        (1..=MAX_SIDE).contains(&self.cols)
            && (1..=MAX_SIDE).contains(&self.rows)
            && self.stages.len() == self.cols
            && self.slots.len() == self.rows * self.cols
    }

    pub fn stage_count(&self, col: usize) -> usize {
        if !self.is_track() || col >= self.cols {
            return 0;
        }
        self.slots[col..]
            .iter()
            .step_by(self.cols)
            .flatten()
            .count()
    }

    /// The deletion picker can show how many rows will be added, even if
    /// this destination would need more than the supported 100 rows.
    pub fn rows_after_merge(&self, from: usize, to: usize) -> usize {
        if from == to {
            return self.rows;
        }
        self.rows.max(self.stage_count(from) + self.stage_count(to))
    }

    // Both operations keep the first seat fixed and change the stride of
    // every row, including those with no occupied seats to the right.
    pub(crate) fn insert_stage(&mut self, gap: usize, name: String) -> Result<(), &'static str> {
        if !self.is_track() || gap > self.cols {
            return Err("Выберите место для этапа");
        }
        if self.cols == MAX_SIDE {
            return Err("В дорожке может быть до 100 этапов");
        }
        let first = self.position(0);
        let mut next = vec![None; (self.cols + 1) * self.rows];
        for (src, dst) in self
            .slots
            .chunks_exact_mut(self.cols)
            .zip(next.chunks_exact_mut(self.cols + 1))
        {
            dst[..gap].swap_with_slice(&mut src[..gap]);
            dst[gap + 1..].swap_with_slice(&mut src[gap..]);
        }
        self.stages.insert(gap, name);
        self.slots = next;
        self.cols += 1;
        self.center = first + self.half_span();
        Ok(())
    }

    /// Destination is the original column index. A missing destination
    /// releases the notes onto the map, ordered by their original rows.
    pub(crate) fn delete_stage(
        &mut self,
        from: usize,
        to: Option<usize>,
    ) -> Result<Vec<(usize, String)>, &'static str> {
        if !self.is_track() || from >= self.cols {
            return Err("Выберите этап дорожки");
        }
        if self.cols == 1 {
            return Err("Последний этап удалить нельзя");
        }
        let mut rows = self.rows;
        if let Some(col) = to {
            if col >= self.cols || col == from {
                return Err("Выберите другой этап");
            }
            rows = self.rows_after_merge(from, col);
            if rows > MAX_SIDE {
                return Err("В выбранном этапе потребуется больше 100 рядов");
            }
        }
        let first = self.position(0);
        let mut next = vec![None; (self.cols - 1) * rows];
        let mut displaced = Vec::new();
        for (r, (src, dst)) in self
            .slots
            .chunks_exact_mut(self.cols)
            .zip(next.chunks_exact_mut(self.cols - 1))
            .enumerate()
        {
            // Reserve every matching row before resolving any collisions.
            if let Some(col) = to
                && src[col].is_none()
            {
                src.swap(from, col);
            }
            if let Some(id) = src[from].take() {
                displaced.push((r, id));
            }
            dst[..from].swap_with_slice(&mut src[..from]);
            dst[from..].swap_with_slice(&mut src[from + 1..]);
        }
        self.stages.remove(from);
        self.slots = next;
        self.cols -= 1;
        self.rows = rows;
        self.center = first + self.half_span();
        if let Some(col) = to {
            let target = col - usize::from(col > from);
            let mut free = self.slots[target..]
                .iter_mut()
                .step_by(self.cols)
                .filter(|s| s.is_none());
            for (_, id) in displaced {
                *free.next().expect("capacity checked before moving seats") = Some(id);
            }
            return Ok(Vec::new());
        }
        Ok(displaced)
    }

    /// Move an entire stage by index, even when several labels are identical.
    /// `to` is the final column index, after the source has been removed.
    pub fn move_stage(&mut self, from: usize, to: usize) -> bool {
        if !self.is_track() || from >= self.cols || to >= self.cols {
            return false;
        }
        if from == to {
            return true;
        }
        let label = self.stages.remove(from);
        self.stages.insert(to, label);
        for row in self.slots.chunks_exact_mut(self.cols) {
            if from < to {
                row[from..=to].rotate_left(1);
            } else {
                row[to..=from].rotate_right(1);
            }
        }
        true
    }

    /// Resizing preserves row and column where possible. Move overflow only
    /// after every retained cell is reserved. Keep the first cell anchored.
    pub fn resize(&mut self, cols: usize, rows: usize) -> bool {
        if !(1..=MAX_SIDE).contains(&cols)
            || !(1..=MAX_SIDE).contains(&rows)
            || self.slots.iter().flatten().count() > cols * rows
        {
            return false;
        }
        if (cols, rows) == (self.cols, self.rows) {
            return true;
        }
        let first = self.position(0);
        if !self.stages.is_empty() {
            // A column is a status. Resizing cannot add, remove or change
            // one. Check each column's capacity before touching any seat.
            if cols != self.cols || self.stages.len() != cols {
                return false;
            }
            if rows < self.rows {
                if (0..cols).any(|c| self.slots[c..].iter().step_by(cols).flatten().count() > rows)
                {
                    return false;
                }
                let (kept, clipped) = self.slots.split_at_mut(cols * rows);
                for col in 0..cols {
                    let free = kept[col..].iter_mut().step_by(cols).filter(|s| s.is_none());
                    let overflow = clipped[col..]
                        .iter_mut()
                        .step_by(cols)
                        .filter_map(Option::take);
                    for (seat, note) in free.zip(overflow) {
                        *seat = Some(note);
                    }
                }
            }
            self.slots.resize(cols * rows, None);
            self.rows = rows;
            self.center = first + self.half_span();
            return true;
        }
        let mut next = vec![None; cols * rows];
        let mut overflow = Vec::new();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if let Some(id) = slot.take() {
                let (r, c) = (i / self.cols, i % self.cols);
                if r < rows && c < cols {
                    next[r * cols + c] = Some(id);
                } else {
                    overflow.push(id);
                }
            }
        }
        for (slot, id) in next.iter_mut().filter(|s| s.is_none()).zip(overflow) {
            *slot = Some(id);
        }
        self.slots = next;
        self.cols = cols;
        self.rows = rows;
        self.center = first + self.half_span();
        true
    }

    pub fn set_step(&mut self, step: Pos) -> bool {
        if ![step.x, step.y]
            .into_iter()
            .all(|n| n.fract() == 0. && (24.0..=320.0).contains(&n))
        {
            return false;
        }
        if step == self.step {
            return true;
        }
        let first = self.position(0);
        self.step = step;
        self.center = first + self.half_span();
        true
    }

    /// Plan a drag without changing any seats. The first ID is the note
    /// grabbed by the pointer. A swap also returns the other note's new seat.
    pub fn plan(&self, ids: &[String], start: usize) -> Option<Vec<(usize, String)>> {
        if start >= self.slots.len() {
            return None;
        }
        let mut selected = HashSet::new();
        let ids: Vec<_> = ids
            .iter()
            .map(String::as_str)
            .filter(|id| selected.insert(*id))
            .collect();
        if ids.is_empty() {
            return Some(Vec::new());
        }
        let track = !self.stages.is_empty();
        if ids.len() > self.slots.len() || selected.contains("") || (track && ids.len() > self.rows)
        {
            return None;
        }
        // The common pointer preview over an empty seat needs no scan of
        // the other 9,999 occupants to find the dragged note's old address.
        if ids.len() == 1 && self.slots[start].as_deref().is_none_or(|id| id == ids[0]) {
            return Some(vec![(start, ids[0].to_owned())]);
        }

        let original: HashMap<_, _> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, id)| {
                let id = id.as_deref()?;
                selected.contains(id).then_some((id, slot))
            })
            .collect();

        // Swapping across stages would change an unrelated note's status.
        if ids.len() == 1
            && let Some(&old) = original.get(ids[0])
            && (!track || old % self.cols == start % self.cols)
            && let Some(other) = &self.slots[start]
        {
            return Some(vec![(start, ids[0].to_owned()), (old, other.clone())]);
        }

        let available = |i: usize| {
            self.slots[i]
                .as_deref()
                .is_none_or(|id| selected.contains(id))
        };
        let (row, col) = (start / self.cols, start % self.cols);
        // Keep relative positions for a multi-note drag within one grid,
        // including a shift into seats vacated by this same selection.
        if ids.len() > 1 && original.len() == ids.len() {
            let lead = original[ids[0]];
            let translated = ids
                .iter()
                .map(|&id| {
                    let old = original[id];
                    let r = (old / self.cols + row).checked_sub(lead / self.cols)?;
                    let c = (old % self.cols + col).checked_sub(lead % self.cols)?;
                    let i = r * self.cols + c;
                    (r < self.rows && c < self.cols && (!track || c == col) && available(i))
                        .then(|| (i, id.to_owned()))
                })
                .collect::<Option<Vec<_>>>();
            if translated.is_some() {
                return translated;
            }
        }

        // Match area-grid.js. Prefer the physically closest seat, then
        // the nearer row, then the higher index. Select the needed prefix
        // before sorting, since a grid may have as many as 10,000 seats.
        let (first, stride) = if track { (col, self.cols) } else { (0, 1) };
        let mut free: Vec<_> = (first..self.slots.len())
            .step_by(stride)
            .filter(|&i| available(i))
            .collect();
        if free.len() < ids.len() {
            return None;
        }
        let key = |&i: &usize| {
            let dx = (i % self.cols).abs_diff(col) * self.step.x as usize;
            let dr = (i / self.cols).abs_diff(row);
            let dy = dr * self.step.y as usize;
            (dx * dx + dy * dy, dr, Reverse(i))
        };
        if free.len() > ids.len() {
            free.select_nth_unstable_by_key(ids.len(), key);
            free.truncate(ids.len());
        }
        free.sort_unstable_by_key(key);
        Some(
            free.into_iter()
                .zip(ids.into_iter().map(str::to_owned))
                .collect(),
        )
    }

    pub fn place(&mut self, ids: &[String], start: usize) -> bool {
        let Some(plan) = self.plan(ids, start) else {
            return false;
        };
        self.remove(ids);
        for (slot, id) in plan {
            self.slots[slot] = Some(id);
        }
        true
    }

    pub fn remove(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let selected: HashSet<_> = ids.iter().collect();
        for slot in &mut self.slots {
            if slot.as_ref().is_some_and(|id| selected.contains(id)) {
                *slot = None;
            }
        }
    }

    /// Grid membership constrains position without changing manual pins.
    pub fn align(&self, nodes: &mut [Node]) {
        let seats: HashMap<_, _> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, id)| id.as_deref().map(|id| (id, i)))
            .collect();
        for node in nodes {
            if let Some(&i) = seats.get(node.id.as_str()) {
                node.pos = self.position(i);
            }
        }
    }
}
