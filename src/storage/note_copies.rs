//! Map copies are local to a single workspace. Never put a note record, key
//! or authentication token on the OS clipboard. Keep only the public wrapper
//! for private notes and require live access again when preparing a paste.
use super::*;

#[cfg(test)]
mod tests;
use crate::{Appearance, Node, Pos, p};

const UNLOCK: &str = "Сначала разблокируйте заметку до конца сеанса или на несколько минут";
const EXPIRED: &str = "Скопируйте заметки заново в текущем пространстве";

struct Item {
    id: String,
    offset: Pos,
    style: Appearance,
    private: bool,
    bytes: Zeroizing<Vec<u8>>,
}

pub struct NoteCopies {
    space: UndoSpace,
    items: Vec<Item>,
    half_size: Pos,
}

/// One short-lived request to the normal serial writer. The clipboard itself
/// never retains a capability to decrypt an individual note.
pub struct NotePaste {
    copies: Arc<NoteCopies>,
    keys: HashMap<String, NoteAccess>,
    folder: String,
    center: Pos,
}

impl NoteCopies {
    pub fn half_size(&self) -> Pos {
        self.half_size
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }
}

impl NotePaste {
    pub fn folder(&self) -> &str {
        &self.folder
    }
}

impl Store {
    pub fn copy_notes<'a>(
        &self,
        nodes: impl IntoIterator<Item = &'a Node>,
        mut access: impl FnMut(&str) -> Option<NoteAccess>,
    ) -> Result<Arc<NoteCopies>> {
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut lo = p(f32::INFINITY, f32::INFINITY);
        let mut hi = p(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for node in nodes {
            let id = node.id.as_str();
            let record = self.note(id)?;
            if !seen.insert(id) {
                return Err(BAD_NOTE);
            }
            crate::locked_note::validate(record)?;
            let private = legacy_note::private_note(record);
            if private
                && !record["sealed"]
                    .as_str()
                    .is_some_and(|s| access(id).is_some_and(|key| key.matches(self, id, s)))
            {
                return Err(UNLOCK);
            }
            let radius = p(node.r, node.r);
            lo = lo.min(node.pos - radius);
            hi = hi.max(node.pos + radius);
            items.push(Item {
                id: node.id.clone(),
                offset: node.pos,
                style: node.appearance,
                private,
                bytes: Zeroizing::new(serde_json::to_vec(record).map_err(|_| BAD_NOTE)?),
            });
        }
        if items.is_empty() {
            return Err("Выберите заметки для копирования");
        }
        let center = (hi + lo) * 0.5;
        for item in &mut items {
            item.offset = item.offset - center;
        }
        Ok(Arc::new(NoteCopies {
            space: self.undo_space().ok_or(EXPIRED)?,
            items,
            half_size: (hi - lo) * 0.5,
        }))
    }

    pub fn prepare_paste(
        &self,
        copies: Arc<NoteCopies>,
        folder: String,
        center: Pos,
        mut access: impl FnMut(&str) -> Option<NoteAccess>,
    ) -> Result<NotePaste> {
        if self.undo_space().as_ref() != Some(&copies.space) {
            return Err(EXPIRED);
        }
        let mut keys = HashMap::new();
        for item in copies.items.iter().filter(|item| item.private) {
            let key = access(&item.id).ok_or(UNLOCK)?;
            keys.insert(item.id.clone(), key);
        }
        Ok(NotePaste {
            copies,
            keys,
            folder,
            center,
        })
    }

    pub fn paste_notes(&self, paste: NotePaste) -> Result<(OpenFile, UndoImport)> {
        let NotePaste {
            copies,
            keys,
            folder,
            center,
        } = paste;
        if self.undo_space().as_ref() != Some(&copies.space) {
            return Err(EXPIRED);
        }
        let layout = self
            .saved_layout
            .as_deref()
            .unwrap_or(&self.original.layout);
        if !layout.has_folder(&folder) {
            return Err("Папка недоступна");
        }
        let ids = copies
            .items
            .iter()
            .map(|item| Ok((item.id.as_str(), catalog::new_id()?)))
            .collect::<Result<HashMap<_, _>>>()?;
        let now = timestamp_ms();
        let mut notes = Vec::with_capacity(ids.len());
        for item in &copies.items {
            let id = &ids[item.id.as_str()];
            let pos = center + item.offset;
            if !pos.x.is_finite()
                || !pos.y.is_finite()
                || pos.x.abs().max(pos.y.abs()) > 16_777_216.
            {
                return Err("Координаты заметки выходят за допустимые границы карты");
            }
            let mut record = parse(&item.bytes)?;
            let place = |note: &mut Value| -> Result<()> {
                let fields = note.as_object_mut().ok_or(BAD_NOTE)?;
                for name in ["mapGroupId", "slot", "agentTask"] {
                    fields.shift_remove(name);
                }
                note["id"] = id.as_str().into();
                note["x"] = pos.x.into();
                note["y"] = pos.y.into();
                note["areaId"] = json!((!folder.is_empty()).then_some(&folder));
                note["pinned"] = false.into();
                note["opens"] = 0.into();
                note["created"] = now.into();
                note["modified"] = now.into();
                if let Some(links) = note["links"].as_array_mut() {
                    for link in links {
                        if let Some(new_id) = link.as_str().and_then(|old| ids.get(old)) {
                            *link = new_id.as_str().into();
                        }
                    }
                }
                Ok(())
            };
            let old = Appearance::read(&record["appearance"]);
            if old != item.style {
                item.style.write(&mut record["appearance"], Some(old));
            }
            if item.private {
                let key = keys.get(&item.id).ok_or(UNLOCK)?;
                let sealed = record["sealed"].as_str().ok_or(BAD_NOTE)?;
                if !key.matches(self, &item.id, sealed) || self.note(&item.id)?["sealed"] != sealed
                {
                    return Err(EXPIRED);
                }
                let bytes = Envelope::parse(sealed.as_bytes(), NOTE)?.open(&key.key, &item.id)?;
                let private = self.private(&bytes, key.clone())?;
                let mut inner = Arc::unwrap_or_clone(private.record);
                migrate_map_label(&record, &mut inner)?;
                if record["links"].is_array() {
                    inner["links"].clone_from(&record["links"]);
                }
                place(&mut inner)?;
                let bytes = Zeroizing::new(serde_json::to_vec(&inner).map_err(|_| BAD_NOTE)?);
                record["sealed"] = key.key.seal(NOTE, id, &bytes)?.into();
                record
                    .as_object_mut()
                    .ok_or(BAD_NOTE)?
                    .shift_remove("mapLabel");
            } else if self.protected(&item.id) {
                return Err(EXPIRED);
            }
            place(&mut record)?;
            crate::locked_note::validate(&record)?;
            notes.push(record);
        }
        let file = self.change_space(catalog::Edit::Paste(notes))?;
        let receipt = UndoImport::appended(&file.store, ids.len(), 0, Some(folder));
        Ok((file, receipt))
    }
}
