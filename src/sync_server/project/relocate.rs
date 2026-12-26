//! Offline switch of a saved working folder. The source remains a complete,
//! unregistered safety copy. Neither the server nor the credential store is
//! involved in moving a binding.
use super::*;
use crate::{
    legacy_history::{
        protection::{remove_copy, remove_empty},
        window,
    },
    recovery_file::Journal,
    storage::OpenFile,
};
use working::{HISTORY, MAIN};

/// Relocate the active, saved Videron.space into an existing empty folder.
/// The returned binding can be paused. A fresh exchange must acknowledge
/// the new path before the UI can report delivery.
pub fn relocate(
    profile: &mut Profile,
    store: &Store,
    layout: &Layout,
    folder: &Path,
    cancel: &Cancel,
) -> Result<(OpenFile, Option<Link>)> {
    cancel.check()?;
    if store.changed(layout) {
        return Err(Error::Changed);
    }
    let source = store.path();
    if !store.shared_folder()
        || source.file_name().is_none_or(|s| s != MAIN)
        || profile.active() != source
        || local(profile.resolve(source))? != source
        || profile.was_encrypted(source) && !store.encrypted()
    {
        return Err(Error::WrongFolder);
    }
    let dir = profile
        .personal()
        .parent()
        .ok_or(Error::Settings)?
        .to_owned();
    let original = source.parent().ok_or(Error::WrongFolder)?;
    let target = Selection::check(&dir, folder)?.empty()?;
    if identity(&target).starts_with(identity(original)) {
        return Err(Error::WrongFolder);
    }
    let switch = Binding::plan(&dir, store, Some(&target))?;
    let _root = local(Directory::root(original))?;
    let _lease = local(Journal::new(source))?
        .try_lease()
        .map_err(|_| Error::Changed)?;
    clean(store, &dir)?;
    let files = store.server_files().map_err(|_| Error::Changed)?;
    let mut stage = Staged::new(&dir, Some(target.clone()))?;
    let history = History::collect(&files, store.server_head(), Some(&stage.path()), cancel)?;
    let _index = profile.lock_index().map_err(|_| Error::Changed)?;
    switch.check(&dir)?;
    clean(store, &dir)?;
    let main = files.main().map_err(|_| Error::Changed)?;
    if !history.matches(&files)? {
        return Err(Error::Changed);
    }
    cancel.check()?;

    let mut installed = false;
    let mut linked = false;
    let mut prepared = false;
    let result = (|| {
        stage.install(&dir, files.lineage(), &main)?;
        installed = true;
        drop(main);
        let _target_lease = local(Journal::new(&target))?
            .try_lease()
            .map_err(|_| Error::Changed)?;
        let opened = local(files.open_relocated(&target))?;
        let moved = local(opened.store.server_files())?;
        history.verify(&files, &moved, cancel)?;
        clean(store, &dir)?;
        clean(&opened.store, &dir)?;
        cancel.check()?;
        if switch.link.is_some() {
            profile
                .prepare_relocation(
                    &target,
                    store.encrypted(),
                    switch.after.ok_or(Error::Settings)?,
                )
                .map_err(|_| Error::Settings)?;
            prepared = true;
        }
        switch.publish(&dir)?;
        linked = true;
        #[cfg(test)]
        tests::after_binding();
        // The last check runs inside the same compare-and-publish lock as
        // registry writes. An unlinked project must still be unlinked here.
        profile
            .relocate_locked(source, &target, store.encrypted(), &|| {
                if cancel.stopped()
                    || registry(&dir)
                        .map_err(|_| crate::legacy_history::CHANGED)?
                        .1
                        != switch.after
                {
                    return Err(crate::legacy_history::CHANGED);
                }
                for copy in [&files, &moved] {
                    if !history
                        .matches_window(copy)
                        .map_err(|_| crate::legacy_history::CHANGED)?
                    {
                        return Err(crate::legacy_history::CHANGED);
                    }
                }
                files.current()?;
                moved.current()
            })
            .map_err(|_| {
                if cancel.stopped() {
                    Error::Cancelled
                } else {
                    Error::Changed
                }
            })?;
        Ok(opened)
    })();
    match result {
        Ok(opened) => Ok((opened, switch.link)),
        Err(error) => {
            // Never undo a concurrent registry edit, nor remove a copy
            // that another writer has already bound or modified.
            if linked {
                switch.rollback(&dir)?;
            }
            if prepared {
                profile.abort_relocation().map_err(|_| Error::Settings)?;
            }
            if (installed || stage.installed_history)
                && registry(&dir)?
                    .0
                    .iter()
                    .all(|l| identity(l.path()) != identity(&target))
            {
                let _ = history.rollback(&target, store, installed, stage.installed_history);
            }
            Err(error)
        }
    }
}

pub(crate) fn relocation_committed(
    dir: &Path,
    target: &Path,
    encrypted: bool,
    expected: [u8; 32],
) -> Result<bool> {
    let (list, digest) = registry(dir)?;
    Ok(digest == Some(expected)
        && list.iter().any(|l| {
            l.path == target
                && l.encrypted == encrypted
                && !l.pending
                && l.protected_lineage.is_none()
        }))
}

pub(super) fn clean(store: &Store, dir: &Path) -> Result<()> {
    if store.protection_pending(dir) {
        return Err(Error::ProtectionPending);
    }
    store
        .check_protection_recovery()
        .map_err(|_| Error::Changed)
}

/// Keep the exact preimage, including formatting and omitted default fields,
/// for an ordinary failed catalog write. A paused link must remain paused.
pub(super) struct Binding {
    pub(super) link: Option<Link>,
    before: Option<Vec<u8>>,
    replacement: Option<Vec<u8>>,
    pub(super) after: Option<[u8; 32]>,
}

impl Binding {
    /// A target replaces the registered path. Removal unbinds that
    /// particular copy and leaves every other project alone.
    pub(super) fn plan(dir: &Path, store: &Store, target: Option<&Path>) -> Result<Self> {
        let (mut list, before) = read_registry(dir)?;
        if let Some(target) = target
            && list.iter().any(|l| identity(l.path()) == identity(target))
        {
            return Err(Error::WrongFolder);
        }
        let mut link = None;
        if let Some(slot) = list
            .iter()
            .position(|l| identity(l.path()) == identity(store.path()))
        {
            let old = &mut list[slot];
            if old.protected_lineage.is_some() {
                return Err(Error::ProtectionPending);
            }
            if old.pending || !old.matches(store) {
                return Err(Error::Space);
            }
            link = Some(if let Some(target) = target {
                old.path = target.to_owned();
                old.clone()
            } else {
                list.remove(slot)
            });
        }
        let replacement = link
            .as_ref()
            .map(|_| serde_json::to_vec(&list))
            .transpose()
            .map_err(|_| Error::Settings)?;
        let after = replacement
            .as_ref()
            .or(before.as_ref())
            .map(|b| Sha256::digest(b).into());
        Ok(Self {
            link,
            before,
            replacement,
            after,
        })
    }

    pub(super) fn check(&self, dir: &Path) -> Result<()> {
        if read_registry(dir)?.1 != self.before {
            return Err(Error::Changed);
        }
        Ok(())
    }

    pub(super) fn publish(&self, dir: &Path) -> Result<()> {
        if let Some(bytes) = &self.replacement {
            let expected = self.before.as_ref().map(|b| Sha256::digest(b).into());
            atomic_file::write_limited(&dir.join(FILE), bytes, expected, LIMIT)
                .map_err(|_| Error::Changed)?;
        }
        Ok(())
    }

    pub(super) fn rollback(&self, dir: &Path) -> Result<()> {
        if let (Some(raw), Some(_)) = (&self.before, &self.replacement) {
            atomic_file::write_limited(&dir.join(FILE), raw, self.after, LIMIT)
                .map_err(|_| Error::Settings)?;
        }
        Ok(())
    }
}

pub(super) struct History {
    names: Vec<String>,
    digests: Vec<[u8; 32]>,
    window: Option<[u8; 32]>,
}

impl History {
    /// Authenticate this exact inventory before switching or removing
    /// a working copy. A relocation also stages the verified bytes.
    pub(super) fn collect(
        files: &ServerFiles,
        head: Option<&str>,
        stage: Option<&Path>,
        cancel: &Cancel,
    ) -> Result<Self> {
        let before = working::window_digest(files.path(), files.lineage())?;
        let names = local(files.list())?;
        let mut digests = Vec::with_capacity(names.len());
        cancel.state.total.store(names.len() * 2, Ordering::Relaxed);
        for name in names.iter().rev() {
            cancel.check()?;
            let raw = files.read(name).map_err(|_| Error::Corrupt)?;
            if let Some(path) = stage {
                local(stage_file(path, files.lineage(), name, &raw))?;
            }
            digests.push(Sha256::digest(&raw).into());
            cancel.state.done.fetch_add(1, Ordering::Relaxed);
        }
        digests.reverse();
        cancel.check()?;
        let window = working::copy_window(files.path(), stage, files.lineage())?;
        if window != before {
            return Err(Error::Changed);
        }
        if window.is_some()
            || head.is_some()
            || names.iter().any(|name| name.contains("/revisions/"))
        {
            let checked = files
                .verify_staged_history(stage.unwrap_or(files.path()), head, &|| cancel.stopped());
            cancel.check()?;
            checked.map_err(|_| Error::Corrupt)?;
        }
        Ok(Self {
            names,
            digests,
            window,
        })
    }

    fn matches_window(&self, files: &ServerFiles) -> Result<bool> {
        Ok(working::window_digest(files.path(), files.lineage())? == self.window)
    }

    pub(super) fn matches(&self, files: &ServerFiles) -> Result<bool> {
        Ok(
            files.list().map_err(|_| Error::Changed)? == self.names
                && self.matches_window(files)?,
        )
    }

    fn verify(&self, source: &ServerFiles, target: &ServerFiles, cancel: &Cancel) -> Result<()> {
        for (name, digest) in self.names.iter().zip(&self.digests) {
            for files in [source, target] {
                cancel.check()?;
                let bytes = files.read(name).map_err(|_| Error::Changed)?;
                if <[u8; 32]>::from(Sha256::digest(&bytes)) != *digest {
                    return Err(Error::Changed);
                }
            }
            cancel.state.done.fetch_add(1, Ordering::Relaxed);
        }
        for files in [source, target] {
            if !self.matches(files)? {
                return Err(Error::Changed);
            }
        }
        Ok(())
    }

    fn rollback(&self, path: &Path, store: &Store, main: bool, history: bool) -> Result<()> {
        let parent = local(Directory::root(path.parent().ok_or(Error::Local)?))?;
        if main {
            let journal = local(Journal::new(path))?;
            let _lease = local(journal.try_lease())?;
            working::no_pending(path)?;
            local(remove_copy(&parent, MAIN, &store.server_version()))?;
        }
        if history {
            let lineage = store.server_lineage().ok_or(Error::Space)?;
            self.erase(&parent, lineage)?;
        }
        Ok(())
    }

    /// Never remove a folder recursively. Ignore all foreign filenames and
    /// preserve even a known filename if its bytes changed after validation.
    pub(super) fn erase(&self, parent: &Directory, lineage: &str) -> Result<()> {
        if self.names.is_empty() {
            return Ok(());
        }
        let root = local(parent.child(HISTORY))?;
        let graph = local(root.child(lineage))?;
        if let Some(digest) = &self.window {
            local(remove_copy(&graph, window::NAME, digest))?;
        }
        for kind in ["revisions", "objects"] {
            let prefix = format!("{HISTORY}/{lineage}/{kind}/");
            if !self.names.iter().any(|name| name.starts_with(&prefix)) {
                continue;
            }
            let dir = local(graph.child(kind))?;
            for (name, digest) in self.names.iter().zip(&self.digests) {
                if let Some(file) = name.strip_prefix(&prefix) {
                    local(remove_copy(&dir, file, digest))?;
                }
            }
            drop(dir);
            remove_empty(&graph, kind);
        }
        drop(graph);
        remove_empty(&root, lineage);
        drop(root);
        remove_empty(parent, HISTORY);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
