//! Note-only saves borrow the original document and the edited records.
//! Keep map order, arbitrary-precision numbers and unknown fields intact.
use super::*;
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::Map;

// Only the "spaces" field and the active entry in that map need replacing.
struct WithField<'a, T>(&'a Map<String, Value>, &'a str, T);

impl<T: Serialize> Serialize for WithField<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, value) in self.0 {
            if name == self.1 {
                map.serialize_entry(name, &self.2)?;
            } else {
                map.serialize_entry(name, value)?;
            }
        }
        map.end()
    }
}

struct Space<'a> {
    fields: &'a Map<String, Value>,
    notes: Vec<&'a Value>,
    routes: Option<&'a [Value]>,
    areas: Option<Vec<std::borrow::Cow<'a, Value>>>,
    marker: Option<&'a Value>,
}

impl Serialize for Space<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        for (name, value) in self.fields {
            match name.as_str() {
                "notes" => map.serialize_entry(name, &self.notes)?,
                "areas" if self.areas.is_some() => map.serialize_entry(name, &self.areas)?,
                "routes" if self.routes.is_some() => map.serialize_entry(name, &self.routes)?,
                MARKER => {
                    if let Some(marker) = self.marker {
                        map.serialize_entry(name, marker)?;
                    }
                }
                _ => map.serialize_entry(name, value)?,
            }
        }
        if let Some(routes) = self.routes
            && !self.fields.contains_key("routes")
        {
            map.serialize_entry("routes", routes)?;
        }
        map.end()
    }
}

impl Store {
    pub(super) fn serialize_notes(
        &self,
        standalone: bool,
        append: Option<&Value>,
    ) -> Result<Zeroizing<String>> {
        let doc = &self.original.document;
        let active = match self.active() {
            Some(id) => &doc["spaces"][id],
            None => doc,
        };
        let original = active["notes"].as_array().ok_or(BAD)?;
        let mut notes: Vec<&Value> =
            Vec::with_capacity(original.len() + usize::from(append.is_some()));
        notes.extend(original);
        for (&idx, record) in self.edits.iter() {
            *notes.get_mut(idx).ok_or(BAD_NOTE)? = record.as_ref();
        }
        notes.extend(append);
        self.validate_notes(doc, Some(&notes))?;
        let space = Space {
            fields: active.as_object().ok_or(BAD)?,
            notes,
            routes: self.route_rows.as_ref().map(|rows| rows.as_slice()),
            areas: self.metrics.area_overlay(&active["areas"])?,
            // Only a tracked external space advances its sync marker.
            marker: if self.library() {
                active.get(MARKER)
            } else if standalone {
                None
            } else {
                self.marker.as_ref()
            },
        };
        self.serialize_space(space)
    }

    pub(super) fn serialize_space(&self, space: impl Serialize) -> Result<Zeroizing<String>> {
        let doc = &self.original.document;
        let raw = if let Some(id) = self.active() {
            let spaces = WithField(doc["spaces"].as_object().ok_or(BAD)?, id, space);
            serde_json::to_string(&WithField(doc.as_object().ok_or(BAD)?, "spaces", spaces))
        } else {
            serde_json::to_string(&space)
        };
        raw.map(Zeroizing::new).map_err(|_| BAD)
    }

    // Clone only the live records needed for the layout patch. In particular
    // don't clone the old attachments of a large deleted batch on every save.
    pub(super) fn space_for_layout(&self) -> Result<Value> {
        let doc = &self.original.document;
        let active = self.active().map_or(doc, |id| &doc["spaces"][id]);
        let fields = active.as_object().ok_or(BAD)?;
        let mut copy = Map::with_capacity(fields.len());
        for (key, value) in fields {
            let field = match key.as_str() {
                "notes" => Value::Array(self.live_notes().cloned().collect()),
                "routes" if self.route_rows.is_some() => {
                    Value::Array(self.route_records()?.to_vec())
                }
                _ => value.clone(),
            };
            copy.insert(key.clone(), field);
        }
        if let Some(routes) = &self.route_rows
            && !fields.contains_key("routes")
        {
            copy.insert("routes".into(), Value::Array(routes.as_ref().clone()));
        }
        Ok(Value::Object(copy))
    }

    // Credentials require a note key even inside a password-protected library.
    // Check exactly the records to be serialized, including inactive spaces.
    pub(super) fn validate_notes(&self, doc: &Value, edited: Option<&[&Value]>) -> Result<()> {
        let check = |space: &Value, replacement: Option<&[&Value]>| -> Result<()> {
            if let Some(notes) = replacement {
                notes
                    .iter()
                    .copied()
                    .try_for_each(crate::locked_note::validate)?;
            } else if let Some(notes) = space["notes"].as_array() {
                notes.iter().try_for_each(crate::locked_note::validate)?;
            }
            Ok(())
        };
        if let Some(active) = self.active() {
            for (id, space) in doc["spaces"].as_object().ok_or(BAD)? {
                check(space, if id == active { edited } else { None })?;
            }
        } else {
            check(doc, edited)?;
        }
        Ok(())
    }
}
