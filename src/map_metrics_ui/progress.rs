//! Agent plans follow the idea on the live map, including a move not
//! written to disk yet. A completed child contributes its full weight once.
use super::*;

#[derive(Clone, Copy, Default)]
struct Total {
    done: f64,
    goal: f64,
    unfinished: bool,
}

impl Total {
    fn add(&mut self, other: Self) {
        self.done += other.done;
        self.goal += other.goal;
        self.unfinished |= other.unfinished;
    }
    fn ratio(self) -> Option<f64> {
        // A tiny outstanding effort can disappear in a floating point sum;
        // never present the last segment as completed until its task is done.
        (self.goal > 0.).then(|| {
            if self.unfinished {
                (self.done / self.goal).min(1.0_f64.next_down())
            } else {
                1.
            }
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Status {
    Pending,
    Working,
    Done,
    Blocked,
    Cancelled,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Working => "working",
            Self::Done => "done",
            Self::Blocked => "blocked",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Mark {
    pub status: Option<Status>,
    pub progress: Option<f32>,
}

#[derive(Default)]
struct Note {
    total: Total,
    status: Option<Status>,
    working_on: Option<String>,
}

#[derive(Default)]
pub(super) struct Tasks {
    notes: HashMap<String, Note>,
    // Live indices, refreshed on layout changes only. A camera move then
    // needs just the working children of the one currently shared idea.
    working: HashMap<String, Vec<(usize, usize)>>,
}

impl Tasks {
    pub(super) fn empty(&self) -> bool {
        self.notes.is_empty()
    }
    pub(super) fn status(&self, id: &str) -> Option<&'static str> {
        self.notes.get(id)?.status.map(Status::key)
    }
    pub(super) fn ratio(&self, id: &str) -> Option<f64> {
        self.notes.get(id)?.total.ratio()
    }
    pub(super) fn mark(&self, id: &str) -> Mark {
        if self.notes.is_empty() {
            return Mark::default();
        }
        let Some(note) = self.notes.get(id) else {
            return Mark::default();
        };
        Mark {
            status: note.status,
            progress: note.total.ratio().map(|r| {
                if note.total.unfinished {
                    (r as f32).min(0.99)
                } else {
                    1.
                }
            }),
        }
    }

    pub(super) fn load(store: &Store) -> Self {
        let mut tasks = Self::default();
        for row in store.public_agent_tasks() {
            let status = match row.status {
                "pending" => Status::Pending,
                "working" => Status::Working,
                "done" => Status::Done,
                "blocked" => Status::Blocked,
                "cancelled" => Status::Cancelled,
                _ => continue,
            };
            let task = tasks.notes.entry(row.id.to_owned()).or_default();
            task.status = Some(status);
            if status == Status::Working {
                task.working_on = Some(row.root.to_owned());
            }
            if status != Status::Cancelled {
                let total = &mut tasks.notes.entry(row.root.to_owned()).or_default().total;
                total.goal += row.weight;
                if status == Status::Done {
                    total.done += row.weight;
                } else {
                    total.unfinished = true;
                }
            }
        }
        tasks
    }

    pub(super) fn working_nodes<'a>(
        &'a self,
        root: &'a str,
        page: usize,
        scene: &'a Scene,
    ) -> impl Iterator<Item = &'a videron_map::Node> {
        self.working
            .get(root)
            .into_iter()
            .flatten()
            .filter_map(move |&(map, i)| {
                if page != map {
                    return None;
                }
                let n = scene.nodes.get(i)?;
                (!n.locked && self.notes.get(&n.id)?.working_on.as_deref() == Some(root))
                    .then_some(n)
            })
    }

    pub(super) fn place(
        &mut self,
        maps: &[FolderMap],
        folders: &mut HashMap<String, f64>,
        grids: &mut HashMap<u64, f64>,
    ) {
        self.working.clear();
        if self.empty() || maps.is_empty() {
            return;
        }
        // Parent-before-child walk. Fold once in reverse, avoiding a walk up
        // the whole path for each idea in a deeply nested project.
        let mut seen = HashSet::from([0]);
        let mut order = vec![(0, 0)];
        let mut sums = vec![Total::default(); maps.len()];
        let mut i = 0;
        while i < order.len() {
            let (page, _) = order[i];
            i += 1;
            let map = &maps[page];
            for marker in &map.markers {
                if marker.target < maps.len() && seen.insert(marker.target) {
                    order.push((marker.target, page));
                }
            }
            for (slot, n) in map.scene.nodes.iter().enumerate() {
                if !n.locked
                    && let Some(note) = self.notes.get(&n.id)
                {
                    sums[page].add(note.total);
                    if let Some(root) = &note.working_on {
                        self.working
                            .entry(root.clone())
                            .or_default()
                            .push((page, slot));
                    }
                }
            }
            for grid in &map.grids {
                let mut sum = Total::default();
                for id in grid.slots.iter().flatten() {
                    if let Some(note) = self.notes.get(id) {
                        sum.add(note.total);
                    }
                }
                if let Some(ratio) = sum.ratio() {
                    grids.insert(grid.id, ratio);
                }
            }
        }
        for &(page, parent) in order[1..].iter().rev() {
            let sum = sums[page];
            if let Some(ratio) = sum.ratio() {
                folders.insert(maps[page].id.clone(), ratio);
            }
            sums[parent].add(sum);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Total;
    #[test]
    fn vanishingly_small_open_tasks_do_not_round_up_to_complete() {
        let mut totals = Total {
            done: 1000.,
            goal: 1000.,
            unfinished: false,
        };
        assert_eq!(totals.ratio(), Some(1.));
        totals.add(Total {
            done: 0.,
            goal: 1e-20,
            unfinished: true,
        });
        assert!(totals.ratio().unwrap() < 1.);
        assert_eq!(Total::default().ratio(), None);
    }
}
