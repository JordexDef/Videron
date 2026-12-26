//! A history cut changes every descendant ID. Publish it only to an empty
//! destination. The source remains available to offline and older clients.
use super::*;

impl Cache {
    pub fn rolling_history(&self, link: &Link) -> bool {
        self.latest
            .as_ref()
            .is_some_and(|(bound, m)| bound == link && m.windows)
    }
    /// Updated on the exchange worker, never scan a folder during rendering.
    pub fn versions(&self, link: &Link) -> Option<usize> {
        let (bound, _) = self.latest.as_ref()?;
        (bound == link).then_some(self.versions)
    }
}

impl Project {
    /// Start a new, bounded generation of an already synchronized project.
    /// This must be an explicit action: ordinary "current notes" forks must
    /// never unexpectedly include deleted or previously private content.
    pub fn publish_recent(
        &self,
        source: &Link,
        store: &Store,
        layout: &Layout,
        folder: Option<&Path>,
    ) -> Result<(Link, Stats)> {
        if self.id == source.id() {
            return Err(Error::Space);
        }
        let (stage, copy) = self.prepare_recent(source, store, layout, folder)?;
        self.publish_source(&copy, Some(stage))
    }

    /// The outer error means no project was reserved. The inner error means
    /// that the new slot must be kept, even after losing a network response.
    pub fn create_recent(
        &self,
        source: &Link,
        store: &Store,
        layout: &Layout,
        folder: Option<&Path>,
        name: &str,
    ) -> Result<Result<(Link, Stats)>> {
        if self.id != source.id() {
            return Err(Error::Space);
        }
        let (stage, copy) = self.prepare_recent(source, store, layout, folder)?;
        self.cancel.check()?;
        let created = self.access.create_project(&self.dir, name)?;
        let dest = Project::new(&self.dir, &self.access, &created.id, self.cancel.clone());
        Ok(dest.publish_source(&copy, Some(stage)))
    }

    fn prepare_recent(
        &self,
        source: &Link,
        store: &Store,
        layout: &Layout,
        folder: Option<&Path>,
    ) -> Result<(Staged, Store)> {
        self.cancel.check()?;
        if !self.access.can_edit_catalog() {
            return Err(Error::Space);
        }
        let target = folder
            .map(|p| Selection::check(&self.dir, p)?.empty())
            .transpose()?;
        let remote = Remote::new(&self.dir, &self.access, source.id())?;
        let files = local(store.server_files())?;
        let check_source = || {
            self.cancel.check()?;
            if !source.matches(store)
                || !source.same_server(&self.access)
                || source.paused
                || source.pending
                || source.protected_lineage.is_some()
                || store.recovered()
                || store.changed(layout)
                || Link::for_store(&self.dir, &self.access, store)?.as_ref() != Some(source)
            {
                return Err(Error::Changed);
            }
            working::no_pending(store.path())?;
            local(files.current())
        };
        check_source()?;
        let index = remote.manifest(None)?;
        let paths = local(files.list())?;
        if index.lineage != source.lineage
            || index.main.is_empty()
            || paths.len() != index.files.len()
            || paths.iter().any(|name| !index.files.contains_key(name))
        {
            return Err(Error::Changed);
        }
        let stage = Staged::new(&self.dir, target)?;
        let copy = store
            .compact_history_copy(&stage.path(), Store::HISTORY_DEPTH)
            .map_err(|_| Error::History)?;
        // An offline peer may have published while the snapshot was built.
        // Leave the original project and all its links untouched in that case.
        check_source()?;
        if remote.manifest_if_changed(&index)?.is_some() {
            return Err(Error::Changed);
        }
        Ok((stage, copy.store))
    }
}
