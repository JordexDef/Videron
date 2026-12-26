//! Verified reference sets are cached only for this working copy. A revision
//! never changes, so a one-note edit normally opens just two new records.
use super::*;

struct RevisionRefs {
    parents: Vec<String>,
    objects: Vec<Arc<str>>,
}
#[derive(Default)]
pub(crate) struct Ledger {
    bound: Option<(PathBuf, String)>,
    revisions: HashMap<String, RevisionRefs>,
    objects: HashMap<Arc<str>, Vec<String>>,
}
pub(crate) struct Cut {
    pub retire: BTreeMap<String, Vec<String>>,
    pub objects: Vec<String>,
}

impl Ledger {
    pub fn inspect(
        &mut self,
        path: &Path,
        key: Option<Arc<Key>>,
        lineage: &str,
        ids: &HashSet<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        if self
            .bound
            .as_ref()
            .is_none_or(|(p, l)| p != path || l != lineage)
        {
            *self = Self {
                bound: Some((path.to_owned(), lineage.to_owned())),
                ..Default::default()
            };
        }
        let graph = shared::archive(path, key, lineage)?;
        let mut reader = Records::new(&graph, lineage, "revisions", usize::MAX)?;
        let mut data = Records::new(&graph, lineage, "objects", usize::MAX)?;
        for &id in ids {
            if cancelled() {
                return Err(CHANGED);
            }
            if self.revisions.contains_key(id) {
                continue;
            }
            let m = reader.manifest(id)?;
            let mut objects = Vec::new();
            for object in m
                .values
                .into_values()
                .chain(m.lists.into_values().flatten())
            {
                if let Some((id, _)) = self.objects.get_key_value(object.as_str()) {
                    objects.push(id.clone());
                    continue;
                }
                if cancelled() {
                    return Err(CHANGED);
                }
                let raw = data.record(&object)?;
                let item: Archived = serde_json::from_str(&raw).map_err(|_| INVALID)?;
                let refs = match (item.value, item.text, item.refs, item.size) {
                    (Some(_), None, None, None) => Vec::new(),
                    (None, Some(_), Some(refs), Some(_)) => {
                        // Verify every fragment and its reconstructed size.
                        data.value(
                            &object,
                            &mut Zeroizing::new(String::new()),
                            &ObjectCache::new(),
                        )?;
                        refs
                    }
                    _ => return Err(INVALID),
                };
                let oid: Arc<str> = object.into();
                objects.push(oid.clone());
                self.objects.insert(oid, refs);
            }
            self.revisions.insert(
                id.to_owned(),
                RevisionRefs {
                    parents: m.parents.unwrap_or_default(),
                    objects,
                },
            );
        }
        Ok(())
    }

    pub fn refs(&self, ids: &HashSet<&str>) -> Result<HashSet<String>> {
        let mut seen = HashSet::new();
        for id in ids {
            for object in &self.revisions.get(*id).ok_or(MISSING)?.objects {
                if seen.insert(object.as_ref()) {
                    seen.extend(
                        self.objects
                            .get(object)
                            .ok_or(MISSING)?
                            .iter()
                            .map(String::as_str),
                    );
                }
            }
        }
        Ok(seen.into_iter().map(str::to_owned).collect())
    }

    pub fn release(&mut self, present: &HashSet<&str>) {
        self.revisions.retain(|id, _| present.contains(id.as_str()));
        self.objects.retain(|id, _| Arc::strong_count(id) > 1);
    }

    // Visit children before parents. No surviving revision can be a parent
    // of an evicted one, even across a merge with unequal branch lengths.
    // Two tips mean an unresolved edit. Defer the cut until the merge lands.
    pub fn plan(
        &self,
        ids: &HashSet<&str>,
        old: Option<&Window>,
        head: &str,
        keep: usize,
    ) -> Result<Option<Cut>> {
        if ids.len() <= keep || keep == 0 || !ids.contains(head) {
            return Ok(None);
        }
        let mut incoming = HashMap::<&str, usize>::new();
        for &id in ids {
            incoming.entry(id).or_default();
            for parent in &self.revisions.get(id).ok_or(MISSING)?.parents {
                if ids.contains(parent.as_str()) {
                    *incoming.entry(parent).or_default() += 1;
                } else if !old.is_some_and(|w| w.retired.contains_key(parent)) {
                    return Ok(None); // Interrupted upload: a parent may still be in flight.
                }
            }
        }
        if incoming.get(head) != Some(&0) || incoming.values().filter(|n| **n == 0).count() != 1 {
            return Ok(None);
        }
        let mut queue = VecDeque::from([head]);
        let mut kept = HashSet::new();
        let mut removed = HashSet::new();
        while let Some(id) = queue.pop_front() {
            if kept.len() < keep {
                kept.insert(id);
            } else {
                removed.insert(id);
            }
            for p in &self.revisions[id].parents {
                if let Some(n) = incoming.get_mut(p.as_str()) {
                    *n = n.checked_sub(1).ok_or(INVALID)?;
                    if *n == 0 {
                        queue.push_back(p);
                    }
                }
            }
        }
        if kept.len() + removed.len() != ids.len() {
            return Err(INVALID);
        }
        self.difference(&removed, &kept).map(Some)
    }

    pub fn difference(&self, removed: &HashSet<&str>, kept: &HashSet<&str>) -> Result<Cut> {
        let keep = self.refs(kept)?;
        let mut objects: Vec<_> = self
            .refs(removed)?
            .into_iter()
            .filter(|id| !keep.contains(id))
            .collect();
        objects.sort_unstable();
        let retire = removed
            .iter()
            .map(|&id| (id.to_owned(), self.revisions[id].parents.clone()))
            .collect();
        Ok(Cut { retire, objects })
    }
}

impl Ledger {
    pub fn intersects(&self, head: &str, active: &HashSet<&str>) -> bool {
        let mut queue = vec![head];
        let mut seen = HashSet::new();
        while let Some(id) = queue.pop() {
            if !seen.insert(id) {
                continue;
            }
            if active.contains(id) {
                return true;
            }
            if let Some(r) = self.revisions.get(id) {
                queue.extend(r.parents.iter().map(String::as_str));
            }
        }
        false
    }
}

impl Ledger {
    pub fn complete(&self, head: &str, ids: &HashSet<&str>, window: &Window) -> bool {
        let mut pending = vec![head];
        let mut visited = HashSet::new();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            if window.retired.contains_key(id) {
                continue;
            }
            let Some(rev) = self.revisions.get(id) else {
                return false;
            };
            pending.extend(rev.parents.iter().map(String::as_str));
        }
        ids.is_subset(&visited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_retire_a_live_fragment_or_an_unmerged_branch() {
        let mut cache = Ledger::default();
        for (id, ps, obj) in [
            ("root", vec![], "old"),
            ("left", vec!["root"], "shared"),
            ("right", vec!["root"], "reused"),
            ("new", vec!["left"], "shared"),
            ("merged", vec!["new", "right"], "reused"),
        ] {
            cache.revisions.insert(
                id.into(),
                RevisionRefs {
                    parents: ps.into_iter().map(str::to_string).collect(),
                    objects: vec![obj.into()],
                },
            );
        }
        cache
            .objects
            .insert("old".into(), vec!["chunk".into(), "expired".into()]);
        cache.objects.insert("shared".into(), vec!["chunk".into()]);
        cache.objects.insert("reused".into(), vec![]);
        let mut ids = HashSet::from(["root", "left", "new", "right"]);
        assert!(cache.plan(&ids, None, "new", 2).unwrap().is_none());
        ids.insert("merged");
        let cut = cache.plan(&ids, None, "merged", 3).unwrap().unwrap();
        assert_eq!(cut.retire.len(), 2);
        assert!(cut.retire.contains_key("root") && cut.retire.contains_key("left"));
        assert_eq!(cut.objects, vec!["expired", "old"]);
        ids.remove("left");
        assert!(cache.plan(&ids, None, "merged", 2).unwrap().is_none());
    }
}
