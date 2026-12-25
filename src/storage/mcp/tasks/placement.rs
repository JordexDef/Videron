//! First-stage placement, matching settleAreaNotes in area-grid.js.
//! Existing notes, including sealed notes, always get priority.
use super::number;
use serde_json::Value;
use std::collections::HashMap;

fn integer(v: &Value, min: usize, max: usize) -> Option<usize> {
    let n = v.as_f64()?;
    (n.fract() == 0. && n >= min as f64 && n <= max as f64).then_some(n as usize)
}

struct Seats<'a> {
    area: &'a Value,
    cols: usize,
    used: Vec<bool>,
    waiting: usize,
}

impl<'a> Seats<'a> {
    fn new(area: &'a Value) -> Option<Self> {
        let grid = &area["grid"];
        let cols = integer(&grid["cols"], 1, 100)?;
        let rows = integer(&grid["rows"], 1, 100)?;
        Some(Self {
            area,
            cols,
            used: vec![false; cols * rows],
            waiting: 0,
        })
    }

    fn reserve(&mut self, slot: &Value) {
        if let Some(i) = integer(slot, 0, self.used.len() - 1)
            && !self.used[i]
        {
            self.used[i] = true;
        } else {
            self.waiting += 1;
        }
    }

    fn place(&mut self, pending: &mut std::slice::IterMut<'_, Value>, overflow: usize) -> usize {
        // A legacy grid may contain missing or duplicate slot numbers. The
        // loader gives them the first vacancies before placing any new notes.
        self.waiting += overflow;
        let g = &self.area["grid"];
        let dx = integer(&g["spacing"], 24, 320).unwrap_or(184);
        let dy = integer(&g["rowSpacing"], 24, 320).unwrap_or(dx);
        let stages = g["stages"].is_array();
        for (i, &used) in self.used.iter().enumerate() {
            if used {
                continue;
            }
            if self.waiting > 0 {
                self.waiting -= 1;
                continue;
            }
            if stages && i % self.cols != 0 {
                continue;
            }
            let Some(note) = pending.next() else {
                break;
            };
            note["areaId"] = self.area["id"].clone();
            note["slot"] = i.into();
            note["x"] = number(g["x"].as_f64().unwrap_or_default() + (i % self.cols * dx) as f64);
            note["y"] = number(g["y"].as_f64().unwrap_or_default() + (i / self.cols * dy) as f64);
        }
        self.waiting
    }
}

pub(super) fn settle(space: &Value, root: &Value, added: &mut [Value]) {
    let Some(mut id) = root["areaId"].as_str() else {
        return;
    };
    let mut by_id: HashMap<_, _> = space["areas"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a["id"].as_str()?, a)))
        .collect();
    let mut grids = Vec::new();
    let mut index = HashMap::new();
    let mut folder = Value::Null;
    // Removing each visited ancestor also ends cycles in old imports.
    while let Some(area) = by_id.remove(id) {
        let Some(seats) = Seats::new(area) else {
            folder = area["id"].clone();
            break;
        };
        index.insert(id, grids.len());
        grids.push(seats);
        let Some(parent) = area["parentId"].as_str() else {
            break;
        };
        id = parent;
    }
    let mut pending = added.iter_mut();
    if !grids.is_empty() {
        for n in space["notes"].as_array().into_iter().flatten() {
            if let Some(&i) = n["areaId"].as_str().and_then(|id| index.get(id)) {
                grids[i].reserve(&n["slot"]);
            }
        }
        let mut overflow = 0;
        for g in &mut grids {
            overflow = g.place(&mut pending, overflow);
            if pending.len() == 0 {
                return;
            }
        }
    }
    for n in pending {
        n["areaId"] = folder.clone();
    }
}
