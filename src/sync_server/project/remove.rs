//! Destructive local action. Only a previously opened, saved working copy
//! can authorize deletion. No server request, recursive delete or path drawn
//! from a server response is involved.
use super::*;
use crate::{
    history_write::publish,
    legacy_history::{CHANGED, protection::remove_copy},
    recovery_file::Journal,
};
use relocate::{Binding, History, clean};
use std::cell::Cell;
use working::MAIN;

/// The UI must have switched away from the reviewed copy. Pass the exact
/// binding shown at confirmation (including pause state), or None for an
/// unbound copy. If the file was removed but final history cleanup failed,
/// the path is no longer in profile.external() and the error is returned.
pub fn remove_local(profile: &mut Profile, store: &Store, expected: Option<&Link>) -> Result<()> {
    let path = store.path();
    if !store.shared_folder()
        || path.file_name().is_none_or(|s| s != MAIN)
        || !profile.external().iter().any(|p| p == path)
        || profile.active() == path
        || profile.was_encrypted(path) != store.encrypted()
        || profile.resolve(path).as_deref() != Ok(path)
    {
        return Err(Error::WrongFolder);
    }
    let dir = profile
        .personal()
        .parent()
        .ok_or(Error::Settings)?
        .to_owned();
    let parent = local(Directory::root(path.parent().ok_or(Error::WrongFolder)?))?;
    let _lease = local(Journal::new(path))?
        .try_lease()
        .map_err(|_| Error::Changed)?;
    clean(store, &dir)?;
    let binding = Binding::plan(&dir, store, None)?;
    if binding.link.as_ref() != expected {
        return Err(Error::Changed);
    }
    let files = store.server_files().map_err(|_| Error::Changed)?;
    let history = History::collect(&files, store.server_head(), None, &Cancel::default())?;

    // Fail before detaching anything on an unavailable, stale or incomplete
    // copy. Keep the sealed file bytes for a no-clobber rollback if the OS
    // refuses the final catalog rename. No history is touched before that.
    let _index = profile.lock_index().map_err(|_| Error::Changed)?;
    binding.check(&dir)?;
    clean(store, &dir)?;
    let main = files.main().map_err(|_| Error::Changed)?;
    if files.list().map_err(|_| Error::Changed)? != history.names {
        return Err(Error::Changed);
    }
    binding.publish(&dir)?;
    #[cfg(test)]
    tests::after_detach();
    let removed = Cell::new(false);
    let commit = profile.remove_inactive_locked(path, &|| {
        // This runs under the same publication lock as registry writes.
        if registry(&dir).map_err(|_| CHANGED)?.1 != binding.after
            || store.protection_pending(&dir)
            || files.list()? != history.names
        {
            return Err(CHANGED);
        }
        store.check_protection_recovery()?;
        remove_copy(&parent, MAIN, &store.server_version())?;
        removed.set(true);
        Ok(())
    });
    if commit.is_err() {
        if removed.get() {
            publish(&parent, MAIN, &main).map_err(|_| Error::Local)?;
        }
        binding.rollback(&dir)?;
        return Err(Error::Changed);
    }
    drop(main);
    drop(_index);
    profile.forget_cameras(path);
    super::detached::forget(&dir, path);

    // From here on interruption can leave orphaned history but must never
    // resurrect a binding or leave a registered file with only half its data.
    if !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        return Err(Error::Local);
    }
    history.erase(&parent, files.lineage())
}

#[cfg(test)]
mod tests;
