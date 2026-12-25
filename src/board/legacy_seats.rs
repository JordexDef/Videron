//! In an old file a folder could live inside a grid. The modern map
//! projects both onto the same page. Reuse that relationship only when the
//! original grid is still on the page receiving the dissolved folder.
use super::{Change, HashMap, HashSet};

#[derive(Default)]
pub(crate) struct Parents {
    pub(crate) folders: HashMap<String, u64>,
    pub(crate) grids: HashMap<u64, u64>,
}

impl Parents {
    pub(super) fn fill(&self, change: &mut Change, dissolved: &[usize]) {
        if self.folders.is_empty() {
            return;
        }
        let removed: HashSet<_> = dissolved.iter().copied().collect();
        let mut candidates = HashMap::new();
        for src in &change.from {
            if removed.contains(&src.index)
                && let Some(&grid) = self.folders.get(&src.id)
            {
                for n in &src.nodes {
                    candidates.insert(n.id.as_str(), grid);
                }
            }
        }
        if candidates.is_empty() {
            return;
        }
        for page in &mut change.to {
            if page.grids.is_empty() || page.nodes.is_empty() {
                continue;
            }
            // Never split a frame or steal a note from a grid that moved
            // intact with its folder. Explicit deletions are already absent.
            let fixed: HashSet<_> = page
                .frames
                .iter()
                .flat_map(|f| f.members.iter())
                .chain(page.grids.iter().flat_map(|g| g.slots.iter().flatten()))
                .collect();
            let pending: Vec<_> = page
                .nodes
                .iter()
                .filter(|n| !fixed.contains(&n.id))
                .filter_map(|n| Some((&n.id, *candidates.get(n.id.as_str())?)))
                .collect();
            if pending.is_empty() {
                continue;
            }
            let index: HashMap<_, _> = page
                .grids
                .iter()
                .enumerate()
                .map(|(i, grid)| (grid.id, i))
                .collect();
            let mut parent: Vec<_> = page
                .grids
                .iter()
                .map(|g| self.grids.get(&g.id).and_then(|id| index.get(id)).copied())
                .collect();
            let mut next = vec![0; page.grids.len()];
            let mut full = Vec::new();
            for (note, id) in pending {
                let mut at = index.get(&id).copied();
                while let Some(i) = at {
                    let slots = &mut page.grids[i].slots;
                    while next[i] < slots.len() && slots[next[i]].is_some() {
                        next[i] += 1;
                    }
                    if next[i] < slots.len() {
                        slots[next[i]] = Some(note.clone());
                        next[i] += 1;
                        break;
                    }
                    full.push(i);
                    at = parent[i];
                }
                // During this pass a full grid cannot gain a free seat.
                // Compress the chain once, even for thousands of siblings.
                for i in full.drain(..) {
                    parent[i] = at;
                }
            }
            page.snap();
        }
    }
}
