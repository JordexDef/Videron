//! A folder's keyboard cursor never becomes a selection by itself. Keep
//! IDs across ordinary edits and resolve them against the live projection.
use super::*;
use videron_map::board::{Command, MapItem};

const CAMERA: [&str; 4] = ["minus", "reset", "plus", "fit"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Cursor {
    Object(MapItem),
    Zoom(&'static str),
}

impl Cursor {
    fn index(&self, map: &FolderMap) -> Option<usize> {
        let start = map.ink.len();
        let notes = start + map.markers.len();
        match self {
            Self::Object(MapItem::Ink(id)) => map.ink.iter().position(|o| o.id == *id),
            Self::Object(MapItem::Folder(page)) => map
                .markers
                .iter()
                .position(|m| m.target == *page)
                .map(|i| start + i),
            Self::Object(MapItem::Note(id)) => map
                .scene
                .nodes
                .iter()
                .position(|n| n.id == *id)
                .map(|i| notes + i),
            Self::Zoom(button) => CAMERA
                .iter()
                .position(|id| id == button)
                .map(|i| notes + map.scene.nodes.len() + i),
        }
    }

    fn step(map: &FolderMap, cursor: Option<&Self>, reverse: bool) -> Option<Self> {
        // Match the focus order on the folder surface: strokes are painted
        // below folder cards and notes. Zoom controls follow the scene.
        let len = map.ink.len() + map.markers.len() + map.scene.nodes.len() + CAMERA.len();
        let current = cursor.and_then(|c| c.index(map));
        let i = if reverse {
            current.unwrap_or(len).checked_sub(1)?
        } else {
            current.map_or(0, |i| i + 1)
        };
        if let Some(ink) = map.ink.get(i) {
            return Some(Self::Object(MapItem::Ink(ink.id)));
        }
        let i = i - map.ink.len();
        if let Some(m) = map.markers.get(i) {
            return Some(Self::Object(MapItem::Folder(m.target)));
        }
        let i = i - map.markers.len();
        if let Some(note) = map.scene.nodes.get(i) {
            return Some(Self::Object(MapItem::Note(note.id.clone())));
        }
        CAMERA
            .get(i - map.scene.nodes.len())
            .copied()
            .map(Self::Zoom)
    }
}

fn object_bounds(map: &FolderMap, item: &MapItem) -> Option<(Pos, Pos)> {
    match item {
        MapItem::Ink(id) => map
            .ink
            .iter()
            .find(|art| art.id == *id)
            .map(|art| art.bounds()),
        MapItem::Note(id) => {
            let n = map.scene.nodes.iter().find(|n| n.id == *id)?;
            let r = map.scene.radius(n);
            Some((n.pos - p(r, r), n.pos + p(r, r)))
        }
        MapItem::Folder(page) => {
            let at = map.markers.iter().find(|m| m.target == *page)?.pos;
            let half = p(32., 29.) * (1. / map.scene.camera.zoom);
            Some((at - half, at + half))
        }
    }
}

fn reveal(map: &mut FolderMap, item: &MapItem, extent: Pos) {
    let Some((lo, hi)) = object_bounds(map, item) else {
        return;
    };
    let camera = &mut map.scene.camera;
    let a = camera.screen(lo);
    let b = camera.screen(hi);
    let half = extent * 0.5;
    if a.x > half.x || a.y > half.y || b.x < -half.x || b.y < -half.y {
        camera.center = (lo + hi) * 0.5;
    }
}

impl MapView {
    // The workspace root, tiles, lists, and seated layouts keep their own
    // input rules. In particular arrows must never detach a grid occupant.
    pub(super) fn free_folder_map(&self) -> bool {
        self.idx > FOLDERS
            && self.free_layout
            && !self.listing()
            && !self.show_tiles()
            && self.maps[self.idx].grids.is_empty()
    }

    fn folder_keyboard_ready(&self, w: &Window) -> bool {
        self.free_folder_map()
            && self.focus.is_focused(w)
            && self.preview.is_none()
            && self.editors.current.is_none()
            && self.explorer.naming.is_none()
            && !self.drawing.editing()
            && self.drawing.choosing()
            && self.explorer.tree_cursor.is_none()
            && self.explorer.row_menu.is_none()
            && self.explorer.ancestors.is_none()
            && self.explorer.picker.is_none()
            && !self.explorer.selection.choosing
            && (self.explorer.selection.is_empty() || self.explorer.selection.from_map)
            && !self.explorer.routes.open()
            && !self.explorer.look.open()
            && self.tools.is_none()
            && self.connect.is_none()
            && self.map_search.is_none()
            && self.stage_popup.is_none()
            && self.assignment.is_none()
            && self.note_style.is_none()
            && self.color_edit.is_none()
            && !self.metrics.open()
            && !self.access.menu
            && !self.io.blocked()
            && !self.shielded()
            && !self.archive.open
            && self.archive.version.is_none()
            && !self.quick.showing()
            && !self.tasks.open
            && !self.search.open
    }

    pub(super) fn normalize_folder_cursor(&mut self, w: &Window) {
        if let Some(cursor) = &self.folder_cursor
            && (!self.folder_keyboard_ready(w) || cursor.index(&self.maps[self.idx]).is_none())
        {
            self.folder_cursor = None;
        }
    }

    pub(super) fn camera_button(
        &self,
        d: Stateful<Div>,
        name: &'static str,
        pal: Palette,
    ) -> Stateful<Div> {
        let d = d.when(self.folder_cursor == Some(Cursor::Zoom(name)), |d| {
            d.aria_active_descendant()
                .border_1()
                .border_color(rgb(pal.outline[1]))
        });
        #[cfg(feature = "screenshots")]
        let d = library_checks::watch_filter(d.relative(), format!("folder-camera-{name}"));
        d
    }

    pub(super) fn zoom_step(&self, increase: bool) -> f32 {
        let step = if self.free_folder_map() { 1.25 } else { 1.2 };
        if increase { step } else { 1. / step }
    }

    pub(super) fn folder_focus_ring(&self, extent: Pos, pal: Palette) -> Option<Stateful<Div>> {
        let Cursor::Object(item) = self.folder_cursor.as_ref()? else {
            return None;
        };
        let map = &self.maps[self.idx];
        let camera = map.scene.camera;
        let (a, size) = if let MapItem::Folder(page) = item {
            let at = map.markers.iter().find(|m| m.target == *page)?.pos;
            let (origin, size, _) = navigation::visible_tile(camera, extent, at)?;
            (origin, size)
        } else {
            let (lo, hi) = object_bounds(map, item)?;
            (extent * 0.5 + camera.screen(lo), (hi - lo) * camera.zoom)
        };
        let label = match item {
            MapItem::Ink(_) => crate::tr("Рисунок"),
            MapItem::Folder(page) => self.maps.get(FOLDERS + *page)?.title.clone().into(),
            MapItem::Note(id) => {
                let note = map.scene.nodes.iter().find(|n| n.id == *id)?;
                if note.locked || self.io.store.as_ref().is_some_and(|s| s.protected(id)) {
                    crate::tr("Зашифрованная заметка")
                } else {
                    note.title.clone().into()
                }
            }
        };
        Some(
            div()
                .id("folder-map-focus")
                .absolute()
                .left(px(a.x - 6.))
                .top(px(a.y - 6.))
                .w(px(size.x + 12.))
                .h(px(size.y + 12.))
                .rounded_lg()
                .border_2()
                .border_color(rgb(pal.outline[1]))
                .role(accesskit::Role::Button)
                .aria_label(label)
                .aria_active_descendant(),
        )
    }

    fn shift_folder_items(&mut self, delta: Pos, w: &Window, cx: &mut Context<Self>) {
        let map = &self.maps[self.idx];
        let mut items: Vec<_> = map
            .scene
            .nodes
            .iter()
            .filter(|n| n.selected)
            .map(|n| MapItem::Note(n.id.clone()))
            .chain(map.selected_ink.iter().copied().map(MapItem::Ink))
            .chain(
                self.explorer
                    .selection
                    .folders
                    .iter()
                    .copied()
                    .map(MapItem::Folder),
            )
            .collect();
        if items.is_empty()
            && let Some(Cursor::Object(item)) = &self.folder_cursor
        {
            items.push(item.clone());
        }
        self.clear_hover(cx);
        if items.is_empty() {
            let cam = &mut self.scene_mut().camera;
            cam.center = cam.center + delta * (1. / cam.zoom);
        } else {
            let focus = self.folder_cursor.as_ref().and_then(|c| match c {
                Cursor::Object(item) if items.contains(item) => Some(item.clone()),
                _ => None,
            });
            self.execute(self.idx - FOLDERS, Command::Nudge(items, delta), w);
            if let Some(item) = focus {
                let extent = self.extent(w);
                reveal(&mut self.maps[self.idx], &item, extent);
            }
        }
    }

    fn activate_folder_cursor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.folder_cursor.clone() {
            Some(Cursor::Zoom(id)) => {
                let action = match id {
                    "minus" | "plus" => Action::Zoom(self.zoom_step(id == "plus")),
                    "reset" => Action::Reset,
                    _ => Action::Fit,
                };
                self.act(action, w, cx);
            }
            Some(Cursor::Object(MapItem::Ink(id))) => {
                self.clear_selection();
                let map = &mut self.maps[self.idx];
                map.scene.select_all(false);
                map.selected_ink.clear();
                map.selected_ink.insert(id);
                board::expand_selection(map);
            }
            Some(Cursor::Object(MapItem::Note(id))) => {
                if let Some(i) = self.scene().nodes.iter().position(|n| n.id == id) {
                    self.act(Action::Browse(Browse::Note(self.idx - FOLDERS, i)), w, cx);
                }
            }
            Some(Cursor::Object(MapItem::Folder(page))) => {
                self.act(Action::Browse(Browse::Jump(page)), w, cx);
            }
            None => {}
        }
    }

    pub(super) fn folder_map_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.folder_keyboard_ready(w) {
            return false;
        }
        self.normalize_folder_cursor(w);
        let k = &e.keystroke;
        let cmd = shortcuts::command(k);
        let key = shortcuts::physical(k);
        let shift = k.modifiers.shift;
        if self.scene().active()
            || self.drawing.active()
            || self.draft.is_some()
            || self.explorer.press.is_some()
            || self.explorer.resizing.is_some()
        {
            return !cmd
                && matches!(
                    key,
                    "delete"
                        | "backspace"
                        | "enter"
                        | "space"
                        | "0"
                        | "+"
                        | "="
                        | "-"
                        | "f"
                        | "tab"
                );
        }
        match key {
            "tab" if !cmd => {
                if e.is_held {
                    return true;
                }
                let next = Cursor::step(&self.maps[self.idx], self.folder_cursor.as_ref(), shift);
                let extent = self.extent(w);
                if let Some(Cursor::Object(item)) = &next {
                    reveal(&mut self.maps[self.idx], item, extent);
                }
                self.folder_cursor = next;
                self.clear_hover(cx);
                // At the end, yield to the application's existing tab strip.
                if self.folder_cursor.is_none() && !self.explorer.tabs.is_empty() {
                    return false;
                }
            }
            "left" | "right" | "up" | "down" if !cmd => {
                let n = if shift { 30. } else { 8. };
                let delta = match key {
                    "left" => p(-n, 0.),
                    "right" => p(n, 0.),
                    "up" => p(0., -n),
                    _ => p(0., n),
                };
                self.shift_folder_items(delta, w, cx);
            }
            "space" | "enter" if !cmd && !shift && self.folder_cursor.is_some() => {
                if !e.is_held {
                    self.activate_folder_cursor(w, cx);
                }
            }
            "escape" if !cmd && self.folder_cursor.take().is_some() => {
                self.clear_selection();
                self.scene_mut().select_all(false);
                self.maps[self.idx].selected_ink.clear();
            }
            "backspace" | "delete" if !cmd => {
                if e.is_held || shift {
                    return true;
                }
                let ink = !self.maps[self.idx].selected_ink.is_empty();
                let notes = self.scene().count() > 0 || !self.explorer.selection.is_empty();
                if ink && notes {
                    self.notice = Some("Выделите отдельно заметки или рисунки");
                } else if ink {
                    self.act(Action::Ink(InkAction::Delete), w, cx);
                } else if self.can_delete_notes() {
                    self.act(
                        if self.explorer.selection.is_empty() && self.auto_frame_selected() {
                            Action::RemoveFrame
                        } else {
                            Action::DeleteNotes
                        },
                        w,
                        cx,
                    );
                } else {
                    return false;
                }
            }
            "g" if cmd && (e.is_held || !self.explorer.selection.folders.is_empty()) => {}
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, FolderMap, MapItem, Pos, Scene, p, reveal};

    #[test]
    fn folder_keys_track_identity_through_reorder_and_forget_removed_objects() {
        let mut map = FolderMap::default();
        map.scene = Scene::stress(3);
        let first = Cursor::step(&map, None, false).unwrap();
        let next = Cursor::step(&map, Some(&first), false).unwrap();
        assert_eq!(first.index(&map), Some(0));
        map.scene.nodes.swap(0, 2);
        assert_eq!(first.index(&map), Some(2));
        assert_eq!(Cursor::step(&map, Some(&first), true), Some(next));
        map.scene.nodes.pop();
        assert_eq!(first.index(&map), None);
        assert_eq!(Cursor::step(&map, None, true), Some(Cursor::Zoom("fit")));
        assert_eq!(Cursor::step(&map, Some(&Cursor::Zoom("fit")), false), None);
    }

    #[test]
    fn folder_keys_only_recenter_offscreen_focus_and_keep_zoom() {
        let mut map = FolderMap::default();
        map.scene = Scene::stress(1);
        let item = MapItem::Note(map.scene.nodes[0].id.clone());
        let extent = p(500., 320.);
        map.scene.camera.zoom = 2.;
        map.scene.nodes[0].pos = p(126., 0.);
        reveal(&mut map, &item, extent);
        assert_eq!(map.scene.camera.center, Pos::default());
        map.scene.nodes[0].pos = p(-600., 800.);
        reveal(&mut map, &item, extent);
        assert_eq!(map.scene.camera.center, p(-600., 800.));
        assert_eq!(map.scene.camera.zoom, 2.);
    }
}
