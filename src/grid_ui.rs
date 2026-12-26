//! Controls for both old stage tracks and ordinary grids. Geometry is
//! relative to the map centre, in logical pixels, even in floating panes.
use super::*;
use std::collections::HashMap;
use videron_map::{Camera, Node, board::Command, grid::Grid};
mod stage_button;
use stage_button::{Button as StageButton, Kind as StageControl};
#[cfg(feature = "screenshots")]
pub(crate) use stage_button::{DOTS, OPACITY};

const GRID_GRIP_HINT: &str = "Нажмите, чтобы изменить размер. Потяните, чтобы переместить.";

// Keep the demo, or a separately opened grid file, independent of the
// editable folders example. Switching scenes retains both undo journals.
pub(super) struct Workspace {
    maps: Vec<FolderMap>,
    seen: Vec<bool>,
    explorer: Explorer,
    board: Board,
}
impl Workspace {
    fn new(map: FolderMap) -> Self {
        let maps = vec![map];
        Self {
            explorer: Explorer::new(&maps),
            maps,
            seen: vec![false],
            board: Board::default(),
        }
    }
}

impl MapView {
    pub(super) fn show_grids(&mut self) {
        self.switch_workspace(true);
        self.trail.clear();
        self.navigate(FOLDERS, None);
    }

    pub(super) fn switch_workspace(&mut self, grids: bool) {
        if self.grids_open == grids {
            return;
        }
        self.navigate(0, None);
        let mut other = self
            .other_workspace
            .take()
            .unwrap_or_else(|| Workspace::new(videron_map::legacy_grid::demo()));
        let current = Workspace {
            maps: self.maps.split_off(FOLDERS),
            seen: self.seen.split_off(FOLDERS),
            explorer: std::mem::replace(&mut self.explorer, other.explorer),
            board: std::mem::replace(&mut self.board, other.board),
        };
        self.maps.append(&mut other.maps);
        self.seen.append(&mut other.seen);
        self.other_workspace = Some(current);
        self.grids_open = grids;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Handle {
    Pitch,
    Columns,
    Rows,
    Stage(usize),
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hover {
    pub id: u64,
    pub handle: Option<Handle>,
    pub column: Option<usize>,
    pub insert: Option<usize>,
    pub menu: bool,
    pub empty: Option<usize>,
}
#[derive(Clone, Copy)]
pub(super) struct Geometry {
    pub lo: Pos,
    pub hi: Pos,
    pub title: Pos,
    pub half_title: f32,
    pitch: f32,
    pitch_y: f32,
    show_stages: bool,
    columns: usize,
}

impl Geometry {
    pub fn new(g: &Grid, cam: Camera) -> Self {
        let pitch = g.step * cam.zoom;
        let half = p(g.cols as f32 * pitch.x, g.rows as f32 * pitch.y) * 0.5;
        let mid = cam.screen(g.center);
        let lo = mid - half;
        let hi = mid + half;
        let show_stages = !g.stages.is_empty() && pitch.x >= 40.;
        let top = lo.y - (22. - pitch.y * 0.5).max(0.);
        let title = p(mid.x, top - if show_stages { 42. } else { 0. });
        let half_title = if g.title.is_empty() {
            20.
        } else {
            (g.title.chars().count() as f32 * 4.2 + 22.)
                .min(124.)
                .min(half.x.max(50.))
        };
        Self {
            lo,
            hi,
            title,
            half_title,
            pitch: pitch.x,
            pitch_y: pitch.y,
            show_stages,
            columns: g.cols,
        }
    }
    pub fn header_y(self) -> f32 {
        self.title.y + 27.
    }
    pub fn header(self, col: usize) -> Pos {
        p(self.lo.x + self.pitch * (col as f32 + 0.5), self.header_y())
    }
    fn stage_inset(self) -> f32 {
        (self.pitch * 0.25).min(14.)
    }
    pub fn grip(self, kind: Handle) -> Pos {
        let mid = (self.lo + self.hi) * 0.5;
        // Outside a tiny cell the resize target must not cover the note.
        let corner = self.hi
            + p(
                (16. - self.pitch * 0.5).max(0.),
                (16. - self.pitch_y * 0.5).max(0.),
            );
        match kind {
            Handle::Stage(col) => self.header(col) - p(self.pitch * 0.5 - self.stage_inset(), 0.),
            Handle::Move => self.title,
            Handle::Pitch => corner,
            Handle::Columns => p(corner.x, mid.y),
            Handle::Rows => p(mid.x, corner.y),
        }
    }
    // The insertion button sits below the handle, even on narrow columns.
    pub fn plus(self, gap: usize) -> Pos {
        p(self.lo.x + self.pitch * gap as f32, self.header_y() + 18.)
    }
    fn more(self, col: usize) -> Pos {
        self.header(col) + p(self.pitch * 0.5 - 17., 0.)
    }
    pub fn header_bounds(self) -> (Pos, Pos) {
        (
            p(self.lo.x, self.header_y() - 13.),
            p(self.hi.x, self.header_y() + 13.),
        )
    }
    pub fn named(self) -> bool {
        self.half_title > 20.
    }
    pub fn stages(self) -> bool {
        self.show_stages
    }
    fn handles(self) -> impl Iterator<Item = Handle> {
        let span = self.hi - self.lo;
        [
            (!self.show_stages && span.y >= 50.).then_some(Handle::Columns),
            (span.x >= 50.).then_some(Handle::Rows),
            Some(Handle::Pitch),
        ]
        .into_iter()
        .flatten()
    }
    fn hit(self, grid: &Grid, local: Pos, resize: bool) -> Option<Hover> {
        let mut hit = Hover {
            id: grid.id,
            handle: None,
            column: None,
            insert: None,
            menu: false,
            empty: None,
        };
        if self.show_stages && self.columns < 100 {
            let gap = ((local.x - self.lo.x) / self.pitch)
                .round()
                .clamp(0., self.columns as f32) as usize;
            let delta = local - self.plus(gap);
            if delta.x.abs() <= 11. && delta.y.abs() <= 11.
                || delta.x.abs() <= 5. && (local.y - self.header_y()).abs() <= 13.
            {
                hit.insert = Some(gap);
                return Some(hit);
            }
        }
        let d = local - self.title;
        if d.x.abs() <= self.half_title && d.y.abs() <= 12. {
            hit.handle = Some(Handle::Move);
            return Some(hit);
        }
        if self.show_stages
            && (local.y - self.header_y()).abs() <= 13.
            && (self.lo.x..self.hi.x).contains(&local.x)
        {
            let col = ((local.x - self.lo.x) / self.pitch).floor() as usize;
            if col >= self.columns {
                return None;
            }
            hit.column = Some(col);
            hit.menu = self.pitch >= 84. && (self.more(col).x - local.x).abs() <= 10.;
            hit.handle = Some(
                if self.columns > 1
                    && (self.grip(Handle::Stage(col)).x - local.x).abs()
                        <= (self.stage_inset() - 2.).min(11.)
                {
                    Handle::Stage(col)
                } else {
                    Handle::Move
                },
            );
            return Some(hit);
        }
        if local.x < self.lo.x - 14.
            || local.x > self.hi.x + 26.
            || local.y < self.lo.y - 14.
            || local.y > self.hi.y + 26.
        {
            return None;
        }
        if !resize {
            return Some(hit);
        }
        for k in self.handles() {
            if !grid.stages.is_empty() && k == Handle::Columns {
                continue;
            }
            let delta = local - self.grip(k);
            let half = match k {
                Handle::Columns => p(8., 16.),
                Handle::Rows => p(16., 8.),
                _ => p(10., 10.),
            };
            if delta.x.abs() <= half.x && delta.y.abs() <= half.y {
                hit.handle = Some(k);
                break;
            }
        }
        Some(hit)
    }
    // Return a *gap* for the insertion line. The final index differs
    // when the original column is removed from the left of the gap.
    fn stage_gap(self, at: Pos) -> Option<usize> {
        if !self.show_stages
            || at.y < self.header_y() - 23.
            || at.y > self.hi.y + 6.
            || at.x < self.lo.x - 14.
            || at.x > self.hi.x + 14.
        {
            return None;
        }
        Some(
            ((at.x - self.lo.x) / self.pitch)
                .round()
                .clamp(0., self.columns as f32) as usize,
        )
    }
}

pub(super) struct Preview {
    pub grid: Grid,
    positions: HashMap<String, Pos>,
}
impl Preview {
    fn new(grid: Grid) -> Self {
        let positions = grid
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, id)| Some((id.as_ref()?.clone(), grid.position(i))))
            .collect();
        Self { grid, positions }
    }
    pub fn project(&self, n: &Node) -> Option<(Pos, f32)> {
        self.positions
            .get(&n.id)
            .map(|pt| (*pt, n.r.min(self.grid.radius_limit())))
    }
}

pub(super) struct Drag {
    original: Grid,
    kind: Handle,
    start: Pos,
    at: Pos,
    moved: bool,
    gap: Option<usize>,
    invalid: bool,
    pub preview: Option<Preview>,
    camera: Camera,
    tick: Instant,
}
impl Drag {
    fn new(grid: &Grid, kind: Handle, start: Pos, camera: Camera) -> Self {
        Self {
            original: grid.clone(),
            kind,
            start,
            at: start,
            moved: false,
            gap: None,
            invalid: false,
            preview: None,
            camera,
            tick: Instant::now(),
        }
    }
    fn destination(&self) -> Option<usize> {
        let Handle::Stage(from) = self.kind else {
            return None;
        };
        let gap = self.gap?;
        let to = gap - usize::from(gap > from);
        (from != to).then_some(to)
    }
    fn update(&mut self, at: Pos, cam: Camera, view: Pos) {
        self.at = at;
        let drag = at - self.start;
        if !self.moved && drag.norm2() < 16. {
            return;
        }
        self.moved = true;
        self.invalid = at.x.abs() > view.x * 0.5 || at.y.abs() > view.y * 0.5;
        self.gap = None;
        if self.invalid {
            self.preview = None;
            return;
        }
        let g = &self.original;
        let delta = drag * (1. / self.camera.zoom);
        let mut cols = g.cols;
        let mut rows = g.rows;
        let mut step = g.step;
        match self.kind {
            Handle::Stage(_) => {
                self.gap = Geometry::new(g, cam).stage_gap(at);
                self.invalid = self.gap.is_none();
                return;
            }
            Handle::Pitch => {
                // The first seat is fixed. The far edge is half a cell
                // beyond the final seat, also for a single row or column.
                step = p(
                    (g.step.x + delta.x / (cols as f32 - 0.5))
                        .round()
                        .clamp(24., 320.),
                    (g.step.y + delta.y / (rows as f32 - 0.5))
                        .round()
                        .clamp(24., 320.),
                );
            }
            Handle::Rows => {
                rows = (rows as f32 + delta.y / step.y).round().clamp(1., 100.) as usize
            }
            Handle::Columns => {
                cols = (cols as f32 + delta.x / step.x).round().clamp(1., 100.) as usize
            }
            Handle::Move => unreachable!(),
        }
        if (cols, rows, step) == (g.cols, g.rows, g.step) {
            self.preview = None;
            return;
        }
        if self
            .preview
            .as_ref()
            .is_some_and(|p| (p.grid.cols, p.grid.rows, p.grid.step) == (cols, rows, step))
        {
            return;
        }
        let mut next = g.clone();
        if next.resize(cols, rows) && next.set_step(step) {
            self.preview = Some(Preview::new(next));
        } else {
            self.preview = None;
            self.invalid = true;
        }
    }
    fn command(&self) -> Option<Command> {
        if self.invalid || !self.moved {
            return None;
        }
        let id = self.original.id;
        Some(match self.kind {
            Handle::Stage(from) => Command::MoveStage(id, from, self.destination()?),
            Handle::Pitch => Command::Spacing(id, self.preview.as_ref()?.grid.step),
            Handle::Rows | Handle::Columns => {
                let g = &self.preview.as_ref()?.grid;
                Command::Resize(id, g.cols, g.rows)
            }
            Handle::Move => return None,
        })
    }
}
fn hit_grid(
    grids: &[Grid],
    cam: Camera,
    local: Pos,
    creating: bool,
    resize: impl Fn(&Grid) -> bool,
) -> Option<Hover> {
    let point = cam.world(local);
    let mut padding = None;
    for g in grids.iter().rev() {
        let Some(mut hit) = Geometry::new(g, cam).hit(g, local, resize(g)) else {
            continue;
        };
        if hit.handle.is_some() || hit.insert.is_some() {
            return Some(hit);
        }
        let Some(slot) = g.nearest(point) else {
            // Keep the controls visible over their margin, but never let
            // that invisible margin intercept a cell in a neighbouring grid.
            padding.get_or_insert(hit);
            continue;
        };
        if creating
            && g.slots[slot].is_none()
            && (cam.screen(g.position(slot)) - local).norm2() <= 12. * 12.
        {
            hit.empty = Some(slot);
        }
        return Some(hit);
    }
    padding
}

impl MapView {
    fn grid_active(&self, id: u64) -> bool {
        self.visible_grid() == Some(id)
            || self
                .drawing
                .box_targets
                .as_ref()
                .is_some_and(|targets| targets.grid == Some(id))
    }

    fn show_resize_handles(&self, grid: &Grid, active: bool, hovered: bool) -> bool {
        self.draft.is_none()
            && self.stage_popup.is_none()
            && (active || hovered && !grid.stages.is_empty())
    }

    pub(super) fn grid_hint(&self) -> Option<&'static str> {
        if self.idx < FOLDERS || self.listing() || self.grid_drag.is_some() || self.draft.is_some()
        {
            return None;
        }
        if let Some(h) = self.grid_hover {
            let g = self.maps[self.idx].grids.iter().find(|g| g.id == h.id)?;
            if h.insert.is_some() {
                return Some("Вставить этап");
            }
            if h.menu {
                return Some("Действия с этапом");
            }
            let hint = match h.handle {
                Some(Handle::Pitch) => "Потяните угол, чтобы изменить шаг сетки",
                Some(Handle::Rows) => "Потяните вверх или вниз, чтобы изменить число рядов",
                Some(Handle::Columns) => "Потяните в сторону, чтобы изменить число столбцов",
                Some(Handle::Stage(_)) => "Переместить этап вместе с заметками",
                Some(Handle::Move) if h.column.is_some() && g.cols > 1 => {
                    "Двойной щелчок — название, правая кнопка — меню"
                }
                Some(Handle::Move) if g.stages.is_empty() && !self.grid_active(g.id) => {
                    GRID_GRIP_HINT
                }
                Some(Handle::Move) => "Переместить всю сетку",
                _ => return None,
            };
            return Some(hint);
        }
        None
    }
    pub(super) fn grid_hit(&self, local: Pos) -> Option<Hover> {
        if self.idx < FOLDERS || self.hand || self.space || !self.drawing.choosing() {
            return None;
        }
        let map = &self.maps[self.idx];
        hit_grid(
            &map.grids,
            map.scene.camera,
            local,
            !self.drawing.open && self.connect.is_none() && self.library.profile.is_some(),
            |g| self.show_resize_handles(g, self.grid_active(g.id), true),
        )
    }
    pub(super) fn begin_grid_drag(&mut self, hit: Hover, local: Pos) -> bool {
        let Some(kind) = hit.handle else {
            return false;
        };
        if kind == Handle::Move {
            return false;
        }
        self.finish_board();
        let map = &mut self.maps[self.idx];
        let Some(g) = map.grids.iter().find(|g| g.id == hit.id) else {
            return false;
        };
        self.grid_drag = Some(Drag::new(g, kind, local, map.scene.camera));
        map.scene.select_all(false);
        map.selected_ink.clear();
        self.selected_grid = Some(hit.id);
        true
    }
    pub(super) fn cancel_grid_drag(&mut self) {
        if let Some(d) = self.grid_drag.take() {
            if matches!(d.kind, Handle::Stage(_)) {
                self.scene_mut().camera = d.camera;
            }
        }
        self.grid_hover = None;
    }
    pub(super) fn release_grid_drag(&mut self, at: Pos, w: &Window) {
        let Some(mut drag) = self.grid_drag.take() else {
            return;
        };
        drag.update(at, self.scene().camera, self.extent(w));
        let map = &self.maps[self.idx];
        if !map.grids.iter().any(|g| g == &drag.original) {
            self.notice = Some("Сетка изменилась. Повторите перенос");
        } else if let Some(cmd) = drag.command() {
            // The camera must not jump to fit the whole map at pointer up.
            let result = self
                .board
                .run(&mut self.maps[FOLDERS..], self.idx - FOLDERS, cmd);
            self.result(result, w, false);
        } else if matches!(drag.kind, Handle::Stage(_)) {
            self.scene_mut().camera = drag.camera;
        } else if drag.invalid {
            let view = self.extent(w);
            self.notice = Some(if at.x.abs() > view.x * 0.5 || at.y.abs() > view.y * 0.5 {
                "Размер не изменён"
            } else if drag.original.stages.is_empty() {
                board::FULL
            } else {
                board::FULL_STAGE
            });
        }
        self.grid_hover = self.grid_hit(at);
    }
    pub(super) fn move_grid_pointer(
        &mut self,
        at: Pos,
        e: &MouseMoveEvent,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.grid_drag.is_some() {
            if e.pressed_button != Some(MouseButton::Left) {
                self.cancel_grid_drag();
            } else {
                let cam = self.scene().camera;
                let view = self.extent(w);
                self.grid_drag.as_mut().unwrap().update(at, cam, view);
            }
            cx.notify();
            return true;
        }
        let hover = if e.pressed_button.is_none() && !self.maps[self.idx].grids.is_empty() {
            let view = self.extent(w);
            if at.x.abs() < view.x * 0.5 && at.y.abs() < view.y * 0.5 {
                self.grid_hit(at)
            } else {
                None
            }
        } else {
            None
        };
        if self.grid_hover != hover {
            self.grid_hover = hover;
            cx.notify();
        }
        if hover.is_some_and(|h| h.handle.is_some() || h.insert.is_some()) {
            self.clear_hover(cx);
            return true;
        }
        false
    }
    pub(super) fn pan_stages(&mut self, view: Pos, w: &Window) {
        let Some(d) = self.grid_drag.as_mut() else {
            return;
        };
        if !matches!(d.kind, Handle::Stage(_)) || !d.moved || d.invalid {
            return;
        }
        let cam = &mut self.maps[self.idx].scene.camera;
        let bounds = Geometry::new(&d.original, *cam);
        let edge = view.x * 0.5 - 32.;
        let direction = d.at.x.signum();
        let speed = (d.at.x.abs() - edge).clamp(0., 32.) * 18.;
        let remaining = if direction > 0. {
            bounds.hi.x - edge
        } else {
            -edge - bounds.lo.x
        };
        let now = Instant::now();
        let dt = (now - d.tick).as_secs_f32().min(0.035);
        d.tick = now;
        if speed > 0. && remaining > 0.5 {
            cam.center.x += direction * (dt * speed).min(remaining) / cam.zoom;
            d.update(d.at, *cam, view);
            w.request_animation_frame();
        }
    }
}

fn block(center: Pos, width: f32, height: f32) -> Div {
    div()
        .absolute()
        .left(px(center.x - width * 0.5))
        .top(px(center.y - height * 0.5))
        .w(px(width))
        .h(px(height))
}
fn grip(k: Handle, at: Pos, hot: bool, pal: Palette) -> Div {
    let (width, height, style) = match k {
        Handle::Pitch => (20., 20., CursorStyle::ResizeUpLeftDownRight),
        Handle::Rows => (30., 12., CursorStyle::ResizeUpDown),
        Handle::Columns => (12., 30., CursorStyle::ResizeLeftRight),
        _ => unreachable!(),
    };
    let fg = if hot { pal.panel } else { pal.highlight };
    let mut d = block(at, width, height)
        .rounded_full()
        .cursor(style)
        .border_1()
        .border_color(rgb(pal.highlight))
        .bg(rgb(if hot { pal.highlight } else { pal.panel }))
        .flex()
        .justify_center()
        .items_center();
    d = match k {
        Handle::Pitch => d.child("↘"),
        Handle::Rows => d.child(div().w(px(14.)).h(px(2.)).rounded_full().bg(rgb(fg))),
        _ => d.child(div().w(px(2.)).h(px(14.)).rounded_full().bg(rgb(fg))),
    };
    d
}
impl MapView {
    pub(super) fn grid_overlays(&self, idx: usize, view: Pos, pal: Palette) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        let map = &self.maps[idx];
        let cam = map.scene.camera;
        let mid = view * 0.5;
        let editable = idx == self.idx && self.drawing.choosing() && !self.hand && !self.space;
        for orig in &map.grids {
            let drag = self
                .grid_drag
                .as_ref()
                .filter(|d| editable && d.original.id == orig.id);
            let hover = self
                .grid_hover
                .filter(|h| editable && h.id == orig.id && self.stage_popup.is_none());
            let g = drag
                .and_then(|d| d.preview.as_ref())
                .map_or(orig, |p| &p.grid);
            let geo = Geometry::new(g, cam);
            let title = mid + geo.title;
            let lo = mid + geo.lo;
            let hi = mid + geo.hi;
            if hi.y < -20.
                || title.y > view.y + 20.
                || (hi.x < -16. && title.x + geo.half_title < 0.)
                || (lo.x > view.x + 16. && title.x - geo.half_title > view.x)
            {
                continue;
            }
            let active = editable && self.grid_active(g.id);
            let selected_slot = match self.explorer.row_menu.as_ref() {
                Some(menu) if editable => menu.slot(g.id),
                Some(_) => None,
                None => hover.and_then(|h| h.empty),
            };
            if let Some(slot) = selected_slot
                && self.draft.is_none()
                && self.can_offer_note()
                && slot < g.slots.len()
                && g.slots[slot].is_none()
            {
                let point = cam.screen(g.position(slot));
                if map.scene.hit(point).is_none()
                    && workspace::marker_at(map, point, None).is_none()
                {
                    parts.push(
                        block(mid + point, 22., 22.)
                            .rounded_full()
                            .bg(rgb(pal.text))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(library_tools::icon(library_tools::Icon::Plus, pal.bg))
                            .into_any_element(),
                    );
                }
            }
            let panel = self.stage_popup.as_ref().filter(|_| active);
            if let Some(ratio) = self.grid_metric(g.id) {
                parts.push(map_metrics_ui::paint::grid_outline(lo, hi, ratio, pal));
            }
            let grid_title = |width, height| {
                block(title, width, height)
                    .id(("grid-grip", g.id))
                    .when(editable, |d| d.cursor(CursorStyle::OpenHand))
                    .when(editable && !active && g.stages.is_empty(), |d| {
                        d.tooltip(move |_, cx| {
                            cx.new(move |_| library_tools::Hint(GRID_GRIP_HINT, pal))
                                .into()
                        })
                    })
            };
            if geo.named() {
                let hot = active || hover.is_some_and(|h| h.handle == Some(Handle::Move));
                let fg = if hot { pal.highlight } else { pal.text };
                parts.push(
                    grid_title(geo.half_title * 2., 24.)
                        .flex()
                        .gap_1()
                        .px_2()
                        .items_center()
                        .justify_center()
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(if hot { pal.highlight } else { pal.line }))
                        .bg(rgb(if hot { pal.active } else { pal.panel }))
                        .text_color(rgb(fg))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(stage_button::dots(if hot { fg } else { pal.muted }, None))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_middle()
                                .child(g.title.clone()),
                        )
                        .into_any_element(),
                );
            } else if editable {
                parts.push(grid_title(40., 20.).into_any_element());
            }
            if geo.show_stages && title.y >= -45. {
                let y = geo.header_y() + mid.y;
                for (i, name) in g.stages.iter().enumerate() {
                    let at = geo.header(i) + mid;
                    if at.x + geo.pitch * 0.5 < 0. || at.x - geo.pitch * 0.5 > view.x {
                        continue;
                    }
                    let hot = !self.pen.using_touch && hover.is_some_and(|h| h.column == Some(i));
                    let moving = drag.is_some_and(|d| d.kind == Handle::Stage(i));
                    let editing = panel.and_then(|p| p.column()) == Some(i)
                        || self.stage_drop.as_ref().is_some_and(|d| {
                            d.target.track.page + FOLDERS == idx
                                && d.target.track.grid == g.id
                                && d.target.column == i
                        });
                    let tint = if hot || moving || editing {
                        pal.highlight
                    } else {
                        pal.muted
                    };
                    let width = (geo.pitch - 6.).max(32.);
                    if moving {
                        parts.push(
                            block(p(at.x, (y + hi.y) * 0.5), width, (hi.y - y).max(0.))
                                .bg(rgba((pal.highlight << 8) | 23))
                                .rounded_md()
                                .into_any_element(),
                        );
                    }
                    let controls = hot || moving;
                    let compact = controls && width < 58. && g.cols > 1;
                    let mut cell = block(at, width, 26.)
                        .rounded_t_md()
                        .border_b_2()
                        .border_color(rgb(if hot || moving || editing {
                            pal.highlight
                        } else {
                            pal.line
                        }))
                        .text_color(rgb(tint))
                        .when(hot || moving || editing, |d| d.bg(rgb(pal.active)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(editable, |d| d.cursor(CursorStyle::OpenHand))
                        .child(
                            div()
                                .when(compact, |d| d.ml(px(16.)))
                                .max_w(px(if !controls {
                                    width - 6.
                                } else if compact {
                                    width - 18.
                                } else if geo.pitch >= 84. {
                                    width - 51.
                                } else {
                                    width - 39.
                                }))
                                .truncate()
                                .text_ellipsis_middle()
                                .font_weight(FontWeight::MEDIUM)
                                .child(name.clone()),
                        );
                    if (hot || moving) && g.cols > 1 {
                        cell = cell.child(
                            block(p(geo.stage_inset() - 3., 12.), 14., 14.)
                                .child(stage_button::dots(pal.highlight, Some(i))),
                        );
                    }
                    if editable && geo.pitch >= 84. && drag.is_none() {
                        cell = cell.child(StageButton {
                            grid: g.id,
                            index: i,
                            at: p(width - 14., 12.),
                            kind: StageControl::Menu,
                            show: hot,
                            over: hot && hover.is_some_and(|h| h.menu),
                            pal,
                        });
                    }
                    parts.push(cell.into_any_element());
                }
                if editable && drag.is_none() && g.cols < 100 && self.stage_popup.is_none() {
                    let hover = hover.filter(|_| !self.pen.using_touch);
                    let hovered = hover.and_then(|h| h.insert.or_else(|| h.column.map(|i| i + 1)));
                    for gap in 0..=g.cols {
                        let at = geo.plus(gap) + mid;
                        if at.x < -10. || at.x > view.x + 10. {
                            continue;
                        }
                        parts.push(
                            StageButton {
                                grid: g.id,
                                index: gap,
                                at,
                                kind: StageControl::Insert {
                                    touch: self.pen.using_touch,
                                },
                                show: hovered == Some(gap),
                                over: hover.is_some_and(|h| h.insert == Some(gap)),
                                pal,
                            }
                            .into_any_element(),
                        );
                    }
                }
                if let Some(gap) = drag
                    .filter(|d| d.destination().is_some())
                    .and_then(|d| d.gap)
                    .or_else(|| panel.and_then(|p| p.gap()))
                {
                    let x = lo.x + gap as f32 * geo.pitch;
                    let top = y - 12.;
                    parts.push(
                        block(p(x, (top + hi.y) * 0.5), 3., hi.y - top)
                            .rounded_full()
                            .bg(rgb(pal.highlight))
                            .into_any_element(),
                    );
                    parts.push(
                        block(p(x, top), 8., 8.)
                            .rounded_full()
                            .bg(rgb(pal.highlight))
                            .into_any_element(),
                    );
                }
            }
            if editable && self.show_resize_handles(g, active, hover.is_some()) {
                if !active {
                    let span = hi - lo;
                    parts.push(
                        block((hi + lo) * 0.5, span.x, span.y)
                            .rounded_lg()
                            .border_1()
                            .border_color(rgba((pal.highlight << 8) | 70))
                            .into_any_element(),
                    );
                }
                for k in geo.handles() {
                    if k == Handle::Columns && !g.stages.is_empty()
                        || drag.is_some_and(|d| d.kind != k)
                    {
                        continue;
                    }
                    let hot = drag.is_some_and(|d| d.kind == k)
                        || hover.is_some_and(|h| h.handle == Some(k));
                    parts.push(grip(k, geo.grip(k) + mid, hot, pal).into_any_element());
                }
            }
        }
        if let Some(d) = &self.grid_drag
            && idx == self.idx
            && d.moved
        {
            let g = d.preview.as_ref().map_or(&d.original, |p| &p.grid);
            let label = if d.invalid {
                crate::tr_owned(
                    if d.at.x.abs() > mid.x
                        || d.at.y.abs() > mid.y
                        || matches!(d.kind, Handle::Stage(_))
                    {
                        "Перенос отменится"
                    } else if g.stages.is_empty() {
                        board::FULL
                    } else {
                        board::FULL_STAGE
                    },
                )
            } else {
                match d.kind {
                    Handle::Pitch => crate::tr_format(
                        "Шаг   {width} × {height}",
                        &[
                            ("width", &g.step.x.to_string()),
                            ("height", &g.step.y.to_string()),
                        ],
                    ),
                    Handle::Stage(from) => format!(
                        "{}  →  {}",
                        g.stages[from],
                        d.destination().unwrap_or(from) + 1
                    ),
                    _ => crate::tr_format(
                        "Столбцы  {columns}    Ряды  {rows}",
                        &[
                            ("columns", &g.cols.to_string()),
                            ("rows", &g.rows.to_string()),
                        ],
                    ),
                }
            };
            let at = d.at + mid;
            parts.push(
                div()
                    .absolute()
                    .left(px((at.x + 14.).min((view.x - 248.).max(6.)).max(6.)))
                    .top(px((if at.y + 52. > view.y {
                        at.y - 42.
                    } else {
                        at.y + 16.
                    })
                    .clamp(4., (view.y - 36.).max(4.))))
                    .flex()
                    .h(px(30.))
                    .max_w(px(242.))
                    .px_3()
                    .items_center()
                    .bg(rgb(pal.panel))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if d.invalid {
                        pal.outline[3]
                    } else {
                        pal.highlight
                    }))
                    .shadow_md()
                    .child(div().truncate().text_ellipsis_middle().child(label))
                    .into_any_element(),
            );
        }
        parts
    }
}
#[cfg(test)]
mod tests {
    use super::{Camera, Drag, Geometry, Grid, Handle, p};
    #[test]
    fn neighbouring_grid_padding_yields_to_cells_but_keeps_real_controls() {
        let grids = [
            Grid::new(1, p(0., 0.), 1, 1),
            Grid::new(2, p(-100., 0.), 1, 1),
        ];
        let cam = Camera {
            zoom: 0.25,
            center: p(0., 0.),
        };
        let dot = cam.screen(grids[0].position(0));
        let margin = super::hit_grid(&grids[1..], cam, dot, true, |_| false).unwrap();
        assert_eq!((margin.id, margin.handle, margin.empty), (2, None, None));
        let hit = super::hit_grid(&grids, cam, dot, true, |_| false).unwrap();
        assert_eq!((hit.id, hit.empty), (1, Some(0)));
        assert_eq!(
            super::hit_grid(&grids, cam, dot, false, |_| false)
                .unwrap()
                .empty,
            None
        );
        let grip = Geometry::new(&grids[1], cam).grip(Handle::Pitch);
        let hidden = super::hit_grid(&grids, cam, grip, true, |_| false).unwrap();
        assert_eq!(hidden.handle, None);
        let resize = super::hit_grid(&grids, cam, grip, true, |g| g.id == 2).unwrap();
        assert_eq!((resize.id, resize.handle), (2, Some(Handle::Pitch)));
    }

    #[test]
    fn one_seat_keeps_a_reachable_corner_and_independent_axes() {
        let mut g = Grid::new(1, p(18., -30.), 1, 1);
        assert!(g.set_step(p(24., 24.)));
        for zoom in [0.04, 0.5, 1., 2., 5.] {
            let cam = Camera {
                zoom,
                center: g.center,
            };
            let geo = Geometry::new(&g, cam);
            let at = geo.grip(Handle::Pitch);
            assert_eq!(geo.hit(&g, at, true).unwrap().handle, Some(Handle::Pitch));
            assert_eq!(
                geo.hit(&g, cam.screen(g.position(0)), true).unwrap().handle,
                None
            );
            let mut d = Drag::new(&g, Handle::Pitch, at, cam);
            d.update(at + p(16., 30.) * zoom.max(0.5), cam, p(1000., 900.));
            let out = &d.preview.as_ref().unwrap().grid;
            assert_eq!(g.position(0), out.position(0));
            assert!(
                out.step.x >= 24. && out.step.x < out.step.y && out.step.y <= 320.
                    || out.step == p(320., 320.)
            );
        }
    }

    #[test]
    fn camera_fit_reserves_headings_in_a_short_pane() {
        for extent in [p(860., 332.), p(460., 290.), p(1100., 555.)] {
            let mut map = videron_map::legacy_grid::demo();
            map.fit(extent);
            for g in &map.grids {
                let geo = Geometry::new(g, map.scene.camera);
                assert!(geo.title.y + extent.y * 0.5 >= 73.);
                assert!(geo.grip(Handle::Pitch).y <= extent.y * 0.5 - 10.);
            }
        }
    }

    #[test]
    fn stage_gap_uses_screen_geometry_not_names() {
        let mut g = Grid::new(42, p(80., 23.), 100, 100);
        g.stages = vec!["Этап".into(); 100];
        for zoom in [0.45, 1., 3., 5.] {
            let cam = Camera {
                zoom,
                center: p(40., 12.),
            };
            let geo = Geometry::new(&g, cam);
            let from = geo.grip(Handle::Stage(0));
            assert_eq!(
                geo.hit(&g, from, true).unwrap().handle,
                Some(Handle::Stage(0))
            );
            assert_eq!(
                geo.hit(&g, geo.header(0), true).unwrap().handle,
                Some(Handle::Move)
            );
            let mut d = Drag::new(&g, Handle::Stage(0), from, cam);
            d.update(p(geo.hi.x, from.y), cam, p(80000., 80000.));
            assert_eq!(d.destination(), Some(99));
            d.update(p(geo.hi.x + 60., from.y), cam, p(80000., 80000.));
            assert!(d.command().is_none());
        }
        let tiny = Geometry::new(
            &g,
            Camera {
                zoom: 0.1,
                center: g.center,
            },
        );
        assert!(!tiny.stages());
        assert_eq!(tiny.stage_gap(tiny.header(1)), None);
    }
}
