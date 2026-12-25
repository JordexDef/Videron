//! One catalogue commit, including the folder tree, notes and their links.
//! A receipt contains no text, passwords or second copy of the workspace.
use super::*;
use crate::note_import::{Batch, ImportSession};
const STALE: &str = "После импорта данные изменились. Автоматическая отмена недоступна";

#[derive(Clone)]
pub struct UndoImport {
    session: Arc<()>,
    digest: [u8; 32],
    notes: usize,
    areas: usize,
    pasted_into: Option<String>,
}

impl Store {
    pub fn import_session(&self) -> ImportSession {
        ImportSession(Arc::downgrade(&self.original.session))
    }

    pub fn accepts_import(&self, session: &ImportSession) -> bool {
        session.0.ptr_eq(&self.import_session().0)
    }

    pub fn import_notes(&self, batch: Batch) -> Result<(OpenFile, UndoImport)> {
        if batch
            .session
            .as_ref()
            .is_some_and(|s| !self.accepts_import(s))
        {
            return Err("Импорт отменён");
        }
        let (notes, areas) = batch.counts();
        let file = self.change_space(catalog::Edit::Import(Box::new(batch)))?;
        let undo = UndoImport::appended(&file.store, notes, areas, None);
        Ok((file, undo))
    }
    pub fn can_undo_import(&self, undo: &UndoImport) -> bool {
        Arc::ptr_eq(&self.original.session, &undo.session)
            && self.digest == undo.digest
            && !self.has_pending_changes()
    }
    pub fn undo_import(&self, undo: &UndoImport) -> Result<OpenFile> {
        if !self.can_undo_import(undo) {
            return Err(STALE);
        }
        // The disk digest is also checked by commit() against concurrent writers.
        self.change_space(catalog::Edit::RemoveImport(undo))
    }
}

impl UndoImport {
    pub(super) fn appended(
        store: &Store,
        notes: usize,
        areas: usize,
        pasted_into: Option<String>,
    ) -> Self {
        Self {
            session: store.original.session.clone(),
            digest: store.digest,
            notes,
            areas,
            pasted_into,
        }
    }

    pub fn pasted_into(&self) -> Option<&str> {
        self.pasted_into.as_deref()
    }

    pub fn note_count(&self) -> usize {
        self.notes
    }

    pub(super) fn remove(&self, space: &mut Value) -> Result<()> {
        // Both arrays are append-only for this one transaction. The originating
        // session and exact committed revision must still match.
        for (field, count) in [("areas", self.areas), ("notes", self.notes)] {
            if count == 0 {
                continue;
            }
            let entries = space[field].as_array_mut().ok_or(STALE)?;
            entries.truncate(entries.len().checked_sub(count).ok_or(STALE)?);
        }
        Ok(())
    }
}
