//! Grid creation and metadata commands on a working Page. Stage edits
//! have their own replay rules in stages.rs.
use super::{
    Board, Command, FULL, FULL_STAGE, FolderMap, Grid, GridPlacement, Page, Pos, Result, grid_name,
    half_grid, p, stage_name,
};
use std::collections::HashSet;
impl Board {
    pub(super) fn add_grid(
        &mut self,
        maps: &[FolderMap],
        page: &mut Page,
        cmd: Command,
    ) -> Result<u64> {
        let fixed = matches!(cmd, Command::CreateGrid(GridPlacement::FirstSeat(_), _));
        let mut g = match cmd {
            Command::CreateGrid(placement, settings) => {
                let mut g = Grid::new(0, Pos::default(), settings.cols, settings.rows);
                settings.apply(&mut g)?;
                g.center = match placement {
                    GridPlacement::Near(center) => center,
                    GridPlacement::FirstSeat(point) => point + (g.center - g.position(0)),
                };
                g
            }
            Command::Grid { center, cols, rows } => Grid::new(0, center, cols, rows),
            Command::Track {
                center,
                title,
                stages,
                rows,
            } => {
                if !(1..=100).contains(&stages.len()) || !(1..=100).contains(&rows) {
                    return Err("В дорожке должно быть от 1 до 100 этапов и рядов");
                }
                let mut g = Grid::new(0, center, stages.len(), rows);
                g.title = grid_name(&title)?;
                g.stages = stages
                    .iter()
                    .map(|s| stage_name(s))
                    .collect::<Result<_>>()?;
                g.step = p(144., 104.);
                g
            }
            _ => unreachable!(),
        };
        let center = g.center;
        if !center.x.is_finite() || !center.y.is_finite() {
            return Err("Выберите место на карте");
        }
        // Imported grids can predate this board's ID counter.
        let occupied: HashSet<u64> = maps
            .iter()
            .flat_map(|m| m.grids.iter().map(|g| g.id))
            .collect();
        let mut id = self.allocate();
        while occupied.contains(&id) {
            id = self.allocate();
        }
        g.id = id;
        let half = half_grid(&g);
        if !fixed
            && (!page.nodes.is_empty()
                || !page.markers.is_empty()
                || !page.grids.is_empty()
                || !page.ink.is_empty())
        {
            g.center = center + page.berth(maps, center - half, center + half);
        }
        page.grids.push(g);
        page.selected.clear();
        page.selected_ink.clear();
        Ok(id)
    }
}

impl Page {
    pub(super) fn edit_grid(
        &mut self,
        id: u64,
        cmd: Command,
        after: &mut super::Outcome,
    ) -> Result<bool> {
        let grid = self.grid(id)?;
        match cmd {
            Command::ConfigureGrid(_, settings) => settings.apply(grid)?,
            Command::RenameGrid(_, raw) => {
                let title = grid_name(&raw)?;
                if title == grid.title {
                    return Ok(false);
                }
                grid.title = title;
            }
            Command::Resize(_, cols, rows) => {
                if !grid.stages.is_empty() && cols != grid.cols {
                    return Err("Дорожку можно изменить только по высоте");
                }
                if !grid.resize(cols, rows) {
                    return Err(if grid.stages.is_empty() {
                        FULL
                    } else {
                        FULL_STAGE
                    });
                }
            }
            Command::Spacing(_, step) => {
                if !grid.set_step(step) {
                    return Err("Шаг от 24 до 320");
                }
            }
            Command::ShiftGrid(_, delta) => grid.center = grid.center + delta,
            Command::RemoveGrid(_) => {
                self.grids.retain(|g| g.id != id);
                after.grid = None;
            }
            _ => unreachable!(),
        }
        self.snap();
        self.selected.clear();
        self.selected_ink.clear();
        Ok(true)
    }
}
