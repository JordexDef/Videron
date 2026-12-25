use super::*;
use crate::note_export::{Batch, Source, Summary};

impl Store {
    /// Freeze public records and membership together. Never retain the key or
    /// take text from an unlocked private editor, even for the preview.
    pub fn export_source(&self, current: &Layout) -> Result<Source> {
        let space = self.original_space();
        let name = self.current_space().name;
        let make = |areas: &Value, notes: &[Value]| {
            Source::new(self.search_source(), self.encrypted(), &name, areas, notes)
        };
        if current == &self.original.layout && self.removed.is_empty() {
            return make(&space["areas"], space["notes"].as_array().ok_or(BAD)?);
        }
        let notes: Vec<_> = self
            .live_notes()
            .map(|n| {
                serde_json::json!({
                    "id":n["id"], "areaId":n["areaId"], "slot":n["slot"]
                })
            })
            .collect();
        let mut metadata = serde_json::json!({"areas":space["areas"]});
        metadata["notes"] = Value::Array(notes);
        self.original
            .layout
            .apply_membership(current, &mut metadata, &self.removed)?;
        make(&metadata["areas"], metadata["notes"].as_array().ok_or(BAD)?)
    }

    fn saved_export(&self) -> Result<Source> {
        self.export_source(
            self.saved_layout
                .as_deref()
                .unwrap_or(&self.original.layout),
        )
    }

    pub fn export_preview(&self, folder: &str) -> Result<Summary> {
        self.saved_export()?.preview(folder)
    }

    pub fn export_notes(
        &self,
        folder: &str,
        consent: bool,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Batch> {
        self.saved_export()?.build(folder, consent, cancel)
    }
}
