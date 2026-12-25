//! Map history is a set of guarded edits, never a restorable copy of a document.
//! The array slot is a fast path only. Identity survives sorting and rebuilding.
use super::{Node, Pos};
use std::collections::{HashMap, VecDeque};

const LIMIT: usize = 20;

#[derive(Debug)]
pub(crate) struct Edit {
    id: String,
    slot: usize,
    origin: Pos,
    expected: Pos,
    pin: Option<(bool, bool)>,
}
impl Edit {
    pub fn new(slot: usize, n: &Node) -> Self {
        Self {
            id: n.id.clone(),
            slot,
            origin: n.pos,
            expected: n.pos,
            pin: None,
        }
    }
    pub fn pin(slot: usize, n: &mut Node, target: bool) -> Self {
        let mut edit = Self::new(slot, n);
        edit.pin = Some((n.pinned, target));
        n.pinned = target;
        edit
    }
    fn changed(&self) -> bool {
        self.origin != self.expected || self.pin.is_some()
    }
    fn current(&self, n: &Node) -> bool {
        n.id == self.id && n.pos == self.expected && self.pin.is_none_or(|(_, to)| n.pinned == to)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Step(Vec<Edit>);

impl FromIterator<Edit> for Step {
    fn from_iter<T: IntoIterator<Item = Edit>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}
impl Step {
    /// Resolve stale slots once, and only for a reordered or pruned scene.
    fn remap(&mut self, nodes: &[Node]) {
        if self
            .0
            .iter()
            .all(|e| nodes.get(e.slot).is_some_and(|n| n.id == e.id))
        {
            return;
        }
        let mut slots = HashMap::with_capacity(nodes.len());
        for (i, n) in nodes.iter().enumerate() {
            slots
                .entry(n.id.as_str())
                .and_modify(|s| *s = usize::MAX)
                .or_insert(i);
        }
        for e in &mut self.0 {
            e.slot = *slots.get(e.id.as_str()).unwrap_or(&usize::MAX);
        }
    }
    pub fn drag(&mut self, nodes: &mut [Node], offset: Pos) {
        self.remap(nodes);
        self.0.retain_mut(|e| {
            let Some(n) = nodes.get_mut(e.slot) else {
                return false;
            };
            if !e.current(n) {
                return false;
            }
            n.pos = e.origin + offset;
            e.expected = n.pos;
            true
        });
    }
    pub fn changed(&self) -> bool {
        self.0.iter().any(Edit::changed)
    }
    fn trim(&mut self) {
        self.0.retain(Edit::changed)
    }

    /// Take the starting positions of neighbours too, so any motion caused by
    /// the gesture belongs to the same undo record as the drag itself.
    pub fn with_neighbours(mut self, nodes: &[Node]) -> Self {
        self.remap(nodes);
        let mut all: Vec<_> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| Edit::new(i, n))
            .collect();
        for edit in self.0 {
            let i = edit.slot;
            if nodes.get(i).is_some_and(|n| edit.current(n)) {
                all[i] = edit
            }
        }
        Self(all)
    }
    pub fn is_current(&self, nodes: &[Node]) -> bool {
        self.0.len() == nodes.len() && self.0.iter().zip(nodes).all(|(e, n)| e.current(n))
    }
    pub fn after_tick(&mut self, nodes: &[Node]) {
        for (e, n) in self.0.iter_mut().zip(nodes) {
            e.expected = n.pos
        }
    }

    /// Invert only the edits actually applied. A skipped item must not reappear
    /// in redo, even if its old coordinates happen to be reused in the meantime.
    pub fn invert(&mut self, nodes: &mut [Node]) -> HistoryResult {
        let count = self.0.len();
        self.remap(nodes);
        self.0.retain_mut(|e| {
            let Some(n) = nodes.get_mut(e.slot) else {
                return false;
            };
            if n.id != e.id
                || (e.origin != e.expected && n.pos != e.expected)
                || e.pin.is_some_and(|(_, to)| n.pinned != to)
            {
                return false;
            }
            if e.origin != e.expected {
                n.pos = e.origin;
                std::mem::swap(&mut e.origin, &mut e.expected);
            }
            if let Some((from, to)) = &mut e.pin {
                n.pinned = *from;
                std::mem::swap(from, to);
            }
            true
        });
        HistoryResult {
            applied: self.0.len(),
            skipped: count - self.0.len(),
        }
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryResult {
    pub applied: usize,
    pub skipped: usize,
}

#[derive(Default)]
pub(crate) struct History {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
}
impl History {
    pub fn record(&mut self, mut step: Step) {
        step.trim();
        if step.0.is_empty() {
            return;
        }
        self.undo.push_back(step);
        if self.undo.len() > LIMIT {
            self.undo.pop_front();
        }
        self.redo.clear();
    }
    pub fn apply(&mut self, nodes: &mut [Node], redo: bool) -> HistoryResult {
        let step = if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        };
        let Some(mut step) = step else {
            return HistoryResult::default();
        };
        let result = step.invert(nodes);
        if result.applied > 0 {
            if redo {
                self.undo.push_back(step)
            } else {
                self.redo.push(step)
            }
        }
        result
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
