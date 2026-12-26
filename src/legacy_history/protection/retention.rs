//! Copy a closed suffix of the graph under another lineage. Old replicas
//! must never mistake the shortened ancestry for a continuation of their own.
use super::*;

pub(crate) const BUDGET: usize = 64 * 1024 * 1024;

/// Authenticate the original bytes before detaching the oldest retained
/// snapshot. No other parent links may be removed.
struct Retained<T> {
    reader: T,
    root: Option<String>,
}

impl<T: RecordReader> RecordReader for Retained<T> {
    fn record(&mut self, id: &str) -> Result<Zeroizing<String>> {
        self.reader.record(id)
    }

    fn manifest(&mut self, id: &str) -> Result<Manifest> {
        let mut m = self.reader.manifest(id)?;
        if self.root.as_deref() == Some(id) {
            m.parents = None;
        }
        Ok(m)
    }
}

struct Selection {
    objects: HashSet<String>,
    revisions: Vec<String>,
    root: Option<String>,
}

impl Selection {
    fn recent(
        reader: &mut impl RecordReader,
        head: &str,
        keep: usize,
        mut bytes: usize,
    ) -> Result<Self> {
        if keep == 0 {
            return Err(INVALID);
        }
        let mut objects = HashSet::new();
        let mut revisions = Vec::new();
        let mut seen = HashSet::from([head.to_owned()]);
        let mut queue = VecDeque::from([head.to_owned()]);
        let mut cut = None;
        while let Some(id) = queue.front() {
            if revisions.len() == keep {
                break;
            }
            let mut manifest = reader.manifest(id)?;
            if manifest.parents.as_ref().is_some_and(Vec::is_empty) {
                manifest.parents = None;
            }
            // Object and parent IDs have fixed width even after re-keying.
            // Cutting the oldest parent edge can only reduce the final size.
            let Some(left) = bytes.checked_sub(encode(&manifest)?.len()) else {
                break;
            };
            bytes = left;
            let id = queue.pop_front().ok_or(INVALID)?;
            // A cut inside two branches would select one offline writer by
            // accident. Require a single boundary or keep the entire merge.
            cut = queue.is_empty().then(|| id.clone());
            revisions.push(id);
            for parent in manifest.parents.unwrap_or_default() {
                if seen.insert(parent.clone()) {
                    queue.push_back(parent);
                }
            }
            objects.extend(manifest.values.into_values());
            objects.extend(manifest.lists.into_values().flatten());
        }
        if revisions.is_empty() {
            return Err(LIMIT);
        }
        let root = if queue.is_empty() {
            None
        } else {
            Some(cut.ok_or("Граница истории проходит через слияние. Выберите другую глубину")?)
        };
        Ok(Self {
            objects,
            revisions,
            root,
        })
    }
}

impl Inventory {
    pub(crate) fn verify_tip(
        &self,
        path: &Path,
        key: Option<Arc<Key>>,
        head: &str,
    ) -> Result<usize> {
        let graph = shared::archive(path, key, &self.lineage)?;
        Self::walk_from(
            &self.objects,
            &self.revisions,
            Records::new(&graph, &self.lineage, OBJECTS, usize::MAX)?,
            window::Live(
                Records::new(&graph, &self.lineage, REVISIONS, usize::MAX)?,
                window::Window::read(&graph, &self.lineage)?.as_ref(),
            ),
            None,
            Cursor::OnlyTip(head),
        )?;
        Ok(self.revisions.len())
    }

    /// The caller already verified the full source including all records
    /// outside the retained range. Re-read only the union of retained objects.
    /// walk_from follows split-value references and rewrites their chunks too.
    pub(crate) fn compact(
        &self,
        source: &Path,
        key: Option<Arc<Key>>,
        head: &str,
        target: &Path,
        lineage: &str,
        keep: usize,
    ) -> Result<Marker> {
        if self.lineage == lineage {
            return Err(INVALID);
        }
        let src = shared::archive(source, key.clone(), &self.lineage)?;
        let window = window::Window::read(&src, &self.lineage)?;
        let mut reader = window::Live(
            Records::new(&src, &self.lineage, REVISIONS, usize::MAX)?,
            window.as_ref(),
        );
        let tail = Selection::recent(&mut reader, head, keep, BUDGET)?;
        let dst = create(target, lineage, key.clone())?;
        let mut objects = Records::new(&dst, lineage, OBJECTS, usize::MAX)?;
        let revisions = Records::new(&dst, lineage, REVISIONS, usize::MAX)?;
        let (head, parents) = Self::walk_from(
            &tail.objects,
            &tail.revisions,
            Records::new(&src, &self.lineage, OBJECTS, usize::MAX)?,
            Retained {
                reader,
                root: tail.root,
            },
            Some((&mut objects, revisions)),
            Cursor::OnlyTip(head),
        )?;
        let staged = Self::read(target, lineage)?;
        if staged.verify_tip(target, key, &head)? != tail.revisions.len() {
            return Err(INVALID);
        }
        Ok(Marker {
            lineage: lineage.into(),
            head,
            parents,
        })
    }
}

#[test]
fn retention_budget_and_merge_boundaries_are_enforced_before_copying() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let lineage = "a".repeat(64);
    let graph = create(&path, &lineage, None).unwrap();
    let mut records = Records::new(&graph, &lineage, REVISIONS, usize::MAX).unwrap();
    let mut add = |value: &str, parents| {
        let m = Manifest {
            parents,
            values: BTreeMap::from([("name".into(), value.repeat(64))]),
            lists: BTreeMap::from([("notes".into(), vec![]), ("areas".into(), vec![])]),
        };
        records.store(&encode(&m).unwrap()).unwrap()
    };
    let root = add("1", None);
    let mut fork = vec![
        add("2", Some(vec![root.clone()])),
        add("3", Some(vec![root])),
    ];
    fork.sort();
    let merge = add("4", Some(fork));
    let tip = add("5", Some(vec![merge.clone()]));
    let max = records.record(&tip).unwrap().len();
    let latest = Selection::recent(&mut records, &tip, 10, max).unwrap();
    assert_eq!(latest.root, Some(tip.clone()));
    assert_eq!(latest.revisions, [tip.clone()]);
    assert!(Selection::recent(&mut records, &tip, 10, max - 1).is_err());
    // Both sides have to fit. A merge itself can become a new root, but
    // keeping just one of its parents would falsify the recorded decisions.
    let pair = Selection::recent(&mut records, &tip, 2, BUDGET).unwrap();
    assert_eq!(pair.root, Some(merge));
    assert!(Selection::recent(&mut records, &tip, 3, BUDGET).is_err());
    let all = Selection::recent(&mut records, &tip, 5, BUDGET).unwrap();
    assert_eq!(all.root, None);
    assert_eq!(all.revisions.len(), 5);
}
