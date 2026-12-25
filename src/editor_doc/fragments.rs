//! Join, paste and move rich text. A move records its cut and insertion together.
use super::*;

impl Doc {
    pub(super) fn join(&self, a: Pos, b: Pos, mut fragment: Vec<Value>) -> (Vec<Value>, Pos) {
        let first = &self.body[a.row];
        let last = &self.body[b.row];
        let mut before = slice(first, 0..a.byte);
        let after = slice(last, b.byte..usize::MAX);
        if fragment.len() <= 1 {
            let source = if self.quick || !before.is_empty() {
                first
            } else if !after.is_empty() {
                last
            } else {
                fragment.first().unwrap_or(first)
            };
            if let Some(middle) = fragment.first() {
                before.extend_from_slice(runs(middle))
            }
            let byte = before.iter().map(|r| raw(&r["text"]).len()).sum();
            before.extend(after);
            return (
                vec![with_runs(metadata(source, "runs"), before)],
                Pos { row: a.row, byte },
            );
        }
        if !before.is_empty() {
            before.extend_from_slice(runs(&fragment[0]));
            fragment[0] = with_runs(metadata(first, "runs"), before);
        }
        let row = a.row + fragment.len() - 1;
        let tail = fragment.last_mut().unwrap();
        let byte = block_len(tail);
        let mut parts = runs(tail).to_vec();
        parts.extend(after);
        *tail = with_runs(tail.take(), parts);
        (fragment, Pos { row, byte })
    }

    /// A text transfer must never contain a widget, its metadata or other
    /// paragraphs outside the selection. Private notes can be copied only by
    /// the user's explicit clipboard gesture, never by navigating the map.
    pub fn fragment(&self) -> Option<Fragment> {
        let (a, b) = self.ordered();
        if a == b || !self.body[a.row..=b.row].iter().all(prose) {
            return None;
        }
        Some(Fragment::from_selection(&self.body, a, b))
    }

    /// Pasting a selection is a single undo step, independent of nearby typing.
    pub fn paste_fragment(&mut self, fragment: Fragment) -> bool {
        let (a, b) = self.ordered();
        let target = &self.body[a.row];
        if !prose(target) || !self.body[a.row..=b.row].iter().all(prose) {
            return false;
        }
        if self.quick {
            return self.paste_quick_fragment(a, b, fragment);
        }
        let mut rows = fragment.into_rows();
        // Plain paragraphs continue the destination's list. A copied list,
        // title or quotation still supplies its own style on an empty line.
        for (i, row) in rows.iter_mut().enumerate() {
            if kind(row) == "paragraph" && list(row).is_empty() && depth(row) == 0 {
                let base = if i == 0 {
                    metadata(target, "runs")
                } else {
                    continued(target)
                };
                *row = with_runs(base, runs(row).to_vec());
            }
        }
        let (rows, end) = self.join(a, b, rows);
        self.splice(a.row..b.row + 1, rows, (end, end), None);
        true
    }

    pub fn move_text(&mut self, target: Pos) {
        let (a, b) = self.ordered();
        let p = self.clamp(target);
        if a == b
            || (self.quick && p.row != a.row)
            || (a..=b).contains(&p)
            || !prose(&self.body[p.row])
            || !prose(&self.body[a.row])
        {
            return;
        }
        let fragment = (a.row..=b.row)
            .map(|row| {
                with_runs(
                    metadata(&self.body[row], "runs"),
                    slice(&self.body[row], span(a, b, row)),
                )
            })
            .collect();
        let after = if p.row == b.row && p > b {
            Pos {
                row: a.row,
                byte: a.byte + p.byte - b.byte,
            }
        } else if p.row > b.row {
            Pos {
                row: p.row - (b.row - a.row),
                byte: p.byte,
            }
        } else {
            p
        };
        let (rows, _) = self.join(a, b, vec![]);
        let mut cut = Change::Replace {
            at: a.row,
            len: b.row - a.row + 1,
            blocks: rows,
        };
        cut.invert(&mut self.body, &mut self.link_change);
        let (inserted, end) = self.join(after, after, fragment);
        cut.invert(&mut self.body, &mut self.link_change);
        let paste = Change::Replace {
            at: after.row,
            len: 1,
            blocks: inserted,
        };
        self.commit(vec![cut, paste], (after, end), None)
    }
}
