use super::*;
use videron_map::legacy_table::{Table, parse_all, stored_cell};

impl Selection {
    // The drag bounds only describe the most recent part of an additive selection.
    pub(super) fn extent(&self) -> (Cell, Cell) {
        let (mut a, mut b) = self.range();
        if let (Some(axis), Some(&lo), Some(&hi)) =
            (self.axis, self.extra.first(), self.extra.last())
        {
            match axis {
                Rows => {
                    a.0 = a.0.min(lo);
                    b.0 = b.0.max(hi);
                }
                Cols => {
                    a.1 = a.1.min(lo);
                    b.1 = b.1.max(hi);
                }
            }
        }
        (a, b)
    }

    pub(super) fn ranges(&self) -> Vec<(Cell, Cell)> {
        let (a, b) = self.range();
        let Some(axis) = self.axis.filter(|_| !self.extra.is_empty()) else {
            return vec![(a, b)];
        };
        self.indices(axis)
            .chunk_by(|x, y| *x + 1 == *y)
            .map(|part| {
                let (lo, hi) = (part[0], part[part.len() - 1]);
                match axis {
                    Rows => (Cell(lo, a.1), Cell(hi, b.1)),
                    Cols => (Cell(a.0, lo), Cell(b.0, hi)),
                }
            })
            .collect()
    }

    // A repeated Ctrl/Cmd click may split the active range in two. Keep
    // the closest surviving heading as the new Shift pivot, and represent
    // all other selected indices explicitly. No phantom cell on the last
    // toggle: the caller leaves cell mode when the selection becomes empty.
    pub(super) fn toggle_heading(&self, axis: Axis, grid: Grid, cell: Cell) -> Option<Self> {
        let clicked = axis.coordinate(cell);
        let mut picked: BTreeSet<_> = self.indices(axis).into_iter().collect();
        let removing = picked.remove(&clicked);
        let mut next = Selection::new(self.index, cell);
        if removing {
            let pivot = *picked.iter().min_by_key(|i| i.abs_diff(clicked))?;
            picked.remove(&pivot);
            next.anchor = match axis {
                Rows => Cell(pivot, 0),
                Cols => Cell(0, pivot),
            };
            next.head = next.anchor;
        } else {
            next.drag = Drag::Select;
        }
        next.extra = picked;
        next.select_axis(axis, grid);
        Some(next)
    }

    pub(super) fn contains_cell(&self, cell: Cell) -> bool {
        let (a, b) = self.range();
        cell.min(a) == a && cell.max(b) == b
            || self
                .axis
                .is_some_and(|axis| self.extra.contains(&axis.coordinate(cell)))
    }

    // A row's head is its last column, and vice versa. Following that
    // corner can jump hundreds of cells along the unrelated dimension.
    pub(super) fn reveal_target(&self) -> Cell {
        match self.axis {
            Some(Rows) => Cell(self.head.0, 0),
            Some(Cols) => Cell(0, self.head.1),
            None => self.head,
        }
    }

    pub(super) fn erase_action(&self, key: &str) -> Action {
        match (key, self.axis) {
            ("delete", Some(axis)) => Action::Delete(axis),
            _ => Action::Clear,
        }
    }

    pub(super) fn arrow(
        &self,
        table: &Value,
        grid: Grid,
        key: &str,
        jump: bool,
        shift: bool,
    ) -> Self {
        let axis = if matches!(key, "up" | "down") {
            Rows
        } else {
            Cols
        };
        let direction = if matches!(key, "up" | "left") { -1 } else { 1 };
        let axis_extend = self.axis == Some(axis) && shift && !jump;
        let (anchor, head) = if self.axis.is_some() && !axis_extend {
            self.extent()
        } else {
            (self.anchor, self.head)
        };
        let from = if shift { head } else { anchor };
        let cell = |i| match axis {
            Rows => Cell(i, from.1),
            Cols => Cell(from.0, i),
        };
        let occupied = |i| {
            let at = cell(i);
            stored_cell(table, at.0, at.1).is_some()
        };
        let last = axis.length(grid) - 1;
        let step = |i: usize| i.saturating_add_signed(direction).min(last);
        let start = axis.coordinate(from);
        let mut next = step(start);
        if jump {
            let run = occupied(start) && occupied(next);
            while step(next) != next
                && if run {
                    occupied(step(next))
                } else {
                    !occupied(next)
                }
            {
                next = step(next);
            }
        }
        let mut selected = Selection::new(self.index, if shift { anchor } else { cell(next) });
        selected.head = cell(next);
        if axis_extend {
            selected.select_axis(axis, grid);
        }
        selected
    }

    pub(super) fn total_target(&self, table: &Value) -> Option<Cell> {
        let grid = Grid::of(table)?;
        let (a, b) = self.extent();
        if (a == b && self.axis.is_none()) || b.max(grid.last()) != grid.last() {
            return None;
        }
        (b.0 + 1..MAX_ROWS)
            .find(|&r| stored_cell(table, r, a.1).is_none())
            .map(|r| Cell(r, a.1))
    }

    pub(super) fn statistics(&self, values: &Table) -> (f64, usize) {
        let mut sum = 0.;
        let mut count = 0;
        let cols = self.indices(Cols);
        for r in self.indices(Rows) {
            for &c in &cols {
                if let Some(n) = values.cell(r, c).number {
                    sum += n;
                    count += 1;
                }
            }
        }
        (sum, count)
    }
}

pub(super) fn range_text(ranges: &[(Cell, Cell)], separator: &str) -> String {
    ranges
        .iter()
        .map(|(a, b)| a.range(*b))
        .collect::<Vec<_>>()
        .join(separator)
}

fn insert_total(board: &mut Value, state: &Selection, function: &str) -> Option<Cell> {
    let target = state.total_target(&board["elements"][state.index])?;
    if !matches!(function, "SUM" | "AVERAGE" | "COUNT") {
        return None;
    }
    if function == "AVERAGE" {
        let workbook = parse_all(board["elements"].as_array()?);
        if state.statistics(workbook[state.index].as_ref()?).1 == 0 {
            return None;
        }
    }
    let refs = range_text(&state.ranges(), ";");
    let formula = format!("={function}({refs})");
    paste_cells(board, state.index, target, vec![vec![formula]]).ok()?;
    Some(target)
}

impl Editor {
    pub(super) fn sheet_total(&mut self, function: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.widgets.canvas_table.as_ref() else {
            return;
        };
        if state.editing || state.name.is_some() {
            return;
        }
        let i = state.index;
        let mut block = self.doc.body[0].clone();
        let Some(target) = insert_total(&mut block["board"], state, function) else {
            return;
        };
        self.doc.update(0, block);
        self.changed(cx);
        self.reveal_sheet_cell(i, target.0, target.1);
        self.select_cells(Selection::new(i, target), w, cx);
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_sheet_selection(&self) -> Option<(usize, Vec<usize>, Vec<usize>)> {
        let scope = self.find_cells()?;
        Some((scope.index, scope.rows, scope.columns))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn arrow_jumps_to_end_of_run_across_gap_or_to_edge_and_shift_keeps_anchor() {
        let table = json!({"type":"table","rows":8,"cols":5,
            "cells":{"A1":0,"A2":"2","A3":"=B1","$a$6":"6","C1":"text","D1":"d"}});
        let grid = Grid::of(&table).unwrap();
        let start = Selection::new(0, Cell(0, 0));
        let end = start.arrow(&table, grid, "down", true, false);
        assert_eq!(end.range(), (Cell(2, 0), Cell(2, 0)));
        let gap = end.arrow(&table, grid, "down", true, true);
        assert_eq!(gap.range(), (Cell(2, 0), Cell(5, 0)));
        let edge = gap.arrow(&table, grid, "down", true, true);
        assert_eq!(edge.range(), (Cell(2, 0), Cell(7, 0)));
        assert_eq!(edge.arrow(&table, grid, "up", true, true).head, Cell(5, 0));
        assert_eq!(
            start.arrow(&table, grid, "down", false, true).head,
            Cell(1, 0)
        );
        let right = start.arrow(&table, grid, "right", true, false);
        assert_eq!(right.anchor, Cell(0, 2));
        let right = right.arrow(&table, grid, "right", true, false);
        assert_eq!(right.anchor, Cell(0, 3));
        assert_eq!(
            right.arrow(&table, grid, "left", true, false).anchor,
            Cell(0, 2)
        );
        assert_eq!(
            start.arrow(&table, grid, "left", true, false).anchor,
            Cell(0, 0)
        );
    }

    #[test]
    fn rotated_axis_arrows_keep_the_pivot_until_cross_axis_selection() {
        let table = json!({"type":"table","angle":-27,"x":55,"y":66,"w":460,"h":300,
            "rows":5,"cols":5,"cells":{"C3":"anchor"}});
        let grid = Grid::of(&table).unwrap();
        let screen = cm::world_point(&table, grid.origin(Cell(2, 2)) + p(12., 9.));
        let picked = grid.cell(cm::local_point(&table, screen));
        assert_eq!(picked, Cell(2, 2));
        for (axis, up, down, cross) in [(Rows, "up", "down", "left"), (Cols, "left", "right", "up")]
        {
            let mut s = Selection::new(0, picked);
            s.select_axis(axis, grid);
            let pivot = s.anchor;
            for (key, edge) in [
                (up, 1usize),
                (up, 0),
                (up, 0),
                (down, 1),
                (down, 2),
                (down, 3),
                (down, 4),
                (down, 4),
            ] {
                s = s.arrow(&table, grid, key, false, true);
                assert_eq!(s.anchor, pivot);
                assert_eq!(s.axis, Some(axis));
                assert_eq!(
                    s.indices(axis),
                    (edge.min(2)..=edge.max(2)).collect::<Vec<_>>()
                );
                assert_eq!(
                    s.reveal_target(),
                    if axis == Rows {
                        Cell(edge, 0)
                    } else {
                        Cell(0, edge)
                    }
                );
            }
            let cells = s.arrow(&table, grid, cross, false, true);
            assert_eq!(cells.axis, None);
            assert_eq!(cells.anchor, pivot);
            assert_eq!(
                cells.head,
                if axis == Rows { Cell(4, 3) } else { Cell(3, 4) }
            );
            assert!(matches!(cells.erase_action("delete"), Action::Clear));
        }
    }

    #[test]
    fn ctrl_heading_toggle_splits_ranges_and_removes_the_last_axis() {
        let table = json!({"type":"table","rows":6,"cols":6,"angle":-10});
        let grid = Grid::of(&table).unwrap();
        for axis in [Rows, Cols] {
            let mut s = Selection::new(1, Cell(1, 1));
            s.head = Cell(3, 3);
            s.select_axis(axis, grid);
            let split = s.toggle_heading(axis, grid, Cell(2, 2)).unwrap();
            assert_eq!(split.indices(axis), [1, 3]);
            assert_eq!(split.ranges().len(), 2);
            assert!(!split.contains_cell(Cell(2, 2)));
            assert_eq!(axis.coordinate(split.anchor), 1);
            let added = split.toggle_heading(axis, grid, Cell(5, 5)).unwrap();
            assert_eq!(added.indices(axis), [1, 3, 5]);
            assert_eq!(axis.coordinate(added.anchor), 5);
            let removed = added.toggle_heading(axis, grid, Cell(1, 1)).unwrap();
            assert_eq!(removed.indices(axis), [3, 5]);
            let last = removed.toggle_heading(axis, grid, Cell(3, 3)).unwrap();
            assert_eq!(last.indices(axis), [5]);
            assert!(last.toggle_heading(axis, grid, Cell(5, 5)).is_none());
        }
    }

    #[test]
    fn context_selection_on_hidden_axes_keeps_selected_cells_and_skips_gaps() {
        let table = json!({"type":"table","rows":6,"cols":5,"showName":false,
            "showColumnLetters":false,"showRowNumbers":false,"angle":18,"w":420,"h":250});
        let grid = Grid::of(&table).unwrap();
        let mut selection = Selection::new(0, Cell(3, 2));
        selection.head = Cell(1, 1);
        let point = grid.origin(Cell(2, 1)) + p(8., 8.);
        let at = grid.cell(cm::local_point(&table, cm::world_point(&table, point)));
        assert!(selection.contains_cell(at));
        assert!(!selection.contains_cell(Cell(1, 3)));
        for (axis, total, left) in [(Rows, 6, 3), (Cols, 5, 3)] {
            let mut doc = json!({"board":{"elements":[table.clone()]}});
            operations::apply(&mut doc, &selection, Action::Delete(axis)).unwrap();
            let after = Grid::of(&doc["board"]["elements"][0]).unwrap();
            assert_eq!(axis.length(grid), total);
            assert_eq!(axis.length(after), left);
            let mut split = Selection::new(0, Cell(0, 0));
            split.select_axis(axis, grid);
            split.extra.insert(3);
            assert!(split.contains_cell(Cell(3, 3)));
            assert!(!split.contains_cell(Cell(2, 2)));
        }
    }

    #[test]
    fn disjoint_total_excludes_gaps_skips_occupied_cells_and_grows_once() {
        let original = json!({"elements":[{"type":"table","rows":4,"cols":2,
            "cells":{"A1":2,"B1":"=A1+1","A2":"100","A3":"5","$a$4":0}}]});
        let mut selected = Selection::new(0, Cell(2, 0));
        selected.select_axis(Rows, Grid::of(&original["elements"][0]).unwrap());
        selected.extra.insert(0);
        assert_eq!(range_text(&selected.ranges(), ", "), "A1:B1, A3:B3");
        for (function, expected) in [("SUM", 10.), ("COUNT", 3.), ("AVERAGE", 10. / 3.)] {
            let mut board = original.clone();
            assert_eq!(
                insert_total(&mut board, &selected, function),
                Some(Cell(4, 0))
            );
            let table = &board["elements"][0];
            assert_eq!(table["rows"], 5);
            assert_eq!(table["cells"]["$a$4"], 0);
            assert_eq!(table["cells"]["A5"], format!("={function}(A1:B1;A3:B3)"));
            let book = parse_all(board["elements"].as_array().unwrap());
            let values = book[0].as_ref().unwrap();
            assert_eq!(selected.statistics(values), (10., 3));
            assert_eq!(values.cell(4, 0).number, Some(expected));
        }
    }

    #[test]
    fn selected_columns_merge_touching_ranges_and_count_only_picked_numbers() {
        let mut board = json!({"elements":[{"type":"table","rows":2,"cols":5,
            "cells":{"A1":"7","B2":8,"C1":"1","D1":"2","E2":"text"}}]});
        let mut selected = Selection::new(0, Cell(0, 4));
        selected.select_axis(Cols, Grid::of(&board["elements"][0]).unwrap());
        selected.extra.extend([1, 2]);
        assert_eq!(
            insert_total(&mut board, &selected, "COUNT"),
            Some(Cell(2, 1))
        );
        assert_eq!(board["elements"][0]["cells"]["B3"], "=COUNT(B1:C2;E1:E2)");
        let book = parse_all(board["elements"].as_array().unwrap());
        assert_eq!(book[0].as_ref().unwrap().cell(2, 1).number, Some(2.));
    }

    #[test]
    fn no_average_of_text_and_no_total_beyond_limit_or_over_an_existing_formula() {
        let mut board = json!({"elements":[{"type":"table","rows":500,"cols":2,
            "cells":{"A1":"text","A2":"=B1","A500":"=1+1"}}]});
        let before = board.clone();
        let mut selected = Selection::new(0, Cell(0, 0));
        selected.head = Cell(0, 1);
        assert_eq!(insert_total(&mut board, &selected, "AVERAGE"), None);
        assert_eq!(
            selected.total_target(&board["elements"][0]),
            Some(Cell(2, 0))
        );
        selected.head = Cell(MAX_ROWS - 2, 1);
        assert_eq!(insert_total(&mut board, &selected, "SUM"), None);
        selected.head = Cell(MAX_ROWS - 1, 1);
        assert_eq!(insert_total(&mut board, &selected, "COUNT"), None);
        assert_eq!(board, before);
    }
}
