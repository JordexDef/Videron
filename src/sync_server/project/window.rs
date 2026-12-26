//! Maintenance is a compare-and-swap on a verified, single-tip inventory.
//! Offline replicas retain their own merge base until they have reconciled.
use super::*;
use crate::{
    legacy_history::window::{Ledger, Window},
    recovery_file::Journal,
};
use std::collections::BTreeMap;

fn rid(name: &str) -> Option<&str> {
    name.split_once("/revisions/")?.1.strip_suffix(".json")
}
fn oid(name: &str) -> Option<&str> {
    name.split_once("/objects/")?.1.strip_suffix(".json")
}

pub(super) fn stage_window(remote: &Remote, index: &Manifest, path: &Path) -> Result<()> {
    let old = local(Window::load(path, &index.lineage))?;
    if let Some(window) = remote.read_window(index, old)? {
        local(window.save(path))?;
    }
    Ok(())
}

pub(super) struct ExchangeWindow<'a> {
    pub ledger: &'a mut Ledger,
    pub window: Option<Window>,
    pub waiting: bool,
}

impl<'a> ExchangeWindow<'a> {
    pub fn open(
        remote: &Remote,
        index: &Manifest,
        files: &ServerFiles,
        ledger: &'a mut Ledger,
    ) -> Result<Self> {
        let old = local(Window::load(files.path(), files.lineage()))?;
        let window = remote.read_window(index, old)?;
        if let Some(w) = &window {
            if index
                .files
                .keys()
                .filter_map(|p| rid(p))
                .any(|id| w.retired.contains_key(id))
            {
                return Err(Error::Corrupt);
            }
            local(w.save(files.path()))?;
        }
        Ok(Self {
            ledger,
            window,
            waiting: false,
        })
    }

    pub fn outgoing<'p>(
        &mut self,
        project: &Project,
        index: &Manifest,
        files: &ServerFiles,
        paths: &'p [String],
        head: Option<&str>,
    ) -> Result<Vec<&'p String>> {
        let missing = paths.iter().rev().filter(|p| !index.files.contains_key(*p));
        let Some(window) = &self.window else {
            return Ok(missing.collect());
        };
        let revisions: HashSet<_> = missing
            .clone()
            .filter_map(|p| rid(p))
            .filter(|id| !window.retired.contains_key(*id))
            .collect();
        if revisions.is_empty() {
            return Ok(Vec::new());
        }
        // Never send an offline branch as an independent tip when its base
        // has already expired. Only this device still has the base snapshot.
        // Pull first, use the normal three-way merge and publish its result.
        local(files.inspect_history(self.ledger, &revisions, &|| project.cancel.stopped()))?;
        let active = index.files.keys().filter_map(|p| rid(p)).collect();
        if !head.is_some_and(|h| self.ledger.intersects(h, &active)) {
            self.waiting = true;
            return Ok(Vec::new());
        }
        let needed = local(self.ledger.refs(&revisions))?;
        Ok(missing
            .filter(|p| {
                rid(p).is_some_and(|id| revisions.contains(id))
                    || oid(p).is_some_and(|id| needed.contains(id))
            })
            .collect())
    }

    pub fn maintain(
        &mut self,
        project: &Project,
        remote: &Remote,
        index: &mut Manifest,
        files: &ServerFiles,
        head: &str,
    ) -> Result<()> {
        if self.waiting || !index.windows {
            return Ok(());
        }
        if self.window.as_ref().map_or("", |w| w.version.as_str()) != index.window {
            self.window = remote.read_window(index, self.window.take())?;
            if let Some(w) = &self.window {
                local(w.save(files.path()))?;
            }
        }
        let ids: HashSet<_> = index.files.keys().filter_map(|p| rid(p)).collect();
        if !ids.contains(head) {
            return Ok(());
        }
        let needs_cut = ids.len() > Store::HISTORY_DEPTH && project.access.can_edit_catalog();
        if !needs_cut && self.window.is_none() {
            return Ok(());
        }
        let names = local(files.list())?;
        let physical: HashSet<_> = names.iter().filter_map(|p| rid(p)).collect();
        if !ids.is_subset(&physical) {
            return Err(Error::Changed);
        }
        let extras: HashSet<_> = physical.difference(&ids).copied().collect();
        if !needs_cut && extras.is_empty() {
            return Ok(());
        }
        if !extras.iter().all(|id| {
            self.window
                .as_ref()
                .is_some_and(|w| w.retired.contains_key(*id))
        }) {
            return Ok(());
        }
        local(files.inspect_history(self.ledger, &physical, &|| project.cancel.stopped()))?;
        project.cancel.check()?;
        if needs_cut {
            let Some(cut) =
                local(
                    self.ledger
                        .plan(&ids, self.window.as_ref(), head, Store::HISTORY_DEPTH),
                )?
            else {
                return Ok(());
            };
            // No deletion while a fragment or any other referenced object
            // is missing on the server. Unclaimed uploads are left intact.
            let contents: HashSet<_> = index.files.keys().filter_map(|p| oid(p)).collect();
            if local(self.ledger.refs(&ids))?
                .iter()
                .any(|id| !contents.contains(id.as_str()))
            {
                return Err(Error::Corrupt);
            }
            files.current().map_err(|_| Error::Changed)?;
            working::no_pending(files.path())?;
            project.cancel.check()?;
            remote.trim(index, head, &cut)?;
            let w = self.window.get_or_insert_with(|| Window {
                lineage: index.lineage.clone(),
                version: String::new(),
                retired: BTreeMap::new(),
            });
            w.version.clone_from(&index.window);
            w.retired.extend(cut.retire);
            local(w.save(files.path()))?;
        }
        let Some(w) = &self.window else {
            return Ok(());
        };
        let kept: HashSet<_> = index.files.keys().filter_map(|p| rid(p)).collect();
        if !self.ledger.complete(head, &kept, w) {
            return Ok(());
        }
        let gone = physical.difference(&kept).copied().collect();
        let local_cut = local(self.ledger.difference(&gone, &kept))?;
        if local_cut
            .retire
            .iter()
            .any(|(id, ps)| w.retired.get(id) != Some(ps))
        {
            return Err(Error::Corrupt);
        }
        // The metadata must be durable first. In a crash a leftover retired
        // file is harmless. Hold the editor lease only during local cleanup.
        let journal = local(Journal::new(files.path()))?;
        let _lease = local(journal.try_lease())?;
        working::no_pending(files.path())?;
        files.current().map_err(|_| Error::Changed)?;
        if local(files.list())? != names
            || local(Window::load(files.path(), files.lineage()))?.as_ref() != Some(w)
        {
            return Err(Error::Changed);
        }
        for id in local_cut.retire.keys() {
            project.cancel.check()?;
            local(files.erase_record("revisions", id))?;
        }
        for id in local_cut.objects {
            project.cancel.check()?;
            if !index.files.contains_key(&format!(
                ".videron-sync/{}/objects/{id}.json",
                files.lineage()
            )) {
                local(files.erase_record("objects", &id))?;
            }
        }
        self.ledger.release(&kept);
        Ok(())
    }
}
