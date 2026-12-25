//! A device can remember its login while a particular working directory
//! stays offline. Switching copies must not transfer the user's preference.
use super::*;
use std::collections::BTreeSet;

const SETTINGS: &str = "server-manual-copies.json";

#[derive(Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoConnect {
    manual: BTreeSet<String>,
    #[serde(skip)]
    revision: Option<[u8; 32]>,
}

fn key(path: &Path) -> String {
    use std::fmt::Write;
    let digest = Sha256::digest(identity(path).as_os_str().as_encoded_bytes());
    let mut name = String::with_capacity(64);
    for byte in digest {
        write!(name, "{byte:02x}").unwrap();
    }
    name
}

impl AutoConnect {
    pub fn load(dir: &Path) -> Result<Self> {
        let d = Directory::root(dir).map_err(|_| Error::Settings)?;
        let raw = match d.bytes(SETTINGS.as_ref(), LIMIT) {
            Ok(raw) => raw,
            Err(MISSING) => return Ok(Self::default()),
            Err(_) => return Err(Error::Settings),
        };
        let mut policy: Self = serde_json::from_slice(&raw).map_err(|_| Error::Settings)?;
        if policy.manual.iter().any(|id| !valid_id(id)) {
            return Err(Error::Settings);
        }
        policy.revision = Some(Sha256::digest(&raw).into());
        Ok(policy)
    }

    pub fn enabled(&self, path: &Path) -> bool {
        self.manual.is_empty() || !self.manual.contains(&key(path))
    }

    pub fn set(&mut self, dir: &Path, link: &Link, enabled: bool) -> Result<()> {
        if link.pending || !registry(dir)?.0.contains(link) {
            return Err(Error::Changed);
        }
        let mut next = Self {
            manual: self.manual.clone(),
            revision: None,
        };
        if enabled {
            next.manual.remove(&key(link.path()));
        } else {
            next.manual.insert(key(link.path()));
        }
        let bytes = serde_json::to_vec(&next).map_err(|_| Error::Settings)?;
        atomic_file::write_limited(&dir.join(SETTINGS), &bytes, self.revision, LIMIT)
            .map_err(|_| Error::Settings)?;
        next.revision = Some(Sha256::digest(&bytes).into());
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_mode_survives_restart_and_copy_reselection() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut link = Link {
            path: dir.join("one/Videron.space"),
            origin: "https://example.test".into(),
            pin: "a".repeat(64),
            project: "c".repeat(64),
            lineage: "d".repeat(64),
            encrypted: false,
            paused: false,
            pending: false,
            protected_lineage: None,
        };
        let register = |link: &Link| {
            std::fs::write(dir.join(FILE), serde_json::to_vec(&[link]).unwrap()).unwrap()
        };
        register(&link);
        let mut policy = AutoConnect::load(dir).unwrap();
        let mut stale = AutoConnect::load(dir).unwrap();
        let first = link.path.clone();
        assert!(policy.enabled(&first));
        policy.set(dir, &link, false).unwrap();
        assert!(stale.set(dir, &link, true).is_err());
        let mut policy = AutoConnect::load(dir).unwrap();
        assert!(!policy.enabled(&first));
        link.path = dir.join("two/Videron.space");
        assert!(policy.set(dir, &link, false).is_err());
        register(&link);
        assert!(policy.enabled(link.path()));
        policy.set(dir, &link, false).unwrap();
        link.path = first;
        register(&link);
        policy.set(dir, &link, true).unwrap();
        let policy = AutoConnect::load(dir).unwrap();
        assert!(policy.enabled(link.path()));
        assert!(!policy.enabled(&dir.join("two/Videron.space")));
        std::fs::write(dir.join(SETTINGS), br#"{"manual":["broken"]}"#).unwrap();
        assert!(AutoConnect::load(dir).is_err());
    }
}
