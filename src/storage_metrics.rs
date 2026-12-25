//! Keep only references to cells in the Go document. Recompute the numeric
//! series from public content and never store a cached chart in a note.
use super::*;
use crate::map_metrics::{self, Binding};
use std::borrow::Cow;

const FIELD: &str = "mapMetric";
const SOURCE: &str = "mapMetricSource";
const MISSING: &str = "Таблица недоступна. Выберите источник заново";
const INVALID: &str = "Проверьте диапазон ячеек и цель";
const AMBIGUOUS: &str = "Невозможно однозначно определить таблицу";

pub(super) type AreaChanges = HashMap<String, Option<Binding>>;

#[derive(Clone)]
pub(super) struct State {
    revision: u64,
    // Existing records and deleted records keep their slots for Ctrl+Z.
    targets: Arc<HashSet<String>>,
    // Newly created grids and folders have no original JSON slot. Patch
    // them by the same UUID as the layout writer, after applying the layout.
    areas: Arc<AreaChanges>,
    saved: Arc<AreaChanges>,
}

impl Default for State {
    fn default() -> Self {
        let areas = Arc::<AreaChanges>::default();
        Self {
            revision: routes::next_revision(),
            targets: Arc::default(),
            saved: areas.clone(),
            areas,
        }
    }
}

impl State {
    pub(super) fn invalidate(&mut self) {
        self.revision = routes::next_revision();
    }

    pub(super) fn register(&mut self, id: &str) {
        Arc::make_mut(&mut self.targets).insert(id.into());
    }

    pub(super) fn patch_areas(&self, areas: &mut Value) -> Result<()> {
        if self.areas.is_empty() {
            return Ok(());
        }
        for area in areas.as_array_mut().ok_or(BAD)? {
            if let Some(binding) = area["id"].as_str().and_then(|id| self.areas.get(id)) {
                write_binding(area, binding.as_ref())?;
            }
        }
        Ok(())
    }

    // Note-only saves borrow every untouched area, including its unknown
    // extensions. Large folders and grids need not be cloned on every save.
    pub(super) fn area_overlay<'a>(
        &self,
        original: &'a Value,
    ) -> Result<Option<Vec<Cow<'a, Value>>>> {
        if self.areas.is_empty() {
            return Ok(None);
        }
        let rows = original.as_array().ok_or(BAD)?;
        let mut areas = Vec::with_capacity(rows.len());
        for row in rows {
            let mut item = Cow::Borrowed(row);
            if let Some(binding) = row["id"].as_str().and_then(|id| self.areas.get(id)) {
                write_binding(item.to_mut(), binding.as_ref())?;
            }
            areas.push(item);
        }
        Ok(Some(areas))
    }

    pub(super) fn saved(&mut self) {
        self.saved = self.areas.clone();
    }

    pub(super) fn acknowledge(&mut self, saved: Self) {
        self.saved = saved.saved;
    }

    pub(super) fn area_changes(&self) -> Option<&AreaChanges> {
        (!Arc::ptr_eq(&self.areas, &self.saved)).then_some(&self.areas)
    }

    pub(super) fn recover_areas(&mut self, changes: AreaChanges) -> Result<()> {
        if changes.values().flatten().any(|b| !valid(b, true)) {
            return Err(INVALID);
        }
        self.areas = Arc::new(changes);
        Ok(())
    }
}

fn binding(record: &Value) -> Option<Binding> {
    Binding::deserialize(record.get(FIELD)?).ok()
}

fn valid(b: &Binding, area: bool) -> bool {
    !b.source_id.is_empty()
        && !b.table_id.is_empty()
        && !b.range.is_empty()
        && b.block_id.as_deref() != Some("")
        && match b.goal {
            Some(goal) => area && goal.is_finite() && goal > 0.,
            None => !area,
        }
}

fn write_binding(record: &mut Value, b: Option<&Binding>) -> Result<()> {
    let fields = record.as_object_mut().ok_or(BAD)?;
    match b {
        Some(b) => {
            fields.insert(FIELD.into(), serde_json::to_value(b).map_err(|_| INVALID)?);
        }
        None => {
            fields.shift_remove(FIELD);
        }
    }
    Ok(())
}

impl Store {
    /// Stable through background snapshots. An edit or workspace switch
    /// invalidates cached table results even if the table IDs are identical.
    pub fn metrics_revision(&self) -> u64 {
        self.metrics.revision
    }

    pub fn grid_metric_id(&self, id: u64) -> String {
        if let Some(index) = id.checked_sub(crate::legacy_grid::GRID_ID) {
            self.original_space()["areas"][index as usize]["id"]
                .as_str()
                .unwrap_or_default()
                .into()
        } else {
            self.original.layout.new_grid_id(id).unwrap_or_default()
        }
    }

    fn original_areas(&self) -> impl Iterator<Item = &Value> {
        self.original_space()["areas"]
            .as_array()
            .into_iter()
            .flatten()
    }

    pub fn metric(&self, area: bool, id: &str) -> Option<Binding> {
        if !area {
            return binding(self.public_note(id)?);
        }
        if let Some(change) = self.metrics.areas.get(id) {
            return change.clone();
        }
        binding(self.original_areas().find(|a| a["id"] == id)?)
    }

    /// Area membership belongs to the live layout. A deleted area is not
    /// rendered or persisted, but its binding remains usable on undo.
    pub fn metrics(&self) -> impl Iterator<Item = (bool, &str, Binding)> {
        let notes = self
            .metrics
            .targets
            .iter()
            .filter_map(|id| Some((false, id.as_str(), self.metric(false, id)?)));
        let saved = self.original_areas().filter_map(|record| {
            let id = record["id"].as_str()?;
            if self.metrics.areas.contains_key(id) {
                return None;
            }
            Some((true, id, binding(record)?))
        });
        let changed = self
            .metrics
            .areas
            .iter()
            .filter_map(|(id, b)| Some((true, id.as_str(), b.clone()?)));
        notes.chain(saved).chain(changed)
    }

    fn metric_record(&mut self, id: &str) -> &mut Value {
        let i = self.original.index[id];
        let edits = Arc::make_mut(&mut self.edits);
        let document = &self.original.document;
        let record = edits.entry(i).or_insert_with(|| {
            let space = self
                .original
                .active
                .as_ref()
                .map_or(document, |id| &document["spaces"][id]);
            Arc::new(space["notes"][i].clone())
        });
        Arc::make_mut(record)
    }

    /// The block index is a temporary picker coordinate. A persisted link
    /// identifies a drawing by its stable key, never by its position or name.
    pub fn set_metric(
        &mut self,
        area: bool,
        id: &str,
        mut next: Option<Binding>,
        block_index: Option<usize>,
    ) -> Result<()> {
        if id.is_empty() {
            return Err(BAD);
        }
        if !area {
            crate::locked_note::validate(self.public_note(id).ok_or(BAD_NOTE)?)?;
        }
        let mut mark = None;
        if let Some(b) = &mut next {
            if !valid(b, area) {
                return Err(INVALID);
            }
            let source = self.public_note(&b.source_id).ok_or(MISSING)?;
            crate::locked_note::validate(source)?;
            let entries = map_metrics::table_headers(source);
            let chosen = entries
                .iter()
                .find(|e| e.table_id == b.table_id && e.block == block_index)
                .ok_or(MISSING)?;
            if b.block_id.is_some() && b.block_id != chosen.block_id {
                return Err(MISSING);
            }
            b.range = map_metrics::parse_range(&b.range, &chosen.table, area)
                .ok_or(INVALID)?
                .text;
            b.block_id.clone_from(&chosen.block_id);
            if let Some(index) = block_index
                && b.block_id.is_none()
            {
                let key = catalog::new_id()?;
                mark = Some((index, key.clone()));
                b.block_id = Some(key);
            } else if map_metrics::source(&entries, b).is_none() {
                return Err(AMBIGUOUS);
            }
        }
        let existing = self.metric(area, id);
        // Detaching a malformed legacy binding should still remove it.
        if existing == next
            && mark.is_none()
            && (next.is_some() || !self.has_metric_field(area, id))
        {
            return Ok(());
        }

        // All fallible source and target checks precede either mutation.
        if let Some((index, key)) = mark {
            let b = next.as_ref().unwrap();
            self.metric_record(&b.source_id)["body"][index][SOURCE] = Value::String(key);
        }
        if area {
            Arc::make_mut(&mut self.metrics.areas).insert(id.into(), next);
        } else {
            write_binding(self.metric_record(id), next.as_ref())?;
            if next.is_some() {
                self.metrics.register(id);
            } else {
                Arc::make_mut(&mut self.metrics.targets).remove(id);
            }
        }
        self.metrics.invalidate();
        self.pending = true;
        Ok(())
    }

    fn has_metric_field(&self, area: bool, id: &str) -> bool {
        if !area {
            return self.public_note(id).is_some_and(|n| n.get(FIELD).is_some());
        }
        self.metrics.areas.get(id).map_or_else(
            || {
                self.original_areas()
                    .any(|a| a["id"] == id && a.get(FIELD).is_some())
            },
            Option::is_some,
        )
    }
}

// Preserve old note journals. No field means no change. Clear removes the
// property even when a formula or the entire source has since disappeared.
#[derive(serde::Serialize, Deserialize)]
pub(super) enum Change {
    Set(Binding),
    Clear,
}

impl Change {
    pub(super) fn between(base: &Value, current: &Value) -> Option<Self> {
        (base.get(FIELD) != current.get(FIELD))
            .then(|| binding(current).map_or(Self::Clear, Self::Set))
    }

    pub(super) fn apply(self, target: &mut Value) -> Result<()> {
        if legacy_note::private(target) {
            return Err(BAD_NOTE);
        }
        match self {
            Self::Set(b) if valid(&b, false) => write_binding(target, Some(&b)),
            Self::Clear => write_binding(target, None),
            _ => Err(INVALID),
        }
    }
}

// Stamping a source for the first time should not checkpoint every image
// inside its drawing, or re-derive the text fields of a legacy record.
pub(super) fn stamps(
    base: &Value,
    current: &Value,
    start: usize,
    end: usize,
    insert: &[Value],
) -> Option<Vec<(usize, String)>> {
    if insert.first()?.get(SOURCE).is_none()
        || end - start != insert.len()
        || current["type"] == "canvas"
        || ["bodyVersion", "tags", "plain", "weight"]
            .iter()
            .any(|k| base.get(*k) != current.get(*k))
    {
        return None;
    }
    let old = base["body"].as_array()?.get(start..end)?;
    let mut stamps = Vec::new();
    for (offset, (before, after)) in old.iter().zip(insert).enumerate() {
        if before.get(SOURCE) == after.get(SOURCE) {
            if !editor::same_value(before, after) {
                return None;
            }
            continue;
        }
        let key = after[SOURCE].as_str().filter(|s| !s.is_empty())?;
        let fields = |(k, _): &(&String, &Value)| *k != SOURCE;
        let a = before.as_object()?.iter().filter(fields);
        let b = after.as_object()?.iter().filter(fields);
        if after["type"] != "drawing"
            || a.clone().count() != b.clone().count()
            || !a
                .zip(b)
                .all(|((ka, va), (kb, vb))| ka == kb && editor::same_value(va, vb))
        {
            return None;
        }
        stamps.push((start + offset, key.into()));
    }
    (!stamps.is_empty()).then_some(stamps)
}

pub(super) fn restore_stamps(note: &mut Value, stamps: Vec<(usize, String)>) -> Result<()> {
    if legacy_note::private(note) {
        return Err(BAD_NOTE);
    }
    for (index, key) in stamps {
        let block = note["body"].get_mut(index).ok_or(BAD_NOTE)?;
        if block["type"] != "drawing" || key.is_empty() {
            return Err(BAD_NOTE);
        }
        block[SOURCE] = key.into();
    }
    Ok(())
}
