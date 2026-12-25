//! Resolve metrics on document changes, never during a camera animation.
//! Only calculated numbers and public ids survive outside the picker.
use super::*;
use std::collections::{HashMap, HashSet};
use videron_map::{
    map_metrics::{self as model, Binding, Entry, Metric},
    storage::Store,
};

#[cfg(test)]
mod checks;
pub(crate) mod paint;
mod picker;
pub(crate) use picker::Target;
#[cfg(feature = "screenshots")]
pub(crate) use picker::{Command, Menu};
#[cfg(feature = "screenshots")]
impl Metrics {
    pub(crate) fn check_field(&self, i: usize) -> Entity<ink_text::CaptionInput> {
        self.picker.as_ref().unwrap().fields[i].clone()
    }
    pub(crate) fn check_position(&self) -> (usize, usize) {
        let d = self.picker.as_ref().unwrap();
        (d.row, d.col)
    }
}
mod panel;
mod progress;
pub(crate) use progress::{Mark, Status};
mod pulse;
use picker::Picker;

#[derive(Default)]
pub(super) struct Metrics {
    revision: Option<(u64, u64)>,
    series: HashMap<String, Vec<Option<f64>>>,
    manual: HashMap<String, Option<f64>>,
    tasks: progress::Tasks,
    folders: HashMap<String, f64>,
    grids: HashMap<u64, f64>,
    picker: Option<Picker>,
}

impl Metrics {
    pub(crate) fn note_metric(&self, id: &str) -> Option<&[Option<f64>]> {
        self.series.get(id).map(Vec::as_slice)
    }
    pub(crate) fn task_mark(&self, id: &str) -> Mark {
        self.tasks.mark(id)
    }
    pub(crate) fn task_status(&self, id: &str) -> Option<&'static str> {
        self.tasks.status(id)
    }
    pub(super) fn has_tasks(&self) -> bool {
        !self.tasks.empty()
    }
    pub(super) fn has_charts(&self) -> bool {
        !self.series.is_empty()
    }
    pub(super) fn stop_drag(&mut self) {
        if let Some(d) = &mut self.picker {
            d.dragging = false;
        }
    }
    pub(super) fn open(&self) -> bool {
        self.picker.is_some()
    }

    fn resolve(&mut self, store: &Store) {
        self.series.clear();
        self.manual.clear();
        self.tasks = progress::Tasks::load(store);
        // Group by source. A single workbook feeds all its targets and is
        // released before preparing the next source, even on large maps.
        let mut sources = HashMap::<String, Vec<_>>::new();
        for (area, target, binding) in store.metrics() {
            if area {
                // A manual source, even if unavailable, overrides task totals.
                self.manual.insert(target.to_owned(), None);
            } else if store.public_note(target).is_none() {
                continue;
            }
            sources
                .entry(binding.source_id.clone())
                .or_default()
                .push((area, target, binding));
        }
        for (id, targets) in sources {
            let Some(note) = store.public_note(&id) else {
                continue;
            };
            let entries = model::numeric_tables(note);
            for (area, target, binding) in targets {
                let Some(i) = model::source(&entries, &binding) else {
                    continue;
                };
                match model::read(&binding, area, &entries[i]) {
                    Some(Metric::Series(points)) => {
                        self.series.insert(target.into(), points);
                    }
                    Some(Metric::Progress { ratio, .. }) => {
                        self.manual.insert(target.into(), Some(ratio));
                    }
                    None => {}
                }
            }
        }
    }

    fn sync(&mut self, store: &Store, revision: u64, maps: &[FolderMap]) {
        let rev = (store.metrics_revision(), revision);
        if self.revision == Some(rev) {
            return;
        }
        if self.revision.is_none_or(|old| old.0 != rev.0) {
            self.resolve(store);
        }
        self.revision = Some(rev);
        self.folders.clear();
        self.grids.clear();
        if self.manual.is_empty() && self.tasks.empty() {
            return;
        }
        self.tasks.place(maps, &mut self.folders, &mut self.grids);
        for (id, ratio) in &self.manual {
            if let Some(value) = ratio {
                self.folders.insert(id.clone(), *value);
            } else {
                self.folders.remove(id);
            }
        }
        if !self.manual.is_empty() {
            for g in maps.iter().flat_map(|m| &m.grids) {
                if let Some(ratio) = self.manual.get(&store.grid_metric_id(g.id)) {
                    if let Some(value) = ratio {
                        self.grids.insert(g.id, *value);
                    } else {
                        self.grids.remove(&g.id);
                    }
                }
            }
        }
    }
}

impl MapView {
    pub(crate) fn note_metric(&self, id: &str) -> Option<&[Option<f64>]> {
        self.metrics.note_metric(id)
    }
    pub(crate) fn agent_task_ratio(&self, id: &str) -> Option<f64> {
        self.metrics.tasks.ratio(id)
    }
    pub(crate) fn area_metric(&self, id: &str) -> Option<f64> {
        self.metrics.folders.get(id).copied()
    }
    pub(crate) fn grid_metric(&self, id: u64) -> Option<f64> {
        self.metrics.grids.get(&id).copied()
    }

    pub(super) fn sync_metrics(&mut self) {
        if self.idx < FOLDERS || self.archive.version.is_some() || self.io.store.is_none() {
            self.metrics = Metrics::default();
            return;
        }
        if self.editors.current.is_some() || self.preview.is_some() {
            self.metrics.picker = None;
            return;
        }
        let store = self.io.store.as_ref().unwrap();
        let rev = self.board.revision();
        if self.metrics.open()
            && (self.metrics.revision != Some((store.metrics_revision(), rev))
                || self.io.blocked()
                || self.access.menu
                || self.search.open
                || self.archive.open)
        {
            self.metrics.picker = None;
        }
        self.metrics.sync(store, rev, &self.maps[FOLDERS..]);
    }
}
