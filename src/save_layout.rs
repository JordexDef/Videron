//! Write back only changes to the map. A projection contains fallback positions,
//! shortened labels and locked placeholders, none of which are source records.
use crate::{
    Appearance, Pos,
    folders::FolderMap,
    ink::{Ink, InkColor, InkShape},
    legacy_grid::GRID_ID,
    p,
    stroke::Profile,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::Arc,
};

const STALE: &str = "Карта и файл не совпадают. Откройте пространство заново";
const INVALID: &str = "Некорректное расположение объектов на карте";
pub(crate) const NEW_AREA_COLOR: &str = "#a7b9cf";
const INK_ID: u64 = 1 << 62;
type Result<T> = std::result::Result<T, &'static str>;

// Unchanged legacy swatches keep their original spelling and any extension data.
fn area_color(record: &mut Value, color: Option<u32>, new: bool) -> Result<()> {
    match color {
        Some(rgb) if rgb <= 0xffffff => record["color"] = json!(format!("#{rgb:06x}")),
        Some(_) => return Err(INVALID),
        None if new => record["color"] = json!(NEW_AREA_COLOR),
        None => {
            record.as_object_mut().ok_or(INVALID)?.shift_remove("color");
        }
    }
    Ok(())
}

#[derive(Clone, PartialEq)]
struct Note {
    page: usize,
    point: Pos,
    pinned: bool,
    appearance: Appearance,
    seat: Option<(u64, usize)>,
    group: Option<u64>,
}

#[derive(Clone, PartialEq)]
struct Folder {
    color: Option<u32>,
    id: String,
    page: usize,
    title: String,
    point: Pos,
    pinned: bool,
    layout_prepared: bool,
}

#[derive(Clone, PartialEq)]
struct Grid {
    color: Option<u32>,
    page: usize,
    title: String,
    point: Pos,
    step: Pos,
    rows: usize,
    cols: usize,
    stages: Vec<String>,
}

#[derive(Clone, PartialEq)]
struct Art {
    page: usize,
    group: Option<u64>,
    ink: Ink,
}

#[derive(Clone, Default, PartialEq)]
struct State {
    folders: BTreeMap<usize, Folder>,
    grids: BTreeMap<u64, Grid>,
    notes: HashMap<String, Note>,
    art: HashMap<u64, Art>,
    order: Vec<u64>,
}

impl State {
    fn capture(maps: &[FolderMap]) -> Result<Self> {
        let mut state = Self::default();
        if maps.first().is_none_or(|m| !m.id.is_empty()) {
            return Err(INVALID);
        }
        // Each live node has exactly one entry. Avoid rehashing the entire
        // map repeatedly during the UI-thread part of autosave and locking.
        state
            .notes
            .reserve(maps.iter().map(|m| m.scene.nodes.len()).sum());
        for (page, map) in maps.iter().enumerate() {
            for m in &map.markers {
                let child = maps.get(m.target).ok_or(INVALID)?;
                let folder = Folder {
                    color: child.color,
                    id: child.id.clone(),
                    title: child.title.clone(),
                    point: m.pos,
                    pinned: m.pinned,
                    layout_prepared: child.layout_prepared,
                    page,
                };
                if child.id.is_empty() || state.folders.insert(m.target, folder).is_some() {
                    return Err(INVALID);
                }
            }
            for node in &map.scene.nodes {
                if !node.appearance.valid() {
                    return Err(INVALID);
                }
                let note = Note {
                    page,
                    point: node.pos,
                    pinned: node.pinned,
                    appearance: node.appearance,
                    seat: None,
                    group: None,
                };
                if state.notes.insert(node.id.clone(), note).is_some() {
                    return Err(INVALID);
                }
            }
            for ink in &map.ink {
                let art = Art {
                    page,
                    group: None,
                    ink: ink.clone(),
                };
                if state.art.insert(ink.id, art).is_some() {
                    return Err(INVALID);
                }
                state.order.push(ink.id);
            }
            for g in &map.grids {
                if !(1..=100).contains(&g.cols)
                    || !(1..=100).contains(&g.rows)
                    || g.slots.len() != g.rows * g.cols
                    || (!g.stages.is_empty() && !g.is_track())
                {
                    return Err(INVALID);
                }
                let grid = Grid {
                    color: g.color,
                    page,
                    title: g.title.clone(),
                    point: g.position(0),
                    step: g.step,
                    rows: g.rows,
                    cols: g.cols,
                    stages: g.stages.clone(),
                };
                if state.grids.insert(g.id, grid).is_some() {
                    return Err(INVALID);
                }
                for (slot, id) in g.slots.iter().enumerate() {
                    let Some(id) = id else { continue };
                    let note = state.notes.get_mut(id).ok_or(INVALID)?;
                    if note.page != page || note.seat.replace((g.id, slot)).is_some() {
                        return Err(INVALID);
                    }
                }
            }
            for group in &map.frames {
                for id in &group.members {
                    let note = state.notes.get_mut(id).ok_or(INVALID)?;
                    if note.page != page
                        || note.seat.is_some()
                        || note.group.replace(group.id).is_some()
                    {
                        return Err(INVALID);
                    }
                }
                for id in &group.ink {
                    let art = state.art.get_mut(id).ok_or(INVALID)?;
                    if art.page != page || art.group.replace(group.id).is_some() {
                        return Err(INVALID);
                    }
                }
            }
        }
        Ok(state)
    }
}

#[derive(Clone)]
pub struct Layout {
    state: Result<Arc<State>>,
    // Namespace is created once per opened baseline. Undo/redo, repeated saves
    // and saves after creating more objects must all use the same persistent IDs.
    namespace: Option<[u8; 16]>,
}

impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        matches!((&self.state, &other.state), (Ok(a), Ok(b)) if Arc::ptr_eq(a,b) || a == b)
    }
}

impl Layout {
    pub fn capture(maps: &[FolderMap]) -> Self {
        let mut bytes = [0; 16];
        Self {
            state: State::capture(maps).map(Arc::new),
            namespace: getrandom::fill(&mut bytes).ok().map(|_| bytes),
        }
    }

    /// Capture only the rows whose persisted seats disagree with the
    /// projection. Do not edit the source snapshot used for synchronization.
    pub(crate) fn repaired_seats(&self, space: &Value) -> HashMap<usize, Arc<Value>> {
        let mut edits = HashMap::new();
        let Ok(state) = &self.state else { return edits };
        if state.grids.is_empty() {
            return edits;
        }
        let grids: HashMap<_, _> = state
            .grids
            .keys()
            .filter_map(|&id| {
                let at = usize::try_from(id.checked_sub(GRID_ID)?).ok()?;
                Some((space["areas"][at]["id"].as_str()?, id))
            })
            .collect();
        for (i, row) in space["notes"].as_array().into_iter().flatten().enumerate() {
            let Some(grid) = row["areaId"].as_str().and_then(|id| grids.get(id)) else {
                continue;
            };
            let Some(n) = row["id"].as_str().and_then(|id| state.notes.get(id)) else {
                continue;
            };
            let mut fixed;
            if let Some((id, slot)) = n.seat {
                if id != *grid || row["slot"].as_f64() == Some(slot as f64) {
                    continue;
                }
                fixed = row.clone();
                fixed["slot"] = json!(slot);
            } else {
                let parent = match n.page {
                    0 => Value::Null,
                    page => match state.folders.get(&page) {
                        Some(folder) => json!(folder.id),
                        None => continue,
                    },
                };
                fixed = row.clone();
                fixed["areaId"] = parent;
                fixed.as_object_mut().unwrap().shift_remove("slot");
                if point(&mut fixed, n.point).is_err() {
                    continue;
                }
            }
            edits.insert(i, Arc::new(fixed));
        }
        edits
    }

    pub(crate) fn new_folder_id(&self, page: usize) -> Option<String> {
        Some(object_uuid(self.namespace?, b'f', page as u64))
    }

    pub(crate) fn new_grid_id(&self, id: u64) -> Option<String> {
        Some(object_uuid(self.namespace?, b'g', id))
    }

    /// The live projection also includes repaired seats from older documents.
    /// A raw areaId/slot lookup can report those cells as free.
    pub(crate) fn vacant_cell(&self, folder: Option<&str>, id: u64, slot: usize) -> Result<Pos> {
        const MISSING: &str = "Папка или сетка недоступна";
        let state = self.state.as_ref().map_err(|&e| e)?;
        let grid = state.grids.get(&id).ok_or(MISSING)?;
        let parent = if grid.page == 0 {
            None
        } else {
            Some(state.folders.get(&grid.page).ok_or(MISSING)?.id.as_str())
        };
        if parent != folder || slot >= grid.rows * grid.cols {
            return Err(MISSING);
        }
        if state.notes.values().any(|n| n.seat == Some((id, slot))) {
            return Err("Эта ячейка уже занята. Выберите свободную");
        }
        Ok(grid.point
            + p(
                (slot % grid.cols) as f32 * grid.step.x,
                (slot / grid.cols) as f32 * grid.step.y,
            ))
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn has_folder(&self, id: &str) -> bool {
        self.state
            .as_ref()
            .is_ok_and(|s| id.is_empty() || s.folders.values().any(|folder| folder.id == id))
    }
    pub(crate) fn appearance(&self, id: &str) -> Option<Appearance> {
        Some(self.state.as_ref().ok()?.notes.get(id)?.appearance)
    }

    pub fn apply(&self, current: &Self, space: &mut Value) -> Result<()> {
        self.apply_removing(current, space, &HashSet::new())
    }

    /// Missing nodes alone must never authorize data loss. Only the exact
    /// active-space IDs explicitly removed by a board command may disappear.
    pub(crate) fn apply_removing(
        &self,
        current: &Self,
        space: &mut Value,
        removed: &HashSet<String>,
    ) -> Result<()> {
        if let Some(patch) = self.structure_patch(current, space, removed)? {
            patch.drawings(space)?;
        }
        Ok(())
    }

    // Export only needs membership. Reuse the save rules for new IDs, moved
    // folders, grids and repaired seats without cloning ink or note bodies.
    #[cfg(feature = "desktop")]
    pub(crate) fn apply_membership(
        &self,
        current: &Self,
        space: &mut Value,
        removed: &HashSet<String>,
    ) -> Result<()> {
        self.structure_patch(current, space, removed).map(drop)
    }

    fn structure_patch<'a>(
        &'a self,
        current: &'a Self,
        space: &mut Value,
        removed: &HashSet<String>,
    ) -> Result<Option<Patch<'a>>> {
        let original = self.state.as_ref().map_err(|&e| e)?;
        let now = current.state.as_ref().map_err(|&e| e)?;
        if original.notes.len() != now.notes.len() + removed.len()
            || removed
                .iter()
                .any(|id| !original.notes.contains_key(id) || now.notes.contains_key(id))
        {
            return Err(STALE);
        }
        if original == now {
            return Ok(None);
        }
        let mut patch = Patch {
            namespace: self
                .namespace
                .ok_or("Не удалось создать идентификаторы объектов")?,
            original,
            now,
            folders: HashMap::new(),
            grids: HashMap::new(),
            removed: HashSet::new(),
        };
        patch.areas(space)?;
        patch.notes(space)?;
        Ok(Some(patch))
    }
}

struct Patch<'a> {
    namespace: [u8; 16],
    original: &'a State,
    now: &'a State,
    folders: HashMap<usize, String>,
    grids: HashMap<u64, String>,
    removed: HashSet<String>,
}

fn point(record: &mut Value, pos: Pos) -> Result<()> {
    if ![pos.x, pos.y].iter().all(|n| n.abs() <= 16_777_216.) {
        return Err(INVALID);
    }
    if !record.is_object() {
        return Err(STALE);
    }
    record["x"] = json!(pos.x);
    record["y"] = json!(pos.y);
    Ok(())
}

fn id(record: &Value) -> Result<&str> {
    record["id"].as_str().ok_or(STALE)
}

// Both the JS editor and the Go validator of sealed notes require a
// lowercase UUID with the v4 and variant bits set for a map group.
fn object_uuid(namespace: [u8; 16], kind: u8, number: u64) -> String {
    let mut bytes = Sha256::new()
        .chain_update(namespace)
        .chain_update([kind])
        .chain_update(number.to_le_bytes())
        .finalize();
    bytes[6] = (bytes[6] & 15) | 0x40;
    bytes[8] = (bytes[8] & 63) | 0x80;
    let mut text = String::with_capacity(36);
    use std::fmt::Write;
    for (i, b) in bytes[..16].iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        write!(text, "{b:02x}").unwrap();
    }
    text
}

impl Patch<'_> {
    fn uuid(&self, kind: u8, number: u64) -> String {
        object_uuid(self.namespace, kind, number)
    }

    fn parent(&self, page: usize) -> Result<Value> {
        if page == 0 {
            Ok(Value::Null)
        } else {
            self.folders
                .get(&page)
                .map(|name| json!(name))
                .ok_or(INVALID)
        }
    }

    fn removed_parent(&self, field: &Value) -> bool {
        field.as_str().is_some_and(|id| self.removed.contains(id))
    }

    // A legacy contour without an anchor is projected at the midpoint of
    // its descendants. Reordering those descendants must not move this
    // folder on the parent map when the file is opened again.
    fn affected_contours(&self) -> HashSet<usize> {
        let mut affected = HashSet::new();
        let mut mark = |mut page: usize| {
            while page != 0 && affected.insert(page) {
                let Some(folder) = self.now.folders.get(&page) else {
                    break;
                };
                page = folder.page;
            }
        };
        for (id, before) in &self.original.notes {
            if let Some(after) = self.now.notes.get(id) {
                if before.point == after.point && before.page == after.page {
                    continue;
                }
                mark(after.page);
            }
            mark(before.page);
        }
        for (idx, before) in &self.original.folders {
            if let Some(after) = self.now.folders.get(idx) {
                if before.point == after.point && before.page == after.page {
                    continue;
                }
                mark(after.page);
            }
            mark(before.page);
        }
        affected
    }

    fn areas(&mut self, space: &mut Value) -> Result<()> {
        let areas = space["areas"].as_array_mut().ok_or(STALE)?;
        let mut index = HashMap::new();
        for (i, area) in areas.iter().enumerate() {
            index.insert(id(area)?.to_owned(), i);
        }
        if index.len() != self.original.folders.len() + self.original.grids.len() {
            return Err(STALE);
        }
        // The old reader numbers grids by the area array index. Resolve those
        // IDs before deleting any rows. Unpacked folders leave empty map slots.
        for (&idx, old) in &self.original.folders {
            if !index.contains_key(&old.id) {
                return Err(STALE);
            }
            if !self.now.folders.contains_key(&idx) {
                self.removed.insert(old.id.clone());
            }
        }
        for &idx in self.original.grids.keys() {
            let i = idx.checked_sub(GRID_ID).ok_or(STALE)? as usize;
            let name = id(areas.get(i).ok_or(STALE)?)?.to_owned();
            if !self.now.grids.contains_key(&idx) {
                self.removed.insert(name.clone());
            }
            self.grids.insert(idx, name);
        }
        let missing_anchor = |area: &Value| {
            let anchor = &area["anchor"];
            anchor.is_null()
                || (anchor.is_object() && !(anchor["x"].is_number() && anchor["y"].is_number()))
        };
        let affected = self
            .original
            .folders
            .values()
            .any(|old| missing_anchor(&areas[index[&old.id]]))
            .then(|| self.affected_contours());
        for (&idx, folder) in &self.now.folders {
            let name = match self.original.folders.get(&idx) {
                Some(old) if old.id == folder.id => old.id.clone(),
                Some(_) => return Err(STALE),
                None => self.uuid(b'f', idx as u64),
            };
            self.folders.insert(idx, name);
        }
        for (&idx, folder) in &self.now.folders {
            let old = self.original.folders.get(&idx);
            let name = &self.folders[&idx];
            let record = if old.is_some() {
                &mut areas[index[name]]
            } else {
                areas.push(json!({"id":name,"mapStyle":"folder","folderLayoutVersion":1}));
                areas.last_mut().unwrap()
            };
            if old.is_none_or(|o| o.color != folder.color) {
                area_color(record, folder.color, old.is_none())?;
            }
            if old.is_none_or(|o| o.title != folder.title) {
                record["name"] = json!(folder.title);
            }
            if old.map_or(folder.pinned, |o| o.pinned != folder.pinned) {
                record["pinned"] = json!(folder.pinned);
            }
            if old.is_some_and(|o| !o.layout_prepared) && folder.layout_prepared {
                record["folderLayoutVersion"] = json!(1);
            }
            if old.is_none_or(|o| o.page != folder.page) || self.removed_parent(&record["parentId"])
            {
                record["parentId"] = self.parent(folder.page)?;
            }
            if old.is_none_or(|o| o.point != folder.point)
                || (affected
                    .as_ref()
                    .is_some_and(|pages| pages.contains(&idx) || pages.contains(&folder.page))
                    && missing_anchor(record))
            {
                if record["anchor"].is_null() {
                    record["anchor"] = json!({});
                }
                point(&mut record["anchor"], folder.point)?;
            }
        }
        for (&idx, grid) in &self.now.grids {
            let old = self.original.grids.get(&idx);
            let area = if old.is_some() {
                &mut areas[index[&self.grids[&idx]]]
            } else {
                let name = self.uuid(b'g', idx);
                areas.push(json!({"id":name,"grid":{}}));
                self.grids.insert(idx, name);
                areas.last_mut().unwrap()
            };
            if old.is_none_or(|o| o.color != grid.color) {
                area_color(area, grid.color, old.is_none())?;
            }
            if old.is_none_or(|o| o.title != grid.title) {
                area["name"] = json!(grid.title);
            }
            if old.is_none_or(|o| o.page != grid.page) || self.removed_parent(&area["parentId"]) {
                area["parentId"] = self.parent(grid.page)?;
            }
            let raw = &mut area["grid"];
            if !raw.is_object() {
                return Err(STALE);
            }
            if old.is_none_or(|o| o.point != grid.point) {
                point(raw, grid.point)?;
            }
            if old.is_none_or(|o| o.rows != grid.rows || o.cols != grid.cols) {
                raw["rows"] = json!(grid.rows);
                raw["cols"] = json!(grid.cols);
            }
            if old.is_none_or(|o| o.step != grid.step) {
                if ![grid.step.x, grid.step.y]
                    .iter()
                    .all(|n| n.fract() == 0. && (24.0..=320.0).contains(n))
                {
                    return Err(INVALID);
                }
                raw["spacing"] = json!(grid.step.x as u32);
                if grid.step.x == grid.step.y {
                    raw.as_object_mut().unwrap().shift_remove("rowSpacing");
                } else {
                    raw["rowSpacing"] = json!(grid.step.y as u32);
                }
            }
            if old.is_none_or(|o| o.stages != grid.stages) {
                if grid.stages.is_empty() {
                    raw.as_object_mut().unwrap().shift_remove("stages");
                } else {
                    raw["stages"] = json!(grid.stages);
                }
            }
        }
        areas.retain(|a| !self.removed_parent(&a["id"]));
        Ok(())
    }

    fn group(&self, raw: &mut Value, old: Option<u64>, next: Option<u64>) {
        if old != next {
            if let Some(number) = next {
                raw["mapGroupId"] = json!(self.uuid(b'm', number));
            } else {
                raw.as_object_mut().unwrap().shift_remove("mapGroupId");
            }
        }
    }

    // Only public layout fields belong here, including on sealed wrappers.
    fn notes(&self, space: &mut Value) -> Result<()> {
        let notes = space["notes"].as_array_mut().ok_or(STALE)?;
        if notes.len() != self.now.notes.len() {
            return Err(STALE);
        }
        // The reader repairs duplicate slots and projects overflow as free
        // notes. A newly vacant seat must not pull those notes back in on
        // reopen. Only materialize such repairs on affected grids.
        let mut changed = HashSet::new();
        for (&idx, grid) in &self.original.grids {
            if self
                .now
                .grids
                .get(&idx)
                .is_none_or(|g| g.cols != grid.cols || g.rows != grid.rows)
            {
                changed.insert(self.grids[&idx].as_str());
            }
        }
        for (name, old) in &self.original.notes {
            let next = self.now.notes.get(name).and_then(|note| note.seat);
            if old.seat != next {
                for (idx, _) in [old.seat, next].into_iter().flatten() {
                    changed.insert(self.grids[&idx].as_str());
                }
            }
        }
        for raw in notes {
            let name = id(raw)?;
            let before = self.original.notes.get(name).ok_or(STALE)?;
            let after = self.now.notes.get(name).ok_or(STALE)?;
            let repair = raw["areaId"].as_str().is_some_and(|area| {
                changed.contains(area)
                    && after.seat.is_none_or(|(idx, slot)| {
                        self.grids[&idx] != area || raw["slot"].as_f64() != Some(slot as f64)
                    })
            });
            let placement_changed = repair
                || before.page != after.page
                || before.seat != after.seat
                || self.removed_parent(&raw["areaId"]);
            // A grid projects even a note with no x/y onto its seat. Releasing
            // it in place must persist that location even without a drag.
            if before.point != after.point || placement_changed {
                point(raw, after.point)?;
            }
            if before.pinned != after.pinned {
                raw["pinned"] = json!(after.pinned);
            }
            if before.appearance != after.appearance {
                after
                    .appearance
                    .write(&mut raw["appearance"], Some(before.appearance));
            }
            if placement_changed {
                if let Some((grid, slot)) = after.seat {
                    raw["areaId"] = json!(self.grids.get(&grid).ok_or(INVALID)?);
                    raw["slot"] = json!(slot);
                } else {
                    raw["areaId"] = self.parent(after.page)?;
                    raw.as_object_mut().unwrap().shift_remove("slot");
                }
            }
            self.group(raw, before.group, after.group);
        }
        Ok(())
    }

    fn drawings(&self, space: &mut Value) -> Result<()> {
        if self.now.art.is_empty() && self.original.art.is_empty() {
            return Ok(());
        }
        if self.removed.is_empty()
            && self.now.art == self.original.art
            && self.now.order == self.original.order
        {
            return Ok(());
        }
        if space.get("mapInk").is_none() {
            space["mapInk"] = json!([]);
        }
        let records = space["mapInk"].as_array_mut().ok_or(STALE)?;
        if records.len() != self.original.art.len() {
            return Err(STALE);
        }
        // Keep the relative interleaving of unrelated pages. Each page must
        // still respect its final back-to-front order, including art that was
        // moved out and back in the same editing session.
        let mut pages: BTreeMap<usize, VecDeque<u64>> = BTreeMap::new();
        for &number in &self.now.order {
            pages
                .entry(self.now.art[&number].page)
                .or_default()
                .push_back(number);
        }
        let mut kept = Vec::with_capacity(self.now.art.len());
        let mut append = |number: u64| -> Result<()> {
            let old = self.original.art.get(&number);
            let record = if old.is_some() {
                let i = number.checked_sub(INK_ID).ok_or(STALE)? as usize;
                records.get_mut(i).ok_or(STALE)?.take()
            } else {
                json!({"id":self.uuid(b'i', number)})
            };
            kept.push(self.drawing(record, old, &self.now.art[&number])?);
            Ok(())
        };
        for i in 0..self.original.art.len() {
            let old = self.original.art.get(&(INK_ID | i as u64)).ok_or(STALE)?;
            if let Some(number) = pages.get_mut(&old.page).and_then(VecDeque::pop_front) {
                append(number)?;
            }
        }
        for number in pages.into_values().flatten() {
            append(number)?;
        }
        *records = kept;
        Ok(())
    }

    fn drawing(&self, mut raw: Value, old: Option<&Art>, art: &Art) -> Result<Value> {
        if old.is_none_or(|o| o.page != art.page) || self.removed_parent(&raw["areaId"]) {
            raw["areaId"] = self.parent(art.page)?;
        }
        self.group(&mut raw, old.and_then(|o| o.group), art.group);
        let before = old.map(|o| &o.ink);
        let ink = &art.ink;
        if before.is_none_or(|i| i.style.width != ink.style.width) {
            raw["lineWidth"] = json!(ink.style.width);
        }
        if before.is_none_or(|i| i.style.glow != ink.style.glow) {
            raw["glow"] = json!(ink.style.glow);
        }
        if before.is_none_or(|i| i.style.color != ink.style.color) {
            let rgb = match ink.style.color {
                InkColor::Theme(0) => 0xd4d4d4,
                InkColor::Theme(n) => *[0xc0adf2, 0x93b8eb, 0x91cfbd, 0xefbc94]
                    .get(n - 1)
                    .ok_or(INVALID)?,
                InkColor::Rgb(rgb) => rgb,
            };
            raw["stroke"] = json!(format!("#{rgb:06x}"));
            raw["fixedStroke"] = json!(ink.style.color != InkColor::Theme(0));
        }
        if before.is_none_or(|i| i.shape != ink.shape) {
            write_shape(&mut raw, ink, before)?;
        } else if before.is_some_and(|i| i.origin != ink.origin) {
            // Avoid re-sampling a translated freehand stroke.
            point(&mut raw, ink.origin)?;
        }
        Ok(raw)
    }
}

fn write_shape(raw: &mut Value, ink: &Ink, before: Option<&Ink>) -> Result<()> {
    let new = before.is_none();
    let (mut origin, end) = ink.bounds();
    let mut size = end - origin;
    if new && !matches!(ink.shape, InkShape::Text { .. }) {
        // Same stable sketch seed as frontend/board-points.js.
        let seed = id(raw)?.encode_utf16().fold(2166136261_u32, |hash, ch| {
            (hash ^ u32::from(ch)).wrapping_mul(16777619)
        }) & 0x7fff_ffff;
        raw["seed"] = json!(seed.max(1));
        raw["roughness"] = json!(1);
        raw["fill"] = json!("none");
        raw["strokeStyle"] = json!("solid");
        raw["fillStyle"] = json!("solid");
    }
    match &ink.shape {
        InkShape::Pen(points) => {
            if points.is_empty() {
                return Err(INVALID);
            }
            // Local points in the Rust scene can be negative. Go uses a
            // positive bounding box and normalized coordinates within it.
            let mut min = points[0];
            let mut max = points[0];
            for &q in points.iter() {
                min = min.min(q);
                max = max.max(q);
            }
            origin = ink.origin + min;
            size = (max - min).max(p(1., 1.));
            raw["type"] = json!("pen");
            // A resized legacy stroke retains the exact original pressure
            // array, including its precision and any extension data.
            if !matches!(before.map(|i| &i.shape), Some(InkShape::Pen(old))
                if old.profile() == points.profile())
            {
                let item = raw.as_object_mut().ok_or(INVALID)?;
                item.remove("pressures");
                if let Profile::Recorded(samples) = points.profile() {
                    if samples.len() != points.len()
                        || !samples.iter().all(|v| (0.0..=1.0).contains(v))
                    {
                        return Err(INVALID);
                    }
                    item.insert("pressures".into(), json!(samples.as_ref()));
                }
                if matches!(points.profile(), Profile::Uniform) {
                    item.remove("strokeProfile");
                } else {
                    item.insert("strokeProfile".into(), json!("freehand"));
                }
            }
            raw["points"] = Value::Array(
                points
                    .iter()
                    .map(|q| json!([(q.x - min.x) / size.x, (q.y - min.y) / size.y]))
                    .collect(),
            );
        }
        InkShape::Text { text, size: font } => {
            raw["type"] = json!("text");
            raw["text"] = json!(text.as_ref());
            raw["fontSize"] = json!(font);
            if new {
                raw["fontFamily"] = json!(2);
                raw["autoResize"] = json!(true);
            }
        }
        InkShape::Rect(span) => {
            size = *span;
            raw["type"] = json!("rect");
            if new {
                raw["rounded"] = json!(true);
            }
        }
        InkShape::Ellipse(span) => {
            size = *span;
            raw["type"] = json!("ellipse");
        }
    }
    point(raw, origin)?;
    if ![size.x, size.y]
        .iter()
        .all(|n| *n > 0. && *n <= 16_777_216.)
    {
        return Err(INVALID);
    }
    raw["w"] = json!(size.x);
    raw["h"] = json!(size.y);
    Ok(())
}
