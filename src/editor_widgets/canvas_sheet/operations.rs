//! Structural changes operate on a copy of the complete board. Cell addresses,
//! peer table references, headers and chart ranges move as one undoable edit.
use super::*;

pub(super) fn coordinates(raw: &str) -> Option<Cell> {
    let (r, c) = videron_map::legacy_table::coordinates(raw)?;
    Some(Cell(r, c))
}
fn formatted(raw: &str, cell: Cell) -> String {
    let col = if raw.starts_with('$') { "$" } else { "" };
    let row = if raw.trim_start_matches('$').contains('$') {
        "$"
    } else {
        ""
    };
    format!("{col}{}{row}{}", column(cell.1), cell.0 + 1)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Axis {
    Rows,
    Cols,
}
impl Axis {
    pub fn coordinate(self, cell: Cell) -> usize {
        match self {
            Rows => cell.0,
            Cols => cell.1,
        }
    }
    pub fn length(self, g: Grid) -> usize {
        match self {
            Rows => g.rows,
            Cols => g.cols,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Rows => "rows",
            Cols => "cols",
        }
    }
    fn header(self) -> &'static str {
        match self {
            Rows => "headerRows",
            Cols => "headerCols",
        }
    }
    fn max(self) -> usize {
        match self {
            Rows => MAX_ROWS,
            Cols => MAX_COLS,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Insert(Axis, usize, usize),
    Delete(Axis),
    Header(Axis),
    Toggle(&'static str),
    Clear,
}
fn headers(t: &Value, a: Axis) -> BTreeSet<usize> {
    t[a.header()]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            v.as_u64()
                .filter(|n| *n < a.max() as u64)
                .map(|n| n as usize)
        })
        .collect()
}

pub(super) fn has_header(t: &Value, a: Axis, index: usize) -> bool {
    headers(t, a).contains(&index)
}

struct Edit {
    axis: Axis,
    insert: Option<(usize, usize)>,
    deleted: Vec<usize>,
}
impl Edit {
    fn remap(&self, i: usize) -> Option<usize> {
        if let Some((at, n)) = self.insert {
            let next = if i >= at { i.checked_add(n)? } else { i };
            return (next < self.axis.max()).then_some(next);
        }
        let count = self.deleted.binary_search(&i).err()?;
        Some(i - count)
    }
    fn remap_address(&self, raw: &str, other: Option<usize>) -> Option<String> {
        let Some(mut cell) = coordinates(raw) else {
            return Some(raw.to_owned());
        };
        let index = match self.axis {
            Rows => &mut cell.0,
            Cols => &mut cell.1,
        };
        if let Some(end) = other {
            while self.deleted.binary_search(index).is_ok() {
                if *index == end {
                    return None;
                }
                if *index < end {
                    *index += 1
                } else {
                    *index -= 1
                }
            }
        }
        *index = self.remap(*index)?;
        Some(formatted(raw, cell))
    }
    fn formula(&self, s: &str, own: bool, name: &str) -> String {
        rewrite_formula(
            s,
            |sheet| sheet.map_or(own, |t| t.to_lowercase() == name),
            |raw, other| self.remap_address(raw, other.map(|cell| self.axis.coordinate(cell))),
        )
    }
    fn apply(&self, block: &mut Value, idx: usize, g: Grid) {
        let elements = block["board"]["elements"].as_array_mut().unwrap();
        let target = &mut elements[idx];
        let axis = self.axis;
        let name = references::sheet_name(target).to_lowercase();
        let id = target["id"].clone();
        let count = axis.length(g);
        let after = (count + self.insert.map_or(0, |(_, n)| n) - self.deleted.len()).max(1);
        let origin = cm::world_point(target, Pos::default());
        let mut size = cm::object_size(target);
        match axis {
            Rows => size.y = g.y + g.dy * after as f32,
            Cols => size.x = g.x + g.dx * after as f32,
        }
        target[axis.key()] = after.into();
        cm::set_size_at(target, size, origin);
        if self.insert.is_some_and(|(at, _)| at == count) {
            return;
        }
        let h = headers(target, axis)
            .into_iter()
            .filter_map(|i| self.remap(i))
            .collect::<Vec<_>>();
        target[axis.header()] = h.into();
        if let Some(cells) = target["cells"].as_object_mut() {
            for (key, value) in std::mem::take(cells) {
                if let Some(to) = self.remap_address(&key, None) {
                    cells.insert(to, value);
                }
            }
        }
        for (j, element) in elements.iter_mut().enumerate() {
            if element["type"] == "chart" && !id.is_null() && element["tableId"] == id {
                if let Some(r) = element["range"].as_str() {
                    let new = self.formula(&format!("={r}"), true, &name);
                    element["range"] = new[1..].into();
                }
            } else if element["type"] == "table"
                && let Some(data) = element["cells"].as_object_mut()
            {
                for (_, v) in data.iter_mut() {
                    if let Some(s) = v.as_str().filter(|s| s.trim_start().starts_with('=')) {
                        *v = self.formula(s, idx == j, &name).into();
                    }
                }
            }
        }
    }
}

pub(super) fn apply(block: &mut Value, state: &Selection, action: Action) -> Option<Cell> {
    let idx = state.index;
    let grid = Grid::of(&block["board"]["elements"][idx])?;
    let target = &mut block["board"]["elements"][idx];
    let mut at = state.anchor;
    match action {
        Action::Insert(axis, i, n) => {
            if n == 0 || i > axis.length(grid) || n > axis.max() - axis.length(grid) {
                return None;
            }
            Edit {
                axis,
                insert: Some((i, n)),
                deleted: vec![],
            }
            .apply(block, idx, grid);
            match axis {
                Rows => at.0 = i,
                Cols => at.1 = i,
            }
        }
        Action::Delete(axis) => {
            let deleted = state.indices(axis);
            if deleted.last().is_none_or(|&i| i >= axis.length(grid)) {
                return None;
            }
            let remaining = axis.length(grid).saturating_sub(deleted.len());
            let i = deleted[0].min(remaining.saturating_sub(1));
            Edit {
                axis,
                insert: None,
                deleted,
            }
            .apply(block, idx, grid);
            match axis {
                Rows => at.0 = i,
                Cols => at.1 = i,
            }
        }
        Action::Header(axis) => {
            let mut list = headers(target, axis);
            let indices = state.indices(axis);
            let clear = indices.iter().all(|i| list.contains(i));
            for i in indices {
                if clear {
                    list.remove(&i);
                } else {
                    list.insert(i);
                }
            }
            target[axis.header()] = list.into_iter().collect::<Vec<_>>().into();
        }
        Action::Toggle(key) => {
            let origin = cm::world_point(target, Pos::default());
            target[key] = (target[key] == false).into();
            let next = Grid::of(target)?;
            let size = Pos {
                x: next.x + grid.dx * grid.cols as f32,
                y: next.y + grid.dy * grid.rows as f32,
            };
            cm::set_size_at(target, size, origin);
        }
        Action::Clear => {
            if let Some(cells) = target["cells"].as_object_mut() {
                let rows = state.indices(Rows);
                let cols = state.indices(Cols);
                cells.retain(|key, _| {
                    coordinates(key).is_none_or(|Cell(r, c)| {
                        rows.binary_search(&r).is_err() || cols.binary_search(&c).is_err()
                    })
                });
            }
        }
    }
    if matches!(
        action,
        Action::Insert(..) | Action::Delete(_) | Action::Toggle(_)
    ) {
        cm::refresh_bindings(&mut block["board"]);
    }
    Some(at)
}

// Rewrite a complete reference at once. A deleted or out-of-bounds target
// must become #REF!, not an invalid qualified token like 'Sales'::#REF!.
fn rewrite_formula(
    s: &str,
    applies: impl Fn(Option<&str>) -> bool,
    remap: impl Fn(&str, Option<Cell>) -> Option<String>,
) -> String {
    let mut next = String::new();
    let mut last = 0;
    for (first, second) in references::ranges(s) {
        if !applies(first.sheet.as_deref())
            || second
                .as_ref()
                .and_then(|r| r.sheet.as_deref())
                .is_some_and(|name| !applies(Some(name)))
        {
            continue;
        }
        let start = remap(
            first.cell,
            second.as_ref().and_then(|r| coordinates(r.cell)),
        );
        let end = second
            .as_ref()
            .and_then(|r| remap(r.cell, coordinates(first.cell)));
        if let Some(start) = start
            && (second.is_none() || end.is_some())
        {
            next.push_str(&s[last..first.address.start]);
            next.push_str(&start);
            if let (Some(b), Some(end)) = (&second, end) {
                next.push_str(&s[first.address.end..b.address.start]);
                next.push_str(&end);
            }
        } else {
            next.push_str(&s[last..first.range.start]);
            next.push_str("#REF!");
        }
        last = second.map_or(first.range.end, |r| r.range.end);
    }
    next.push_str(&s[last..]);
    next
}

pub(super) fn copy_formula(s: &str, from: Cell, to: Cell) -> String {
    if !s.trim_start().starts_with('=') {
        return s.to_owned();
    }
    rewrite_formula(
        s,
        |_| true,
        |addr, _| {
            let Some(Cell(row, col)) = coordinates(addr) else {
                return Some(addr.to_owned());
            };
            let shift = |n: usize, a: usize, b: usize, fixed: bool| {
                if fixed {
                    Some(n)
                } else {
                    (n + b).checked_sub(a)
                }
            };
            let row = shift(
                row,
                from.0,
                to.0,
                addr.trim_start_matches('$').contains('$'),
            );
            let col = shift(col, from.1, to.1, addr.starts_with('$'));
            let to = Cell(row?, col?);
            (to.0 < MAX_ROWS && to.1 < MAX_COLS).then(|| formatted(addr, to))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{Action, Cell, Cols, Grid, Rows, Selection, apply, cm};

    #[test]
    fn rotated_sheet_edits_keep_the_same_visible_origin_and_cell_hits() {
        let mut block = serde_json::json!({"board":{"elements":[{
            "type":"table","id":"sheet","x":22,"y":14,"w":318,"h":187,"angle":-37,
            "rows":5,"cols":4,"cells":{"B2":"2"}
        },{
            "type":"arrow","endBinding":{"id":"sheet","u":1,"v":1}
        }]}});
        let origin = cm::corners(&block["board"]["elements"][0])[0];
        let selected = Selection::new(0, Cell(2, 2));
        for action in [
            Action::Insert(Rows, 2, 4),
            Action::Insert(Cols, 2, 3),
            Action::Toggle("showName"),
            Action::Toggle("showColumnLetters"),
            Action::Toggle("showRowNumbers"),
            Action::Delete(Rows),
            Action::Delete(Cols),
        ] {
            apply(&mut block, &selected, action).unwrap();
            let e = &block["board"]["elements"][0];
            assert!((cm::corners(e)[0] - origin).norm2() < 0.0001);
            let arrow = cm::points(&block["board"]["elements"][1]);
            assert!((cm::corners(e)[2] - arrow[1]).norm2() < 0.0001);
            let grid = Grid::of(e).unwrap();
            let local = (grid.origin(Cell(1, 1)) + grid.corner(Cell(1, 1))) * 0.5;
            let hit = grid.cell(cm::local_point(e, cm::world_point(e, local)));
            assert_eq!(hit, Cell(1, 1));
            assert_eq!(e["cells"][hit.label()], "2");
        }
    }
}
