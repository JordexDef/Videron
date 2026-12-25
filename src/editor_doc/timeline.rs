//! Attach the history of the previous visit to a freshly read document.
//! Old offsets are only valid in the old document. Walk each branch there,
//! then build new inverse edits against the live blocks, never against disk.
use super::{Change, Doc, Pos, Step, Value, drawing_history, history_merge};
use std::collections::HashSet;

impl Doc {
    pub(crate) fn resume_history(
        &mut self,
        mut saved: Doc,
        link: impl Fn(&str) -> Option<bool>,
    ) -> bool {
        if self.quick != saved.quick {
            return false;
        }
        let mut complete = true;
        let mut prepended = false;
        if self.quick && !self.quick_empty() {
            let tail = if saved.quick_empty() {
                &[][..]
            } else {
                saved.body.as_slice()
            };
            if self.body.len() > tail.len() && self.body.ends_with(tail) {
                let added = self.body.len() - tail.len();
                complete = saved.shift_quick_history(&self.body[..added]);
                prepended = true;
            }
        }
        let Doc {
            body,
            anchor,
            caret,
            past,
            future,
            truncated,
            ..
        } = saved;
        self.truncated = truncated;
        if prepended || body == self.body {
            self.select(anchor, caret);
            self.past = past;
            self.future = future;
        } else {
            // A selection from the previous visit must never cover new peer text.
            self.truncated = true;
            if !past.is_empty() {
                self.past = replay(&body, past, &self.body, self.quick, &mut complete);
            }
            if !future.is_empty() {
                self.future = replay(&body, future, &self.body, self.quick, &mut complete);
            }
        }
        // Link steps are single-edge operations, independent of body changes.
        // The next inverse tells us which direction the live edge must have.
        for stack in [&mut self.past, &mut self.future] {
            let mut seen = HashSet::new();
            let mut stale = HashSet::new();
            for step in stack.iter().rev() {
                if let [Change::Link { target, enabled }] = &step.changes[..]
                    && seen.insert(target.as_str())
                    && link(target) != Some(!enabled)
                {
                    stale.insert(target.clone());
                }
            }
            if !stale.is_empty() {
                stack.retain(|step| !matches!(&step.changes[..], [Change::Link{target,..}] if stale.contains(target)));
                complete = false;
            }
        }
        complete
    }
}

fn replay(
    head: &[Value],
    steps: Vec<Step>,
    live: &[Value],
    quick: bool,
    complete: &mut bool,
) -> Vec<Step> {
    let mut saved = head.to_vec();
    let mut current = live.to_vec();
    let mut safe = Vec::with_capacity(steps.len());
    for mut step in steps.into_iter().rev() {
        let cursor = Pos {
            row: step.selection.1.row.min(current.len() - 1),
            byte: 0,
        };
        if matches!(&step.changes[..], [Change::Link { .. }]) {
            step.selection = (cursor, cursor);
            safe.push(step);
            continue;
        }
        // Never reinterpret a paired whole-block replacement as a text
        // edit to a collaborator's replacement of the same block.
        if step.pair.is_some()
            && let [Change::Replace { at, len: 1, blocks }] = &step.changes[..]
            && !blocks.is_empty()
            && saved.get(*at) != current.get(*at)
        {
            *complete = false;
            break;
        }
        if saved.len() == current.len()
            && let [Change::Replace { at, len: 1, blocks }] = &mut step.changes[..]
            && let [old] = blocks.as_mut_slice()
        {
            let at = *at;
            let Some(next) = history_merge::rebase_row(&saved, at, old, &current) else {
                *complete = false;
                break;
            };
            saved[at] = std::mem::replace(old, next.clone());
            drawing_history::compact(&mut step.changes, &current);
            current[at] = next;
            let caret = Pos { row: at, byte: 0 };
            step.selection = (caret, caret);
            safe.push(step);
            continue;
        }
        let mut target = saved.clone();
        for change in step.changes.iter_mut().rev() {
            change.invert(&mut target, &mut None);
        }
        let Some(next) = history_merge::rebase(&saved, &target, &current)
            .filter(|b| !b.is_empty() && *b != current && (!quick || super::quick::valid_feed(b)))
        else {
            // All older steps on this branch depend on this exact state.
            *complete = false;
            break;
        };
        let start = current
            .iter()
            .zip(&next)
            .take_while(|(a, b)| a == b)
            .count();
        let tail = current[start..]
            .iter()
            .rev()
            .zip(next[start..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let mut changes = vec![Change::Replace {
            at: start,
            len: current.len() - start - tail,
            blocks: next[start..next.len() - tail].to_vec(),
        }];
        drawing_history::compact(&mut changes, &current);
        let cursor = Pos {
            row: start.min(next.len() - 1),
            byte: 0,
        };
        safe.push(Step {
            pair: step.pair,
            changes,
            selection: (cursor, cursor),
        });
        current = next;
        saved = target;
    }
    safe.reverse();
    safe
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(text: &str) -> Value {
        json!({"type":"paragraph","runs":[{"text":text}]})
    }
    fn reopen(doc: &Doc) -> Doc {
        serde_json::from_slice(&serde_json::to_vec(doc).unwrap()).unwrap()
    }

    #[test]
    #[ignore = "timing sample, run in isolation"]
    fn measure_session_replay() {
        let payload = json!({"type":"image","data":"X".repeat(2*1024*1024)});
        let mut d = Doc::new(vec![row("0"), row("Plan"), payload]);
        for i in 1..=80 {
            d.update(0, row(&i.to_string()));
        }
        let mut samples = [0.; 9];
        for t in &mut samples {
            let mut now = Doc::new(d.body.clone());
            now.body[1] = row("Peer");
            let saved = reopen(&d);
            let start = std::time::Instant::now();
            assert!(now.resume_history(saved, |_| None));
            *t = start.elapsed().as_secs_f64() * 1000.;
            for _ in 0..80 {
                now.undo(false)
            }
            assert_eq!(now.text(0), "0");
            assert_eq!(now.text(1), "Peer");
            assert_eq!(now.body[2], d.body[2]);
        }
        samples.sort_by(f64::total_cmp);
        eprintln!(
            "80 inverses beside a 2 MiB image, median {:.2} ms",
            samples[4]
        );
    }

    #[test]
    fn both_branches_keep_edits_made_outside_the_session() {
        let mut d = Doc::new(vec![row("Отчёт"), row("План")]);
        d.update(0, row("Отчёт 1"));
        d.update(0, row("Отчёт 12"));
        d.update(1, row("План на лето"));
        d.undo(false);
        let mut now = Doc::new(vec![row("Мой отчёт 12"), row("План")]);
        assert!(now.resume_history(reopen(&d), |_| None));
        assert_eq!(now.plain(), "Мой отчёт 12\nПлан");
        now.undo(false);
        assert_eq!(now.text(0), "Мой отчёт 1");
        now.undo(false);
        assert_eq!(now.text(0), "Мой отчёт");
        for _ in 0..3 {
            now.undo(true);
        }
        assert_eq!(now.plain(), "Мой отчёт 12\nПлан на лето");
        assert!(now.selected().is_empty());
    }

    #[test]
    fn ambiguous_older_action_stops_only_its_branch() {
        let mut d = Doc::new(vec![row("First"), row("Second"), row("Last")]);
        d.update(2, row("Older"));
        d.update(0, row("Mine"));
        d.update(1, row("B"));
        d.update(2, row("C"));
        d.undo(false);
        let mut now = Doc::new(vec![row("Peer"), row("B"), row("Older")]);
        assert!(!now.resume_history(reopen(&d), |_| None));
        now.undo(false);
        assert_eq!(now.plain(), "Peer\nSecond\nOlder");
        assert!(!now.can_undo(false));
        now.undo(true);
        now.undo(true);
        assert_eq!(now.plain(), "Peer\nB\nC");
    }

    #[test]
    fn links_validate_their_own_direction_and_endpoint_without_losing_text() {
        let mut d = Doc::new(vec![row("Before")]);
        d.update(0, row("After"));
        for (id, on) in [
            ("gone", false),
            ("changed", true),
            ("valid", true),
            ("valid", false),
        ] {
            d.note_link(id.into(), on);
            d.take_link();
        }
        let mut now = Doc::new(d.body.clone());
        assert!(!now.resume_history(reopen(&d), |id| (id != "gone").then_some(false)));
        now.undo(false);
        assert_eq!(now.take_link(), Some(("valid".into(), true)));
        now.undo(false);
        assert_eq!(now.take_link(), Some(("valid".into(), false)));
        now.undo(false);
        assert_eq!(now.text(0), "Before");
        assert!(!now.can_undo(false));
    }

    #[test]
    fn rebased_drawing_steps_follow_objects_across_reordering_and_next_visit() {
        let block = |items: Value| json!({"type":"drawing","board":{"version":2,"elements":items}});
        let mut d = Doc::new(vec![block(json!([{"id":"a","x":1},{"id":"b","x":2}]))]);
        d.update(0, block(json!([{"id":"a","x":5},{"id":"b","x":2}])));
        let mut now = Doc::new(vec![block(json!([{"id":"b","x":8},{"id":"a","x":5}]))]);
        assert!(now.resume_history(reopen(&d), |_| None));
        now.undo(false);
        assert_eq!(
            now.body[0]["board"]["elements"],
            json!([{"id":"b","x":8},{"id":"a","x":1}])
        );
        let mut reopened = Doc::new(now.body.clone());
        assert!(reopened.resume_history(reopen(&now), |_| None));
        reopened.undo(true);
        assert_eq!(
            reopened.body[0]["board"]["elements"],
            json!([{"id":"b","x":8},{"id":"a","x":5}])
        );
    }
}
