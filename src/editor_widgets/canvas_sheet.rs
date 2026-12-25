//! Editing an arbitrary table in the canvas. The focused caption uses the
//! very same observer and grouped Doc::update_field as a standalone sheet.
use super::{
    sheets::{MAX_COLS, MAX_ROWS},
    *,
};
use crate::Pos;
use operations::{
    Action,
    Axis::{self, *},
};
use std::collections::BTreeSet;
use videron_map::canvas_model as cm;
mod bar;
mod clipboard;
mod fill_series;
mod formula;
pub(crate) use formula::skip_closing as skip_formula_closing;
mod growth;
mod navigation;
pub(crate) use growth::Growth;
mod operations;
mod overlay;
mod references;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Cell(usize, usize);
impl Cell {
    fn slot(self, sheet: usize) -> Slot {
        Slot::Cell {
            sheet,
            r: self.0,
            c: self.1,
        }
    }
    fn label(self) -> String {
        address(self.0, self.1)
    }
    fn min(self, b: Self) -> Self {
        Self(self.0.min(b.0), self.1.min(b.1))
    }
    fn max(self, b: Self) -> Self {
        Self(self.0.max(b.0), self.1.max(b.1))
    }
    fn range(self, b: Self) -> String {
        if self == b {
            self.label()
        } else {
            format!("{}:{}", self.label(), b.label())
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Grid {
    title: f32,
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    rows: usize,
    cols: usize,
}
impl Grid {
    fn of(t: &Value) -> Option<Self> {
        if t["locked"] == true {
            return None;
        }
        Self::geometry(t)
    }

    // Read-only projections, including find results on a locked table, must
    // agree exactly with the positions used when editing the same cells.
    pub(crate) fn geometry(t: &Value) -> Option<Self> {
        if t["type"] != "table"
            || !matches!(t["cells"], Value::Null | Value::Object(_))
            || ["sealed", "vault", "password"]
                .iter()
                .any(|k| t.get(*k).is_some())
        {
            return None;
        }
        let title = if t["showName"] == false { 0. } else { 33. };
        let x = if t["showRowNumbers"] == false {
            0.
        } else {
            30.
        };
        let y = title
            + if t["showColumnLetters"] == false {
                0.
            } else {
                24.
            };
        let rows = (t["rows"].as_f64().unwrap_or(5.) as usize).clamp(1, MAX_ROWS);
        let cols = (t["cols"].as_f64().unwrap_or(4.) as usize).clamp(1, MAX_COLS);
        let size = cm::object_size(t);
        Some(Self {
            title,
            x,
            y,
            rows,
            cols,
            dx: (size.x - x) / cols as f32,
            dy: (size.y - y) / rows as f32,
        })
    }
    fn last(self) -> Cell {
        Cell(self.rows - 1, self.cols - 1)
    }
    fn cell(self, p: Pos) -> Cell {
        Cell(
            ((p.y - self.y) / self.dy) as usize,
            ((p.x - self.x) / self.dx) as usize,
        )
        .min(self.last())
    }
    fn origin(self, cell: Cell) -> Pos {
        p(
            self.x + cell.1 as f32 * self.dx,
            self.y + cell.0 as f32 * self.dy,
        )
    }
    fn corner(self, cell: Cell) -> Pos {
        self.origin(cell) + p(self.dx, self.dy)
    }
    pub(crate) fn bounds(self, row: usize, col: usize) -> Option<(Pos, Pos)> {
        (row < self.rows && col < self.cols).then(|| {
            let cell = Cell(row, col);
            (self.origin(cell), self.corner(cell))
        })
    }
    pub(crate) fn row_at(self, y: f32) -> usize {
        self.cell(p(0., y)).0
    }
    fn fill_handle(self, cell: Cell, zoom: f32) -> Pos {
        // Leave the bottom right corner free for the object's resize grip.
        let mut at = self.corner(cell);
        if cell == self.last() {
            at.x -= (16. / zoom).min(at.x * 0.5);
        }
        at
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Main,
    More,
    Functions,
}
#[derive(Clone, Copy)]
enum Drag {
    None,
    Select,
    Reference(references::Pick),
    Fill(Cell),
}
pub(super) struct Selection {
    index: usize,
    anchor: Cell,
    head: Cell,
    axis: Option<Axis>,
    extra: BTreeSet<usize>,
    menu: Menu,
    active_function: usize,
    dismissed: bool,
    drag: Drag,
    preview: fill_series::Preview,
    references: references::Targets,
    name: Option<Entity<CaptionInput>>,
    pub(super) editing: bool,
    message: Option<&'static str>,
}
impl Selection {
    fn new(index: usize, cell: Cell) -> Self {
        Self {
            index,
            anchor: cell,
            head: cell,
            axis: None,
            extra: BTreeSet::new(),
            menu: Menu::Main,
            active_function: 0,
            dismissed: false,
            drag: Drag::None,
            preview: Default::default(),
            references: Default::default(),
            name: None,
            editing: false,
            message: None,
        }
    }
    fn range(&self) -> (Cell, Cell) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }
    fn indices(&self, axis: Axis) -> Vec<usize> {
        let (a, b) = self.range();
        let indices = axis.coordinate(a)..=axis.coordinate(b);
        if self.axis == Some(axis) && !self.extra.is_empty() {
            self.extra
                .iter()
                .copied()
                .chain(indices)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        } else {
            indices.collect()
        }
    }
    fn select_axis(&mut self, axis: Axis, g: Grid) {
        self.axis = Some(axis);
        match axis {
            Rows => {
                self.anchor.1 = 0;
                self.head.1 = g.cols - 1
            }
            Cols => {
                self.anchor.0 = 0;
                self.head.0 = g.rows - 1
            }
        }
    }
    fn extend(&mut self, cell: Cell, g: Grid) {
        self.head = cell;
        if let Some(axis) = self.axis {
            self.select_axis(axis, g)
        }
    }
    fn begin_fill(&mut self, grid: Grid, local: Pos, zoom: f32) -> bool {
        let corner = self.range().1;
        if self.axis.is_some()
            || self.editing
            || self.name.is_some()
            || ((grid.fill_handle(corner, zoom) - local) * zoom).norm2() > 49.
        {
            return false;
        }
        // A click without dragging must not extend by one cell.
        self.preview = Default::default();
        self.drag = Drag::Fill(corner);
        true
    }
}

impl Editor {
    pub(crate) fn new_canvas_table(&self) -> Value {
        sheets::new_table(&self.doc.body)["board"]["elements"][0].take()
    }
    pub(crate) fn active_canvas_sheet(&self) -> Option<usize> {
        Some(self.widgets.canvas_table.as_ref()?.index)
    }
    fn table_grid(&self, index: usize) -> Option<Grid> {
        Grid::of(&self.doc.body.first()?["board"]["elements"][index])
    }
    pub(super) fn canvas_name_focused(&self, w: &Window, cx: &App) -> bool {
        self.widgets
            .canvas_table
            .as_ref()
            .and_then(|s| s.name.as_ref())
            .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(w))
    }
    pub(crate) fn find_cells(&self) -> Option<videron_map::canvas_find::CellScope> {
        let selection = self.widgets.canvas_table.as_ref()?;
        Some(videron_map::canvas_find::CellScope {
            index: selection.index,
            rows: selection.indices(Rows),
            columns: selection.indices(Cols),
        })
    }

    pub(crate) fn close_canvas_sheet(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.widgets.canvas_table.take().is_none() {
            return;
        }
        self.widgets.field = None;
        self.focus.focus(w, cx);
        cx.notify();
    }
    fn select_cells(&mut self, state: Selection, w: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.table_grid(state.index) else {
            return;
        };
        if state.anchor.max(state.head).min(g.last()) != state.anchor.max(state.head) {
            return;
        }
        let slot = state.anchor.slot(state.index);
        self.widgets.notice = None;
        self.widgets.canvas_table = Some(state);
        self.begin_field(0, slot, w, cx);
    }
    pub(crate) fn open_sheet_at(
        &mut self,
        index: usize,
        row: usize,
        col: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_cells(Selection::new(index, Cell(row, col)), w, cx);
    }
    pub(crate) fn begin_canvas_fill(&mut self, index: usize, local: Pos, zoom: f32) -> bool {
        let Some(g) = self.table_grid(index) else {
            return false;
        };
        self.widgets
            .canvas_table
            .as_mut()
            .is_some_and(|s| s.index == index && s.begin_fill(g, local, zoom))
    }
    pub(crate) fn edit_canvas_cell(
        &mut self,
        index: usize,
        local: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(g) = self.table_grid(index) else {
            return;
        };
        let cell = g.cell(local);
        let mods = w.modifiers();
        let active = self
            .widgets
            .canvas_table
            .as_ref()
            .filter(|s| s.index == index);
        let mut next = Selection::new(index, cell);
        let axis = if local.y >= g.y && local.x < g.x {
            Some(Rows)
        } else if local.y < g.y && local.x >= g.x && local.y >= g.title {
            Some(Cols)
        } else {
            None
        };
        if let Some(s) = active
            && s.name.is_none()
        {
            if mods.shift && (axis.is_none() || axis == s.axis) {
                next.anchor = s.anchor;
            }
            if (mods.control || mods.platform)
                && let Some(a) = axis
                && s.axis == Some(a)
            {
                if !mods.shift {
                    if let Some(picked) = s.toggle_heading(a, g, cell) {
                        self.select_cells(picked, w, cx);
                    } else {
                        self.close_canvas_sheet(w, cx);
                    }
                    return;
                }
                next.extra = s.indices(a).into_iter().collect();
            }
        }
        next.drag = Drag::Select;
        let name = local.y < g.title;
        if let Some(axis) = axis {
            next.select_axis(axis, g)
        } else if local.x < g.x && local.y < g.y && !name {
            next.anchor = Cell(0, 0);
            next.head = g.last();
            next.drag = Drag::None;
        }
        self.select_cells(next, w, cx);
        if name {
            self.rename_canvas_sheet(w, cx)
        }
    }
    pub(crate) fn menu_canvas_cell(
        &mut self,
        index: usize,
        local: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(g) = self.table_grid(index) else {
            return;
        };
        let pos = g.cell(local);
        let existing = self
            .widgets
            .canvas_table
            .as_ref()
            .is_some_and(|s| s.index == index && s.contains_cell(pos) && s.name.is_none());
        if !existing {
            self.close_canvas_sheet(w, cx);
            self.edit_canvas_cell(index, local, w, cx);
        }
        if let Some(s) = &mut self.widgets.canvas_table {
            s.menu = Menu::More;
            s.drag = Drag::None;
        }
        cx.notify();
    }
    pub(crate) fn sheet_drag_axes(&self) -> Option<(bool, bool)> {
        let s = self.widgets.canvas_table.as_ref()?;
        match s.drag {
            Drag::None => None,
            Drag::Select if s.name.is_some() => None,
            Drag::Select => Some((s.axis != Some(Rows), s.axis != Some(Cols))),
            Drag::Reference(_) | Drag::Fill(_) => Some((true, true)),
        }
    }

    pub(crate) fn drag_canvas_cell(&mut self, local: Pos, cx: &mut Context<Self>) {
        let Some(s) = &mut self.widgets.canvas_table else {
            return;
        };
        let target = match s.drag {
            Drag::Reference(pick) => pick.sheet,
            Drag::None => return,
            _ => s.index,
        };
        let Some(g) = Grid::geometry(&self.doc.body[0]["board"]["elements"][target]) else {
            return;
        };
        let cell = g.cell(local);
        match s.drag {
            Drag::Select => s.extend(cell, g),
            Drag::None => return,
            Drag::Reference(ref mut pick) => pick.end = cell,
            Drag::Fill(_) => s.drag = Drag::Fill(g.fill_target(local)),
        }
        cx.notify();
    }
    pub(crate) fn cancel_canvas_cell_drag(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Keep the formula draft and the fill source. No reference or fill has
        // been applied yet; only the floating preview needs to disappear.
        if let Some(s) = &mut self.widgets.canvas_table
            && (s.editing || matches!(s.drag, Drag::Fill(_)))
        {
            s.drag = Drag::None;
            s.preview = Default::default();
        } else {
            self.close_canvas_sheet(w, cx);
        }
    }
    pub(crate) fn end_canvas_cell(
        &mut self,
        mods: gpui::Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.widgets.canvas_table.as_mut() else {
            return;
        };
        let drag = std::mem::replace(&mut s.drag, Drag::None);
        s.preview = Default::default();
        match drag {
            Drag::Reference(pick) => {
                if pick.revision == self.doc.revision()
                    && s.editing
                    && let Some(reference) =
                        pick.address(&self.doc.body[0]["board"]["elements"], s.index)
                {
                    self.pick_cell_reference(&reference, w, cx);
                }
            }
            Drag::Fill(to) => {
                let (from, end) = s.range();
                if fill_series::expanded(from, end, to).is_none() {
                    cx.notify();
                    return;
                }
                let mut block = self.doc.body[0].clone();
                let (i, copy) = (s.index, mods.control || mods.platform);
                if let Some((a, b)) = fill_series::extend(&mut block, i, from, end, to, copy) {
                    self.doc.update(0, block);
                    self.changed(cx);
                    let mut state = Selection::new(i, a);
                    state.head = b;
                    self.select_cells(state, w, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }
    fn table_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.widgets.canvas_table.as_mut() else {
            return;
        };
        let mut block = self.doc.body[0].clone();
        let Some(cell) = operations::apply(&mut block, state, action) else {
            state.message = Some("Максимум 500 строк и 52 столбца");
            cx.notify();
            return;
        };
        let idx = state.index;
        self.doc.update(0, block);
        self.changed(cx);
        self.select_cells(Selection::new(idx, cell), w, cx);
    }
}

fn paste_cells(
    board: &mut Value,
    index: usize,
    start: Cell,
    matrix: Vec<Vec<String>>,
) -> Result<(), &'static str> {
    let invalid = "Некорректные данные в таблице";
    let table = board
        .get_mut("elements")
        .and_then(|items| items.get_mut(index))
        .ok_or(invalid)?;
    let grid = Grid::of(table).ok_or(invalid)?;
    let origin = cm::world_point(table, Pos::default());
    sheets::paste_matrix(table, (grid.rows, grid.cols), start.0, start.1, matrix)?;
    let next = Grid::of(table).ok_or(invalid)?;
    if next.rows != grid.rows || next.cols != grid.cols {
        // On the canvas keep existing cells in place when the paste grows
        // the sheet, regardless of rotation or its original cell dimensions.
        cm::set_size_at(table, grid.corner(next.last()), origin);
        cm::refresh_bindings(board);
    }
    Ok(())
}

#[cfg(test)]
mod geometry_tests {
    use super::{Cell, Drag, Grid, Selection, cm, p, paste_cells};
    use serde_json::json;

    #[test]
    fn search_projects_locked_cells_without_enabling_editing() {
        let mut table = json!({
            "type":"table","locked":true,"rows":3,"cols":2,"w":300,"h":180,
            "showName":false,"showRowNumbers":false,"showColumnLetters":false,"angle":-27
        });
        assert!(Grid::of(&table).is_none());
        let grid = Grid::geometry(&table).unwrap();
        let (lo, hi) = grid.bounds(2, 1).unwrap();
        assert_eq!((lo, hi), (p(150., 120.), p(300., 180.)));
        assert!(grid.bounds(3, 0).is_none());
        assert!(grid.bounds(0, 2).is_none());
        let point = cm::world_point(&table, (lo + hi) * 0.5);
        table["locked"] = false.into();
        let edit = Grid::of(&table).unwrap();
        assert_eq!(edit.cell(cm::local_point(&table, point)), Cell(2, 1));
        table["sealed"] = true.into();
        assert!(Grid::geometry(&table).is_none());
    }

    #[test]
    fn paste_into_rotated_sheet_keeps_existing_cells_stationary() {
        let mut board = json!({"elements":[{
            "type":"table","x":60,"y":110,"angle":28,"w":485,"h":247,
            "rows":5,"cols":4,"cells":{"B2":"original"}
        }]});
        let cell = |table: &serde_json::Value| {
            let g = Grid::of(table).unwrap();
            cm::world_point(table, g.corner(Cell(1, 1)))
        };
        let before = cell(&board["elements"][0]);
        let rows = super::sheets::parse_tsv("1\t2\n3\t4", 500, 52).unwrap();
        paste_cells(&mut board, 0, Cell(4, 3), rows).unwrap();
        let t = &board["elements"][0];
        assert_eq!(t["rows"], 6);
        assert_eq!(t["cols"], 5);
        assert_eq!(t["cells"]["B2"], "original");
        assert_eq!(t["cells"]["E6"], "4");
        assert!((cell(t) - before).norm2() < 0.0001);
    }

    #[test]
    fn last_cell_fill_and_resize_handles_are_separate() {
        let grid = Grid::of(&json!({"type":"table"})).unwrap();
        for zoom in [0.25, 1., 3.] {
            let last = grid.last();
            let mut s = Selection::new(0, last);
            assert!(!s.begin_fill(grid, grid.corner(last), zoom));
            assert!(s.begin_fill(grid, grid.fill_handle(last, zoom), zoom));
        }
    }

    #[test]
    fn fill_handle_has_screen_space_radius_and_click_does_not_extend() {
        let table = json!({"type":"table","angle":-45});
        let g = Grid::of(&table).unwrap();
        let corner = Cell(1, 1);
        for zoom in [0.25, 1., 3.] {
            let cursor = |offset| {
                let world = cm::world_point(&table, g.corner(corner) + p(offset / zoom, 0.));
                cm::local_point(&table, world)
            };
            let mut s = Selection::new(0, corner);
            assert!(!s.begin_fill(g, cursor(8.), zoom));
            assert!(s.begin_fill(g, cursor(5.), zoom));
            assert!(matches!(s.drag, Drag::Fill(to) if to == corner));
        }
    }
}
