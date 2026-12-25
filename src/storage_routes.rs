//! Edits are scoped to the current space. Never prune an unavailable note
//! here. Restoring it should also restore all its visits.
use super::*;
use crate::routes::{Route, Stop};

const BAD_ROUTE: &str = "Некорректный маршрут";
const EMPTY: &str = "Добавьте хотя бы одну остановку";
const PRIVATE: &str = "Выберите незашифрованную заметку";

pub(super) fn next_revision() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn fields(row: &Value) -> Option<(&str, &str, &[Value])> {
    let id = row.get("id")?.as_str()?;
    let name = row.get("name")?.as_str()?;
    let stops = row.get("stops")?.as_array()?;
    Some((id, name, stops))
}

fn visit(row: &Value) -> Option<(&str, Option<&str>)> {
    let id = row.get("noteId")?.as_str().filter(|s| !s.is_empty())?;
    Some((id, row.get("fragment").and_then(Value::as_str)))
}

/// Complete only recognized legacy visits. Preserve unknown rows, unavailable
/// targets and extension data. Never invent or remove a visit at open time.
pub(super) fn repaired_rows(space: &Value) -> Option<Arc<Vec<Value>>> {
    let rows = space.get("routes")?.as_array()?;
    let mut fixed: Option<Vec<Value>> = None;
    for (i, row) in rows.iter().enumerate() {
        let Some((_, _, stops)) = fields(row) else {
            continue;
        };
        for (j, stop) in stops.iter().enumerate() {
            if visit(stop).is_some() && stop.get("fragment").is_none() {
                fixed.get_or_insert_with(|| rows.clone())[i]["stops"][j]["fragment"] = Value::Null;
            }
        }
    }
    fixed.map(Arc::new)
}

impl Store {
    pub(super) fn route_records(&self) -> Result<&[Value]> {
        if let Some(rows) = &self.route_rows {
            return Ok(rows);
        }
        match self.original_space().get("routes") {
            None | Some(Value::Null) => Ok(&[]),
            Some(Value::Array(rows)) => Ok(rows),
            _ => Err(BAD_ROUTE),
        }
    }

    pub(super) fn changed_routes(&self) -> Option<&[Value]> {
        let rows = self.route_rows.as_ref()?;
        if self
            .saved_route_rows
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, rows))
        {
            return None;
        }
        Some(rows)
    }

    fn edit_routes(&mut self) -> Result<&mut Vec<Value>> {
        if self.route_rows.is_none() {
            self.route_rows = Some(Arc::new(self.route_records()?.to_vec()));
        }
        Ok(Arc::make_mut(self.route_rows.as_mut().unwrap()))
    }

    /// Same across background snapshots. Reopening or switching workspaces
    /// invalidates a cached route even if that space has the same route IDs.
    pub fn routes_revision(&self) -> u64 {
        self.routes_revision
    }

    pub fn routes(&self) -> Vec<Route> {
        self.route_records()
            .unwrap_or_default()
            .iter()
            .filter_map(|row| {
                let (id, name, items) = fields(row)?;
                let stops = items
                    .iter()
                    .filter_map(visit)
                    .map(|(note, key)| Stop {
                        note_id: note.to_owned(),
                        fragment: key.map(str::to_owned),
                    })
                    .collect();
                Some(Route {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    stops,
                })
            })
            .collect()
    }

    /// The draft stays outside the Store until explicit confirmation.
    pub fn new_route(&self) -> Result<Route> {
        let id = catalog::new_id()?;
        if self.route_records()?.iter().any(|r| r["id"] == id) {
            return Err(BAD_ROUTE);
        }
        Ok(Route {
            id,
            ..Default::default()
        })
    }

    pub fn save_route(&mut self, route: &Route) -> Result<()> {
        if route.stops.is_empty() {
            return Err(EMPTY);
        }
        if route.id.is_empty() || route.name.contains(['\n', '\r', '\0']) {
            return Err(BAD_ROUTE);
        }
        let rows = self.route_records()?;
        let index = rows.iter().position(|r| r["id"] == route.id);
        let name = route.name.trim();
        let name = if name.is_empty() {
            let slot = rows[..index.unwrap_or(rows.len())]
                .iter()
                .filter_map(fields)
                .count()
                + 1;
            format!("Маршрут {slot}")
        } else {
            name.to_owned()
        };
        let original = match index {
            Some(i) => {
                let (_, old_name, stops) = fields(&rows[i]).ok_or(BAD_ROUTE)?;
                if old_name == name
                    && stops.len() == route.stops.len()
                    && stops.iter().zip(&route.stops).all(|(item, stop)| {
                        visit(item) == Some((stop.note_id.as_str(), stop.fragment.as_deref()))
                    })
                {
                    return Ok(());
                }
                stops
            }
            None => &[][..],
        };

        // Preserve unknown fields and the order of identical visits. Each
        // bucket is a queue of indices, with links in one flat allocation.
        let mut first = HashMap::with_capacity(original.len());
        let mut next = vec![None; original.len()];
        for (i, item) in original.iter().enumerate().rev() {
            if let Some(key) = visit(item) {
                next[i] = first.insert(key, Some(i)).flatten();
            }
        }
        // Validate the entire edit before touching the document. Reuse
        // existing JSON by moving it once, including visits to missing notes.
        enum Source {
            Stored(usize),
            Added(Value),
        }
        let mut plan = Vec::with_capacity(route.stops.len());
        for stop in &route.stops {
            let key = (stop.note_id.as_str(), stop.fragment.as_deref());
            if let Some(head) = first.get_mut(&key)
                && let Some(i) = *head
            {
                *head = next[i];
                plan.push(Source::Stored(i));
            } else {
                if self.public_note(&stop.note_id).is_none() {
                    return Err(PRIVATE);
                }
                plan.push(Source::Added(
                    serde_json::to_value(stop).map_err(|_| BAD_ROUTE)?,
                ));
            }
        }
        let rows = self.edit_routes()?;
        let row = match index {
            Some(i) => &mut rows[i],
            None => {
                rows.push(json!({"id":route.id, "name":name, "stops":[]}));
                rows.last_mut().unwrap()
            }
        };
        let stops = row["stops"].as_array_mut().expect("validated route");
        *stops = plan
            .into_iter()
            .map(|source| match source {
                Source::Stored(i) => stops[i].take(),
                Source::Added(value) => value,
            })
            .collect();
        row["name"] = Value::String(name);
        self.routes_revision = next_revision();
        self.pending = true;
        Ok(())
    }

    pub fn delete_route(&mut self, id: &str) -> Result<()> {
        let i = self
            .route_records()?
            .iter()
            .position(|r| fields(r).is_some_and(|(key, _, _)| key == id))
            .ok_or(BAD_ROUTE)?;
        self.edit_routes()?.remove(i);
        self.routes_revision = next_revision();
        self.pending = true;
        Ok(())
    }
}
