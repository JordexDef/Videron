//! Pointer previews and commands for the editable folder workspace.
use super::*;
use grid_ui::Handle;
use videron_map::board::{self, Command, DropAt, Outcome};
mod direction;

/// Keep note actions centered in the map (including a floating folder).
/// Reserve both corner docks even when undo or redo is temporarily absent.
#[derive(Clone, Copy)]
pub(super) struct NoteDock {
    inset: f32,
    bottom: f32,
    pub clearance: f32,
}

impl NoteDock {
    fn layout(width: f32, classic: bool, drawing: bool, locked: bool, nested: bool) -> Self {
        let span = if locked { 312. } else { 744. } + if nested { 156. } else { 0. };
        let inline = classic && !drawing && width >= span + 2. * 248.;
        let inset = if inline { 248. } else { 12. };
        let bottom = if drawing {
            // The pen palette splits into two rows in compact mode.
            if width < 880. { 98. } else { 70. }
        } else if inline {
            20.
        } else if classic {
            72.
        } else {
            16.
        };
        let available = (width - 2. * inset).max(1.);
        let rows = (span / available).ceil().clamp(1., 5.);
        Self {
            inset,
            bottom,
            clearance: bottom + 52. + (rows - 1.) * 34.,
        }
    }
}

/// Reserve the same space with or without a toast so the actions do not
/// jump under the pointer when the message expires. A narrow bar can wrap.
fn selection_bar_y(size: Pos, top: f32, bottom: f32, library: bool) -> (f32, bool) {
    let height = if size.x < 570. { 96. } else { 54. };
    let padding = if library { 124. } else { 8. };
    let end = (size.y - padding).max(height).min(size.y);
    let above = bottom + height > end && top > end - bottom;
    let y = if above {
        top.clamp(height.min(end), end)
    } else {
        bottom.clamp(8., (end - height).max(8.))
    };
    (y, above)
}

#[derive(Clone, Copy)]
pub(super) enum Edit {
    NewGrid,
    NewFolder,
    Unpack,
    Group,
    Separate,
    DeleteGrid,
    ResizeGrid,
    Up,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Notes,
    Grid(u64),
    Marker(usize),
}
/// One calculation for both the live preview and the final pointer-up.
/// Only an unmodified box can select a grid as a container.
#[derive(Default)]
pub(super) struct BoxTargets {
    pub folders: std::collections::HashSet<usize>,
    pub grid: Option<u64>,
    pub count: usize,
}

impl BoxTargets {
    pub fn new(map: &FolderMap, lo: Pos, hi: Pos, extend: bool) -> Self {
        let camera = map.scene.camera;
        let inside = |point: Pos| {
            let at = camera.screen(point);
            at.x >= lo.x && at.y >= lo.y && at.x <= hi.x && at.y <= hi.y
        };
        let mut targets = Self::default();
        targets.folders.extend(
            map.markers
                .iter()
                .filter(|m| inside(m.pos))
                .map(|m| m.target),
        );
        if !extend {
            for g in &map.grids {
                let half = p(g.step.x * g.cols as f32, g.step.y * g.rows as f32) * 0.5;
                if inside(g.center - half) && inside(g.center + half) {
                    targets.count += 1;
                    targets.grid =
                        (targets.count == 1 && targets.folders.is_empty()).then_some(g.id);
                }
            }
        }
        targets
    }
    fn summary(&self, map: &FolderMap) -> String {
        if self.grid.is_some() {
            return crate::tr_owned("Вся сетка");
        }
        let mut parts = Vec::new();
        for (label, n) in [
            ("Сетки", self.count),
            ("Папки", self.folders.len()),
            ("Заметки", map.scene.count()),
            ("Рисунки", map.selected_ink.len()),
        ] {
            if n > 0 {
                parts.push(format!("{} · {n}", crate::tr(label)));
            }
        }
        if parts.is_empty() {
            crate::tr_owned("Ничего не выбрано")
        } else {
            parts.join("   ")
        }
    }
}

pub(super) struct Draft {
    kind: Kind,
    start: Pos,
    anchor: Pos,
    leader: Option<String>,
    nodes: Vec<(String, Pos, usize)>,
    ink: Vec<videron_map::ink::Ink>,
    members: Vec<board::FrameGroup>,
    origin: Pos,
    target: DropAt,
    delta: Pos,
    moved: bool,
    denied: bool,
    seats: Vec<usize>,
    swap: bool,
}
impl Draft {
    fn new(map: &FolderMap, kind: Kind, start: Pos, leader: Option<String>) -> Self {
        let origin = match kind {
            Kind::Grid(id) => map.grids.iter().find(|g| g.id == id).unwrap().center,
            Kind::Marker(child) => map.markers.iter().find(|m| m.target == child).unwrap().pos,
            _ => Pos::default(),
        };
        let nodes = map
            .scene
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| kind == Kind::Notes && n.selected)
            .map(|(slot, n)| (n.id.clone(), n.pos, slot))
            .collect();
        Self {
            kind,
            start,
            anchor: map.scene.camera.world(start),
            leader,
            nodes,
            ink: map
                .ink
                .iter()
                .filter(|o| kind == Kind::Notes && map.selected_ink.contains(&o.id))
                .cloned()
                .collect(),
            origin,
            members: map.frames.clone(),
            seats: vec![],
            swap: false,
            target: DropAt::Free(Pos::default()),
            delta: Pos::default(),
            moved: false,
            denied: false,
        }
    }
    // Only undo the temporary preview. A foreign change that reached a
    // dragged member aborts the gesture and keeps that new position.
    fn show(&mut self, map: &mut FolderMap, new_delta: Pos) -> bool {
        let mut valid = true;
        match self.kind {
            Kind::Notes => {
                // Resolve changed slots by ID before moving anything. A stale
                // position is left untouched, even when rolling back a preview.
                let nodes = &mut map.scene.nodes;
                if self
                    .nodes
                    .iter()
                    .any(|(id, _, i)| !nodes.get(*i).is_some_and(|n| &n.id == id))
                {
                    let slots: std::collections::HashMap<_, _> =
                        nodes.iter().enumerate().map(|(i, n)| (&n.id, i)).collect();
                    for (id, _, i) in &mut self.nodes {
                        *i = slots.get(id).copied().unwrap_or(usize::MAX);
                    }
                }
                for (_, at, slot) in &self.nodes {
                    if let Some(n) = nodes.get_mut(*slot)
                        && n.pos == *at + self.delta
                    {
                        n.pos = *at + new_delta;
                    } else {
                        valid = false;
                    }
                }
                valid &= map.frames == self.members;
                if !self.ink.is_empty() {
                    let positions: std::collections::HashMap<_, _> =
                        self.ink.iter().map(|o| (o.id, o.origin)).collect();
                    let mut moved = 0;
                    for obj in &mut map.ink {
                        if let Some(origin) = positions.get(&obj.id) {
                            if obj.origin == *origin + self.delta {
                                obj.origin = *origin + new_delta;
                                moved += 1;
                            }
                        }
                    }
                    valid &= moved == self.ink.len();
                }
            }
            Kind::Marker(child) => {
                let Some(m) = map.markers.iter_mut().find(|m| m.target == child) else {
                    return false;
                };
                if m.pos != self.origin + self.delta {
                    return false;
                }
                m.pos = self.origin + new_delta;
            }
            Kind::Grid(id) => {
                let Some(g) = map.grids.iter_mut().find(|g| g.id == id) else {
                    return false;
                };
                if g.center != self.origin + self.delta {
                    return false;
                }
                g.center = self.origin + new_delta;
                g.align(&mut map.scene.nodes);
            }
        }
        self.delta = new_delta;
        valid
    }
}
pub(super) fn marker_at(map: &FolderMap, at: Pos, skip: Option<usize>) -> Option<usize> {
    let cam = map.scene.camera;
    map.markers
        .iter()
        .rev()
        .find(|m| {
            if skip == Some(m.target) {
                return false;
            }
            let d = at - cam.screen(m.pos);
            if let Some((_, side)) = navigation::compact_tile(cam, Pos::default(), m.pos) {
                return d.x.abs() <= side * 0.5 + 3. && d.y.abs() <= side * 0.5 + 3.;
            }
            (d.x.abs() <= 38. && (-32. ..=30.).contains(&d.y))
                || (d.x.abs() <= 74. && (28. ..=53.).contains(&d.y))
        })
        .map(|m| m.target)
}
fn up_zone(local: Pos) -> bool {
    (16. ..=210.).contains(&local.x) && (16. ..=58.).contains(&local.y)
}
impl MapView {
    pub(super) fn moves_to_tree(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| d.moved && !matches!(d.kind, Kind::Grid(_)))
    }
    pub(super) fn drop_folder(&self) -> Option<usize> {
        if let Some(page) = self.library.drop_folder {
            return Some(page - FOLDERS);
        }
        if let Some(id) = self.explorer.destination() {
            return Some(id);
        }
        match self.draft.as_ref()?.target {
            DropAt::Folder(j) => Some(j),
            _ => None,
        }
    }
    pub(super) fn slot_preview(&self) -> Option<(u64, &[usize])> {
        if let Some(drop) = &self.stage_drop {
            return (drop.target.track.page + FOLDERS == self.idx)
                .then_some((drop.target.track.grid, drop.seats.as_slice()));
        }
        let d = self.draft.as_ref()?;
        match d.target {
            DropAt::Slot(id, _) => Some((id, &d.seats)),
            _ => None,
        }
    }
    pub(super) fn finish_board(&mut self) {
        if self.idx >= FOLDERS {
            self.board.finish(&mut self.maps[FOLDERS..]);
        }
    }
    pub(super) fn cancel_drag(&mut self) {
        self.explorer.stop_tree_drag();
        self.stage_drop = None;
        self.cancel_grid_drag();
        self.cancel_drawing();
        self.explorer.pane.drag = None;
        self.explorer.press = None;
        if let Some(width) = self.explorer.resizing.take() {
            self.explorer.width = width;
        }
        if let Some(mut d) = self.draft.take() {
            d.show(&mut self.maps[self.idx], Pos::default());
        }
        self.scene_mut().cancel();
    }
    fn parent_page(&self) -> Option<usize> {
        if self.idx <= FOLDERS {
            return None;
        }
        board::parent(&self.maps[FOLDERS..], self.idx - FOLDERS)
    }
    pub(super) fn rebuild_path(&mut self) {
        let page = self.idx - FOLDERS;
        self.trail = self
            .explorer
            .index
            .path(page)
            .into_iter()
            .take_while(|&id| id != page)
            .map(|id| (FOLDERS + id, None))
            .collect();
    }
    pub(super) fn result(&mut self, result: board::Result<Outcome>, w: &Window, fit: bool) {
        match result {
            Err(why) => self.notice = Some(why),
            Ok(dest) => {
                let page = FOLDERS + dest.page;
                let switched = self.idx != page;
                self.selected_grid = dest.grid;
                self.preview = None;
                self.notice = None;
                if switched {
                    self.navigate(page, None);
                }
                if !switched {
                    self.sync_explorer(false);
                }
                self.rebuild_path();
                self.sync_tiles();
                if !self.show_tiles() && (switched || fit || !self.seen[page]) {
                    let extent = self.extent(w);
                    self.maps[page].fit(extent);
                    self.seen[page] = true;
                }
                *self.label_hits.borrow_mut() = LabelHits::default();
            }
        }
    }
    pub(super) fn execute(&mut self, src: usize, cmd: Command, w: &Window) {
        let fit = matches!(
            cmd,
            Command::Grid { .. }
                | Command::Folder(..)
                | Command::Resize(..)
                | Command::Spacing(..)
                | Command::Unpack(..)
                | Command::Move {
                    target: DropAt::Folder(_),
                    ..
                }
                | Command::MoveFolder(_, DropAt::Folder(_))
        );
        let result = self.board.run(&mut self.maps[FOLDERS..], src, cmd);
        videron_map::drop_trace::mark("history");
        self.result(result, w, fit);
    }
    pub(super) fn append_folder_slot(&mut self, title: String) {
        let id = self.maps.len() - FOLDERS;
        self.maps.push(FolderMap {
            layout_prepared: true,
            id: self
                .io
                .store
                .as_ref()
                .and_then(|store| store.new_folder_id(id))
                .unwrap_or_else(|| format!("local-{id}")),
            title,
            ..Default::default()
        });
        self.seen.push(false);
    }
    pub(super) fn create_folder(&mut self, title: String, w: &mut Window, cx: &mut Context<Self>) {
        self.create_tinted_folder(title, None, w, cx);
    }
    pub(super) fn create_tinted_folder(
        &mut self,
        title: String,
        color: Option<u32>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let src = self.idx - FOLDERS;
        let id = self.maps.len() - FOLDERS;
        let map = &self.maps[self.idx];
        let x = map
            .scene
            .nodes
            .iter()
            .map(|n| n.pos.x + n.r)
            .chain(map.markers.iter().map(|m| m.pos.x + 48.))
            .chain(map.ink.iter().map(|o| o.bounds().1.x))
            .chain(
                map.grids
                    .iter()
                    .map(|g| g.center.x + g.cols as f32 * g.step.x * 0.5),
            )
            .fold(f32::NEG_INFINITY, f32::max);
        let at = if x.is_finite() {
            p(x + 130., map.scene.camera.center.y)
        } else {
            map.scene.camera.center
        };
        self.append_folder_slot(title);
        self.maps[FOLDERS + id].color = color;
        self.execute(src, Command::Folder(id, at), w);
        if self.explorer.index.contains(id) {
            self.browse(Browse::Jump(id), w, cx);
        } else {
            self.maps.pop();
            self.seen.pop();
        }
    }
    pub(super) fn edit(&mut self, edit: Edit, w: &Window) {
        if self.idx < FOLDERS {
            return;
        }
        self.finish_board();
        let mut src = self.idx - FOLDERS;
        let cmd = match edit {
            Edit::NewGrid | Edit::ResizeGrid | Edit::NewFolder => unreachable!(),
            Edit::Unpack => {
                let Some(up) = self.parent_page() else { return };
                let child = src;
                src = up;
                Command::Unpack(child)
            }
            Edit::Group => Command::Group,
            Edit::Separate => Command::Ungroup,
            Edit::Up => {
                let Some(up) = self.parent_page() else { return };
                Command::Move {
                    target: DropAt::Folder(up),
                    leader: None,
                }
            }
            Edit::DeleteGrid => {
                let Some(id) = self.selected_grid else {
                    return;
                };
                Command::RemoveGrid(id)
            }
        };
        self.execute(src, cmd, w);
    }
    pub(super) fn finish_map_box(&mut self, targets: BoxTargets) {
        if targets.count > 0 {
            self.scene_mut().select_all(false);
            self.selected_grid = targets.grid;
            if targets.grid.is_none() {
                self.notice = Some("Обведите одну сетку или выберите папки отдельно");
            }
            return;
        }
        self.explorer
            .selection
            .members
            .folders
            .extend(targets.folders);
        self.sync_map_folders();
    }

    fn sync_map_folders(&mut self) {
        let map = &mut self.maps[self.idx];
        board::expand_selection(map);
        let selected = &mut self.explorer.selection;
        if selected.folders.is_empty() || !map.selected_ink.is_empty() {
            // Ink belongs to frame commands and cannot be sent to a folder
            // batch. Keep the whole frame together, including its notes.
            if !selected.folders.is_empty() {
                self.notice = Some("Выберите рисунки и папки отдельно");
            }
            if selected.from_map || !selected.folders.is_empty() {
                *selected = Default::default();
            }
            return;
        }
        selected.from_map = true;
        selected.members.notes = map
            .scene
            .nodes
            .iter()
            .filter(|n| n.selected)
            .map(|n| n.id.clone())
            .collect();
    }
    pub(super) fn board_down(
        &mut self,
        at: Pos,
        extend: bool,
        label: Option<usize>,
        double: bool,
    ) -> bool {
        self.finish_board();
        let hit_grid = self.grid_hit(at).filter(|_| !extend);
        if let Some(hit) = hit_grid
            && self.begin_grid_drag(hit, at)
        {
            return true;
        }
        self.selected_grid = None;
        let map = &mut self.maps[self.idx];
        let cam = map.scene.camera;
        let mut leader = None;
        let kind = if let Some(child) = marker_at(map, at, None) {
            if extend {
                let folders = &mut self.explorer.selection.members.folders;
                if !folders.remove(&child) {
                    folders.insert(child);
                }
                self.sync_map_folders();
                return true;
            }
            Kind::Marker(child)
        } else if let Some(hit) = hit_grid.filter(|h| h.handle == Some(Handle::Move)) {
            self.selected_grid = Some(hit.id);
            map.selected_ink.clear();
            map.scene.select_all(false);
            Kind::Grid(hit.id)
        } else {
            let frame = board::frame_at(map, at);
            let hit = label.or_else(|| map.scene.hit(at)).or_else(|| {
                // A seat is a full cell. Actual nodes, painted labels and
                // ink take priority over the extra clickable space.
                let occupant = map
                    .grids
                    .iter()
                    .rev()
                    .find_map(|g| g.nearest(cam.world(at)).map(|k| &g.slots[k]))?
                    .as_ref()?;
                if super::sketch::hit_ink(map, at).is_some() {
                    return None;
                }
                map.scene.nodes.iter().position(|node| node.id == *occupant)
            });
            let (ids, ink_ids) = if let Some(frame) = frame.filter(|_| !double || hit.is_none()) {
                (frame.members.clone(), frame.ink.clone())
            } else if let Some(i) = hit {
                let id = &map.scene.nodes[i].id;
                leader = Some(id.clone());
                if double {
                    self.preview = Some(i);
                }
                map.frames
                    .iter()
                    .find(|f| f.contains(id))
                    .map(|f| (f.members.clone(), f.ink.clone()))
                    .unwrap_or_else(|| (vec![id.clone()], vec![]))
            } else if let Some(item) = super::sketch::hit_ink(map, at) {
                if let Some(group) = map.frames.iter().find(|f| f.ink.contains(&item.id)) {
                    (group.members.clone(), group.ink.clone())
                } else {
                    (vec![], vec![item.id])
                }
            } else {
                for grid in map.grids.iter().rev() {
                    if let Some(k) = grid.nearest(cam.world(at)) {
                        let d = cam.screen(grid.position(k)) - at;
                        if d.norm2() <= 12. * 12. && grid.slots[k].is_none() {
                            // A click opens the note picker. Avoid flashing the grid
                            // controls during the interval between press and release.
                            if extend || hit_grid.is_none_or(|h| h.empty != Some(k)) {
                                self.explorer.selection = Default::default();
                                self.selected_grid = Some(grid.id);
                            }
                            map.selected_ink.clear();
                            map.scene.select_all(false);
                            if !extend {
                                self.draft = Some(Draft::new(map, Kind::Grid(grid.id), at, None));
                            }
                            return true;
                        }
                    }
                }
                return false;
            };
            let members =
                (ids.len() > 8).then(|| ids.iter().collect::<std::collections::HashSet<_>>());
            let includes = |id: &String| {
                members
                    .as_ref()
                    .map_or_else(|| ids.contains(id), |s| s.contains(id))
            };
            let selected = ink_ids.iter().any(|id| map.selected_ink.contains(id))
                || map
                    .scene
                    .nodes
                    .iter()
                    .any(|n| n.selected && includes(&n.id));
            if !extend && !selected {
                map.scene.select_all(false);
                map.selected_ink.clear();
            }
            for id in ink_ids {
                if extend && selected {
                    map.selected_ink.remove(&id);
                } else {
                    map.selected_ink.insert(id);
                }
            }
            for n in &mut map.scene.nodes {
                if includes(&n.id) {
                    n.selected = !extend || !selected;
                }
            }
            // Opening the first editor adds a tab strip before mouse-up.
            // That layout change must never turn a double-click into a drag.
            if extend || double {
                if self.explorer.selection.from_map {
                    self.sync_map_folders();
                }
                return true;
            }
            Kind::Notes
        };
        self.draft = Some(Draft::new(map, kind, at, leader));
        true
    }
    pub(super) fn board_drag(&mut self, at: Pos, w: &Window) {
        let extent = self.extent(w);
        let sidebar = self.sidebar(w);
        let screen = at + self.center(w);
        let stage_target = self.stage_target(screen, w, false);
        let same_target = stage_target.is_some_and(|(key, track)| self.same_stage_drop(key, track));
        let tree_y = screen.y - self.tree_origin();
        let tree_height = self.tree_height(w);
        let map = &mut self.maps[self.idx];
        let Some(d) = self.draft.as_mut() else { return };
        if !d.moved && (at - d.start).norm2() < 16. {
            return;
        }
        d.moved = true;
        self.preview = None;
        let cam = map.scene.camera;
        // The sidebar previews the destination. Restore the original geometry
        // before selecting any folder, including on a cancelled drop.
        let delta = if screen.x < sidebar {
            Pos::default()
        } else {
            cam.world(at) - d.anchor
        };
        if !d.show(map, delta) {
            self.cancel_drag();
            self.notice = Some("Карта изменилась. Повторите перенос");
            return;
        }
        d.target = DropAt::Free(d.delta);
        let point = at + extent * 0.5;
        d.denied = false;
        if d.kind == Kind::Notes
            && let Some((target, track_only)) = stage_target
        {
            if same_target {
                return;
            }
            let ids = d.nodes.iter().map(|(id, _, _)| id.clone()).collect();
            self.preview_stage_drop(self.idx - FOLDERS, ids, target, track_only);
            return;
        }
        self.stage_drop = None;
        if screen.x < 0. {
            d.denied = true;
            return;
        }
        if screen.x < sidebar {
            let target = self
                .explorer
                .tree_drop_row(tree_y, tree_height)
                .filter(|&j| match d.kind {
                    Kind::Marker(child) => self.explorer.index.can_move_folder(child, j),
                    Kind::Notes => j != self.idx - FOLDERS,
                    Kind::Grid(_) => false,
                });
            if let Some(j) = target {
                d.target = DropAt::Folder(j);
            } else {
                d.denied = true;
            }
            return;
        }
        if point.x < 0. || point.x > extent.x || point.y < 0. || point.y > extent.y {
            d.denied = true;
            return;
        }
        if matches!(d.kind, Kind::Grid(_)) {
            return;
        }
        let skip = if let Kind::Marker(j) = d.kind {
            Some(j)
        } else {
            None
        };
        if self.idx > FOLDERS && up_zone(at + extent * 0.5) {
            if let Some(up) = self.parent_page() {
                self.draft.as_mut().unwrap().target = DropAt::Folder(up);
            }
        } else if let Some(j) = marker_at(map, at, skip) {
            d.target = DropAt::Folder(j);
        } else if d.kind == Kind::Notes {
            for grid in map.grids.iter().rev() {
                if let Some(k) = grid.nearest(cam.world(at)) {
                    d.target = DropAt::Slot(grid.id, k);
                    d.seats.clear();
                    d.swap = false;
                    let mut ids: Vec<_> = d.nodes.iter().map(|(id, _, _)| id.clone()).collect();
                    if d.ink.is_empty()
                        && !map
                            .frames
                            .iter()
                            .any(|f| f.members.iter().any(|id| ids.contains(id)))
                    {
                        if let Some(i) = ids.iter().position(|id| Some(id) == d.leader.as_ref()) {
                            ids.swap(0, i);
                        }
                        if let Some(plan) = grid.plan(&ids, k) {
                            d.swap = plan.len() > ids.len();
                            d.seats = plan.into_iter().map(|(seat, _)| seat).collect();
                        }
                    }
                    break;
                }
            }
        }
    }
    pub(super) fn board_up(&mut self, at: Pos, w: &mut Window, cx: &mut Context<Self>) {
        self.explorer.stop_tree_drag();
        self.board_drag(at, w);
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        let delta = draft.delta;
        if !draft.show(&mut self.maps[self.idx], Pos::default()) {
            return;
        }
        if self.commit_stage_drop(w) {
            return;
        }
        if draft.denied {
            self.notice = Some("Перенос отменён");
            return;
        }
        if !draft.moved {
            if let Kind::Marker(child) = draft.kind {
                self.act(Action::EnterFolder(child + FOLDERS), w, cx);
            } else if let Kind::Grid(id) = draft.kind
                && self
                    .grid_hit(draft.start)
                    .is_some_and(|h| h.id == id && h.empty.is_some())
            {
                self.map_creation(
                    draft.start,
                    self.center(w) + draft.start,
                    creation::Trigger::Cell,
                    w,
                    cx,
                );
            }
            return;
        }
        let cmd = match draft.kind {
            Kind::Notes => Command::Move {
                target: draft.target,
                leader: draft.leader,
            },
            Kind::Grid(id) => Command::ShiftGrid(id, delta),
            Kind::Marker(child) => Command::MoveFolder(child, draft.target),
        };
        self.execute(self.idx - FOLDERS, cmd, w);
    }
}
#[derive(PartialEq, Eq)]
enum FrameSelection {
    None,
    Partial,
    Whole,
}
impl MapView {
    // Use the same rule for Delete and the toolbar. Checking each frame member
    // against every node made large selections quadratic on every redraw.
    fn frame_selection(&self, count: usize) -> FrameSelection {
        let map = &self.maps[self.idx];
        if count == 0 || map.frames.is_empty() {
            return FrameSelection::None;
        }
        let selected: std::collections::HashSet<_> = map
            .scene
            .nodes
            .iter()
            .filter(|n| n.selected)
            .map(|n| n.id.as_str())
            .collect();
        let mut state = FrameSelection::None;
        for frame in &map.frames {
            if frame.members.len() + frame.ink.len() == count
                && frame.ink.iter().all(|id| map.selected_ink.contains(id))
                && frame
                    .members
                    .iter()
                    .all(|id| selected.contains(id.as_str()))
            {
                return FrameSelection::Whole;
            }
            if state == FrameSelection::None
                && (frame.ink.iter().any(|id| map.selected_ink.contains(id))
                    || frame
                        .members
                        .iter()
                        .any(|id| selected.contains(id.as_str())))
            {
                state = FrameSelection::Partial;
            }
        }
        state
    }

    pub(super) fn whole_frame_selected(&self) -> bool {
        let notes = self.scene().count();
        notes > 0
            && self.explorer.selection.is_empty()
            && self.frame_selection(notes + self.maps[self.idx].selected_ink.len())
                == FrameSelection::Whole
    }

    pub(super) fn remove_frame(&mut self, w: &Window) {
        use videron_map::ink::InkShape;
        if !self.whole_frame_selected() {
            return;
        }
        let map = &self.maps[self.idx];
        // A single rectangle or ellipse can be the frame itself. Keep
        // captions, freehand strokes and multi-drawing groups intact.
        if map.selected_ink.len() == 1
            && map.ink.iter().any(|item| {
                map.selected_ink.contains(&item.id)
                    && matches!(item.shape, InkShape::Rect(_) | InkShape::Ellipse(_))
            })
        {
            self.execute(self.idx - FOLDERS, Command::DeleteInk, w);
        } else {
            self.edit(Edit::Separate, w);
        }
        if self.notice.is_none() {
            self.scene_mut().select_all(false);
            self.maps[self.idx].selected_ink.clear();
            self.notice = Some("Рамка убрана. Содержимое осталось на карте");
        }
    }

    // Map-local attachment point, recomputed on camera, pane and layout
    // changes. The picker follows this same strip even at the viewport edge.
    pub(super) fn selection_anchor(&self, w: &Window) -> (Pos, bool) {
        let map = &self.maps[self.idx];
        let size = self.extent(w);
        let camera = map.scene.camera;
        let mut lo = p(f32::INFINITY, f32::INFINITY);
        let mut hi = lo * -1.;
        let style = self.style_preview();
        for node in map.scene.nodes.iter().filter(|n| n.selected) {
            let at = camera.screen(node.pos);
            let r = style.project(&map.scene, node).1 * camera.zoom;
            lo = lo.min(at - p(r, r));
            hi = hi.max(at + p(r, r + 23.));
        }
        for item in map.ink.iter().filter(|i| map.selected_ink.contains(&i.id)) {
            let (a, b) = item.bounds();
            lo = lo.min(camera.screen(a));
            hi = hi.max(camera.screen(b));
        }
        if !lo.x.is_finite() {
            return (size * 0.5, false);
        }
        let x = size.x * 0.5 + (lo.x + hi.x) * 0.5;
        let half = (size.x * 0.5).min(304.);
        let x = x.clamp(half, (size.x - half).max(half));
        let bottom = hi.y + size.y * 0.5 + 12.;
        let top = lo.y + size.y * 0.5 - 16.;
        let (y, above) = selection_bar_y(size, top, bottom, self.library.profile.is_some());
        (p(x, y), above)
    }

    pub(super) fn note_actions(
        &self,
        selection: shell::MapSelection,
        width: f32,
    ) -> Option<NoteDock> {
        let note = selection.only_note?;
        if self.idx < FOLDERS
            || self.explorer.routes.open()
            || self.grid_drag.is_some()
            || !self.explorer.selection.is_empty()
            || self.visible_grid().is_some()
            || self.drawing.box_targets.is_some()
            || self.draft.as_ref().is_some_and(|d| d.moved)
        {
            return None;
        }
        Some(NoteDock::layout(
            width,
            self.library.profile.is_some(),
            self.drawing.open,
            self.scene().nodes[note].locked,
            self.idx > FOLDERS,
        ))
    }

    pub(super) fn board_tools(
        &self,
        w: &Window,
        selection: shell::MapSelection,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let map = &self.maps[self.idx];
        let classic = self.library.profile.is_some();
        let count = selection.total;
        let floating = count >= 2
            && self.visible_grid().is_none()
            && self.drawing.box_targets.is_none()
            && !self.draft.as_ref().is_some_and(|d| d.moved);
        let bar = crate::surfaces::toolbar(pal)
            .when(self.note_dock.is_some(), |bar| {
                bar.occlude()
                    .cursor_default()
                    .justify_center()
                    .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .on_scroll(|_, _, cx| cx.stop_propagation())
            })
            .when(!floating && self.note_dock.is_none(), |bar| {
                bar.absolute()
                    .top(px(if classic { 66. } else { 16. }))
                    .right_4()
            })
            .max_w_full()
            .flex_wrap()
            .flex()
            .items_center()
            .p_1()
            .gap_1();
        if let Some(targets) = &self.drawing.box_targets {
            return bar
                .h(px(36.))
                .px_3()
                .text_color(rgb(pal.text))
                .child(targets.summary(map))
                .into_any_element();
        }
        let tool = |id, label, edit, cx: &mut Context<Self>| {
            button(id, label, Action::Edit(edit), false, pal, cx).into_any_element()
        };
        if let Some(d) = self.draft.as_ref().filter(|d| d.moved) {
            let grouped = || self.frame_selection(d.nodes.len()) != FrameSelection::None;
            let text = if let Some(drop) = &self.stage_drop {
                drop.summary.clone()
            } else if d.denied {
                crate::tr_owned("Сюда перенести нельзя")
            } else {
                match d.target {
                    DropAt::Folder(j) => crate::tr_format(
                        "В папку  ·  {name}",
                        &[("name", &self.maps[FOLDERS + j].title)],
                    ),
                    DropAt::Slot(..) if !d.ink.is_empty() || grouped() => board::GROUP_GRID.into(),
                    DropAt::Slot(id, _) => {
                        let grid = map.grids.iter().find(|g| g.id == id).unwrap();
                        if d.swap {
                            crate::tr_owned("Обмен местами")
                        } else if !grid.stages.is_empty() {
                            if let Some(&k) = d.seats.first() {
                                crate::tr_format(
                                    "{name}   ·   Ряд {row}",
                                    &[
                                        ("name", &grid.stages[k % grid.cols]),
                                        ("row", &(k / grid.cols + 1).to_string()),
                                    ],
                                )
                            } else {
                                board::FULL_STAGE.into()
                            }
                        } else if let Some(&k) = d.seats.first() {
                            crate::tr_format(
                                "Сетка   ·   Ряд {row}   Место {seat}",
                                &[
                                    ("row", &(k / grid.cols + 1).to_string()),
                                    ("seat", &(k % grid.cols + 1).to_string()),
                                ],
                            )
                        } else {
                            board::FULL.into()
                        }
                    }
                    DropAt::Free(_) => match d.kind {
                        Kind::Grid(_) => crate::tr_owned("Перемещение сетки"),
                        Kind::Notes if !d.ink.is_empty() => crate::tr_owned("Перетащите на папку"),
                        Kind::Notes if grouped() => crate::tr_owned("Перетащите рамку на папку"),
                        Kind::Notes => crate::tr_owned("На папку или в ячейку"),
                        Kind::Marker(_) => crate::tr_owned("Перетащите на другую папку"),
                    },
                }
            };
            return bar
                .h(px(38.))
                .px_3()
                .text_color(rgb(pal.highlight))
                .child(text)
                .into_any_element();
        }
        let frame = self.frame_selection(count);
        let grouped = frame != FrameSelection::None;
        let bar = bar
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        if let Some(g) = map.grids.iter().find(|g| Some(g.id) == self.visible_grid()) {
            return bar
                .when(self.can_connect(), |bar| {
                    bar.child(self.metric_button(map_metrics_ui::Target::Grid(g.id), pal, cx))
                })
                .child(tool(
                    "grid-size",
                    "Изменить размер сетки…",
                    Edit::ResizeGrid,
                    cx,
                ))
                .when(!g.stages.is_empty(), |b| {
                    b.when(g.cols < 100, |b| {
                        b.child(button(
                            "add-stage",
                            "+ Этап",
                            Action::AppendStage,
                            false,
                            pal,
                            cx,
                        ))
                    })
                    .when(g.cols == 100, |b| b.child(crate::tr("100 этапов")))
                })
                .child(split(pal))
                .child(button(
                    "grid-name",
                    "Название",
                    Action::NameGrid,
                    false,
                    pal,
                    cx,
                ))
                .child(tool(
                    "remove-grid",
                    if g.stages.is_empty() {
                        "Убрать сетку"
                    } else {
                        "Убрать дорожку"
                    },
                    Edit::DeleteGrid,
                    cx,
                ))
                .into_any_element();
        }
        let delete = count > 0 && self.can_delete_notes();
        if classic && self.idx == FOLDERS && count == 0 {
            return div().into_any_element();
        }
        let bar = bar
            .when(floating, |bar| {
                bar.child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(rgb(pal.selection()))
                        .text_color(rgb(pal.accent()))
                        .child(tr_format(
                            "Выбрано · {count}",
                            &[("count", &count.to_string())],
                        )),
                )
                .when(map.selected_ink.is_empty(), |bar| {
                    let pick = session_panel::control(
                        "map-file-notes",
                        pal,
                        self.explorer.selection.choosing,
                    )
                    .child(library_sidebar::icon(
                        library_sidebar::Icon::Folder,
                        16.,
                        pal.text,
                    ))
                    .child(tr("В папку…"))
                    .on_click(cx.listener(|v, _, w, cx| v.toggle_batch_picker(w, cx)));
                    bar.child(library_tools::tracked(pick, "map-file-notes"))
                })
            })
            .when(count >= 2 && frame != FrameSelection::Whole, |b| {
                b.child(tool(
                    "group",
                    if map.selected_ink.is_empty() {
                        "В рамку"
                    } else {
                        "Сгруппировать"
                    },
                    Edit::Group,
                    cx,
                ))
            })
            .when(grouped, |b| {
                if frame == FrameSelection::Whole && count > map.selected_ink.len() {
                    b.child(button(
                        "separate",
                        "Убрать рамку",
                        Action::RemoveFrame,
                        false,
                        pal,
                        cx,
                    ))
                } else {
                    b.child(tool("separate", "Разгруппировать", Edit::Separate, cx))
                }
            })
            .when_some(selection.only_note, |b, note| {
                let page = self.idx - FOLDERS;
                b.when(self.can_connect() && !map.scene.nodes[note].locked, |bar| {
                    bar.child(self.metric_button(
                        map_metrics_ui::Target::Note(self.idx, note),
                        pal,
                        cx,
                    ))
                })
                .when(
                    self.io.store.is_some() && !map.scene.nodes[note].locked,
                    |b| {
                        let id = map.scene.nodes[note].id.clone();
                        b.child(self.ai_button(id.clone(), crate::ai_ui::AiButton::Map, pal, cx))
                            .when(
                                self.io
                                    .store
                                    .as_ref()
                                    .and_then(|s| s.public_note(&id))
                                    .is_some_and(|n| n["type"] != "quick"),
                                |bar| {
                                    bar.child(
                                        session_panel::password_control("ext-note", pal)
                                            .child(crate::tr("Расширения"))
                                            .on_click(cx.listener(move |v, _, w, cx| {
                                                v.catalog_action(
                                                    library_ui::Command::Extension(
                                                        extension_ui::Action::Open(Some(
                                                            id.clone(),
                                                        )),
                                                    ),
                                                    w,
                                                    cx,
                                                )
                                            })),
                                    )
                                },
                            )
                    },
                )
                .child(
                    library_tools::tracked(
                        session_panel::control("note-appearance", pal, false),
                        "note-appearance",
                    )
                    .child(tab_icon::icon("lucide/palette", pal.text, 15.))
                    .child(crate::tr("Внешний вид"))
                    .on_click(cx.listener(move |v, _, w, cx| v.open_style(page, note, w, cx))),
                )
            })
            .when(delete, |b| {
                b.child(
                    button(
                        "delete-notes",
                        if !map.selected_ink.is_empty() {
                            "Удалить выбранное…"
                        } else if count == 1 {
                            "Удалить заметку…"
                        } else {
                            "Удалить заметки…"
                        },
                        Action::DeleteNotes,
                        false,
                        pal,
                        cx,
                    )
                    .text_color(rgb(pal.danger())),
                )
            })
            .when(count > 0 && self.idx > FOLDERS, |b| {
                b.child(tool("up", "На уровень выше", Edit::Up, cx))
            })
            .when(count == 0 && self.idx > FOLDERS, |b| {
                b.when(self.can_connect() && !self.drawing.open, |bar| {
                    bar.child(self.metric_button(map_metrics_ui::Target::Folder(self.idx), pal, cx))
                })
                .when(
                    !self.drawing.open && (!map.scene.nodes.is_empty() || !map.markers.is_empty()),
                    |b| self.arrangement_actions(b, pal, cx).child(split(pal)),
                )
                .child(tool("unpack", "Убрать папку", Edit::Unpack, cx))
                .when(!classic && !self.drawing.open, |b| b.child(split(pal)))
            })
            .when(
                !self.drawing.open && (!classic && !floating || !map.selected_ink.is_empty()),
                |b| {
                    b.child(button(
                        "drawing",
                        if map.selected_ink.is_empty() {
                            "Рисовать"
                        } else {
                            "Оформление"
                        },
                        Action::Ink(sketch::InkAction::Open),
                        false,
                        pal,
                        cx,
                    ))
                    .when(!classic, |b| b.child(split(pal)))
                },
            )
            .when(!classic && !floating, |b| {
                b.child(button(
                    "add-track",
                    "+ Этапы",
                    Action::NewTrack,
                    false,
                    pal,
                    cx,
                ))
                .child(tool("add-folder", "+ Папка", Edit::NewFolder, cx))
                .child(tool("add-grid", "+ Сетка", Edit::NewGrid, cx))
            });
        if let Some(dock) = self.note_dock {
            #[cfg(feature = "screenshots")]
            let bar = crate::library_checks::watch_filter(bar.relative(), "note-action-strip");
            // Only the visible toolbar intercepts input, never its empty margins.
            return div()
                .absolute()
                .left(px(dock.inset))
                .right(px(dock.inset))
                .bottom(px(dock.bottom))
                .flex()
                .justify_center()
                .child(bar)
                .into_any_element();
        }
        if !floating {
            return bar.into_any_element();
        }
        let (at, above) = self.selection_anchor(w);
        let width = (self.extent(w).x - 16.).clamp(1., 592.);
        div()
            .absolute()
            .left(px(at.x - width * 0.5))
            .w(px(width))
            .when(!above, |d| d.top(px(at.y)))
            .when(above, |d| d.bottom(px(self.extent(w).y - at.y)))
            .flex()
            .justify_center()
            .child(bar)
            .into_any_element()
    }
    pub(super) fn leaving_target(&self) -> bool {
        self.idx > FOLDERS
            && self
                .draft
                .as_ref()
                .is_some_and(|d| d.moved && !matches!(d.kind, Kind::Grid(_)))
    }
    pub(super) fn up_target(&self, pal: Palette) -> AnyElement {
        let hot = self.drop_folder() == self.parent_page();
        div()
            .absolute()
            .left_4()
            .top_4()
            .w(px(194.))
            .h(px(42.))
            .border_1()
            .border_color(rgb(pal.highlight))
            .rounded_lg()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(if hot { pal.highlight } else { pal.panel }))
            .text_color(rgb(if hot { pal.panel } else { pal.highlight }))
            .child(crate::tr("↑   На уровень выше"))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, FolderMap, Kind, NoteDock, Scene, p, selection_bar_y};

    #[test]
    fn note_actions_clear_corners_drawing_and_wrapped_rows() {
        for locked in [true, false] {
            for nested in [true, false] {
                for width in [340., 480., 700., 840., 990., 1200., 1540.] {
                    let dock = NoteDock::layout(width, true, false, locked, nested);
                    assert!(dock.bottom >= 72. || (dock.bottom == 20. && dock.inset >= 248.));
                    assert!(dock.clearance >= dock.bottom + 52.);
                    assert!(dock.inset * 2. < width);
                    let pen = NoteDock::layout(width, true, true, locked, nested);
                    assert!(pen.bottom >= if width < 880. { 98. } else { 70. });
                }
            }
        }
        assert_eq!(NoteDock::layout(996., true, false, true, false).bottom, 20.);
        assert_eq!(
            NoteDock::layout(996., true, false, false, false).bottom,
            72.
        );
        assert_eq!(
            NoteDock::layout(996., false, false, false, false).bottom,
            16.
        );
    }

    #[test]
    fn copied_groups_keep_actions_above_zoom_and_feedback() {
        let size = p(996., 748.);
        assert_eq!(selection_bar_y(size, 550., 667., true), (550., true));
        assert_eq!(selection_bar_y(size, 210., 320., true), (320., false));
        // Even a selection reaching below the window must keep its bar visible.
        let (y, above) = selection_bar_y(p(410., 430.), 800., 930., true);
        assert!(above && y <= 430. - 124. && y >= 96.);
    }

    #[test]
    fn keyboard_copies_stay_in_view_at_the_edges_and_avoid_occupied_space() {
        let mut map = FolderMap {
            scene: Scene::stress(1),
            ..Default::default()
        };
        let extent = p(500., 380.);
        let half = p(120., 25.);
        for zoom in [0.4, 1., 1.8] {
            map.scene.camera.center = p(200., -60.);
            map.scene.camera.zoom = zoom;
            let camera = map.scene.camera;
            let corner = camera.world(extent - p(65., 73.));
            map.scene.nodes[0].pos = camera.world(extent - p(18., 146.)) - half;
            let at = crate::creation::copy_vacancy(&map, corner, half, Some(extent));
            let hi = camera.screen(at + half);
            let lo = camera.screen(at - half);
            assert!(hi.x <= extent.x - 17. && hi.y <= extent.y - 145.);
            assert!(lo.x >= -extent.x + 17. && lo.y >= -extent.y + 75.);
            assert!(at != map.scene.nodes[0].pos);
        }
    }

    #[test]
    fn drag_follows_ids_on_reorder_and_rollback_preserves_remote_positions() {
        let mut map = FolderMap {
            scene: Scene::stress(4),
            ..Default::default()
        };
        for (i, n) in map.scene.nodes.iter_mut().enumerate() {
            n.pos = p(i as f32 * 100., 0.);
            n.selected = i % 2 == 0;
        }
        let mut draft = Draft::new(&map, Kind::Notes, p(0., 0.), None);
        assert!(draft.show(&mut map, p(1., 2.)));
        map.scene.nodes.swap(0, 1);
        assert!(draft.show(&mut map, p(3., 4.)));
        assert_eq!(map.scene.nodes[0].pos, p(100., 0.));
        assert_eq!(map.scene.nodes[1].pos, p(3., 4.));
        assert_eq!(map.scene.nodes[2].pos, p(203., 4.));
        map.scene.nodes[1].pos = p(-1., 50.);
        assert!(!draft.show(&mut map, p(0., 0.)));
        assert_eq!(map.scene.nodes[1].pos, p(-1., 50.));
        assert_eq!(map.scene.nodes[2].pos, p(200., 0.));
        map.scene.nodes.remove(1);
        assert!(!draft.show(&mut map, p(0., 0.)));
        assert_eq!(map.scene.nodes[2].pos, p(300., 0.));
    }
}
