//! Repair only references affected by the merge. In particular a note that
//! survives a deletion conflict gets its incoming links back.
use super::{INVALID, Index, Result, Value, strings};
use std::collections::{HashMap, HashSet};

pub(super) fn links(notes: &mut [Value], sources: &[Index<'_>; 3]) {
    let [base, left, right] = sources;
    if base.ids == left.ids && base.ids == right.ids {
        return;
    }
    let ids: HashSet<_> = notes.iter().filter_map(|v| v["id"].as_str()).collect();
    let mut removed = HashSet::new();
    let mut survivors = HashMap::new();
    for index in sources {
        removed.extend(index.ids.iter().copied().filter(|id| !ids.contains(id)));
    }
    for &id in &base.ids {
        if ids.contains(id) {
            if !left.items.contains_key(id) {
                survivors.insert(id, 2);
            } else if !right.items.contains_key(id) {
                survivors.insert(id, 1);
            }
        }
    }
    if removed.is_empty() && survivors.is_empty() {
        return;
    }
    for note in notes {
        if let Some(links) = note.get_mut("links").and_then(Value::as_array_mut) {
            links.retain(|v| v.as_str().is_none_or(|id| !removed.contains(id)));
        }
        let Some(id) = note["id"].as_str() else {
            continue;
        };
        let Some(original) = base.items.get(id) else {
            continue;
        };
        if survivors.is_empty() {
            continue;
        }
        let mut present: HashSet<_> = strings(note.get("links")).collect();
        let mut restore = vec![];
        let mut sets: [Option<HashSet<&str>>; 3] = Default::default();
        for t in strings(original.get("links")) {
            let Some(&side) = survivors.get(t) else {
                continue;
            };
            if present.contains(t) {
                continue;
            }
            let set = sets[side].get_or_insert_with(|| {
                strings(sources[side].items.get(id).and_then(|n| n.get("links"))).collect()
            });
            if set.contains(t) && present.insert(t) {
                restore.push(Value::from(t));
            }
        }
        if !restore.is_empty() {
            if let Some(links) = note["links"].as_array_mut() {
                links.extend(restore);
            } else {
                note["links"] = Value::Array(restore);
            }
        }
    }
}

fn integer(v: &Value, min: usize, max: usize) -> Option<usize> {
    let f = v.as_f64()?;
    (f.fract() == 0.0 && f >= min as f64 && f <= max as f64).then_some(f as usize)
}

struct Grid {
    cols: usize,
    size: usize,
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    used: HashSet<usize>,
    next: usize,
}

impl Grid {
    fn read(value: &Value) -> Option<Self> {
        let cols = integer(&value["cols"], 1, 100)?;
        let rows = integer(&value["rows"], 1, 100)?;
        let dx = integer(&value["spacing"], 24, 320).unwrap_or(184);
        Some(Self {
            cols,
            size: cols * rows,
            x: value["x"].as_f64().unwrap_or_default(),
            y: value["y"].as_f64().unwrap_or_default(),
            dx: dx as f64,
            dy: integer(&value["rowSpacing"], 24, 320).unwrap_or(dx) as f64,
            next: 0,
            used: HashSet::new(),
        })
    }

    fn set_position(&self, n: &mut Value, slot: usize) {
        for (k, v) in [
            ("x", self.x + (slot % self.cols) as f64 * self.dx),
            ("y", self.y + (slot / self.cols) as f64 * self.dy),
        ] {
            if n[k].as_f64() != Some(v) {
                n[k] = if v.fract() == 0. && v.abs() < (1u64 << 53) as f64 {
                    Value::from(v as i64)
                } else {
                    Value::from(v)
                };
            }
        }
    }

    fn vacancy(&mut self) -> Option<usize> {
        while self.next < self.size {
            let s = self.next;
            self.next += 1;
            if !self.used.contains(&s) {
                return Some(s);
            }
        }
        None
    }
}

// Reattach a newly created child to the nearest surviving ancestor after a
// concurrent folder deletion. Collapse deleted chains just once per folder.
fn removed_parents<'a>(
    ids: &HashMap<String, usize>,
    sources: [&'a Value; 3],
) -> HashMap<&'a str, Option<usize>> {
    let mut missing = HashMap::new();
    for space in sources {
        for a in space["areas"].as_array().into_iter().flatten() {
            if let Some(id) = a["id"].as_str()
                && !ids.contains_key(id)
            {
                missing.entry(id).or_insert_with(|| a["parentId"].as_str());
            }
        }
    }
    let mut result = HashMap::new();
    let mut path = vec![];
    for &start in missing.keys() {
        let mut current = Some(start);
        let target = loop {
            let Some(id) = current else {
                break None;
            };
            if let Some(i) = ids.get(id) {
                break Some(*i);
            }
            if let Some(i) = result.get(id) {
                break *i;
            }
            result.insert(id, None);
            path.push(id);
            current = missing.get(id).copied().flatten();
        };
        for id in path.drain(..) {
            result.insert(id, target);
        }
    }
    result
}

fn reference(v: &mut Value, field: &str, target: Option<usize>, ids: &[String]) {
    match target {
        Some(i) if v[field] != ids[i] => v[field] = Value::from(ids[i].as_str()),
        None if !v[field].is_null() => v[field] = Value::Null,
        _ => {}
    }
}

pub(super) fn workspace(doc: &mut Value, sources: [&Value; 3]) -> Result<()> {
    let areas = doc["areas"].as_array_mut().ok_or(INVALID)?;
    let names: Vec<_> = areas
        .iter()
        .map(|a| a["id"].as_str().unwrap().to_owned())
        .collect();
    let by_id: HashMap<_, _> = names.iter().cloned().zip(0..).collect();
    let missing = removed_parents(&by_id, sources);
    let resolve = |v: &Value| {
        v.as_str().and_then(|id| {
            by_id
                .get(id)
                .copied()
                .or_else(|| missing.get(id).copied().flatten())
        })
    };
    let mut parent: Vec<_> = areas.iter().map(|a| resolve(&a["parentId"])).collect();
    // Two individually legal parent edits can form a cycle. Cut its final
    // edge in file order as in normalizeAreaTree, without recursive descent.
    let mut visited = vec![None; areas.len()];
    for start in 0..areas.len() {
        let mut i = start;
        while visited[i].is_none() {
            visited[i] = Some(start);
            let Some(p) = parent[i] else {
                break;
            };
            if visited[p] == Some(start) {
                parent[i] = None;
                break;
            }
            i = p;
        }
    }
    let mut grids = Vec::with_capacity(areas.len());
    for (i, a) in areas.iter_mut().enumerate() {
        reference(a, "parentId", parent[i], &names);
        grids.push(Grid::read(&a["grid"]));
    }
    // Ink and frame members must follow the same parent if it disappeared.
    for a in doc
        .get_mut("mapInk")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        reference(a, "areaId", resolve(&a["areaId"]), &names);
    }

    let notes = doc["notes"].as_array_mut().ok_or(INVALID)?;
    let mut waiting = HashMap::<usize, Vec<usize>>::new();
    let mut order = vec![];
    let mut sealed = HashSet::new();
    for (i, n) in notes.iter_mut().enumerate() {
        if let Some(s) = n.get("sealed") {
            if s.as_str().is_none_or(str::is_empty)
                || ["title", "plain"]
                    .iter()
                    .any(|&k| !n[k].is_null() && n[k] != "")
                || ["body", "tags"]
                    .iter()
                    .any(|&k| !n[k].is_null() && n[k].as_array().is_none_or(|x| !x.is_empty()))
                || [
                    "board",
                    "dataText",
                    "dataLanguage",
                    "dataHasHeader",
                    "agentTask",
                ]
                .iter()
                .any(|&k| n.get(k).is_some())
            {
                return Err(INVALID);
            }
            sealed.insert(n["id"].as_str().unwrap().to_owned());
        }
        let area = resolve(&n["areaId"]);
        reference(n, "areaId", area, &names);
        let Some(g) = area.filter(|&j| grids[j].is_some()) else {
            if !n["slot"].is_null() {
                n["slot"] = Value::Null;
            }
            continue;
        };
        let grid = grids[g].as_mut().unwrap();
        if let Some(s) = integer(&n["slot"], 0, grid.size - 1).filter(|s| grid.used.insert(*s)) {
            grid.set_position(n, s);
        } else {
            waiting
                .entry(g)
                .or_insert_with(|| {
                    order.push(g);
                    Vec::new()
                })
                .push(i);
        }
    }
    // Reserve all original seats first. If two devices filled the same slot,
    // the loser gets the next vacant seat, or moves up to the parent folder.
    // Once a grid is full, later siblings can skip it and its full parents.
    let mut full = vec![];
    for source in order {
        let mut target = Some(source);
        for &idx in &waiting[&source] {
            let note = &mut notes[idx];
            let slot = loop {
                let Some(i) = target else {
                    break Value::Null;
                };
                let Some(g) = &mut grids[i] else {
                    break Value::Null;
                };
                if let Some(s) = g.vacancy() {
                    g.set_position(note, s);
                    break Value::from(s);
                }
                full.push(i);
                target = parent[i];
            };
            reference(note, "areaId", target, &names);
            if !slot.is_null() || !note["slot"].is_null() {
                note["slot"] = slot;
            }
        }
        for i in full.drain(..) {
            parent[i] = target;
        }
    }
    if !sealed.is_empty() {
        for route in doc
            .get_mut("routes")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            for stop in route
                .get_mut("stops")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if stop["noteId"]
                    .as_str()
                    .is_some_and(|id| sealed.contains(id))
                    && !stop["fragment"].is_null()
                {
                    stop["fragment"] = Value::Null;
                }
            }
        }
    }
    Ok(())
}
