//! Only revision identities and edges survive a cut. A returning replica still
//! owns its last local snapshot, which is the common base of its offline work.
//! A missing record without an explicit retirement receipt remains an error.
use super::*;
use std::collections::HashMap;

pub(crate) const NAME: &str = ".videron-window.json";

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Window {
    pub lineage: String,
    pub version: String,
    #[serde(deserialize_with = "unique_edges")]
    pub retired: BTreeMap<String, Vec<String>>,
}

pub(crate) fn unique_edges<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, Vec<String>>, D::Error> {
    use serde::de::{Error, MapAccess, Visitor};
    struct Edges;
    impl<'de> Visitor<'de> for Edges {
        type Value = BTreeMap<String, Vec<String>>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("revision ids with unique parent lists")
        }
        fn visit_map<A: MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut rows = BTreeMap::new();
            while let Some((id, ps)) = map.next_entry::<String, Vec<String>>()? {
                if !valid_id(&id) || ps.len() > 2 || rows.insert(id, ps).is_some() {
                    return Err(A::Error::custom("invalid history edge"));
                }
            }
            Ok(rows)
        }
    }
    d.deserialize_map(Edges)
}

impl Window {
    pub fn validate(&self) -> Result<()> {
        if !valid_id(&self.lineage)
            || !valid_id(&self.version)
            || self.retired.is_empty()
            || self.retired.len() > 1_000_000
        {
            return Err(INVALID);
        }
        // Retirement must be closed towards the past. Check cycles without
        // recursion, even for an archive from an untrusted source.
        let mut children = HashMap::<&str, usize>::new();
        for (id, links) in &self.retired {
            if !valid_id(id) || links.len() > 2 || (links.len() == 2 && links[0] >= links[1]) {
                return Err(INVALID);
            }
            children.entry(id).or_default();
            for p in links {
                if !self.retired.contains_key(p) {
                    return Err(MISSING);
                }
                *children.entry(p).or_default() += 1;
            }
        }
        let mut ready: Vec<_> = children
            .iter()
            .filter(|(_, count)| **count == 0)
            .map(|(&id, _)| id)
            .collect();
        while let Some(id) = ready.pop() {
            children.remove(id);
            for p in &self.retired[id] {
                let left = children.get_mut(p.as_str()).ok_or(INVALID)?;
                *left = left.checked_sub(1).ok_or(INVALID)?;
                if *left == 0 {
                    ready.push(p);
                }
            }
        }
        if !children.is_empty() {
            return Err(INVALID);
        }
        Ok(())
    }

    pub fn live_parents(&self, mut links: Vec<String>) -> Vec<String> {
        links.retain(|p| !self.retired.contains_key(p));
        links
    }

    #[cfg(feature = "server")]
    pub fn load(main: &Path, lineage: &str) -> Result<Option<Self>> {
        let graph = match shared::archive(main, None, lineage) {
            Ok(g) => g,
            Err(MISSING) => return Ok(None),
            Err(e) => return Err(e),
        };
        Self::read(&graph, lineage)
    }

    pub(super) fn read(graph: &Graph, lineage: &str) -> Result<Option<Self>> {
        let raw = match graph.graph.bytes(OsStr::new(NAME), SIZE) {
            Ok(bytes) => bytes,
            Err(MISSING) => return Ok(None),
            Err(e) => return Err(e),
        };
        let w: Self = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
        if w.lineage != lineage {
            return Err(INVALID);
        }
        w.validate()?;
        Ok(Some(w))
    }

    #[cfg(feature = "server")]
    pub fn save(&self, main: &Path) -> Result<()> {
        self.validate()?;
        let graph = shared::archive(main, None, &self.lineage)?;
        let existing = match graph.graph.bytes(OsStr::new(NAME), SIZE) {
            Ok(raw) => {
                let old: Self = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
                if old == *self {
                    return Ok(());
                }
                if old.lineage != self.lineage
                    || old
                        .retired
                        .iter()
                        .any(|(id, links)| self.retired.get(id) != Some(links))
                {
                    return Err(CHANGED);
                }
                Some(Sha256::digest(&raw).into())
            }
            Err(MISSING) => None,
            Err(e) => return Err(e),
        };
        let target = checked_path(main)?
            .parent()
            .ok_or(UNSAFE)?
            .join(".videron-sync")
            .join(&self.lineage)
            .join(NAME);
        crate::atomic_file::write_limited(
            &target,
            &serde_json::to_vec(self).map_err(|_| INVALID)?,
            existing,
            SIZE,
        )
    }
}

#[cfg(feature = "server")]
mod cut;
#[cfg(feature = "server")]
pub(crate) use cut::{Cut, Ledger};

#[cfg(feature = "server")]
pub(super) struct Live<'a, T>(pub T, pub Option<&'a Window>);

#[cfg(feature = "server")]
impl<T: RecordReader> RecordReader for Live<'_, T> {
    fn record(&mut self, id: &str) -> Result<Zeroizing<String>> {
        self.0.record(id)
    }
    fn manifest(&mut self, id: &str) -> Result<Manifest> {
        let mut m = self.0.manifest(id)?;
        if let Some(window) = self.1 {
            let ps = window.live_parents(m.parents.unwrap_or_default());
            m.parents = (!ps.is_empty()).then_some(ps);
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges_must_be_unique_closed_and_acyclic() {
        let (a, b, c) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
        let dup = format!(r#"{{"lineage":"{b}","version":"{c}","retired":{{"{a}":[],"{a}":[]}}}}"#);
        assert!(serde_json::from_str::<Window>(&dup).is_err());
        let mut w = Window {
            lineage: b.clone(),
            version: c,
            retired: BTreeMap::from([(a.clone(), vec![b.clone()])]),
        };
        assert_eq!(w.validate(), Err(MISSING));
        w.retired.insert(b.clone(), vec![a.clone()]);
        assert_eq!(w.validate(), Err(INVALID));
        w.retired.insert(b.clone(), vec![]);
        w.validate().unwrap();
        assert_eq!(
            w.live_parents(vec![b, "d".repeat(64)]),
            vec!["d".repeat(64)]
        );
    }
}
