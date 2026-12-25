//! UTF-8 byte navigation and selection. Widgets bound the editable range.
use super::*;

impl Doc {
    pub fn selected(&self) -> String {
        let (a, b) = self.ordered();
        let mut selected = String::new();
        for row in a.row..=b.row {
            if row > a.row {
                selected.push('\n');
            }
            append_range(&self.body[row], span(a, b, row), &mut selected);
        }
        selected
    }

    pub(super) fn clamp(&self, p: Pos) -> Pos {
        let row = p.row.min(self.body.len() - 1);
        Pos {
            row,
            byte: clamp_byte(&self.body[row], p.byte),
        }
    }
    pub fn select(&mut self, anchor: Pos, caret: Pos) {
        let a = self.clamp(anchor);
        let mut c = if anchor == caret {
            a
        } else {
            self.clamp(caret)
        };
        // A text gesture cannot consume a drawing, attachment, password block or code editor.
        if a.row != c.row {
            if self.quick {
                c = Pos {
                    row: a.row,
                    byte: if c.row > a.row {
                        block_len(&self.body[a.row])
                    } else {
                        0
                    },
                };
            } else if !prose(&self.body[a.row]) {
                c = a
            } else if c.row > a.row {
                if let Some(i) = (a.row + 1..=c.row).find(|&r| !prose(&self.body[r])) {
                    c = Pos {
                        row: i - 1,
                        byte: block_len(&self.body[i - 1]),
                    };
                }
            } else if let Some(i) = (c.row..a.row).rev().find(|&r| !prose(&self.body[r])) {
                c = Pos {
                    row: i + 1,
                    byte: 0,
                };
            }
        }
        if (a, c) != (self.anchor, self.caret) {
            self.typing = None;
            self.marks = None
        }
        self.anchor = a;
        self.caret = c;
    }
}
