//! Resolve note destinations in map coordinates. A menu retains the identity
//! of its destination, never the active tab or the cursor at submit time.
use super::*;
use crate::tr_format;
use library_ui::NewBody;
use videron_map::{grid::Grid, storage::UndoSpace};

#[derive(PartialEq)]
struct Seat {
    grid: u64,
    slot: usize,
    dimensions: (usize, usize),
    step: Pos,
    center: Pos,
    stage: Option<String>,
}

impl Seat {
    fn new(g: &Grid, slot: usize) -> Self {
        Self {
            grid: g.id,
            slot,
            dimensions: (g.cols, g.rows),
            step: g.step,
            center: g.center,
            stage: g.stages.get(slot % g.cols).cloned(),
        }
    }

    fn resolve(&self, map: &FolderMap) -> Result<Pos, &'static str> {
        let grid = map
            .grids
            .iter()
            .find(|g| g.id == self.grid)
            .filter(|g| self.slot < g.slots.len() && Self::new(g, self.slot) == *self)
            .ok_or("Сетка изменилась. Повторите выбор")?;
        if grid.slots[self.slot].is_some() {
            if grid.slots.iter().all(Option::is_some) {
                return Err(board::FULL);
            }
            return Err("Эта ячейка уже занята. Выберите свободную");
        }
        Ok(grid.position(self.slot))
    }
}

pub(crate) enum Trigger {
    Direct,
    Cell,
    Context,
}

pub(crate) struct Destination {
    space: Option<UndoSpace>,
    folder: String,
    pub(crate) point: Option<Pos>,
    seat: Option<Seat>,
    pub label: String,
}

impl Destination {
    pub(crate) fn is_map_point(&self) -> bool {
        self.point.is_some() && self.seat.is_none()
    }
    pub(crate) fn is_slot(&self) -> bool {
        self.seat.is_some()
    }
    pub(crate) fn slot(&self, grid: u64) -> Option<usize> {
        self.seat
            .as_ref()
            .filter(|s| s.grid == grid)
            .map(|s| s.slot)
    }
}

impl MapView {
    pub(crate) fn can_offer_note(&self) -> bool {
        self.can_connect()
            && !self.drawing.editing()
            && !self.explorer.routes.open()
            && !self.archive.open
            && !self.access.menu
            && !self.quick.showing()
            && !self.explorer.transfer.active()
            && !self.explorer.look.open()
            && self.explorer.naming.is_none()
            && self.draft.is_none()
            && self.grid_drag.is_none()
    }

    // Page is relative to the project root, as it is in directory::Item.
    pub(crate) fn folder_creation(
        &mut self,
        page: usize,
        anchor: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.offer_note(page, None, None, anchor, w, cx);
    }

    fn offer_note(
        &mut self,
        page: usize,
        point: Option<Pos>,
        seat: Option<Seat>,
        anchor: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_offer_note() || session::pending(cx) || !self.explorer.index.contains(page) {
            return;
        }
        let map = &self.maps[FOLDERS + page];
        let label = if let Some(cell) = &seat {
            let col = cell.slot % cell.dimensions.0 + 1;
            let row = cell.slot / cell.dimensions.0 + 1;
            let column = cell.stage.clone().unwrap_or_else(|| col.to_string());
            tr_format(
                "Столбец {column} · ряд {row}",
                &[("column", &column), ("row", &row.to_string())],
            )
        } else if page == 0 {
            crate::tr_owned("Верхний уровень")
        } else {
            tr_format("В папку «{name}»", &[("name", &map.title)])
        };
        let dest = Destination {
            space: self.io.store.as_ref().and_then(|s| s.undo_space()),
            folder: map.id.clone(),
            seat,
            point,
            label,
        };
        self.cancel_drag();
        self.finish_board();
        self.selected_grid = None;
        self.explorer.selection.choosing = false;
        self.tools = None;
        self.explorer.reading.reset();
        let mut menu = collection::Menu::creation(page, dest, anchor);
        if self.access.copied_notes.is_some() && self.preview.is_none() {
            menu.allow_paste();
        }
        self.explorer.row_menu = Some(menu);
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn map_creation(
        &mut self,
        at: Pos,
        anchor: Pos,
        trigger: Trigger,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let direct = matches!(trigger, Trigger::Direct);
        if self.hand
            || self.space
            || self.connect.is_some()
            || !self.drawing.choosing()
            || self.drawing.open
            || self.scene().active()
            || !self.can_offer_note()
            || self.label_hits.borrow().hit(anchor).is_some()
            || self.scene().hit(at).is_some()
        {
            return false;
        }
        let map = &self.maps[self.idx];
        if let Some(folder) = workspace::marker_at(map, at, None) {
            if direct {
                return false;
            }
            self.folder_creation(folder, anchor, w, cx);
            return true;
        }
        if board::frame_at(map, at).is_some() || sketch::hit_ink(map, at).is_some() {
            return false;
        }
        let point = map.scene.camera.world(at);
        let mut seat = None;
        if let Some(hit) = self.grid_hit(at) {
            if hit.handle.is_some() || hit.insert.is_some() {
                return false;
            }
            if let Some(g) = map.grids.iter().find(|g| g.id == hit.id)
                && let Some(slot) = g.nearest(point)
            {
                if g.slots[slot].is_some() {
                    if matches!(trigger, Trigger::Context) && g.slots.iter().all(Option::is_some) {
                        self.notice = Some(board::FULL);
                        cx.notify();
                        return true;
                    }
                    return false;
                }
                seat = Some(Seat::new(g, slot));
            }
        }
        self.offer_note(self.idx - FOLDERS, Some(point), seat, anchor, w, cx);
        if direct {
            self.select_first_note_type(w, cx);
        } else if matches!(trigger, Trigger::Context)
            && let Some(menu) = &mut self.explorer.row_menu
        {
            menu.grid_command();
        }
        true
    }

    pub(crate) fn add_at_destination(
        &mut self,
        page: usize,
        dest: Destination,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_offer_note() || session::pending(cx) {
            return;
        }
        if self.io.store.as_ref().and_then(|s| s.undo_space()) != dest.space
            || !self.explorer.index.contains(page)
            || self
                .maps
                .get(page + FOLDERS)
                .is_none_or(|m| m.id != dest.folder)
        {
            self.notice = Some("Папка или сетка недоступна");
            return;
        }
        if matches!(action, Action::Edit(Edit::NewGrid))
            && dest.is_map_point()
            && self.idx == FOLDERS + page
        {
            self.grid_settings(None, dest.point, w, cx);
            return;
        }
        if matches!(action, Action::Edit(Edit::ResizeGrid))
            && self.idx == FOLDERS + page
            && let Some(cell) = &dest.seat
        {
            match cell.resolve(&self.maps[self.idx]) {
                Ok(_) => self.grid_settings(Some(cell.grid), dest.point, w, cx),
                Err(message) => self.notice = Some(message),
            }
            return;
        }
        let body = match action {
            Action::NewNote => NewBody::Text(String::new()),
            Action::NewCanvas => NewBody::Canvas,
            Action::NewQuick => NewBody::Quick,
            Action::NewData(format) => NewBody::Data(format),
            _ => return,
        };
        let (point, seat) = if let Some(cell) = dest.seat {
            match cell.resolve(&self.maps[FOLDERS + page]) {
                Ok(at) => (Some(at), Some((cell.grid, cell.slot))),
                Err(e) => {
                    self.notice = Some(e);
                    return;
                }
            }
        } else {
            (dest.point, None)
        };
        self.clear_selection();
        self.connect = None;
        self.focus.focus(w, cx);
        self.create_entry_at(FOLDERS + page, String::new(), body, point, seat, cx);
    }
}

// Free creation must not appear to occupy a seat without a grid assignment.
// Try the viewport centre first. A large grid may cover the entire spiral.
pub(crate) fn vacancy(map: &FolderMap) -> Pos {
    copy_vacancy(map, map.scene.camera.center, p(36., 36.), None)
}

/// Reserve the bounding rectangle of the whole selection, so a group can
/// move as one translation. A standard single note keeps the creation gaps.
pub(crate) fn copy_vacancy(map: &FolderMap, center: Pos, half: Pos, viewport: Option<Pos>) -> Pos {
    // At a viewport edge the cursor can be visible while half the pasted
    // group is off screen. Limit its centre in world coordinates, leaving
    // space for captions, the creation tools and bottom controls.
    let limits = viewport.and_then(|extent| {
        let camera = map.scene.camera;
        let lo = camera.world(p(18., 76.) - extent) + half;
        let hi = camera.world(extent - p(18., 146.)) - half;
        (lo.x <= hi.x && lo.y <= hi.y).then_some((lo, hi))
    });
    let center = limits.map_or(center, |(lo, hi)| center.max(lo).min(hi));
    let extra = p((half.x - 36.).max(0.), (half.y - 36.).max(0.));
    let clear = |d: Pos, radius: f32| {
        let near = p((d.x.abs() - extra.x).max(0.), (d.y.abs() - extra.y).max(0.));
        near.norm2() > radius * radius
    };
    let free = |at: Pos| {
        map.grids.iter().all(|g| {
            let d = at - g.center;
            d.x.abs() > g.step.x * g.cols as f32 * 0.5 + 44. + extra.x
                || d.y.abs() > g.step.y * g.rows as f32 * 0.5 + 44. + extra.y
        }) && map.markers.iter().all(|m| clear(m.pos - at, 90.))
            && map.scene.nodes.iter().all(|n| clear(n.pos - at, n.r + 54.))
    };
    if free(center) {
        return center;
    }
    // Keep the nearest off-screen vacancy as a fallback for a full map.
    // Once the spiral clears the farthest corner no later sample can fit.
    let max_radius2 = limits.map(|(lo, hi)| (center - lo).max(hi - center).norm2());
    let mut fallback = None;
    for i in 1..512 {
        let angle = i as f32 * 2.399963;
        let radius = (82. + extra.x.min(extra.y)) * (i as f32).sqrt();
        if let Some(at) = fallback
            && max_radius2.is_some_and(|r| radius * radius > r)
        {
            return at;
        }
        let at = center + p(angle.cos(), angle.sin()) * radius;
        let inside = limits
            .is_none_or(|(lo, hi)| at.x >= lo.x && at.y >= lo.y && at.x <= hi.x && at.y <= hi.y);
        if (inside || fallback.is_none()) && free(at) {
            if inside {
                return at;
            }
            fallback = Some(at);
        }
    }
    if let Some(at) = fallback {
        return at;
    }
    let right = map
        .grids
        .iter()
        .map(|g| g.center.x + g.step.x * g.cols as f32 * 0.5)
        .chain(map.markers.iter().map(|m| m.pos.x))
        .chain(map.scene.nodes.iter().map(|n| n.pos.x + n.r))
        .fold(center.x, f32::max);
    p(right + 96. + extra.x, center.y)
}
