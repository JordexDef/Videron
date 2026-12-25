//! Replay a single local history step over a newer document. A failure means
//! the caller must stop traversing that stack. Never partially apply a step.
use super::{block_text, kind, prose};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

struct Span {
    // Deleting one A in AAA has three valid positions. Use the rightmost
    // alignment to replay it, but check for overlap across *all* alignments.
    earliest: usize,
    remove: Range<usize>,
    insert: Range<usize>,
}

impl Span {
    fn between<T: PartialEq, I: DoubleEndedIterator<Item = T> + Clone>(
        (old_len, old): (usize, I),
        (new_len, new): (usize, I),
        width: fn(T) -> usize,
    ) -> Self {
        let start = old
            .clone()
            .zip(new.clone())
            .take_while(|(a, b)| a == b)
            .map(|(item, _)| width(item))
            .sum::<usize>();
        let suffix = old
            .rev()
            .zip(new.rev())
            .take_while(|(a, b)| a == b)
            .map(|(item, _)| width(item))
            .sum::<usize>();
        let limit = old_len.min(new_len);
        let earliest = start.min(limit - suffix);
        let suffix = suffix.min(limit - start);
        Self {
            earliest,
            remove: start..old_len - suffix,
            insert: start..new_len - suffix,
        }
    }

    fn rows(a: &[Value], b: &[Value]) -> Self {
        Self::between((a.len(), a.iter()), (b.len(), b.iter()), |_| 1)
    }

    fn text(a: &str, b: &str) -> Self {
        // Compute UTF-8 byte ranges without splitting grapheme clusters or
        // allocating an array of every character in a long code block.
        Self::between(
            (a.len(), a.graphemes(true)),
            (b.len(), b.graphemes(true)),
            str::len,
        )
    }

    fn in_live(&self, peer: &Self, saved_len: usize) -> Option<Range<usize>> {
        if peer.remove == (0..saved_len)
            || (self.remove.is_empty()
                && peer.remove.is_empty()
                && self.earliest <= peer.remove.start
                && peer.earliest <= self.remove.start)
        {
            return None;
        }
        if peer.remove.end <= self.earliest {
            let at = self.remove.start - peer.remove.len() + peer.insert.len();
            Some(at..at + self.remove.len())
        } else if self.remove.end <= peer.earliest {
            Some(self.remove.clone())
        } else {
            None
        }
    }
}

fn same_except(a: &Value, b: &Value, field: &str) -> bool {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return false;
    };
    a.len() == b.len() && a.iter().all(|(k, v)| k == field || b.get(k) == Some(v))
}

fn text_change(saved: &Value, target: &Value, live: &Value) -> Option<Value> {
    let code = kind(saved) == "code";
    let compatible = |other: &Value| {
        if code {
            same_except(saved, other, "text")
        } else {
            prose(saved)
                && same_except(saved, other, "runs")
                && [saved, other]
                    .iter()
                    .all(|b| b["runs"].as_array().is_some_and(|r| r.len() == 1))
                && same_except(&saved["runs"][0], &other["runs"][0], "text")
        }
    };
    if !compatible(target) || !compatible(live) {
        return None;
    }
    fn text(block: &Value, code: bool) -> Option<&str> {
        (if code {
            &block["text"]
        } else {
            &block["runs"][0]["text"]
        })
        .as_str()
    }
    let before = text(saved, code)?;
    let after = text(target, code)?;
    let current = text(live, code)?;
    let change = Span::text(before, after);
    let at = change.in_live(&Span::text(before, current), before.len())?;
    let merged = [
        current.get(..at.start)?,
        after.get(change.insert)?,
        current.get(at.end..)?,
    ]
    .concat();
    let mut result = live.clone();
    if code {
        result["text"] = merged.into();
    } else {
        result["runs"][0]["text"] = merged.into();
    }
    Some(result)
}

// Object IDs are stable across peer z-order changes. Restore edits to existing
// objects only when each touched object is still present exactly once and intact.
fn drawing_change(saved: &Value, target: &Value, live: &Value) -> Option<Value> {
    if !same_except(saved, target, "board")
        || !same_except(saved, live, "board")
        || !same_except(&saved["board"], &target["board"], "elements")
        || saved["board"]["version"] != live["board"]["version"]
    {
        return None;
    }
    let a = saved["board"]["elements"].as_array()?;
    let b = target["board"]["elements"].as_array()?;
    if a.len() != b.len() {
        return None;
    }
    fn id(v: &Value) -> Option<&str> {
        v["id"].as_str().filter(|s| !s.is_empty())
    }
    let mut ids = HashSet::new();
    let mut edits = HashMap::new();
    for (before, after) in a.iter().zip(b) {
        let key = id(before)?;
        if id(after)? != key || !ids.insert(key) {
            return None;
        }
        if before != after {
            edits.insert(key, (before, after));
        }
    }
    ids.clear();
    let mut result = live.clone();
    for (index, item) in live["board"]["elements"].as_array()?.iter().enumerate() {
        let key = id(item)?;
        if !ids.insert(key) {
            return None;
        }
        if let Some((before, after)) = edits.remove(key) {
            if item != before {
                return None;
            }
            result["board"]["elements"][index] = after.clone();
        }
    }
    edits.is_empty().then_some(result)
}

// A paragraph has no stable ID. A matching position alone is insufficient if
// the same text also occurs at another position, even with different marks.
fn key(block: &Value) -> (&str, Cow<'_, str>) {
    let text = if prose(block) {
        if let Some([run]) = block["runs"].as_array().map(Vec::as_slice) {
            Cow::Borrowed(run["text"].as_str().unwrap_or_default())
        } else {
            Cow::Owned(block_text(block))
        }
    } else {
        Cow::Borrowed(
            block["text"]
                .as_str()
                .or_else(|| block["alt"].as_str())
                .unwrap_or_default(),
        )
    };
    (kind(block), text)
}

fn merged_row(before: &Value, after: &Value, current: &Value) -> Option<Value> {
    if before == after {
        Some(current.clone())
    } else if before == current {
        Some(after.clone())
    } else if kind(before) == "drawing" {
        drawing_change(before, after, current)
    } else {
        text_change(before, after, current)
    }
}

// Most typing steps touch one paragraph. Check just its two anchors, then
// return that paragraph alone. Large unrelated attachments stay in place.
pub(super) fn rebase_row(
    saved: &[Value],
    at: usize,
    target: &Value,
    live: &[Value],
) -> Option<Value> {
    let before = saved.get(at)?;
    let current = live.get(at)?;
    let original = key(before);
    let latest = key(current);
    for (i, row) in saved.iter().enumerate().chain(live.iter().enumerate()) {
        if i != at {
            let other = key(row);
            if other == original || other == latest {
                return None;
            }
        }
    }
    merged_row(before, target, current).filter(|next| next != current)
}

pub(super) fn rebase(saved: &[Value], target: &[Value], live: &[Value]) -> Option<Vec<Value>> {
    if saved == target {
        return Some(live.to_vec());
    }
    if saved == live {
        return Some(target.to_vec());
    }
    if target == live {
        return None;
    }
    if saved.len() != target.len() || saved.len() != live.len() {
        let local = Span::rows(saved, target);
        let at = local.in_live(&Span::rows(saved, live), saved.len())?;
        let mut result = Vec::with_capacity(live.len() - at.len() + local.insert.len());
        result.extend_from_slice(&live[..at.start]);
        result.extend_from_slice(&target[local.insert]);
        result.extend_from_slice(&live[at.end..]);
        return (!result.is_empty()).then_some(result);
    }
    // Index only the anchors of changed rows. A move, a duplicate or a
    // deletion plus insertion elsewhere must not redirect an inverse edit.
    let mut anchors = HashMap::new();
    for (i, (a, b)) in saved.iter().zip(target).enumerate() {
        if a != b {
            anchors.insert(key(a), i);
            anchors.insert(key(&live[i]), i);
        }
    }
    for (i, row) in saved.iter().enumerate().chain(live.iter().enumerate()) {
        if anchors.get(&key(row)).is_some_and(|&index| index != i) {
            return None;
        }
    }
    saved
        .iter()
        .zip(target)
        .zip(live)
        .map(|((before, after), current)| merged_row(before, after, current))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines(text: &[&str]) -> Vec<Value> {
        text.iter()
            .map(|s| json!({"type":"paragraph","runs":[{"text": s}]}))
            .collect()
    }

    #[test]
    fn unrelated_rows_keep_peer_formatting_in_both_directions() {
        let saved = lines(&["Договор", "Автор"]);
        let mut live = lines(&["Договор", "Кто написал"]);
        live[1]["runs"][0]["color"] = "#00ffaa".into();
        for local in ["Черновик", "Договор 2"] {
            let target = lines(&[local, "Автор"]);
            let restored = rebase(&saved, &target, &live).unwrap();
            assert_eq!(restored, [target[0].clone(), live[1].clone()]);
            assert_eq!(rebase(&target, &saved, &restored), Some(live.clone()));
        }
        live[0]["runs"][0]["bold"] = true.into();
        assert!(rebase(&saved, &lines(&["Черновик", "Автор"]), &live).is_none());
    }

    #[test]
    fn same_run_keeps_external_unicode_edits_on_either_side() {
        let saved = lines(&["раз ещё два"]);
        let before = lines(&["раз два"]);
        for (now, expected) in [
            ("Начало 🧩 раз ещё два", "Начало 🧩 раз два"),
            ("раз ещё два!", "раз два!"),
        ] {
            let restored = rebase(&saved, &before, &lines(&[now])).unwrap();
            assert_eq!(restored, lines(&[expected]));
            assert_eq!(rebase(&before, &saved, &restored), Some(lines(&[now])));
        }
        // Both changes are inside the same user-perceived character.
        assert!(rebase(&lines(&["👍🏻!"]), &lines(&["✋🏻!"]), &lines(&["👍🏽!"])).is_none());
    }

    #[test]
    fn disjoint_code_lines_require_the_same_language() {
        let code = |s: &str| [json!({"type":"code","language":"python","text":s})];
        let saved = code("x = 2\ny = 1");
        let target = code("x = 1\ny = 1");
        let mut live = code("x = 2\ny = 3");
        assert_eq!(
            rebase(&saved, &target, &live).unwrap(),
            code("x = 1\ny = 3")
        );
        live[0]["language"] = "text".into();
        assert!(rebase(&saved, &target, &live).is_none());
    }

    #[test]
    fn peer_insertions_and_deletions_shift_the_local_change() {
        let saved = lines(&["локально", "низ"]);
        let target = lines(&["было", "низ"]);
        let live = lines(&["новый", "локально", "низ"]);
        let restored = lines(&["новый", "было", "низ"]);
        assert_eq!(rebase(&saved, &target, &live), Some(restored.clone()));
        assert_eq!(rebase(&live, &restored, &saved), Some(target));
        assert_eq!(
            rebase(&live, &saved, &restored),
            Some(lines(&["было", "низ"]))
        );
    }

    #[test]
    fn conflicting_or_ambiguous_edits_cannot_be_replayed() {
        for (old, next, peer) in [
            ("A", "B", "B"),
            ("A", "AB", "C"),
            ("ab", "aXb", "aYb"),
            ("aaa", "aa", "aba"),
            ("золото", "золота", "золоту"),
        ] {
            assert!(rebase(&lines(&[old]), &lines(&[next]), &lines(&[peer])).is_none());
        }
        let saved = lines(&["A", "B"]);
        for live in [lines(&["A", "A", "B"]), lines(&["B", "A"])] {
            assert!(rebase(&saved, &lines(&["Моё", "B"]), &live).is_none());
        }
        assert!(
            rebase(
                &lines(&["X", "A", "A"]),
                &lines(&["X", "Моё", "A"]),
                &lines(&["A", "A", "B"])
            )
            .is_none()
        );
    }

    #[test]
    fn canvas_preserves_peer_order_and_objects_but_refuses_a_moved_or_missing_target() {
        let board =
            |elements: Value| [json!({"type":"drawing","board":{"version":2,"elements":elements}})];
        let saved = board(json!([{"id":"a","x":10},{"id":"b"}]));
        let target = board(json!([{"id":"a","x":0},{"id":"b"}]));
        let live = board(json!([{"id":"b","text":"peer"},{"id":"c"},{"id":"a","x":10}]));
        assert_eq!(
            rebase(&saved, &target, &live).unwrap(),
            board(json!([{"id":"b","text":"peer"},{"id":"c"},{"id":"a","x":0}]))
        );
        for conflict in [
            json!([{"id":"b"}]),
            json!([{"id":"a","x":11}]),
            json!([{"id":"a","x":10},{"id":"a","x":10}]),
        ] {
            assert!(rebase(&saved, &target, &board(conflict)).is_none());
        }
    }
}
