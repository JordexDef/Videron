//! History shared by text, widgets, map relationships and drawing previews.
use super::*;
use std::time::Duration;

impl Doc {
    // Relationships participate in the same chronological history as typing.
    // Only the changed edge is inverted. Other links may have changed on the map.
    pub fn note_link(&mut self, target: String, enabled: bool) {
        self.commit(
            vec![Change::Link { target, enabled }],
            (self.anchor, self.caret),
            None,
        );
    }
    pub fn take_link(&mut self) -> Option<(String, bool)> {
        self.link_change.take()
    }
    pub fn forget_link(&mut self, id: &str) {
        for stack in [&mut self.past, &mut self.future] {
            stack.retain(
                |step| !matches!(&step.changes[..],[Change::Link{target,..}] if target==id),
            );
        }
    }

    pub(crate) fn placement_boundary(&mut self, token: u64) {
        self.typing = None;
        self.future.clear();
        self.placements.record(self.past.len(), token);
    }

    pub(crate) fn placement_at(&self, token: u64) -> bool {
        self.placements.at(self.past.len(), token)
    }

    pub(crate) fn replay_location(&self, redo: bool) -> Option<crate::editor_location::Replay> {
        self.placements.replay(self.past.len(), redo)
    }
    pub(crate) fn can_replay(&self, redo: bool) -> bool {
        self.can_undo(redo) || self.replay_location(redo).is_some()
    }
    pub fn can_undo(&self, redo: bool) -> bool {
        if redo {
            !self.future.is_empty()
        } else {
            !self.past.is_empty()
        }
    }
    pub fn undo(&mut self, redo: bool) {
        // A transfer can only be inverted by the owner of both documents.
        if self.paired_peer(redo).is_none() {
            self.apply_history(redo);
        }
    }

    pub(super) fn apply_history(&mut self, redo: bool) {
        let (source, target) = if redo {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let Some(mut step) = source.pop() else { return };
        for change in step.changes.iter_mut().rev() {
            change.invert(&mut self.body, &mut self.link_change)
        }
        step.changes.reverse();
        std::mem::swap(&mut self.anchor, &mut step.selection.0);
        std::mem::swap(&mut self.caret, &mut step.selection.1);
        target.push(step);
        self.revision += 1;
        self.marks = None;
        self.typing = None;
    }

    pub(super) fn record_step(&mut self, mut changes: Vec<Change>) {
        drawing_history::compact(&mut changes, &self.body);
        self.placements.edit(self.past.len());
        if self.past.len() >= 80 {
            self.placements.trim();
            self.past.remove(0);
            self.truncated = true;
        }
        self.past.push(Step {
            pair: None,
            changes,
            selection: (self.anchor, self.caret),
        });
    }

    // Only the child editor handles gestures while expanded. Publish its
    // current block for autosave, keeping the parent's undo cursor untouched
    // until the user returns to the note.
    pub fn preview_drawing(&mut self, row: usize, block: Value) -> Value {
        std::mem::replace(self.preview_drawing_mut(row), block)
    }

    pub fn preview_drawing_mut(&mut self, row: usize) -> &mut Value {
        self.typing = None;
        self.revision += 1;
        &mut self.body[row]
    }

    fn imported_tail(&self, row: usize) -> bool {
        matches!(self.body.get(row..), Some([block])
            if block["type"] == "drawing" && block["sourceFormat"] == "excalidraw")
    }

    // Only the child owns undo while it is open. None means it has undone
    // every gesture, so autosave must see the exact original text again.
    pub(crate) fn preview_imported_scene(&mut self, row: usize, scene: Option<&Value>) -> bool {
        match scene {
            Some(board) if row == self.body.len() => {
                let mut block = json!({
                    "type": "drawing", "presentation": "drawing", "sourceFormat": "excalidraw"
                });
                block["board"] = board.clone();
                self.body.push(block);
            }
            Some(board) if self.imported_tail(row) => self.body[row]["board"] = board.clone(),
            None if self.imported_tail(row) => {
                self.body.pop();
            }
            _ => return false,
        }
        self.typing = None;
        self.revision += 1;
        true
    }

    pub(crate) fn finish_imported_scene(&mut self, row: usize) {
        if self.imported_tail(row) {
            // The live block is already present. Record only its inverse,
            // keeping the source selection and any earlier steps intact.
            self.record_step(vec![Change::Replace {
                at: row,
                len: 1,
                blocks: Vec::new(),
            }]);
            self.future.clear();
        }
    }

    pub fn finish_drawings(&mut self, before: impl IntoIterator<Item = (usize, Value)>) {
        let mut changes: Vec<_> = before
            .into_iter()
            .filter(|(at, old)| self.body[*at] != *old)
            .map(|(at, old)| Change::Replace {
                at,
                len: 1,
                blocks: vec![old],
            })
            .collect();
        // References may have changed across several independent blocks.
        // Each replacement here has a stable, distinct row, so sparse
        // inverses are safe even with several drawings in one undo step.
        if changes.len() > 1 {
            for change in &mut changes {
                drawing_history::compact(std::slice::from_mut(change), &self.body);
            }
        }
        if !changes.is_empty() {
            self.record_step(changes);
            self.future.clear();
        }
    }

    pub fn at_initial_state(&self) -> bool {
        !self.truncated && self.past.is_empty()
    }

    pub(super) fn commit(
        &mut self,
        mut changes: Vec<Change>,
        selection: Selection,
        typing: Option<Typing>,
    ) {
        let now = Instant::now();
        let same = typing == Some(Typing::ContinueComposition)
            || typing.is_some()
                && self.typing.is_some_and(|(key, pos, at)| {
                    Some(key) == typing
                        && self.anchor == pos
                        && self.caret == pos
                        && (matches!(key, Typing::CanvasCell(_))
                            || now.duration_since(at) < Duration::from_millis(750))
                });
        for change in &mut changes {
            change.invert(&mut self.body, &mut self.link_change)
        }
        if same && let Some(previous) = self.past.last_mut() {
            drawing_history::coalesce(previous, changes, &self.body);
        } else {
            self.record_step(changes);
        }
        self.future.clear();
        self.revision += 1;
        if typing.is_none() {
            self.marks = None
        }
        (self.anchor, self.caret) = selection;
        self.typing = typing.map(|key| (key, self.caret, now));
    }

    pub(super) fn splice(
        &mut self,
        range: Range<usize>,
        blocks: Vec<Value>,
        focus: Selection,
        typing: Option<Typing>,
    ) {
        if self.body[range.clone()] == blocks {
            self.select(focus.0, focus.1);
            return;
        }
        let change = Change::Replace {
            at: range.start,
            len: range.len(),
            blocks,
        };
        self.commit(vec![change], focus, typing);
    }
}
