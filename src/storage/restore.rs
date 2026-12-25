//! Restore a server snapshot into a caller-owned, empty staging directory.
//! Only the caller may register the directory, after transport verification.
use super::*;
use legacy_history::{
    CHANGED, Directory, INVALID, UNSAFE, protection::verify_backup_marker, restore::Stage,
};
use std::io::Read;

#[cfg(test)]
mod tests;

impl Store {
    pub(super) fn verify_backup_marker(&self, previous: &str) -> Result<()> {
        verify_backup_marker(
            self.path(),
            self.key.clone().ok_or(INVALID)?,
            self.lineage().ok_or(INVALID)?,
            previous,
        )
    }

    /// Restored history, the current main and every encrypted note keep their
    /// original keys. Only the workspace lineage and the new name change.
    pub fn restore_backup(
        &self,
        target: &Path,
        name: &str,
        format: &str,
        reader: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<OpenFile> {
        let name = name.trim();
        if !crate::sync_server::Project::valid_name(name) {
            return Err("Укажите название пространства до 80 символов");
        }
        if cancelled() {
            return Err(CHANGED);
        }
        let _dir = Directory::root(target)?;
        if std::fs::read_dir(target)
            .map_err(|_| UNSAFE)?
            .next()
            .is_some()
        {
            return Err(atomic_file::EXISTS);
        }
        let source = self.server_files()?;
        if self.key.is_some() {
            source.authenticated_main()?;
        }
        let from_vdb = format == "vdb";
        let mut stage = None;
        let mut main = None;
        backup_stream::visit(
            self,
            format,
            reader,
            cancelled,
            &mut |lineage, filename, record| {
                let staged = match &mut stage {
                    Some(staged) => staged,
                    None => stage.insert(Stage::new(
                        target,
                        lineage,
                        self.key.clone(),
                        from_vdb,
                        cancelled,
                    )?),
                };
                // The archive reader fixes one validated lineage for the stream.
                if let Some(id) = filename.strip_prefix("main-") {
                    if id != lineage || main.is_some() {
                        return Err(INVALID);
                    }
                    let source_key = if from_vdb { None } else { self.key.as_deref() };
                    let space = match source_key {
                        Some(key) => parse(&Envelope::parse(record, SPACE)?.open(key, "")?)?,
                        None => protection::unwrap_space(record)?,
                    };
                    main = Some(protection::snapshot(&space, lineage, source_key)?);
                    Ok(())
                } else {
                    staged.push(filename, record)
                }
            },
        )?;
        let mut stage = stage.ok_or(INVALID)?;
        let head = stage.bootstrap(main.ok_or(INVALID)?)?;
        let path = target.join("Videron.space");
        let lineage = protection::fresh_lineage()?;
        let (tip, payload) = stage.rewrite(&path, &lineage, &head)?;
        let mut space = parse(payload.as_bytes())?;
        drop(payload);
        self.validate_notes(&space, None)?;
        space["name"] = json!(name);
        space[MARKER] = json!({"lineage":lineage});
        let check = || {
            if cancelled() {
                return Err(CHANGED);
            }
            source.current()
        };
        if cancelled() {
            return Err(CHANGED);
        }
        let restored = Self::publish_copy(&path, self.key.clone(), space, Some(tip), check)?;
        if !matches!(restored.history, Some(Ok(_))) {
            return Err(INVALID);
        }
        restored.store.ensure_current()?;
        check()?;
        Ok(restored)
    }
}
