//! The tree, folder tabs and list share page indices with the board.
//! Detached pages live in the undo journal but cannot be opened through the UI.
mod drag;
mod panes;
mod rows;
mod strip;

use super::*;
use crate::ink_text::CaptionInput;
use std::collections::HashSet;
use std::time::Duration;
use videron_map::directory::{Directory, Item as Row, StageKey, TrackKey};

pub(super) const NAV: f32 = 44.;
pub(super) const TREE_ROW: f32 = 31.;
pub(super) const TREE_PAD: f32 = 8.;
pub(super) const LIST_ROW: f32 = 48.;
const OPEN_DELAY: Duration = Duration::from_millis(600);

struct TreeDrag {
    at: Pos,
    row: Option<Row>,
    since: Instant,
    // Dropping the gesture cancels its pending tick, even on a quick restart.
    _timer: Task<()>,
}

fn tree_scroll_step(y: f32, height: f32, seconds: f32) -> f32 {
    if !(0. ..height).contains(&y) {
        return 0.;
    }
    let band = 32f32.min(height * 0.25);
    let distance = (band - y).max(0.) - (y - height + band).max(0.);
    distance * 27. * seconds.min(0.05)
}

fn has_tree_children(map: &FolderMap) -> bool {
    !map.markers.is_empty() || !map.scene.nodes.is_empty() || map.grids.iter().any(|g| g.is_track())
}
#[derive(Clone, Copy)]
pub(super) enum Browse {
    ToggleTree,
    Dock(usize, usize),
    Float(usize),
    Dismiss,
    TabPicker,
    List(bool),
    FolderTiles(bool),
    Collection(crate::collection::Scope),
    Fold(usize),
    FoldTrack(TrackKey),
    FoldStage(StageKey),
    ViewTrack(TrackKey, Option<usize>),
    Jump(usize),
    Note(usize, usize),
    OpenTab(usize),
    CloseTab(usize),
    Visit(bool),
    Close(usize),
    Reopen,
    Rename,
    NameEnd(bool),
}
pub(super) struct Naming {
    pub color: Option<u32>,
    pub input: Entity<CaptionInput>,
    target: Option<usize>,
    error: Option<&'static str>,
}
pub(super) struct Press {
    row: Row,
    start: Pos,
    mods: Modifiers,
    tree: bool,
    dragged: bool,
    allow_root: bool,
    dest: Option<usize>,
}
pub(super) struct Explorer {
    pub pane: docking::Pane,
    pub tiles: crate::tiles::Tiles,
    pub reading: crate::map_reading::Reading,
    pub look: crate::quick_look::State,
    pub routes: crate::map_routes::Routes,
    pub tile_previews: crate::tile_preview::Cache,
    pub layout_checks: crate::folder_actions::LayoutChecks,
    pub press: Option<Press>,
    tree_drag: Option<TreeDrag>,
    pub selection: crate::row_selection::Selection,
    pub closed: Vec<(Tab, usize)>,
    pub visits: tab_session::Visits,
    pub transfer: tab_transfer::Transfer,
    pub locations: std::collections::HashMap<SharedString, (usize, usize)>,
    pub hover: Option<crate::paired_hover::Pair>,
    pub tree_pointer: Option<Pos>,
    pub index: Directory,
    pub naming: Option<Naming>,
    pub resizing: Option<f32>,
    divider_hover: Option<std::time::Instant>,
    pub width: f32,
    pub tree: bool,
    pub tree_cursor: Option<crate::tree_keys::Cursor>,
    pub list: bool,
    pub scope: crate::collection::Scope,
    pub counts: crate::collection::Counts,
    pub row_menu: Option<crate::collection::Menu>,
    pub ancestors: Option<crate::library_panel::Ancestors>,
    pub tabs: Vec<Tab>,
    pub tab_names: Vec<String>,
    pub focused_tab: Option<Tab>,
    pub picker: Option<tabs::Picker>,
    pub rows: Vec<Row>,
    pub collapsed: HashSet<usize>,
    pub closed_tracks: HashSet<TrackKey>,
    pub closed_stages: HashSet<StageKey>,
    pub entries: Vec<Row>,
    pub scroll: UniformListScrollHandle,
    pub list_scroll: UniformListScrollHandle,
    pub tab_scroll: ScrollHandle,
}
impl Explorer {
    pub fn new(maps: &[FolderMap]) -> Self {
        Self {
            look: Default::default(),
            hover: None,
            tree_pointer: None,
            index: Directory::new(maps),
            naming: None,
            resizing: None,
            divider_hover: None,
            width: 224.,
            pane: Default::default(),
            tiles: Default::default(),
            reading: Default::default(),
            routes: Default::default(),
            tile_previews: Default::default(),
            layout_checks: Default::default(),
            press: None,
            tree_drag: None,
            selection: Default::default(),
            closed: vec![],
            visits: Default::default(),
            transfer: Default::default(),
            locations: Default::default(),
            tree: false,
            tree_cursor: None,
            list: false,
            scope: Default::default(),
            counts: Default::default(),
            row_menu: None,
            ancestors: None,
            tabs: vec![],
            tab_names: vec![],
            focused_tab: None,
            picker: None,
            rows: vec![],
            entries: vec![],
            closed_tracks: HashSet::new(),
            closed_stages: HashSet::new(),
            collapsed: (1..maps.len()).collect(),
            scroll: Default::default(),
            list_scroll: Default::default(),
            tab_scroll: Default::default(),
        }
    }
    fn reset_rows(&mut self) {
        self.stop_tree_drag();
        self.hover = None;
        self.tree_pointer = None;
        self.row_menu = None;
        self.ancestors = None;
        // A visible row index must never outlive a re-sort, move or deletion.
        // Keyboard folding restores its header explicitly.
        self.tree_cursor = None;
        self.tiles.invalidate();
    }
    pub fn target_row(&self, y: f32, height: f32) -> Option<usize> {
        self.tree_item(y, height)
            .filter(|r| r.is_folder())
            .map(|r| r.page)
    }
    pub(super) fn tree_drop_row(&self, y: f32, height: f32) -> Option<usize> {
        if self.tree && (-TREE_ROW..0.).contains(&y) {
            Some(0)
        } else {
            self.target_row(y, height)
        }
    }
    pub(super) fn stop_tree_drag(&mut self) {
        self.tree_drag = None;
    }
    pub(super) fn list_item(&self, point: Pos) -> Option<Row> {
        let state = self.list_scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        if !bounds.contains(&gpui::point(px(point.x), px(point.y))) {
            return None;
        }
        let local = point.y - f32::from(bounds.origin.y + state.base_handle.offset().y);
        self.entries
            .get((local / LIST_ROW).floor() as usize)
            .copied()
    }
    pub fn tree_item(&self, y: f32, height: f32) -> Option<Row> {
        if !self.tree || !(TREE_PAD..height - TREE_PAD).contains(&y) {
            return None;
        }
        let offset = f32::from(self.scroll.0.borrow().base_handle.offset().y);
        self.rows
            .get(((y - TREE_PAD - offset) / TREE_ROW).floor() as usize)
            .copied()
    }
}
impl MapView {
    pub(super) fn tab_height(&self) -> f32 {
        if self.library.profile.is_some() && !self.explorer.tabs.is_empty() {
            37.
        } else {
            0.
        }
    }
    pub(super) fn tree_origin(&self) -> f32 {
        if self.library.profile.is_some() {
            crate::library_sidebar::TOP + self.tab_height()
        } else {
            self.view_top()
        }
    }
    pub(super) fn tree_height(&self, w: &Window) -> f32 {
        if self.library.profile.is_some() {
            (f32::from(w.viewport_size().height) - self.tree_origin() - 90.).max(0.)
        } else {
            self.map_size(w).y
        }
    }
    pub(super) fn view_top(&self) -> f32 {
        if self.library.profile.is_some() {
            HEADER + self.tab_height()
        } else if self.idx >= FOLDERS {
            HEADER + NAV
        } else {
            HEADER
        }
    }
    pub(super) fn listing(&self) -> bool {
        self.idx >= FOLDERS && self.explorer.list
    }
    pub(super) fn max_tree(w: &Window) -> f32 {
        (viewport(w).x * 0.46).floor().clamp(200., 480.)
    }
    pub(super) fn sidebar(&self, w: &Window) -> f32 {
        if self.idx >= FOLDERS && self.explorer.tree {
            self.explorer.width.min(Self::max_tree(w))
        } else {
            0.
        }
    }
    pub(super) fn map_size(&self, w: &Window) -> Pos {
        viewport(w)
            - p(
                self.sidebar(w),
                self.view_top()
                    - HEADER
                    - if self.library.profile.is_some() {
                        FOOTER
                    } else {
                        0.
                    },
            )
    }
    pub(super) fn extent(&self, w: &Window) -> Pos {
        self.panel(w)
            .map_or_else(|| self.map_size(w), |p| p.body_size())
    }
    pub(super) fn center(&self, w: &Window) -> Pos {
        self.panel(w)
            .map_or_else(|| self.map_size(w) * 0.5, |p| p.body_center())
            + self.map_origin(w)
    }
    pub(super) fn relative(&self, point: Point<Pixels>, w: &Window) -> Pos {
        pos(point) - self.center(w)
    }
    pub(super) fn resize_sidebar(
        &mut self,
        e: &MouseMoveEvent,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.explorer.resizing.is_none() {
            return false;
        }
        if e.pressed_button != Some(MouseButton::Left) {
            self.cancel_drag();
        } else {
            self.explorer.width = f32::from(e.position.x).clamp(200., Self::max_tree(w));
        }
        cx.notify();
        true
    }
    pub(super) fn sync_explorer(&mut self, focus: bool) {
        if self.idx < FOLDERS {
            return;
        }
        let page = self.idx - FOLDERS;
        let maps = &self.maps[FOLDERS..];
        let nav = &mut self.explorer;
        nav.reset_rows();
        videron_map::drop_trace::mark("navigate");
        nav.index = Directory::new(maps);
        self.search.invalidate_map();
        let current = Tab::Folder(page);
        if page > 0
            && self.preview.is_none()
            && !(nav.list && nav.scope.global())
            && !nav.pane.open
            && !nav.tabs.contains(&current)
        {
            nav.tabs.push(current.clone());
        }
        nav.refresh_locations(maps);
        nav.refresh_names(maps, self.io.store.as_ref());
        videron_map::drop_trace::mark("tabs");
        if focus {
            for ancestor in nav.index.path(page) {
                nav.collapsed.remove(&ancestor);
            }
            nav.list_scroll = Default::default();
        }
        if nav.tree {
            nav.rows =
                nav.index
                    .tree_items(maps, &nav.collapsed, &nav.closed_tracks, &nav.closed_stages);
        }
        self.refresh_collection();
        if focus {
            self.reveal_current_folder();
        }
        videron_map::drop_trace::mark("tree");
    }

    // Changing only the projection cannot change membership or tab locations.
    // Use the ordinary rebuild if returning from a floating/global view needs
    // a new tab or if revealing this path expands any folded branch.
    fn change_list_view(&mut self) {
        let page = self.idx - FOLDERS;
        let nav = &mut self.explorer;
        let needs_tab = page != 0
            && !nav.pane.open
            && !(nav.list && nav.scope.global())
            && !nav.tabs.contains(&Tab::Folder(page));
        if needs_tab
            || !nav.index.contains(page)
            || nav
                .index
                .ancestors(page)
                .any(|p| nav.collapsed.contains(&p))
        {
            return self.sync_explorer(true);
        }
        nav.reset_rows();
        nav.list_scroll = Default::default();
        if nav.list {
            self.refresh_collection();
        } else {
            nav.entries = Vec::new();
        }
        self.reveal_current_folder();
    }

    pub(super) fn reveal_current_folder(&self) {
        let page = self.idx - FOLDERS;
        let nav = &self.explorer;
        if let Some(i) = nav.tabs.iter().position(|id| id == &Tab::Folder(page)) {
            nav.tab_scroll.scroll_to_item(i);
        }
        self.reveal_tree_folder(page);
    }
    fn reveal_tree_folder(&self, page: usize) {
        let nav = &self.explorer;
        if nav.tree
            && let Some(i) = nav
                .rows
                .iter()
                .position(|r| r.is_folder() && r.page == page)
        {
            nav.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        }
    }
    pub(super) fn begin_name(
        &mut self,
        target: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preview = None;
        self.space = false;
        self.drawing.close();
        let initial = target
            .map(|p| self.maps[FOLDERS + p].title.clone())
            .unwrap_or_else(|| {
                let base = crate::tr_owned("Новая папка");
                let siblings = &self.maps[self.idx].markers;
                if !siblings.iter().any(|m| m.title == base) {
                    return base;
                }
                // Keep duplicate-name resolution linear even for imports
                // containing thousands of consecutive numbered folders.
                let names: std::collections::HashSet<_> =
                    siblings.iter().map(|m| m.title.as_str()).collect();
                for next in 2..=siblings.len() + 1 {
                    let s = crate::tr_format("Новая папка {next}", &[("next", &next.to_string())]);
                    if !names.contains(s.as_str()) {
                        return s;
                    }
                }
                base
            });
        let dark = self.dark(w);
        let input = cx.new(|cx| {
            let mut edit = CaptionInput::single_line(initial, cx);
            edit.dark = dark;
            edit
        });
        w.prevent_default();
        input.read(cx).focus_handle(cx).focus(w, cx);
        self.explorer.naming = Some(Naming {
            color: target.map_or(Some(stage_panel::DEFAULT_COLOR), |i| {
                self.maps[FOLDERS + i].color
            }),
            input,
            target,
            error: None,
        });
    }
    fn name_end(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut name) = self.explorer.naming.take() else {
            return;
        };
        if !save {
            return;
        }
        match board::folder_name(&name.input.read(cx).value()) {
            Err(e) => {
                name.error = Some(e);
                name.input.read(cx).focus_handle(cx).focus(w, cx);
                self.explorer.naming = Some(name);
            }
            Ok(title) => match name.target {
                None => self.create_tinted_folder(title, name.color, w, cx),
                Some(id) => {
                    // F2 may address a folder several branches away from the
                    // displayed map. A rename belongs to the folder or its parent.
                    let current = self.idx - FOLDERS;
                    let owner = if self.explorer.index.ancestors(id).nth(1) == Some(current) {
                        current
                    } else {
                        id
                    };
                    let cmd = match name.color {
                        Some(c) => board::Command::EditFolder(id, title, c),
                        None => board::Command::Rename(id, title),
                    };
                    self.execute(owner, cmd, w);
                }
            },
        }
    }
    pub(super) fn browse(&mut self, b: Browse, w: &mut Window, cx: &mut Context<Self>) {
        if self.idx < FOLDERS {
            return;
        }
        let current = self.idx - FOLDERS;
        self.explorer.selection.choosing = false;
        match b {
            Browse::TabPicker => self.open_tab_picker(w, cx),
            Browse::Dock(page, slot) => self.change_presentation(page, Some(slot)),
            Browse::Float(page) => self.change_presentation(page, None),
            Browse::Dismiss => {
                if self.explorer.pane.open {
                    self.explorer.list = false;
                    self.trail.clear();
                    self.navigate(FOLDERS, None);
                }
            }
            Browse::ToggleTree => {
                let nav = &mut self.explorer;
                nav.tree = !nav.tree;
                nav.tree_cursor = None;
                nav.hover = None;
                nav.tree_pointer = None;
                if nav.tree {
                    for page in nav.index.path(current) {
                        nav.collapsed.remove(&page);
                    }
                    nav.rows = nav.index.tree_items(
                        &self.maps[FOLDERS..],
                        &nav.collapsed,
                        &nav.closed_tracks,
                        &nav.closed_stages,
                    );
                    self.reveal_tree_folder(current);
                } else if nav.selection.tree_active() {
                    self.clear_selection();
                }
            }
            Browse::Fold(id) => {
                if !self.explorer.collapsed.remove(&id) {
                    self.explorer.collapsed.insert(id);
                }
                self.sync_explorer(false);
            }
            Browse::FoldTrack(key) => {
                if !self.explorer.closed_tracks.remove(&key) {
                    self.explorer.closed_tracks.insert(key);
                }
                self.sync_explorer(false);
            }
            Browse::FoldStage(key) => {
                if !self.explorer.closed_stages.remove(&key) {
                    self.explorer.closed_stages.insert(key);
                }
                self.sync_explorer(false);
            }
            Browse::ViewTrack(track, column) => self.show_track(track, column, w, cx),
            Browse::Collection(scope) => {
                self.clear_selection();
                self.preview = None;
                self.drawing.close();
                self.hand = false;
                self.space = false;
                self.explorer.scope = scope;
                self.explorer.list = true;
                if scope.global() {
                    self.explorer.pane.open = false;
                }
                self.change_list_view();
            }
            Browse::List(_) | Browse::FolderTiles(_) => {
                let value = matches!(b, Browse::List(true));
                if value && self.listing() && self.preview.is_none() {
                    return;
                }
                // A local list contains every note on the map. Show a map
                // selection as actual checkboxes before allowing Delete.
                let map_ids = if value
                    && !self.listing()
                    && self.preview.is_none()
                    && self.explorer.selection.is_empty()
                    && self.selected_grid.is_none()
                    && self.maps[self.idx].selected_ink.is_empty()
                {
                    self.scene()
                        .nodes
                        .iter()
                        .filter(|n| n.selected)
                        .map(|n| n.id.clone())
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                };
                if !value
                    && self.listing()
                    && !self.explorer.scope.global()
                    && self.explorer.selection.stage_source == Some(current)
                {
                    // The projection is already selected on this one map.
                    self.explorer.selection = Default::default();
                } else if !value || !self.listing() {
                    self.clear_selection();
                }
                if !value || !self.listing() {
                    self.explorer.scope = Default::default();
                }
                self.preview = None;
                self.drawing.close();
                self.hand = false;
                self.space = false;
                self.explorer.list = value;
                self.change_list_view();
                // Resolve the target directly. Passing through the previous
                // map first could trigger a layout repair on the way to tiles.
                if let Browse::FolderTiles(tiles) = b {
                    self.choose_folder_layout(tiles, w, cx);
                }
                if !map_ids.is_empty() {
                    self.restore_batch_selection(&map_ids, &[]);
                }
            }
            Browse::Jump(page) | Browse::Note(page, _) => {
                if !self.explorer.index.contains(page) {
                    return;
                }
                let preview = match b {
                    Browse::Note(_, i) if i < self.maps[FOLDERS + page].scene.nodes.len() => {
                        Some(i)
                    }
                    Browse::Note(..) => return,
                    _ => None,
                };
                if preview.is_none() {
                    self.explorer.scope = Default::default();
                }
                let keep_scroll =
                    self.listing() && self.explorer.scope.global() && preview.is_some();
                let scroll = keep_scroll.then(|| self.explorer.list_scroll.clone());
                self.navigate_in(page + FOLDERS, preview, self.explorer.pane.open);
                if let Some(scroll) = scroll {
                    self.explorer.list_scroll = scroll;
                }
                self.rebuild_path();
                let size = self.extent(w);
                self.sync_tiles();
                if !self.show_tiles() && !self.seen[self.idx] {
                    self.maps[self.idx].fit_initial(size);
                    self.seen[self.idx] = true;
                }
                if let Browse::Note(_, i) = b {
                    let map = &mut self.maps[self.idx];
                    if i >= map.scene.nodes.len() {
                        return;
                    }
                    map.scene.select_all(false);
                    map.selected_ink.clear();
                    map.scene.nodes[i].selected = true;
                    let at = map.scene.nodes[i].pos;
                    let camera = &mut map.scene.camera;
                    let q = camera.screen(at);
                    let half = size * 0.5;
                    if self.library.profile.is_none()
                        && !self.explorer.list
                        && (q.x.abs() > half.x - 60.
                            || q.y.abs() > half.y - 60.
                            || (q.x > half.x - 400. && q.y < 0.))
                    {
                        camera.center = at + p(162. / camera.zoom, 0.);
                    }
                    board::expand_selection(map);
                    self.preview = Some(i);
                }
            }
            Browse::OpenTab(i) => {
                if let Some(tab) = self.explorer.tabs.get(i).cloned() {
                    self.activate_tab(&tab, w, cx);
                }
            }
            Browse::Visit(forward) => self.visit(forward, w, cx),
            Browse::Close(page) => {
                if let Some(i) = self
                    .explorer
                    .tabs
                    .iter()
                    .position(|id| id == &Tab::Folder(page))
                {
                    self.close_tab(i, w, cx);
                }
            }
            Browse::CloseTab(i) => self.close_tab(i, w, cx),
            Browse::Reopen => self.reopen_tab(w, cx),
            Browse::Rename if current != 0 => self.begin_name(Some(current), w, cx),
            Browse::Rename => {}
            Browse::NameEnd(ok) => self.name_end(ok, w, cx),
        }
        if matches!(
            b,
            Browse::Jump(_) | Browse::List(false) | Browse::Float(_) | Browse::Dock(..)
        ) {
            self.prepare_open_folder(w);
        }
        if matches!(
            b,
            Browse::Fold(_) | Browse::FoldTrack(_) | Browse::FoldStage(_)
        ) && !self.explorer.selection.is_empty()
        {
            let nav = &mut self.explorer;
            let list = if nav.list || nav.tiles.active() {
                nav.entries.as_slice()
            } else {
                &[]
            };
            nav.selection
                .prune_collapsed(&nav.rows, list, &self.maps[FOLDERS..]);
            self.project_selection();
        }
    }
    pub(super) fn browse_key(
        &mut self,
        k: &Keystroke,
        cmd: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = crate::shortcuts::key(k);
        if key == "escape"
            && (self.explorer.press.is_some()
                || self.draft.is_some()
                || self.explorer.resizing.is_some())
        {
            self.cancel_drag();
            cx.notify();
            return true;
        }
        if self.explorer.naming.is_some() {
            if matches!(key, "enter" | "escape") {
                self.act(Action::Browse(Browse::NameEnd(key == "enter")), w, cx);
            }
            return true;
        }
        if self.explorer.selection.choosing && self.batch_picker_key(k, w, cx) {
            return true;
        }
        if self.show_tiles() && self.tile_key(k, cmd, w, cx) {
            return true;
        }
        if self.selection_key(k, cmd, w, cx) {
            return true;
        }
        let here = self.idx - FOLDERS;
        let action = match (key, cmd) {
            ("f2", false) if here > 0 && !(self.listing() && self.explorer.scope.global()) => {
                Browse::Rename
            }
            ("n", true) if k.modifiers.shift => {
                self.act(
                    if self.library.profile.is_some() && !k.modifiers.alt {
                        Action::NewCanvas
                    } else {
                        Action::Edit(Edit::NewFolder)
                    },
                    w,
                    cx,
                );
                return true;
            }
            ("b" | "\\", true) => Browse::ToggleTree,
            ("t", true) if k.modifiers.shift => Browse::Reopen,
            ("w", true) if self.explorer.pane.open => Browse::Dismiss,
            ("w", true) if self.listing() && self.explorer.scope.global() => Browse::List(false),
            ("w", true) if here > 0 => Browse::Close(here),
            ("tab", true) => {
                let ids = &self.explorer.tabs;
                let start = ids
                    .iter()
                    .position(|t| t == &Tab::Folder(here))
                    .map_or(0, |i| i + 1);
                let next =
                    (start + if k.modifiers.shift { ids.len() } else { 1 }) % (ids.len() + 1);
                if next == 0 {
                    Browse::Jump(0)
                } else {
                    Browse::OpenTab(next - 1)
                }
            }
            ("escape", false) if self.show_tiles() && self.explorer.pane.open => Browse::Dismiss,
            ("escape", false) if self.show_tiles() => Browse::Close(here),
            ("escape", false) if self.listing() && self.preview.is_none() => Browse::List(false),
            ("delete" | "backspace", false) if self.listing() && self.can_delete_notes() => {
                self.act(Action::DeleteNotes, w, cx);
                return true;
            }
            ("escape" | "backspace", false) | ("z" | "y", true) => return false,
            _ => return self.listing() || self.show_tiles(),
        };
        self.act(Action::Browse(action), w, cx);
        true
    }
}
// Folder and document icons share the same 16 px canvas in both themes.
pub(super) fn icon(folder: bool, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut path = PathBuilder::stroke(px(1.3));
            if folder {
                path.move_to(at(1., 13.));
                for (x, y) in [(1., 3.), (6., 3.), (8., 5.), (15., 5.), (15., 13.)] {
                    path.line_to(at(x, y));
                }
                path.close();
                path.move_to(at(1., 7.));
                path.line_to(at(15., 7.));
            } else {
                path.move_to(at(3., 1.5));
                for (x, y) in [(10., 1.5), (13., 5.), (13., 14.5), (3., 14.5)] {
                    path.line_to(at(x, y));
                }
                path.close();
                for y in [7., 10.] {
                    path.move_to(at(5., y));
                    path.line_to(at(11., y));
                }
            }
            if let Ok(path) = path.build() {
                w.paint_path(path, rgb(color));
            }
        },
    )
    .size(px(16.))
    .flex_shrink_0()
}
// Keep UI Automation actions on the same path as keyboard navigation. A
// virtualized row may have been replaced before the AT request arrives.
pub(super) fn row_action(
    handle: &Entity<MapView>,
    index: usize,
    row: Row,
    tree: bool,
    fold: Option<Browse>,
) -> impl FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + use<> {
    let owner = handle.downgrade();
    move |_, w, cx| {
        let _ = owner.update(cx, |v, cx| {
            let nav = &v.explorer;
            let rows = if tree { &nav.rows } else { &nav.entries };
            if rows.get(index) != Some(&row)
                || (tree && !nav.tree)
                || (!tree && !v.listing())
                || v.io.blocked()
                || v.access.menu
                || v.shielded()
                || session::pending(cx)
            {
                return;
            }
            if let Some(action) = fold {
                v.act(Action::Browse(action), w, cx);
            } else if let Some(track) = row.track.filter(|_| row.note.is_none()) {
                v.act(Action::Browse(Browse::ViewTrack(track, row.column)), w, cx);
            } else {
                v.explorer.tree_cursor = None;
                v.open_directory_row(row, tree, w, cx);
            }
        });
    }
}

pub(super) fn page_title(maps: &[FolderMap], page: usize) -> String {
    if page == 0 {
        crate::tr_owned("Главная")
    } else {
        maps[FOLDERS + page].title.clone()
    }
}
impl Explorer {
    pub fn destination(&self) -> Option<usize> {
        self.press.as_ref()?.dest
    }
}

#[cfg(test)]
mod tree_drag_tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn edge_speed_is_symmetric_stops_outside_and_limits_delayed_ticks() {
        let step = |at| tree_scroll_step(at, 400., 0.016);
        assert!(step(8.) > step(21.) && step(21.) > 0.);
        assert_eq!(step(8.), -step(392.));
        for at in [-1., 32., 200., 368., 400., 401.] {
            assert_eq!(step(at), 0.);
        }
        assert_eq!(
            tree_scroll_step(0., 400., 2.),
            tree_scroll_step(0., 400., 0.05)
        );
        assert_eq!(tree_scroll_step(15., 60., 0.02), 0.);
    }

    #[test]
    fn pinned_target_is_only_used_by_internal_drags_and_preserves_the_tree_origin() {
        let maps = [FolderMap::default()];
        let mut tree = Explorer::new(&maps);
        assert_eq!(tree.tree_drop_row(-5., 200.), None);
        tree.tree = true;
        tree.rows = tree.index.tree_items(
            &maps,
            &tree.collapsed,
            &tree.closed_tracks,
            &tree.closed_stages,
        );
        assert_eq!(tree.tree_drop_row(-TREE_ROW - 1., 200.), None);
        assert_eq!(tree.tree_drop_row(-TREE_ROW, 200.), Some(0));
        assert_eq!(tree.target_row(-5., 200.), None);
        assert_eq!(tree.tree_drop_row(0., 200.), None);
        assert_eq!(tree.tree_drop_row(TREE_PAD, 200.), Some(0));
        assert_eq!(tree.tree_drop_row(TREE_PAD + TREE_ROW, 200.), None);
    }
}
