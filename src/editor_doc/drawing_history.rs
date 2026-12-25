//! A drawing is one block but may contain many megabytes of images. Keep
//! changed object fields and ordering, not the whole block, in each undo step.
//! IDs are only used to find a correspondence. Undo and redo operate on slots
//! in this Doc's own ordered timeline, including for legacy objects without IDs.
use super::{Change, Step, Value};
use std::collections::HashMap;
use std::mem;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Edit {
    len: usize,
    ops: Vec<Op>,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Op {
    Retain {
        from: usize,
        to: usize,
        fields: Vec<(String, Option<Value>)>,
    },
    Restore(usize, Value),
    Remove(usize),
}

fn same_except(a: &Value, b: &Value, except: &str) -> bool {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return false;
    };
    a.len() == b.len() && a.iter().all(|(k, v)| k == except || b.get(k) == Some(v))
}

// Match stable IDs across reordering. For an id-less block with a new object
// inserted near the start, preserve the common suffix too.
fn changes(before: &mut [Value], after: &[Value]) -> Vec<Op> {
    let mut ops = vec![];
    let suffix = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let prefix = before
        .iter()
        .zip(after)
        .take(before.len().min(after.len()) - suffix)
        .take_while(|(a, b)| a == b)
        .count();
    if before.len() != after.len() {
        for n in 1..=suffix {
            ops.push(Op::Retain {
                from: after.len() - n,
                to: before.len() - n,
                fields: vec![],
            });
        }
    }
    let old_end = before.len() - suffix;
    let new_end = after.len() - suffix;
    let mut claimed = vec![false; new_end - prefix];
    let by_id: HashMap<_, _> = (prefix..new_end)
        .filter_map(|i| Some((after[i]["id"].as_str()?, i)))
        .collect();
    for to in prefix..old_end {
        let old = &mut before[to];
        // Fall back to the same slot for equal-length replacements (e.g.
        // anonymous tables), and never match an object twice for duplicate IDs.
        let from = old["id"]
            .as_str()
            .and_then(|id| by_id.get(id).copied())
            .or_else(|| (old_end == new_end).then_some(to));
        let Some(from) =
            from.filter(|&i| !claimed[i - prefix] && old.is_object() && after[i].is_object())
        else {
            ops.push(Op::Restore(to, old.take()));
            continue;
        };
        claimed[from - prefix] = true;
        let new = &after[from];
        if from == to && new == old {
            continue;
        }
        let mut fields = Vec::new();
        let old = old.as_object_mut().unwrap();
        let new = new.as_object().unwrap();
        for (k, v) in old.iter_mut() {
            if new.get(k) != Some(v) {
                fields.push((k.clone(), Some(v.take())));
            }
        }
        for k in new.keys() {
            if !old.contains_key(k) {
                fields.push((k.clone(), None));
            }
        }
        ops.push(Op::Retain { from, to, fields });
    }
    for (i, taken) in claimed.into_iter().enumerate() {
        if !taken {
            ops.push(Op::Remove(prefix + i))
        }
    }
    ops
}

impl Edit {
    pub(super) fn invert(&mut self, block: &mut Value) {
        let items = block["board"]["elements"]
            .as_array_mut()
            .expect("drawing undo in its original block");
        // Take all affected slots before writing any destination, so cycles,
        // group reorders and nonadjacent eraser deletions need no cloning.
        let mut writes = Vec::with_capacity(self.ops.len());
        for op in &mut self.ops {
            match op {
                Op::Retain { from, to, fields } => {
                    let mut item = items[*from].take();
                    if !fields.is_empty() {
                        let map = item.as_object_mut().unwrap();
                        for (key, value) in fields {
                            *value = match value.take() {
                                Some(old) => map.insert(key.clone(), old),
                                None => map.remove(key),
                            };
                        }
                    }
                    writes.push((*to, item));
                    mem::swap(from, to);
                }
                Op::Restore(i, value) => {
                    writes.push((*i, value.take()));
                    *op = Op::Remove(*i);
                }
                Op::Remove(i) => *op = Op::Restore(*i, items[*i].take()),
            }
        }
        let len = mem::replace(&mut self.len, items.len());
        items.resize(len, Value::Null);
        for (i, item) in writes {
            items[i] = item
        }
    }
}

/// Called after applying an ordinary one-block replacement. The displaced
/// block is available here by ownership; no need to clone the new document.
pub(super) fn compact(step: &mut [Change], body: &[Value]) {
    let [Change::Replace { at, len: 1, blocks }] = step else {
        return;
    };
    let [before] = blocks.as_mut_slice() else {
        return;
    };
    let after = &body[*at];
    if before["type"] != "drawing"
        || !same_except(before, after, "board")
        || !same_except(&before["board"], &after["board"], "elements")
    {
        return;
    }
    let Some(new) = after["board"]["elements"].as_array() else {
        return;
    };
    let Some(old) = before["board"]
        .get_mut("elements")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    step[0] = Change::Drawing {
        at: *at,
        edit: Edit {
            len: old.len(),
            ops: changes(old, new),
        },
    };
}

/// A later keystroke can touch an extra field (e.g. auto-growing a text
/// frame). Recover the original in the *displaced* block and recompute the
/// sparse inverse, retaining the selection at the start of this typing burst.
pub(super) fn coalesce(step: &mut Step, mut next: Vec<Change>, body: &[Value]) {
    let [Change::Drawing { at, edit }] = step.changes.as_mut_slice() else {
        return;
    };
    let [
        Change::Replace {
            at: row,
            blocks,
            len: 1,
        },
    ] = next.as_mut_slice()
    else {
        return;
    };
    if at != row || blocks.len() != 1 {
        return;
    }
    edit.invert(&mut blocks[0]);
    compact(&mut next, body);
    step.changes = next;
}

#[cfg(test)]
mod tests {
    use super::super::Doc;
    use super::*;
    use serde_json::json;

    fn drawing(items: Value) -> Value {
        json!({"type":"drawing","presentation":"drawing","board":{"version":1,"elements":items}})
    }

    fn assert_sparse(stack: &[Step]) {
        for step in stack {
            let [Change::Drawing { edit, .. }] = &step.changes[..] else {
                panic!("whole-drawing history")
            };
            for op in &edit.ops {
                match op {
                    Op::Retain { fields, .. } => {
                        for (k, v) in fields {
                            assert_ne!(k, "src", "image bytes in geometry history");
                            assert!(v.as_ref().is_none_or(|v| v.to_string().len() < 128));
                        }
                    }
                    Op::Restore(_, v) => assert!(v.to_string().len() < 128),
                    Op::Remove(_) => {}
                }
            }
        }
    }

    #[test]
    fn eighty_geometry_changes_keep_no_image_bytes_in_either_stack() {
        let src = "a".repeat(128 * 1024);
        let mut block = drawing(json!([
            {"id":"photo","type":"image","x":0,"src":src},
            {"id":"label","type":"text","text":"old"},
            {"id":"photo2","type":"image","src":src},
        ]));
        let mut doc = Doc::new(vec![block.clone()]);
        for i in 1..=83 {
            let items = &mut block["board"]["elements"];
            items[0]["x"] = i.into();
            items[1]["text"] = format!("caption {i}").into();
            doc.update(0, block.clone());
        }
        assert_eq!(doc.past.len(), 80);
        assert_sparse(&doc.past);
        for _ in 0..80 {
            doc.undo(false)
        }
        assert_eq!(doc.body[0]["board"]["elements"][0]["x"], 3);
        assert_sparse(&doc.future);
        for _ in 0..80 {
            doc.undo(true)
        }
        assert_eq!(doc.body, [block]);
    }

    #[test]
    fn undo_sparse_reorder_addition_and_noncontiguous_erase() {
        let image = json!({"id":"img","src":"b".repeat(4096),"type":"image"});
        let line = json!({"id":"line","type":"line","stroke":"#abc"});
        let label = json!({"id":"label","type":"text","text":"caption","custom":null});
        let stages = [
            drawing(json!([line,label,image,{"id":"box"}])),
            drawing(json!([image,line,label,{"id":"circle"},{"id":"box"}])),
            drawing(json!([{"id":"circle"},image,{"id":"line","type":"line","angle":2}])),
            drawing(json!([image,{"id":"line","type":"line","angle":5}])),
            drawing(json!([{"id":"x"},image,{"id":"line","type":"line","angle":5}])),
        ];
        let mut doc = Doc::new(vec![stages[0].clone()]);
        for block in &stages[1..] {
            doc.update(0, block.clone())
        }
        assert_sparse(&doc.past);
        for expected in stages[..stages.len() - 1].iter().rev() {
            doc.undo(false);
            assert_eq!(&doc.body[0], expected);
        }
        assert_sparse(&doc.future);
        for expected in &stages[1..] {
            doc.undo(true);
            assert_eq!(&doc.body[0], expected);
        }
    }

    #[test]
    fn coalescing_restores_late_auto_resize_and_selection_of_a_different_row() {
        let before = drawing(json!([{"type":"text","text":""}]));
        let first = drawing(json!([{"type":"text","text":"x"}]));
        let typed = drawing(json!([{"type":"text","text":"xy","h":220}]));
        let mut doc = Doc::new(vec![before.clone(), before.clone()]);
        doc.update_field(0, first.clone(), 1);
        doc.update_field(0, typed.clone(), 1);
        doc.update_field(1, first, 1);
        assert_eq!(doc.past.len(), 2);
        doc.undo(false);
        assert_eq!(doc.body, [typed.clone(), before.clone()]);
        doc.undo(false);
        assert_eq!(doc.body, [before.clone(), before.clone()]);
        doc.undo(true);
        assert_eq!(doc.body, [typed, before]);
        doc.note_link("related".into(), true);
        assert_eq!(doc.take_link(), Some(("related".into(), true)));
        assert!(!doc.can_undo(true));
    }

    #[test]
    fn expanded_session_keeps_selection_and_only_one_sparse_edit() {
        let photo = json!({"id":"p","type":"image","src":"a".repeat(128 * 1024)});
        let initial = drawing(json!([photo]));
        let intro = json!({"type":"paragraph","runs":[{"text":"Before"}]});
        let mut doc = Doc::new(vec![intro.clone(), initial.clone(), intro]);
        let cursor = super::super::Pos { row: 2, byte: 4 };
        doc.select(cursor, cursor);
        let mut current = initial.clone();
        let mut original = None;
        for i in 1..=90 {
            current["board"]["elements"][0]["x"] = i.into();
            original.get_or_insert(doc.preview_drawing(1, current.clone()));
        }
        doc.finish_drawings([(1, original.unwrap())]);
        assert_eq!(doc.past.len(), 1);
        assert_sparse(&doc.past);
        doc.undo(false);
        assert_eq!(doc.body[1], initial);
        assert_eq!((doc.anchor, doc.caret), (cursor, cursor));
        assert!(doc.at_initial_state());
        doc.undo(true);
        assert_eq!(doc.body[1], current);
    }

    #[test]
    fn exhausted_history_does_not_restore_the_unedited_drawing() {
        let mut doc = Doc::new(vec![drawing(json!([]))]);
        for i in 1..=81 {
            doc.update(0, drawing(json!([{"id":"p","type":"rect","x":i}])));
        }
        for _ in 0..80 {
            doc.undo(false);
        }
        assert!(!doc.can_undo(false));
        assert!(!doc.at_initial_state());
        assert_eq!(doc.body[0]["board"]["elements"][0]["x"], 1);
    }

    #[test]
    fn changing_metadata_in_a_typing_burst_falls_back_to_original_block() {
        let initial = drawing(json!([{"type":"table","cells":{}}]));
        let mut doc = Doc::new(vec![initial.clone()]);
        let mut block = initial.clone();
        block["board"]["elements"][0]["cells"]["A1"] = "5".into();
        doc.update_field(0, block.clone(), 23);
        block["board"]["version"] = 2.into();
        block["board"]["background"] = "#eeeeee".into();
        doc.update_field(0, block.clone(), 23);
        doc.undo(false);
        assert_eq!(doc.body[0], initial);
        doc.undo(true);
        assert_eq!(doc.body[0], block);
    }

    #[test]
    fn repeated_and_missing_ids_never_alias_one_another() {
        let variants = [
            json!(null),
            json!({"id":"same","n":1}),
            json!({"id":"same","n":2}),
            json!({}),
            json!({"x":2}),
        ];
        let mut doc = Doc::new(vec![drawing(json!([]))]);
        for i in 0..32usize {
            for j in 0..32usize {
                let subset = |bits: usize| {
                    drawing(Value::Array(
                        variants
                            .iter()
                            .enumerate()
                            .filter(|(k, _)| bits & (1 << k) != 0)
                            .map(|(_, v)| v.clone())
                            .collect(),
                    ))
                };
                let a = subset(i);
                let b = subset(j);
                if a == b {
                    continue;
                }
                doc.update(0, a.clone());
                doc.update(0, b.clone());
                doc.undo(false);
                assert_eq!(doc.body[0], a);
                doc.undo(true);
                assert_eq!(doc.body[0], b);
            }
        }
    }
}
