//! A quick note is an ordered feed. Each record owns its paragraph, identity
//! and creation time, even when its text is cleared or spans several lines.
use super::{Change, Doc, Fragment, Pos, Value, json, kind, raw, runs, slice, with_runs};
use std::collections::HashSet;

fn placeholder(rows: &[Value]) -> bool {
    matches!(rows, [row] if row.get("id").is_none() && kind(row) == "paragraph" && runs(row).is_empty())
}

// A concurrent edit can restore a local deletion while changing adjacent
// text too. Generic replay must not insert the same entry a second time.
pub(super) fn valid_feed(rows: &[Value]) -> bool {
    if placeholder(rows) {
        return true;
    }
    let mut ids = HashSet::new();
    rows.iter().all(|row| {
        let id = raw(&row["id"]);
        !id.is_empty() && ids.insert(id)
    })
}

impl Doc {
    pub fn quick(body: Vec<Value>) -> Self {
        Self {
            quick: true,
            ..Self::new(body)
        }
    }

    pub fn quick_empty(&self) -> bool {
        self.quick && placeholder(&self.body)
    }

    /// The caller allocates the ID and timestamp exactly once, before insertion.
    pub fn quick_insert(&mut self, block: Value) {
        if !self.quick || kind(&block) != "paragraph" || raw(&block["id"]).is_empty() {
            return;
        }
        let cursor = Pos {
            row: 0,
            byte: runs(&block).iter().map(|r| raw(&r["text"]).len()).sum(),
        };
        self.splice(
            0..usize::from(self.quick_empty()),
            vec![block],
            (cursor, cursor),
            None,
        );
    }

    /// Preserve inline marks, but never import another paragraph's metadata.
    pub(super) fn paste_quick_fragment(&mut self, a: Pos, b: Pos, fragment: Fragment) -> bool {
        if self.quick_empty() {
            return false;
        }
        let block = &self.body[a.row];
        let mut parts = slice(block, 0..a.byte);
        let mut end = a;
        for (i, row) in fragment.into_rows().into_iter().enumerate() {
            if i > 0 {
                parts.push(json!({"text":"\n"}));
                end.byte += 1;
            }
            for run in runs(&row) {
                end.byte += raw(&run["text"]).len();
                parts.push(run.clone());
            }
        }
        parts.extend(slice(block, b.byte..usize::MAX));
        self.splice(
            a.row..a.row + 1,
            vec![with_runs(block.clone(), parts)],
            (end, end),
            None,
        );
        true
    }

    /// Map captures are already persisted and must survive editor undo/redo.
    pub fn quick_prepend_external(&mut self, block: Value) {
        if !self.quick || kind(&block) != "paragraph" || raw(&block["id"]).is_empty() {
            return;
        }
        self.shift_quick_history(std::slice::from_ref(&block));
        if self.quick_empty() {
            self.body[0] = block;
        } else {
            self.body.insert(0, block);
        }
        self.typing = None;
        self.marks = None;
        self.revision += 1;
    }

    /// New captures precede the entire previous feed in both branches of the
    /// timeline. Shift sparse inverses directly instead of cloning every row
    /// and replaying each step on a full snapshot.
    pub(super) fn shift_quick_history(&mut self, prefix: &[Value]) -> bool {
        let n = prefix.len();
        let was_empty = self.quick_empty();
        let shift = |p: &mut Pos, empty: bool| {
            if empty {
                *p = Pos {
                    row: n - 1,
                    byte: 0,
                };
            } else {
                p.row += n;
            }
        };
        shift(&mut self.caret, was_empty);
        shift(&mut self.anchor, was_empty);
        let ids: HashSet<_> = prefix.iter().map(|b| raw(&b["id"])).collect();
        let mut complete = true;
        for stack in [&mut self.past, &mut self.future] {
            let mut empty = was_empty;
            let mut skip = 0;
            'steps: for (i, step) in stack.iter_mut().enumerate().rev() {
                for change in step.changes.iter_mut().rev() {
                    match change {
                        Change::Move { from, to } => {
                            *from += n;
                            *to += n;
                        }
                        Change::Replace { at, len, blocks } => {
                            // A remote restoration of a locally deleted entry
                            // must never let Ctrl+Z create a second copy of it.
                            if blocks.iter().any(|b| ids.contains(raw(&b["id"]))) {
                                skip = i + 1;
                                break 'steps;
                            }
                            *at += n;
                            // The old empty feed was represented by a hidden
                            // paragraph. With a nonempty prefix it needs no row.
                            if empty {
                                *len = 0;
                            }
                            empty = placeholder(blocks);
                            if empty {
                                blocks.clear();
                            }
                        }
                        Change::Drawing { at, .. } => *at += n,
                        Change::Link { .. } => (),
                    }
                }
                shift(&mut step.selection.0, empty);
                shift(&mut step.selection.1, empty);
            }
            if skip > 0 {
                stack.drain(..skip);
                complete = false;
            }
        }
        self.truncated = true;
        complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, text: &str) -> Value {
        json!({"type":"paragraph","id":id,"created":42,"runs":[{"text":text}]})
    }

    fn pos(row: usize, byte: usize) -> Pos {
        Pos { row, byte }
    }

    fn ids(doc: &Doc) -> Vec<&str> {
        doc.body.iter().map(|b| b["id"].as_str().unwrap()).collect()
    }

    fn reopen(old: &Doc, body: Vec<Value>) -> Doc {
        let checkpoint = serde_json::to_vec(old).unwrap();
        let mut live = Doc::quick(body);
        assert!(live.resume_history(serde_json::from_slice(&checkpoint).unwrap(), |_| None));
        live
    }

    #[test]
    fn one_entry_accepts_newlines_and_rich_paste_without_splitting() {
        let mut d = Doc::quick(vec![]);
        d.replace("hidden");
        d.enter();
        d.insert(json!({"type":"drawing"}));
        d.drop_blocks(0, vec![json!({"type":"image"})]);
        assert!(d.quick_empty() && !d.can_undo(false));
        d.quick_insert(entry("a", "-"));
        d.replace(" ");
        d.paste_plain("Строка\r\n---");
        d.enter();
        d.replace("Ещё\nодна");
        d.style("task");
        assert_eq!(d.text(0), "- Строка\n---\nЕщё\nодна");
        assert_eq!(ids(&d), ["a"]);
        assert!(d.body[0].get("listStyle").is_none());
        d.select(pos(0, 0), pos(0, usize::MAX));
        let fragment = Fragment::from_html("<h2>План</h2><p><b>Встреча</b></p>").unwrap();
        assert!(d.paste_fragment(fragment));
        assert_eq!(d.text(0), "План\nВстреча");
        assert_eq!(d.caret, pos(0, d.text(0).len()));
        assert_eq!(d.body[0]["type"], "paragraph");
        assert_eq!(d.body[0]["created"], 42);
        assert_eq!(ids(&d), ["a"]);
        assert!(runs(&d.body[0]).iter().any(|r| r["bold"] == true));
        d.undo(false);
        assert_eq!(d.text(0), "- Строка\n---\nЕщё\nодна");
    }

    #[test]
    fn gestures_and_delete_cannot_consume_neighbours() {
        let mut d = Doc::quick(vec![entry("a", "текст"), entry("b", "👒")]);
        d.select(pos(1, 0), pos(1, 0));
        d.delete(true);
        d.select(pos(0, usize::MAX), pos(0, usize::MAX));
        d.delete(false);
        assert!(!d.can_undo(false));
        d.select(pos(1, usize::MAX), pos(0, 0));
        assert_eq!(d.selected(), "👒");
        d.move_text(pos(0, 0));
        d.toggle("bold");
        assert_eq!(d.body[1]["runs"][0]["bold"], true);
        d.delete(true);
        assert_eq!(ids(&d), ["a", "b"]);
        assert_eq!(d.text(0), "текст");
        assert_eq!(d.text(1), "");
        d.remove(0);
        assert!(!d.quick_empty());
        d.select(pos(0, 0), pos(0, 0));
        d.replace("тест");
        assert_eq!(d.body[0]["id"], "b");
    }

    #[test]
    fn capture_rebases_reorder_replace_and_redo_without_joining_history() {
        let mut d = Doc::quick(vec![entry("a", "слово"), entry("b", "слово")]);
        d.move_block(1, 0);
        let matches = [0, 1].map(|row| (pos(row, 0), pos(row, "слово".len())));
        d.replace_all(&matches, "новое\nслово");
        assert_eq!(ids(&d), ["b", "a"]);
        assert_eq!(d.text(1), "новое\nслово");
        d.remove(0);
        d.undo(false);
        d.quick_prepend_external(entry("c", "слово"));
        assert_eq!(d.caret, pos(1, "новое\nслово".len()));
        d.undo(false);
        assert_eq!(d.text(0), "слово");
        assert_eq!(d.text(1), "слово");
        assert_eq!(d.text(2), "слово");
        let body = [
            vec![entry("e", "пятое"), entry("d", "четвёртое")],
            d.body.clone(),
        ]
        .concat();
        let mut d = reopen(&d, body);
        d.undo(false);
        assert_eq!(ids(&d), ["e", "d", "c", "a", "b"]);
        assert!(!d.can_undo(false));
        d.undo(true);
        d.undo(true);
        assert_eq!(d.text(2), "слово");
        assert_eq!(d.text(3), "новое\nслово");
        d.undo(true);
        assert_eq!(ids(&d), ["e", "d", "c", "a"]);
        assert!(d.body.iter().all(|b| b["created"] == 42));
        assert!(!d.can_undo(true));
    }

    #[test]
    fn empty_feed_placeholder_never_appears_next_to_a_capture() {
        let mut d = Doc::quick(vec![]);
        d.quick_insert(entry("a", "один"));
        d.remove(0);
        assert!(d.quick_empty());
        let mut d = reopen(&d, vec![entry("b", "два")]);
        d.undo(false);
        assert_eq!(ids(&d), ["b", "a"]);
        d.undo(false);
        assert_eq!(ids(&d), ["b"]);
        assert_eq!(d.caret, pos(0, 0));
        d.quick_prepend_external(entry("c", "три"));
        d.undo(true);
        assert_eq!(ids(&d), ["c", "b", "a"]);
        d.undo(true);
        assert_eq!(ids(&d), ["c", "b"]);
        let mut d = Doc::quick(vec![]);
        d.quick_insert(entry("x", "черновик"));
        d.undo(false);
        d.quick_prepend_external(entry("y", "карта"));
        d.undo(true);
        assert_eq!(ids(&d), ["y", "x"]);
    }

    #[test]
    fn concurrent_edits_beside_a_restored_record_never_duplicate_it() {
        let mut d = Doc::quick(vec![entry("a", "1"), entry("b", "2"), entry("c", "3")]);
        d.remove(1);
        let mut live = Doc::quick(vec![entry("a", "1+"), entry("b", "2+"), entry("c", "3")]);
        assert!(!live.resume_history(d, |_| None));
        live.undo(false);
        assert_eq!(ids(&live), ["a", "b", "c"]);
        assert_eq!(live.text(1), "2+");
    }

    #[test]
    fn a_peer_restoration_never_resurrects_duplicate_ids() {
        let mut d = Doc::quick(vec![entry("x", "устарело")]);
        d.remove(0);
        let mut live = Doc::quick(vec![entry("x", "восстановлено")]);
        assert!(!live.resume_history(d, |_| None));
        assert!(!live.can_undo(false));
        assert_eq!(ids(&live), ["x"]);
        assert_eq!(live.text(0), "восстановлено");
    }
}
