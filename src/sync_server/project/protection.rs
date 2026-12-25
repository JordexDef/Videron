//! Replace a synchronized plaintext graph in one server transaction and then
//! switch the local working copy. Recovery never sends a stale plaintext PUT.
use super::*;
use crate::{storage::OpenFile, vault};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtectionPolicy {
    pub managed: bool,
    pub count: usize,
    /// Another client already protected this lineage. Only the local folder
    /// should be converted, with the password for the verified new graph.
    pub adopt: bool,
}

impl Link {
    /// Disconnected, paused and incomplete bindings must not silently become
    /// unconnected spaces when the user requests in-place encryption.
    pub fn bound(dir: &Path, store: &Store) -> Result<bool> {
        let path = identity(store.path());
        Ok(registry(dir)?.0.iter().any(|l| identity(l.path()) == path))
    }

    fn replace_binding(&self, dir: &Path, next: &Self) -> Result<()> {
        let (mut list, digest) = registry(dir)?;
        let slot = list.iter_mut().find(|l| *l == self).ok_or(Error::Changed)?;
        *slot = next.clone();
        Self::write(dir, &list, digest)
    }

    // A prior invocation already confirmed the server commit. The provider
    // must not roll back to the old plaintext state or a different graph
    // between that receipt and the local compare-and-swap.
    pub(super) fn check_transition(&self, lineage: &str, previous: &str) -> Result<()> {
        if self
            .protected_lineage
            .as_deref()
            .is_some_and(|id| id != lineage || self.lineage != previous)
        {
            return Err(Error::Space);
        }
        Ok(())
    }

    fn migrated(&self, store: &Store) -> Result<Self> {
        if store.path() != self.path()
            || !store.encrypted()
            || self.protected_lineage.is_none()
            || self.protected_lineage.as_deref() != store.server_lineage()
        {
            return Err(Error::Space);
        }
        let mut next = self.clone();
        next.lineage = next.protected_lineage.take().ok_or(Error::Space)?;
        next.encrypted = true;
        Ok(next)
    }

    /// The reserved lineage authorizes no network writes. Only the unlocked
    /// encrypted file at this exact path can finish a torn metadata switch.
    pub(super) fn recover_protection(self, dir: &Path, store: &Store) -> Result<Self> {
        if self.matches(store) {
            return Ok(self);
        }
        let next = self.migrated(store)?;
        self.replace_binding(dir, &next)?;
        Ok(next)
    }

    /// Reopen the previous working copy instead of downloading a new folder
    /// over unsent edits. Do not assign the new lineage until it authenticates.
    pub(super) fn reopen_protected(&self, dir: &Path, index: &Manifest) -> Result<Self> {
        let profile = local(Profile::load_in(dir))?;
        let path = local(profile.checked_file(self.path()))?;
        let raw = zeroize::Zeroizing::new(local(atomic_file::read(&path))?);
        if Store::server_protection(&raw).map_err(|_| Error::Corrupt)? {
            if self.protected_lineage.as_deref() != Some(index.lineage.as_str()) {
                return Err(Error::WrongFolder);
            }
        } else if profile.was_encrypted(&path)
            || !self.matches(&local(Store::open(&path, None))?.store)
        {
            return Err(Error::WrongFolder);
        }
        if !self.paused {
            return Ok(self.clone());
        }
        let mut next = self.clone();
        next.paused = false;
        self.replace_binding(dir, &next)?;
        Ok(next)
    }
}

impl Project {
    fn check_binding(&self, link: &Link, store: &Store) -> Result<()> {
        self.cancel.check()?;
        if link.project != self.id
            || !link.same_server(&self.access)
            || link.pending
            || link.paused
            || link.encrypted
            || !link.matches(store)
        {
            return Err(Error::Space);
        }
        if Link::for_store(&self.dir, &self.access, store)?.as_ref() != Some(link) {
            return Err(Error::Changed);
        }
        working::no_pending(store.path())?;
        Ok(())
    }

    fn check_policy(
        &self,
        link: &Link,
        store: &Store,
    ) -> Result<(Remote, Manifest, ProtectionPolicy)> {
        self.check_binding(link, store)?;
        let remote = self.remote()?;
        let index = remote.manifest(None)?;
        link.check_transition(&index.lineage, &index.previous_lineage)?;
        let adopt = link.lineage == index.previous_lineage;
        if index.main.is_empty()
            || !adopt && (index.lineage != link.lineage || !index.previous_lineage.is_empty())
        {
            return Err(Error::Space);
        }
        let policy = remote.protection_policy(adopt)?;
        self.cancel.check()?;
        Ok((remote, index, policy))
    }

    /// Ask before showing any password fields. A fresh request in protect()
    /// rechecks both the direction and the confirmed number of backups.
    pub fn protection_policy(&self, link: &Link, store: &Store) -> Result<ProtectionPolicy> {
        self.check_policy(link, store).map(|(_, _, policy)| policy)
    }

    pub fn protect(
        &self,
        link: &Link,
        store: &Store,
        password: &str,
        policy: ProtectionPolicy,
        report: impl Fn(&'static str),
    ) -> Result<(Link, OpenFile, bool)> {
        report("Проверяю рабочую копию и резервные копии…");
        let (remote, index, actual) = self.check_policy(link, store)?;
        if actual.adopt != policy.adopt {
            return Err(if actual.adopt {
                Error::Protected
            } else {
                Error::Changed
            });
        }
        if !actual.adopt && actual != policy {
            return Err(Error::BackupPolicy);
        }
        report("Сверяю историю и вложения…");
        self.cancel.state.done.store(0, Ordering::Relaxed);
        self.cancel
            .state
            .total
            .store(index.files.len(), Ordering::Relaxed);
        let temp;
        let stage = if actual.adopt {
            temp = staging(&self.dir)?;
            let path = temp.path().join("Videron.space");
            self.download_protected(&remote, &index, &path)?;
            report("Проверяю пароль и шифрую локальные правки…");
            store.adopt_protection(password, &path)
        } else {
            // In particular, never exchange() here. Local-only edits must not
            // be uploaded in the clear just before encryption.
            let source = local(store.server_files())?;
            self.pull_for_protection(&source, store, &remote, &index)?;
            report("Шифрую пространство, историю и вложения…");
            store.prepare_protection(password)
        }
        .map_err(|e| match e {
            vault::PASSWORD | vault::WEAK => Error::ProtectionPassword,
            crate::legacy_history::CHANGED => Error::Changed,
            _ => Error::Local,
        })?;
        report("Проверяю зашифрованную копию…");
        self.check_binding(link, store)?;
        stage.verify_source().map_err(|_| Error::Changed)?;
        let staged = stage.staged();
        let lineage = staged.server_lineage().ok_or(Error::Corrupt)?;
        if !staged.encrypted()
            || !valid_id(lineage)
            || lineage == link.lineage
            || actual.adopt && lineage != index.lineage
        {
            return Err(Error::Corrupt);
        }
        if !actual.adopt {
            report("Передаю зашифрованную историю…");
            remote.replace_plaintext(&index, staged, policy, &|done, total| {
                self.cancel.check()?;
                self.cancel.state.done.store(done, Ordering::Relaxed);
                self.cancel.state.total.store(total, Ordering::Relaxed);
                if done == total && policy.count > 0 {
                    report("Сервер шифрует резервные копии…");
                }
                Ok(())
            })?;
        } else {
            self.cancel.check()?;
        }
        // Once the server committed, cancellation cannot roll it back. A
        // failed local switch always re-enters via the adoption path.
        report("Обновляю рабочую папку…");
        let mut reserved = link.clone();
        reserved.protected_lineage = Some(lineage.into());
        link.replace_binding(&self.dir, &reserved)
            .map_err(|_| Error::ProtectionPending)?;
        // commit verifies the full source again under the write lease.
        // On failure keep the reservation. Retry must adopt, never upload.
        let (file, cleanup) = stage
            .commit(&self.dir)
            .map_err(|_| Error::ProtectionPending)?;
        let next = reserved
            .migrated(&file.store)
            .map_err(|_| Error::ProtectionPending)?;
        let pending = reserved.replace_binding(&self.dir, &next).is_err();
        Ok((next, file, cleanup || pending))
    }

    fn pull_for_protection(
        &self,
        files: &ServerFiles,
        store: &Store,
        remote: &Remote,
        index: &Manifest,
    ) -> Result<()> {
        let present: HashSet<_> = local(files.list())?.into_iter().collect();
        // Ordered paths put objects before revisions. Verify the exact remote
        // and existing bytes, even if an object is currently unattached.
        for (path, digest) in &index.files {
            self.cancel.check()?;
            if present.contains(path) {
                let bytes = local(files.read(path))?;
                if !super::super::remote::digest_matches(&bytes, digest) {
                    return Err(Error::Corrupt);
                }
            } else {
                let bytes = remote.download(path, digest)?;
                files.put(path, &bytes).map_err(|_| Error::Corrupt)?;
            }
            self.cancel.state.done.fetch_add(1, Ordering::Relaxed);
        }
        self.cancel.check()?;
        let main = remote.download("", &index.main)?;
        store
            .include_protection_bootstrap(&main)
            .map_err(|_| Error::Corrupt)?;
        files.current().map_err(|_| Error::Changed)
    }

    fn download_protected(&self, remote: &Remote, index: &Manifest, path: &Path) -> Result<()> {
        let main = remote.download("", &index.main)?;
        if !Store::server_protection(&main).map_err(|_| Error::Corrupt)? {
            return Err(Error::Corrupt);
        }
        local(stage_file(path, &index.lineage, "", &main))?;
        drop(main);
        let records: Vec<_> = index.files.iter().collect();
        let boundary = records.partition_point(|(p, _)| p.contains("/objects/"));
        for chunk in [&records[..boundary], &records[boundary..]] {
            self.batch(remote, chunk.len(), |r, i| {
                let (name, digest) = chunk[i];
                let data = r.download(name, digest)?;
                self.cancel.check()?;
                local(stage_file(path, &index.lineage, name, &data))
            })?;
        }
        self.cancel.check()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_reserved_encrypted_lineage_finishes_an_interrupted_switch() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        let target = tempfile::tempdir().unwrap();
        let path = target.path().join("Videron.space");
        let file = Store::create_workspace(&path, "Test", Some("test-password")).unwrap();
        let store = &file.store;
        let old = Link {
            path,
            origin: "https://localhost:443".into(),
            pin: "1".repeat(64),
            project: String::new(),
            lineage: "a".repeat(64),
            encrypted: false,
            pending: false,
            paused: false,
            protected_lineage: Some("b".repeat(64)),
        };
        Link::write(profile, std::slice::from_ref(&old), None).unwrap();
        assert_eq!(
            old.clone().recover_protection(profile, store),
            Err(Error::Space)
        );
        let mut reserved = old.clone();
        reserved.protected_lineage = Some(store.server_lineage().unwrap().into());
        old.replace_binding(profile, &reserved).unwrap();
        let recovered = registry(profile).unwrap().0.remove(0);
        let lineage = store.server_lineage().unwrap();
        assert_eq!(
            recovered.check_transition(&old.lineage, ""),
            Err(Error::Space)
        );
        assert_eq!(
            recovered.check_transition(&"c".repeat(64), &old.lineage),
            Err(Error::Space)
        );
        assert_eq!(recovered.check_transition(lineage, ""), Err(Error::Space));
        assert_eq!(recovered.check_transition(lineage, &old.lineage), Ok(()));
        let mut downgrade = recovered.clone();
        downgrade.protected_lineage = None;
        assert_eq!(
            downgrade.register(profile, Some(&recovered)),
            Err(Error::Space)
        );
        let next = reserved.clone().recover_protection(profile, store).unwrap();
        assert!(next.matches(store));
        assert!(next.protected_lineage.is_none());
        assert_eq!(registry(profile).unwrap().0, vec![next]);
        assert_eq!(
            reserved.recover_protection(profile, store),
            Err(Error::Changed)
        );
    }
}
