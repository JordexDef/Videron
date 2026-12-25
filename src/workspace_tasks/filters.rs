//! Source filters operate on a single snapshot. Changing the active segment
//! does not re-read the notes or copy labels, even for long checklists.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum Filter {
    #[default]
    All,
    Notes,
    Canvas,
    Agent,
}

impl Filter {
    pub(super) const CHOICES: [Self; 4] = [Self::All, Self::Notes, Self::Canvas, Self::Agent];

    pub(crate) fn map_title(self) -> String {
        if self == Self::All {
            crate::tr_owned("Открытые задачи")
        } else {
            format!("{} · {}", crate::tr("Задачи"), crate::tr(self.button().1))
        }
    }

    pub(super) fn button(self) -> (&'static str, &'static str) {
        match self {
            Self::All => ("tasks-all", "Все"),
            Self::Notes => ("tasks-notes", "Заметки"),
            Self::Canvas => ("tasks-canvas", "Холсты"),
            Self::Agent => ("tasks-agent", "ИИ"),
        }
    }

    pub(super) fn includes(self, row: &Row) -> bool {
        self == Self::All || row.source_filter() == self
    }
}

impl Tasks {
    pub(super) fn row(&self, i: usize) -> Option<&Row> {
        self.rows.get(*self.visible.get(i)?)
    }

    pub(super) fn available(&self, filter: Filter) -> bool {
        filter == Filter::All || self.filter == filter || self.counts[filter as usize] > 0
    }

    pub(super) fn has_filters(&self) -> bool {
        self.filter != Filter::All || self.counts[1..].iter().filter(|&&n| n > 0).count() > 1
    }

    fn reindex(&mut self) {
        self.visible.clear();
        self.visible.extend(
            self.rows
                .iter()
                .enumerate()
                .filter_map(|(i, r)| self.filter.includes(r).then_some(i)),
        );
        self.new_selected = self.visible.is_empty();
    }

    pub(super) fn replace_rows(
        &mut self,
        rows: Vec<Row>,
        bookmark: Option<&Bookmark>,
        store: &videron_map::storage::Store,
    ) {
        self.counts = [rows.len(), 0, 0, 0];
        for row in &rows {
            self.counts[row.source_filter() as usize] += 1;
        }
        self.rows = rows;
        self.reindex();
        self.cursor = bookmark
            .and_then(|b| b.find(&self.rows, store.public_note(&b.id)?))
            .and_then(|i| self.visible.binary_search(&i).ok())
            .unwrap_or(self.cursor)
            .min(self.len().saturating_sub(1));
        if self.visible.is_empty() {
            self.scroll = Default::default();
        }
    }

    pub(super) fn apply_filter(&mut self, filter: Filter) {
        if self.filter == filter || !self.open || !self.available(filter) {
            return;
        }
        self.filter = filter;
        self.reindex();
        self.scroll = Default::default();
        self.cursor = 0;
    }

    pub(super) fn step_filter(&mut self, reverse: bool) {
        if !self.has_filters() {
            return;
        }
        let n = Filter::CHOICES.len();
        let step = if reverse { n - 1 } else { 1 };
        for i in 1..n {
            let f = Filter::CHOICES[(self.filter as usize + i * step) % n];
            if self.available(f) {
                self.apply_filter(f);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Filter, Tasks, index};
    use serde_json::json;
    use videron_map::storage::Store;

    #[test]
    fn filter_preserves_source_indices_and_recovers_when_last_agent_task_closes() {
        let task = json!({"type":"paragraph","listStyle":"task","runs":[{"text":"Read"}]});
        let note = json!({"id":"note","title":"Plan","body":[task,{"type":"drawing",
            "board":{"elements":[{"type":"text","id":"a","body":[task]}]}},task]});
        let child = json!({"id":"child","title":"Post","agentTask":{
            "rootId":"note","status":"working","key":"post","result":"","weight":1}});
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("tasks.json");
        std::fs::write(
            &path,
            json!({"version":3,"active":"main","spaces":{"main":
            {"areas":[],"notes":[note,child]}}})
            .to_string(),
        )
        .unwrap();
        let store = Store::open(&path, None).unwrap().store;
        let mut tasks = Tasks {
            open: true,
            ..Default::default()
        };
        tasks.replace_rows(
            index::collect(store.public_notes(), |id| store.public_note(id)),
            None,
            &store,
        );
        assert_eq!(tasks.counts, [4, 2, 1, 1]);
        tasks.step_filter(false);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks.row(1).unwrap().block(), Some(2));
        tasks.step_filter(false);
        assert_eq!(tasks.row(0).unwrap().block(), Some(1));
        tasks.step_filter(false);
        assert_eq!(tasks.row(0).unwrap().id.as_ref(), "child");
        let mark = tasks.row(0).unwrap().bookmark();
        tasks.replace_rows(
            index::collect(std::iter::once(&note), |_| None),
            Some(&mark),
            &store,
        );
        assert_eq!((tasks.filter, tasks.len()), (Filter::Agent, 0));
        assert!(tasks.has_filters() && tasks.new_selected);
        tasks.step_filter(false);
        assert_eq!((tasks.filter, tasks.len()), (Filter::All, 3));
        tasks.step_filter(true);
        assert_eq!(tasks.filter, Filter::Canvas);
    }

    #[test]
    fn selection_is_resolved_inside_the_filtered_list_after_an_earlier_row_disappears() {
        let item = |t: &str| json!({"type":"paragraph","listStyle":"task","runs":[{"text":t}]});
        let note = json!({"id":"plan","body":[item("First"),item("Second"),item("Third")]});
        let board = json!({"id":"drawing","type":"canvas","board":{"elements":[
            {"id":"frame","type":"text","body":[item("Other")]}]}});
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("tasks.json");
        std::fs::write(
            &path,
            json!({"version":3,"active":"main","spaces":{"main":
            {"areas":[],"notes":[board,note]}}})
            .to_string(),
        )
        .unwrap();
        let mut store = Store::open(&path, None).unwrap().store;
        let mut tasks = Tasks {
            open: true,
            filter: Filter::Notes,
            ..Default::default()
        };
        let rows = |s: &Store| index::collect(s.public_notes(), |id| s.public_note(id));
        tasks.replace_rows(rows(&store), None, &store);
        tasks.cursor = 1;
        let mark = tasks.row(1).unwrap().bookmark();
        let mut updated = note["body"].as_array().unwrap().clone();
        updated[0]["taskState"] = "done".into();
        store.edit_note("plan", "Plan", &updated).unwrap();
        tasks.replace_rows(rows(&store), Some(&mark), &store);
        assert_eq!(tasks.cursor, 0);
        assert_eq!(tasks.row(0).unwrap().label.as_ref(), "Second");
    }
}
