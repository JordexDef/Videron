//! Two ordinary notes share a history boundary, but keep independent edits.
//! The token is only used within this process (session histories are volatile).
use super::{Change, Doc, Pos, Value, kind, paragraph};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use videron_map::canvas_model::{formula_tokens, table_name};

static SERIAL: AtomicU64 = AtomicU64::new(1);
const STALE: &str = "Сначала отмените более поздние правки в другой заметке";
type Result<T = ()> = std::result::Result<T, &'static str>;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Pair {
    peer: String,
    serial: u64,
    received: bool,
}

fn tables(block: &Value) -> impl Iterator<Item = &Value> {
    block["board"]["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["type"] == "table")
}

fn name(t: &Value) -> String {
    table_name(t)
        .chars()
        .take(80)
        .collect::<String>()
        .to_lowercase()
}

fn refers_to(t: &Value, mut matches: impl FnMut(&str) -> bool) -> bool {
    t["cells"]
        .as_object()
        .into_iter()
        .flat_map(|cells| cells.values().filter_map(Value::as_str))
        .flat_map(formula_tokens)
        .filter_map(|r| r.sheet)
        .any(|s| matches(&s.to_lowercase()))
}

// A table name is scoped to the note. Don't silently change what a formula
// resolves to, including a reference from a table left in the original note.
fn check_sheets(body: &[Value], row: usize, dest: &[Value]) -> Result {
    let moved = &body[row];
    let names: HashSet<_> = tables(moved).map(name).collect();
    if names.is_empty() {
        return Ok(());
    }
    let remaining = body[..row].iter().chain(&body[row + 1..]);
    for table in dest.iter().chain(remaining).flat_map(tables) {
        if names.contains(&name(table)) {
            return Err("Названия таблиц совпадают. Переименуйте таблицу перед переносом");
        }
    }
    if tables(moved).any(|t| refers_to(t, |s| !names.contains(s)))
        || body
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != row)
            .map(|(_, v)| v)
            .chain(dest)
            .flat_map(tables)
            .any(|t| refers_to(t, |s| names.contains(s)))
    {
        return Err("Таблица связана формулами с другими блоками. Перенос отменён");
    }
    Ok(())
}

impl Doc {
    fn pair(&self, redo: bool) -> Option<&Pair> {
        (if redo { &self.future } else { &self.past })
            .last()?
            .pair
            .as_ref()
    }
    pub fn paired_peer(&self, redo: bool) -> Option<&str> {
        Some(self.pair(redo)?.peer.as_str())
    }

    fn finish_move(&mut self, change: Change, at: usize, peer: &str, serial: u64, received: bool) {
        self.record_step(vec![change]);
        self.past.last_mut().unwrap().pair = Some(Pair {
            peer: peer.to_owned(),
            serial,
            received,
        });
        self.future.clear();
        self.revision += 1;
        self.typing = None;
        self.marks = None;
        self.anchor = Pos {
            row: at.min(self.body.len() - 1),
            byte: 0,
        };
        self.caret = self.anchor;
    }

    pub fn send_block(
        &mut self,
        id: &str,
        row: usize,
        target: &mut Doc,
        to: &str,
        at: usize,
        publish: impl FnOnce(&[Value], &[Value]) -> Result,
    ) -> Result {
        if self.quick || target.quick {
            return Err("Записи быстрых заметок можно перемещать только внутри заметки");
        }
        if id == to || row >= self.body.len() || at > target.body.len() {
            return Err("Место переноса изменилось");
        }
        let block = &self.body[row];
        if !matches!(
            kind(block),
            "paragraph"
                | "heading"
                | "subheading"
                | "quote"
                | "code"
                | "divider"
                | "image"
                | "attachment"
                | "drawing"
        ) {
            return Err("Этот блок нельзя переносить между заметками");
        }
        let placeholder = paragraph();
        if self.body.len() == 1 && *block == placeholder {
            return Err("В заметке пустой абзац");
        }
        check_sheets(&self.body, row, &target.body)?;
        let empty =
            target.body.len() == 1 && target.body[0] == placeholder && *block != placeholder;
        let at = if empty { 0 } else { at };
        // Apply just two splices. The displaced values double as rollback
        // buffers, so large notes and both undo stacks never need cloning.
        let mut incoming = Change::Replace {
            at,
            len: usize::from(empty),
            blocks: vec![block.clone()],
        };
        let mut outgoing = Change::Replace {
            at: row,
            len: 1,
            blocks: if self.body.len() == 1 {
                vec![placeholder]
            } else {
                vec![]
            },
        };
        outgoing.invert(&mut self.body, &mut None);
        incoming.invert(&mut target.body, &mut None);
        if let Err(reason) = publish(&self.body, &target.body) {
            incoming.invert(&mut target.body, &mut None);
            outgoing.invert(&mut self.body, &mut None);
            return Err(reason);
        }
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        self.finish_move(outgoing, row, to, serial, false);
        target.finish_move(incoming, at, id, serial, true);
        Ok(())
    }

    fn paired_splice(&self, redo: bool) -> Result<(usize, &[Value])> {
        let stack = if redo { &self.future } else { &self.past };
        match &stack.last().ok_or(STALE)?.changes[..] {
            [Change::Replace { at, blocks, .. }] => Ok((*at, blocks)),
            _ => Err(STALE),
        }
    }

    pub fn undo_pair(
        &mut self,
        id: &str,
        other: &mut Doc,
        peer: &str,
        redo: bool,
        publish: impl FnOnce(&[Value], &[Value]) -> Result,
    ) -> Result {
        let a = self.pair(redo).ok_or(STALE)?;
        let b = other.pair(redo).ok_or(STALE)?;
        if id == peer || a.peer != peer || b.peer != id || a.serial != b.serial {
            return Err(STALE);
        }
        // A session restored after external changes may have new references
        // or tables with the same name. Check the live pair in either direction.
        let (from, to) = if a.received != redo {
            (&*self, &*other)
        } else {
            (&*other, &*self)
        };
        let row = from.paired_splice(redo)?.0;
        let (_, incoming) = to.paired_splice(redo)?;
        if incoming.len() != 1 || from.body.get(row) != incoming.first() {
            return Err(STALE);
        }
        check_sheets(&from.body, row, &to.body)?;
        let revisions = (self.revision, other.revision);
        self.apply_history(redo);
        other.apply_history(redo);
        if let Err(reason) = publish(&self.body, &other.body) {
            self.apply_history(!redo);
            other.apply_history(!redo);
            (self.revision, other.revision) = revisions;
            return Err(reason);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn line(s: &str) -> Value {
        json!({"type":"paragraph","runs":[{"text":s,"bold":true}]})
    }
    fn table(title: &str, formula: &str) -> Value {
        json!({"type":"drawing","presentation":"table","board":{"elements":[
            {"type":"table","name":title,"cells":{"A1":formula}}
        ]}})
    }
    fn accept(_: &[Value], _: &[Value]) -> Result {
        Ok(())
    }
    fn reject(_: &[Value], _: &[Value]) -> Result {
        Err("rejected")
    }

    #[test]
    fn move_placeholders_and_preserve_verbatim_blocks_on_undo_from_either_tab() {
        for block in [
            line("Привет"),
            table("T", "=1+2"),
            json!({"type":"image","src":"data:image/png;base64,ABCD","opaque":{"n":1}}),
            json!({"type":"drawing","board":{"version":2,"elements":[{"type":"rect"}]}}),
            json!({"type":"attachment","data":"base64","id":"a"}),
        ] {
            let mut left = Doc::new(vec![block.clone()]);
            let mut right = Doc::new(vec![]);
            left.send_block("L", 0, &mut right, "R", 1, accept).unwrap();
            assert_eq!(right.body, [block.clone()]);
            assert_eq!(left.body, [paragraph()]);
            left.undo(false);
            assert_eq!(left.body, [paragraph()]);
            right.undo_pair("R", &mut left, "L", false, accept).unwrap();
            assert_eq!(right.body, [paragraph()]);
            assert_eq!(left.body, [block.clone()]);
            left.undo_pair("L", &mut right, "R", true, accept).unwrap();
            assert_eq!(right.body, [block]);
        }
    }

    #[test]
    fn no_partial_transfer_on_rejection_or_newer_peer_edit() {
        let mut a = Doc::new(vec![line("a"), line("b")]);
        let mut b = Doc::new(vec![line("x")]);
        assert!(a.send_block("L", 1, &mut b, "R", 0, reject).is_err());
        assert_eq!(a.body, [line("a"), line("b")]);
        assert_eq!(b.body, [line("x")]);
        assert!(!a.can_undo(false) && !b.can_undo(false));
        a.send_block("L", 1, &mut b, "R", 0, accept).unwrap();
        assert!(a.undo_pair("L", &mut b, "R", false, reject).is_err());
        assert_eq!(a.body, [line("a")]);
        assert_eq!(b.body, [line("b"), line("x")]);
        b.insert_paragraph(0);
        assert!(a.undo_pair("L", &mut b, "R", false, accept).is_err());
        assert_eq!(b.body.len(), 3);
        b.undo(false);
        a.undo_pair("L", &mut b, "R", false, accept).unwrap();
        assert_eq!(a.body, [line("a"), line("b")]);
        assert_eq!(b.body, [line("x")]);
        b.insert_paragraph(0);
        assert!(a.undo_pair("L", &mut b, "R", true, accept).is_err());
        assert_eq!(a.body, [line("a"), line("b")]);
    }

    #[test]
    fn stop_credentials_missing_rows_and_table_reference_collisions() {
        let mut other = Doc::new(vec![table("first", "=1")]);
        for block in [
            json!({"type":"credentials","entries":[]}),
            table("First", "=2"),
            table("Other", "=First::A1"),
            paragraph(),
        ] {
            let mut a = Doc::new(vec![block.clone()]);
            assert!(a.send_block("L", 0, &mut other, "R", 0, accept).is_err());
            assert!(a.send_block("L", 1, &mut other, "R", 0, accept).is_err());
            assert_eq!(a.body, [block]);
            assert!(!other.can_undo(false));
        }
    }

    #[test]
    fn restored_undo_respects_new_formulas_and_table_names() {
        for extra in [table("T", "=42"), table("Another", "=T::A1")] {
            let mut a = Doc::new(vec![line("a"), table("T", "=1"), line("b")]);
            let mut b = Doc::new(vec![line("x")]);
            a.send_block("A", 1, &mut b, "B", 1, accept).unwrap();
            let data = serde_json::to_vec(&a).unwrap();
            let mut reopened = Doc::new(vec![line("a"), line("b"), extra]);
            assert!(reopened.resume_history(serde_json::from_slice(&data).unwrap(), |_| None));
            let original = reopened.body.clone();
            assert!(b.undo_pair("B", &mut reopened, "A", false, accept).is_err());
            assert_eq!(reopened.body, original);
            assert_eq!(b.body, [line("x"), table("T", "=1")]);
        }
    }

    #[test]
    fn session_replay_keeps_pair_and_independent_external_edits() {
        let mut a = Doc::new(vec![line("one"), line("two"), line("three")]);
        let mut b = Doc::new(vec![line("x")]);
        a.send_block("A", 1, &mut b, "B", 1, accept).unwrap();
        let data = serde_json::to_vec(&a).unwrap();
        let mut opened = Doc::new(vec![line("peer"), line("three")]);
        assert!(opened.resume_history(serde_json::from_slice(&data).unwrap(), |_| None));
        b.undo_pair("B", &mut opened, "A", false, accept).unwrap();
        assert_eq!(opened.body, [line("peer"), line("two"), line("three")]);
        assert_eq!(b.body, [line("x")]);
    }
}
