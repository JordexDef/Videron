//! Build the extension once on pointer-up. The entire rectangle becomes one Doc edit.
use super::*;

pub(super) fn expanded(a: Cell, b: Cell, to: Cell) -> Option<(Cell, Cell)> {
    let vertical = a.0.saturating_sub(to.0) + to.0.saturating_sub(b.0);
    let horizontal = a.1.saturating_sub(to.1) + to.1.saturating_sub(b.1);
    if vertical == 0 && horizontal == 0 {
        return None;
    }
    if vertical >= horizontal {
        Some((Cell(a.0.min(to.0), a.1), Cell(b.0.max(to.0), b.1)))
    } else {
        Some((Cell(a.0, a.1.min(to.1)), Cell(b.0, b.1.max(to.1))))
    }
}

mod calendar;
mod numbers;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use videron_map::legacy_table::{Table, parse_all, preview_cell, stored_cell};

type Series = Box<dyn Fn(i32) -> Option<String>>;

fn series(raw: &[String]) -> Option<Series> {
    if raw.is_empty() || raw.iter().any(|s| s.is_empty() || s.len() > 32_768) {
        return None;
    }
    calendar::dates(raw)
        .or_else(|| numbers::numeric(raw))
        .or_else(|| calendar::named(raw))
        .or_else(|| numbers::labels(raw))
}

struct Plan {
    axis: Axis,
    first: Cell,
    last: Cell,
    from: usize,
    through: usize,
    lanes: std::ops::RangeInclusive<usize>,
}
impl Plan {
    fn new(t: &Value, a: Cell, b: Cell, to: Cell) -> Option<Self> {
        let grid = Grid::of(t)?;
        let limit = grid.fill_limit();
        if a.min(b) != a || b.min(grid.last()) != b || to.min(limit) != to {
            return None;
        }
        let (first, last) = expanded(a, b, to)?;
        let (axis, lanes) = if first.0 != a.0 || last.0 != b.0 {
            (Rows, a.1..=b.1)
        } else {
            (Cols, a.0..=b.0)
        };
        let (from, through) = if axis.coordinate(first) < axis.coordinate(a) {
            (axis.coordinate(first), axis.coordinate(a) - 1)
        } else {
            (axis.coordinate(b) + 1, axis.coordinate(last))
        };
        Some(Self {
            axis,
            first,
            last,
            from,
            through,
            lanes,
        })
    }
}

fn position(axis: Axis, lane: usize, n: usize) -> Cell {
    match axis {
        Rows => Cell(n, lane),
        Cols => Cell(lane, n),
    }
}

// Old files can spell A1 as $A$1 or a1. Preserve that spelling when writing
// back. Normal tables need no extra key map.
struct Input<'a> {
    cells: &'a Value,
    aliases: OnceCell<HashMap<(usize, usize), &'a str>>,
    elements: &'a [Value],
    index: usize,
    calculated: OnceCell<Option<Table>>,
}
impl<'a> Input<'a> {
    fn new(block: &'a Value, index: usize) -> Option<Self> {
        let elements = block["board"]["elements"].as_array()?;
        let cells = &elements.get(index)?["cells"];
        Some(Self {
            cells,
            aliases: OnceCell::new(),
            elements,
            index,
            calculated: OnceCell::new(),
        })
    }
    fn key(&self, cell: Cell) -> String {
        self.aliases
            .get_or_init(|| {
                let mut aliases = HashMap::new();
                if let Some(raw) = self.cells.as_object() {
                    for name in raw.keys() {
                        if name.len() <= 7
                            && name.bytes().any(|b| b == b'$' || b.is_ascii_lowercase())
                            && let Some(Cell(r, c)) = operations::coordinates(name)
                            && !raw.contains_key(&address(r, c))
                        {
                            // Same canonical-first lookup as Slot::value, without
                            // scanning all source keys for each empty destination.
                            aliases.entry((r, c)).or_insert(name.as_str());
                        }
                    }
                }
                aliases
            })
            .get(&(cell.0, cell.1))
            .map_or_else(|| cell.label(), |s| (*s).to_owned())
    }
    fn frozen(&self, cell: Cell) -> Option<String> {
        let table = self
            .calculated
            .get_or_init(|| parse_all(self.elements).get_mut(self.index)?.take())
            .as_ref()?;
        let value = table.cell(cell.0, cell.1);
        Some(if let Some(n) = value.number {
            n.to_string()
        } else if value.text.is_empty() {
            String::new()
        } else {
            format!("'{}", value.text)
        })
    }
    fn lane(&self, axis: Axis, k: usize, a: Cell, b: Cell, copy: bool) -> Option<Lane> {
        let start = axis.coordinate(a);
        let mut values = Vec::new();
        for n in start..=axis.coordinate(b) {
            let cell = position(axis, k, n);
            let text = match stored_cell(&self.elements[self.index], cell.0, cell.1) {
                Some(Value::String(s)) if s.len() > 32_768 => return None,
                Some(Value::String(s)) if copy && s.starts_with('=') => self.frozen(cell)?,
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => String::new(),
            };
            values.push(text)
        }
        let rule = if copy { None } else { series(&values) };
        Some(Lane {
            axis,
            k,
            start,
            values,
            rule,
        })
    }
}

struct Lane {
    axis: Axis,
    k: usize,
    start: usize,
    values: Vec<String>,
    rule: Option<Series>,
}
impl Lane {
    fn template(&self, n: usize) -> (Cell, &str) {
        let offset = (n as i32 - self.start as i32).rem_euclid(self.values.len() as i32) as usize;
        (
            position(self.axis, self.k, self.start + offset),
            &self.values[offset],
        )
    }
    fn at(&self, n: usize, copy: bool) -> String {
        if !copy
            && let Some(value) = self
                .rule
                .as_ref()
                .and_then(|f| f(n as i32 - self.start as i32))
        {
            return value;
        }
        let (source, raw) = self.template(n);
        if copy {
            return raw.to_owned();
        }
        operations::copy_formula(raw, source, position(self.axis, self.k, n))
    }
}

// One cache per axis per gesture. Moving the pointer within a cell does
// not reparse the selection or evaluate all sheets. Ctrl switches immediately.
#[derive(Default)]
pub(super) struct Preview {
    rows: OnceCell<Option<PreviewLane>>,
    cols: OnceCell<Option<PreviewLane>>,
}
struct PreviewLane {
    fill: Lane,
    dependencies: RefCell<HashMap<usize, Option<Lane>>>,
    frozen: RefCell<HashMap<usize, String>>,
    last: RefCell<Option<(usize, String, String)>>,
}

// An apostrophe protects literal text in storage only.
fn visible(mut text: String) -> String {
    if text.starts_with('\'') {
        text.remove(0);
    }
    text
}

impl PreviewLane {
    fn projected(&self, input: &Input<'_>, plan: &Plan, a: Cell, b: Cell, n: usize) -> String {
        let raw = self.fill.at(n, false);
        if !raw.starts_with('=') {
            return visible(raw);
        }
        let Cell(r, c) = position(plan.axis, self.fill.k, n);
        // Only make another lane when the extreme formula depends on it.
        // Querying an untouched cell delegates to the original workbook.
        let mut deps = self.dependencies.borrow_mut();
        preview_cell(input.elements, input.index, r, c, |row, col| {
            let (j, k) = match plan.axis {
                Rows => (row, col),
                Cols => (col, row),
            };
            if !(plan.from..=plan.through).contains(&j) || !plan.lanes.contains(&k) {
                return None;
            }
            if k == self.fill.k {
                return Some(if j == n {
                    raw.clone()
                } else {
                    self.fill.at(j, false)
                });
            }
            let lane = deps
                .entry(k)
                .or_insert_with(|| input.lane(plan.axis, k, a, b, false))
                .as_ref()?;
            Some(lane.at(j, false))
        })
        .unwrap_or(raw)
    }
    fn copied(&self, input: &Input<'_>, n: usize) -> String {
        let (source, raw) = self.fill.template(n);
        if !raw.starts_with('=') {
            return visible(raw.to_owned());
        }
        self.frozen
            .borrow_mut()
            .entry(self.fill.axis.coordinate(source))
            .or_insert_with(|| {
                preview_cell(input.elements, input.index, source.0, source.1, |_, _| None)
                    .unwrap_or_else(|| raw.to_owned())
            })
            .clone()
    }
}
impl Preview {
    pub(super) fn at(
        &self,
        block: &Value,
        index: usize,
        a: Cell,
        b: Cell,
        to: Cell,
    ) -> Option<(String, String)> {
        let plan = Plan::new(&block["board"]["elements"][index], a, b, to)?;
        let cache = if plan.axis == Rows {
            &self.rows
        } else {
            &self.cols
        };
        let input = Input::new(block, index)?;
        let preview = cache
            .get_or_init(|| {
                let k = *plan.lanes.end();
                let fill = input.lane(plan.axis, k, a, b, false)?;
                Some(PreviewLane {
                    fill,
                    dependencies: RefCell::default(),
                    frozen: RefCell::default(),
                    last: RefCell::default(),
                })
            })
            .as_ref()?;
        let n = if plan.from < preview.fill.start {
            plan.from
        } else {
            plan.through
        };
        let mut last = preview.last.borrow_mut();
        if last.as_ref().is_none_or(|(prev, _, _)| *prev != n) {
            let value = preview.projected(&input, &plan, a, b, n);
            let copy = preview.copied(&input, n);
            *last = Some((n, value, copy))
        }
        last.as_ref()
            .map(|(_, value, copy)| (value.clone(), copy.clone()))
    }
}

#[cfg(test)]
pub(super) fn preview(
    block: &Value,
    index: usize,
    a: Cell,
    b: Cell,
    to: Cell,
) -> Option<(String, String)> {
    Preview::default().at(block, index, a, b, to)
}

pub(super) fn extend(
    block: &mut Value,
    index: usize,
    a: Cell,
    b: Cell,
    to: Cell,
    copy: bool,
) -> Option<(Cell, Cell)> {
    let plan = Plan::new(&block["board"]["elements"][index], a, b, to)?;
    let input = Input::new(block, index)?;
    let mut pending = Vec::new();
    let mut bytes = 0;
    for k in plan.lanes {
        let lane = input.lane(plan.axis, k, a, b, copy)?;
        for n in plan.from..=plan.through {
            let text = lane.at(n, copy);
            let key = input.key(position(plan.axis, k, n));
            if input
                .cells
                .get(&key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                == text
                && !input.cells[&key].is_number()
            {
                continue;
            }
            bytes += text.len();
            if text.len() > 32_768 || bytes > 8 * 1024 * 1024 {
                return None;
            }
            pending.push((key, text));
        }
    }
    // Append only after validating every value. The caller publishes this
    // board once, so undo removes the added cells and the new axis together.
    let g = Grid::of(&block["board"]["elements"][index])?;
    let count = plan.axis.length(g);
    let needed = plan.axis.coordinate(plan.last) + 1;
    if needed > count {
        operations::apply(
            block,
            &Selection::new(index, a),
            Action::Insert(plan.axis, count, needed - count),
        )?;
    }
    if !pending.is_empty() {
        let target = &mut block["board"]["elements"][index]["cells"];
        if target.is_null() {
            *target = json!({})
        }
        let cells = target.as_object_mut()?;
        for (key, value) in pending {
            if value.is_empty() {
                cells.remove(&key);
            } else {
                cells.insert(key, value.into());
            }
        }
    }
    Some((plan.first, plan.last))
}

#[cfg(test)]
mod tests;
