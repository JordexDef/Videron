//! Non-destructive history maintenance. The caller owns a fresh staging
//! directory. This operation never alters the source or registers a copy.
use super::*;
use legacy_history::{CHANGED, Directory, INVALID, UNSAFE, protection::Inventory};
use std::fs;

#[cfg(test)]
mod tests;

impl Store {
    fn check_history_source(&self, inventory: &Inventory) -> Result<()> {
        self.ensure_current()?;
        self.check_protection_recovery()?;
        if Inventory::read(self.path(), &inventory.lineage)? != *inventory {
            return Err(CHANGED);
        }
        Ok(())
    }

    fn checked_history(&self) -> Result<(Inventory, Value, usize)> {
        self.check_protection_recovery()?;
        let source = self.server_files()?;
        let head = self.server_head().ok_or(INVALID)?;
        let disk = source.main()?;
        let space = match self.key.as_deref() {
            Some(key) => {
                let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&disk);
                parse(&Envelope::parse(bytes, SPACE)?.open(key, "")?)?
            }
            None => protection::unwrap_space(&disk)?,
        };
        self.validate_notes(&space, None)?;
        // A valid graph on disk is insufficient if the working file points
        // at another state or was edited without updating its marker.
        if protection::snapshot(&space, source.lineage(), self.key.as_deref())?.head != head {
            return Err(CHANGED);
        }
        let inventory = Inventory::read(self.path(), source.lineage())?;
        let count = inventory.verify_tip(self.path(), self.key.clone(), head)?;
        self.check_history_source(&inventory)?;
        Ok((inventory, space, count))
    }

    /// Check all records (including fragments), graph edges and the current
    /// working document. A pending edit or a second tip must be resolved first.
    pub fn verify_history(&self) -> Result<usize> {
        self.checked_history().map(|(_, _, count)| count)
    }

    /// Copy at most `keep` revisions including the current one and at most
    /// 64 MiB of serialized manifests. The new project has a fresh identity,
    /// retains all protection, and cannot be merged back into the old history.
    /// The destination must be Videron.space in a separate empty directory.
    pub fn compact_history_copy(&self, destination: &Path, keep: usize) -> Result<OpenFile> {
        let path = legacy_history::checked_path(destination)?;
        if keep == 0 || path.file_name().is_none_or(|name| name != "Videron.space") {
            return Err(INVALID);
        }
        let folder = path.parent().ok_or(UNSAFE)?;
        let _dir = Directory::root(folder)?;
        let parent = canonical_path(folder)?;
        if parent.starts_with(self.identity()?.parent().ok_or(UNSAFE)?) {
            return Err(UNSAFE);
        }
        if fs::read_dir(folder).map_err(|_| UNSAFE)?.next().is_some() {
            return Err(atomic_file::EXISTS);
        }
        let (inventory, mut space, _) = self.checked_history()?;
        let lineage = protection::fresh_lineage()?;
        let mapped = inventory.compact(
            self.path(),
            self.key.clone(),
            self.server_head().ok_or(INVALID)?,
            &path,
            &lineage,
            keep,
        )?;
        space[MARKER] = json!({"lineage":lineage,"head":mapped.head});
        if let Some(parents) = mapped.parents {
            space[MARKER]["parents"] = json!(parents);
        }
        // Recreate the mapped head from the entire original document,
        // including hidden notes. No preview or editor projection is used.
        protection::snapshot(&space, &lineage, self.key.as_deref())?;
        let check = || {
            if canonical_path(folder)? != parent {
                return Err(UNSAFE);
            }
            self.check_history_source(&inventory)
        };
        let copy = Self::publish_copy(&path, self.key.clone(), space, None, check)?;
        if !matches!(copy.history, Some(Ok(_))) || copy.store.server_head() != Some(&mapped.head) {
            return Err(INVALID);
        }
        copy.store.ensure_current()?;
        check()?;
        Ok(copy)
    }
}
