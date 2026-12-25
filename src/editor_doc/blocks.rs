//! Atomic edits to whole rows and embedded widgets.
use super::*;

impl Doc {
    /// Only splice the proposed suffix. A stale public store must not replace
    /// newer local edits, and a rich prefix must stay out of the undo record.
    pub(crate) fn extension_append(&mut self, mut proposed: Vec<Value>) -> bool {
        let pristine = self.body == [paragraph()] || self.body == [json!({"type":"paragraph"})];
        let start = if pristine { 0 } else { self.body.len() };
        if self.quick || proposed.len() <= start || proposed[..start] != self.body[..start] {
            return false;
        }
        let end = Pos {
            row: proposed.len() - 1,
            byte: block_len(proposed.last().unwrap()),
        };
        self.splice(
            start..self.body.len(),
            proposed.split_off(start),
            (end, end),
            None,
        );
        true
    }

    /// Dropped files land together between rows and undo as a single operation.
    pub fn drop_blocks(&mut self, row: usize, mut blocks: Vec<Value>) {
        if self.quick || blocks.is_empty() {
            return;
        }
        let row = row.min(self.body.len());
        let next = Pos {
            row: row + blocks.len(),
            byte: 0,
        };
        if !self.body.get(row).is_some_and(prose) {
            blocks.push(paragraph());
        }
        self.splice(row..row, blocks, (next, next), None);
    }
    pub fn insert_paragraph(&mut self, row: usize) {
        if self.quick {
            return;
        }
        let row = row.min(self.body.len());
        let next = Pos { row, byte: 0 };
        self.splice(row..row, vec![paragraph()], (next, next), None);
    }

    pub fn insert(&mut self, block: Value) -> usize {
        if self.quick {
            return self.caret.row;
        }
        let (a, b) = self.ordered();
        self.insert_at(a, b, block, false)
    }

    pub(super) fn insert_at(&mut self, a: Pos, b: Pos, block: Value, rule: bool) -> usize {
        let first = &self.body[a.row];
        let last = &self.body[b.row];
        let is_text = prose(first);
        let start = if is_text { a.row } else { a.row + 1 };
        let mut rows = Vec::new();
        if is_text && !rule && a.byte > 0 {
            rows.push(with_runs(metadata(first, "runs"), slice(first, 0..a.byte)));
        }
        let index = start + rows.len();
        let editable = prose(&block) || kind(&block) == "code";
        let mut focus = Pos {
            row: index,
            byte: block_len(&block),
        };
        rows.push(block);
        let after = if is_text {
            slice(last, b.byte..usize::MAX)
        } else {
            vec![]
        };
        if !after.is_empty() {
            let base = if a.byte > 0 && matches!(list(last), "task" | "task-choice") {
                continued(last)
            } else {
                metadata(last, "runs")
            };
            rows.push(with_runs(base, after));
        } else if !prose(&rows[index - start]) && !self.body.get(b.row + 1).is_some_and(prose) {
            rows.push(paragraph());
        }
        if !editable {
            focus = Pos {
                row: index + 1,
                byte: 0,
            }
        }
        self.splice(start..b.row + 1, rows, (focus, focus), None);
        index
    }

    pub fn remove(&mut self, row: usize) {
        if row >= self.body.len() {
            return;
        }
        let tail = if self.body.len() == 1 {
            vec![paragraph()]
        } else {
            vec![]
        };
        let p = Pos {
            row: row.min(self.body.len().saturating_sub(2)),
            byte: 0,
        };
        self.splice(row..row + 1, tail, (p, p), None)
    }

    pub fn move_block(&mut self, row: usize, to: usize) {
        let to = to.min(self.body.len() - 1);
        if row >= self.body.len() || row == to {
            return;
        }
        let p = Pos {
            row: to,
            byte: if self.caret.row == row {
                self.caret.byte
            } else {
                0
            },
        };
        self.commit(vec![Change::Move { from: row, to }], (p, p), None)
    }

    // A formula may take several pauses and pointer picks. Keep writing
    // through for crash recovery while preserving a single cancellable edit.
    pub fn edit_canvas_value(&mut self, block: Value, field: u64) {
        let p = Pos { row: 0, byte: 0 };
        self.splice(0..1, vec![block], (p, p), Some(Typing::CanvasCell(field)));
    }
    pub fn cancel_canvas_value(&mut self, field: u64) -> bool {
        if !matches!(self.typing, Some((Typing::CanvasCell(key),_,_)) if key==field) {
            return false;
        }
        self.undo(false);
        self.future.clear();
        true
    }

    /// One typing burst in a nested cell or credential input is one change.
    /// The field token belongs to that focus session, not the block as a whole.
    pub fn update_field(&mut self, row: usize, block: Value, group_id: u64) {
        if row >= self.body.len() {
            return;
        }
        let focus = Pos { row, byte: 0 };
        self.splice(
            row..row + 1,
            vec![block],
            (focus, focus),
            Some(Typing::Field(row, group_id)),
        );
    }

    pub fn update(&mut self, row: usize, block: Value) {
        if row >= self.body.len() {
            return;
        }
        let pos = if self.caret.row == row || self.anchor.row == row {
            let point = Pos {
                row,
                byte: clamp_byte(&block, self.caret.byte),
            };
            (point, point)
        } else {
            (self.anchor, self.caret)
        };
        self.splice(row..row + 1, vec![block], pos, None)
    }
}
