//! Read-only Quick Look. Space still belongs to the hand tool until released.
//! Keep navigation independent of the editor, its undo stack and private keys.
use super::*;
use std::{cell::Cell, collections::HashMap, time::Duration};
use videron_map::{Node, directory::Item, storage::Store};

#[cfg(all(test, feature = "screenshots"))]
mod bench;
mod content;
mod panel;

const TAP: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Map,
    Tree,
    Rows,
}

struct Target<Id = String> {
    page: usize,
    index: usize,
    id: Id,
}

struct Tap {
    start: Instant,
    origin: Origin,
    target: Target,
    owner: usize,
}

#[derive(Default)]
pub(super) struct State {
    tap: Option<Tap>,
    // Capture wheel events even over the virtual lists, which consume scrolling.
    pub(super) wheel: Rc<Cell<bool>>,
    dialog: Option<Dialog>,
    pub(super) keyboard_at: Option<Point<Pixels>>,
}

impl State {
    pub(super) fn open(&self) -> bool {
        self.dialog.is_some()
    }

    pub(super) fn cancel_tap(&mut self) {
        self.tap = None;
    }

    pub(super) fn clear(&mut self) {
        self.tap = None;
        self.dialog = None;
        self.keyboard_at = None;
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn loaded_media(&self, cx: &App) -> usize {
        self.dialog
            .as_ref()
            .map_or(0, |d| d.content.loaded_media(cx))
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn selected(&self) -> Option<(&str, usize, usize)> {
        self.dialog
            .as_ref()
            .map(|d| (d.order.current().id, d.order.index, d.order.items.len()))
    }
}

struct Dialog {
    order: Order,
    content: content::Content,
    scroll: ScrollHandle,
}

pub(super) struct Order {
    // Keep an immutable ID snapshot for sync, but avoid one heap allocation
    // and one free per note whenever Space opens and closes a large map.
    ids: String,
    items: Vec<Target<std::ops::Range<usize>>>,
    index: usize,
}

impl Order {
    fn capture(nodes: &[Node], t: &Target, indices: impl Iterator<Item = usize>) -> Option<Self> {
        let count = indices.size_hint().0;
        // A newly created Videron note uses a 36-byte UUID. Imported IDs
        // can differ in length and are always retained byte for byte.
        let mut ids = String::with_capacity(count * t.id.len().min(36));
        let mut items = Vec::with_capacity(count);
        let mut selected = None;
        for index in indices {
            let Some(n) = nodes.get(index) else { continue };
            if index == t.index && selected.is_none() {
                selected = Some(items.len());
            }
            let start = ids.len();
            ids.push_str(&n.id);
            items.push(Target {
                page: t.page,
                index,
                id: start..ids.len(),
            });
        }
        Some(Self {
            ids,
            items,
            index: selected?,
        })
    }

    fn current(&self) -> Target<&str> {
        let row = &self.items[self.index];
        Target {
            page: row.page,
            index: row.index,
            id: &self.ids[row.id.clone()],
        }
    }

    fn step(&mut self, next: bool) {
        let n = self.items.len();
        self.index = (self.index + if next { 1 } else { n - 1 }) % n;
    }

    // Only on a merged projection. Preserve the old reading order by ID.
    // If the current note disappeared, advance to the next surviving one.
    fn rebase(&mut self, maps: &[FolderMap], active: impl Fn(usize) -> bool) -> bool {
        let positions: HashMap<_, _> = maps
            .iter()
            .enumerate()
            .filter(|(p, _)| active(*p))
            .flat_map(|(page, map)| {
                map.scene
                    .nodes
                    .iter()
                    .enumerate()
                    .map(move |(i, n)| (n.id.as_str(), (page, i)))
            })
            .collect();
        let mut before = 0;
        let mut old = 0;
        self.items.retain_mut(|item| {
            let at = old;
            old += 1;
            let Some(&(page, index)) = positions.get(&self.ids[item.id.clone()]) else {
                return false;
            };
            item.page = page;
            item.index = index;
            before += usize::from(at < self.index);
            true
        });
        self.index = if before == self.items.len() {
            0
        } else {
            before
        };
        !self.items.is_empty()
    }
}

impl Target {
    fn new(maps: &[FolderMap], page: usize, index: usize) -> Option<Self> {
        Some(Self {
            page,
            index,
            id: maps.get(page)?.scene.nodes.get(index)?.id.clone(),
        })
    }
}

impl<Id: AsRef<str>> Target<Id> {
    fn node<'a>(&self, maps: &'a [FolderMap]) -> Option<&'a Node> {
        maps.get(self.page)?
            .scene
            .nodes
            .get(self.index)
            .filter(|n| n.id == self.id.as_ref())
    }
}

fn one_selected(nodes: &[Node]) -> Option<usize> {
    let mut selected = nodes.iter().enumerate().filter(|(_, n)| n.selected);
    let (i, _) = selected.next()?;
    selected.next().is_none().then_some(i)
}

fn public<'a>(store: &'a Store, n: &Node) -> Option<&'a serde_json::Value> {
    if n.locked {
        return None;
    }
    store
        .public_note(&n.id)
        .filter(|note| note["locked"] != true)
}

impl MapView {
    fn look_available(&self, w: &Window) -> bool {
        self.can_connect()
            && self.focus.is_focused(w)
            && self.preview.is_none()
            && self.editors.current.is_none()
            && self.explorer.tree_cursor.is_none()
            && self.tool_cursor.is_none()
            && !self.access.menu
            && !self.search.open
            && !self.tasks.open
            && !self.quick.showing()
            && !self.archive.open
            && !self.metrics.open()
            && !self.explorer.routes.open()
            && !self.explorer.routes.playing()
            && self.tools.is_none()
            && !self.links_panel
            && self.connect.is_none()
            && !self.drawing.open
            && !self.drawing.active()
            && !self.drawing.editing()
            && self.draft.is_none()
            && !self.scene().active()
            && self.grid_drag.is_none()
            && self.stage_popup.is_none()
            && self.assignment.is_none()
            && self.note_style.is_none()
            && self.color_edit.is_none()
            && self.explorer.naming.is_none()
            && self.explorer.picker.is_none()
            && self.explorer.pane.drag.is_none()
            && self.explorer.resizing.is_none()
            && self.explorer.press.is_none()
            && !self.explorer.selection.choosing
    }

    fn look_target(&self, w: &Window) -> Option<(Origin, Target)> {
        let pointer = w.mouse_position();
        let at = pos(pointer);
        let nav = &self.explorer;
        let maps = &self.maps[FOLDERS..];
        let page = self.idx - FOLDERS;
        let row_target = |origin, r: Item| Some((origin, Target::new(maps, r.page, r.note?)?));
        let keyboard = nav.look.keyboard_at == Some(pointer);
        if !keyboard
            && at.x >= 0.
            && at.x < self.sidebar(w)
            && let Some(row) = nav.tree_item(at.y - self.tree_origin(), self.tree_height(w))
        {
            return row_target(Origin::Tree, row);
        }
        if self.show_tiles() || self.listing() {
            if !keyboard {
                let row = if self.show_tiles() {
                    self.tile_under(at, w)
                } else {
                    nav.list_item(at)
                };
                if let Some(row) = row {
                    return row_target(Origin::Rows, row);
                }
            }
            if nav.selection.tree_active() {
                return None;
            }
            let i = nav.selection.tile_cursor(&nav.entries, maps)?;
            return row_target(Origin::Rows, nav.entries[i]);
        }
        let local = at - self.center(w);
        let half = self.extent(w) * 0.5;
        let hovered = if local.x.abs() < half.x && local.y.abs() < half.y {
            self.label_hits
                .borrow()
                .hit(at)
                .or_else(|| self.scene().hit(local))
        } else {
            None
        };
        let index = hovered.or_else(|| one_selected(&self.scene().nodes))?;
        Some((Origin::Map, Target::new(maps, page, index)?))
    }

    pub(super) fn begin_look(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if e.is_held || self.space || self.explorer.look.tap.is_some() {
            return;
        }
        let start = Instant::now();
        if self.look_available(w)
            && let Some((origin, target)) = self.look_target(w)
        {
            self.explorer.look.wheel.set(false);
            self.explorer.look.tap = Some(Tap {
                start,
                origin,
                target,
                owner: self.idx,
            });
        }
        if !self.listing() && !self.show_tiles() {
            self.space = true;
            cx.notify();
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn release_look(&mut self, e: &KeyUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key != "space" {
            return;
        }
        let pan = std::mem::take(&mut self.space);
        if pan {
            cx.notify()
        }
        let Some(tap) = self.explorer.look.tap.take() else {
            return;
        };
        if tap.start.elapsed() >= TAP
            || tap.owner != self.idx
            || self.explorer.look.wheel.get()
            || e.keystroke.modifiers != Modifiers::default()
            || session::pending(cx)
            || !self.look_available(w)
            || (tap.origin == Origin::Map && !pan)
        {
            return;
        }
        let maps = &self.maps[FOLDERS..];
        let t = tap.target;
        if t.node(maps).is_none() {
            return;
        }
        self.open_look_target(t, tap.origin, cx);
        w.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn look_map_note(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(target) = Target::new(&self.maps[FOLDERS..], self.idx - FOLDERS, index) {
            self.open_look_target(target, Origin::Map, cx);
        }
    }

    pub(super) fn look_row(&mut self, row: Item, tree: bool, cx: &mut Context<Self>) {
        if let Some(target) = row
            .note
            .and_then(|i| Target::new(&self.maps[FOLDERS..], row.page, i))
        {
            self.open_look_target(target, if tree { Origin::Tree } else { Origin::Rows }, cx);
        }
    }

    fn open_look_target(&mut self, t: Target, origin: Origin, cx: &mut Context<Self>) {
        let maps = &self.maps[FOLDERS..];
        let nodes = &maps[t.page].scene.nodes;
        let order = match origin {
            Origin::Rows if self.listing() && self.explorer.scope.global() => {
                let mut ids = String::new();
                let mut items = Vec::with_capacity(self.explorer.entries.len());
                let mut current = None;
                for row in &self.explorer.entries {
                    let Some(index) = row.note else {
                        continue;
                    };
                    if row.page == t.page && index == t.index {
                        current = Some(items.len());
                    }
                    let start = ids.len();
                    ids.push_str(&maps[row.page].scene.nodes[index].id);
                    items.push(Target {
                        page: row.page,
                        index,
                        id: start..ids.len(),
                    });
                }
                current.map(|index| Order { ids, items, index })
            }
            Origin::Map => Order::capture(nodes, &t, 0..nodes.len()),
            origin => {
                let rows = if origin == Origin::Tree {
                    &self.explorer.rows
                } else {
                    &self.explorer.entries
                };
                let indices = rows
                    .iter()
                    .filter(|row| row.page == t.page)
                    .filter_map(|row| row.note);
                Order::capture(nodes, &t, indices)
            }
        };
        let Some(order) = order else { return };
        self.explorer.reading.reset();
        self.clear_hover(cx);
        self.show_look(order, cx);
    }

    fn show_look(&mut self, order: Order, cx: &mut Context<Self>) {
        let Some(n) = order.current().node(&self.maps[FOLDERS..]) else {
            return;
        };
        let record = self.io.store.as_ref().and_then(|store| public(store, n));
        let content = content::Content::new(record, cx);
        self.explorer.look.dialog = Some(Dialog {
            order,
            content,
            scroll: ScrollHandle::new(),
        });
        cx.notify();
    }

    pub(super) fn take_look_order(&mut self, next: &Store, cx: &App) -> Option<Order> {
        let dialog = self.explorer.look.dialog.take()?;
        let owner = self.io.store.as_ref()?.undo_space()?;
        (!session::pending(cx) && !self.shielded() && owner == next.undo_space()?)
            .then_some(dialog.order)
    }

    pub(super) fn restore_look_order(&mut self, mut order: Order, cx: &mut Context<Self>) {
        if self.can_connect()
            && !session::pending(cx)
            && order.rebase(&self.maps[FOLDERS..], |p| self.explorer.index.contains(p))
        {
            self.show_look(order, cx)
        }
    }

    fn look_action(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.explorer.look.dialog.as_ref() else {
            return;
        };
        if session::pending(cx) || self.shielded() {
            return;
        }
        match key {
            "space" | "escape" => self.explorer.look.clear(),
            _ if self.io.blocked() => return,
            "left" | "right" if d.order.items.len() > 1 => {
                let mut order = self.explorer.look.dialog.take().unwrap().order;
                order.step(key == "right");
                self.show_look(order, cx)
            }
            "enter" => {
                let t = d.order.current();
                let action = t
                    .node(&self.maps[FOLDERS..])
                    .map(|_| Browse::Note(t.page, t.index));
                self.explorer.look.clear();
                if let Some(action) = action {
                    self.act(Action::Browse(action), w, cx)
                }
            }
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                let scroll = &d.scroll;
                let top = f32::from(scroll.offset().y);
                let limit = f32::from(scroll.max_offset().y).max(0.);
                let page = (f32::from(scroll.bounds().size.height) - 36.).max(40.);
                let y = match key {
                    "home" => 0.,
                    "end" => -limit,
                    "up" => top + 40.,
                    "down" => top - 40.,
                    "pageup" => top + page,
                    _ => top - page,
                };
                scroll.set_offset(point(px(0.), px(y.clamp(-limit, 0.))));
            }
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn look_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers == Modifiers::default()
            && !(e.is_held && matches!(k.key.as_str(), "enter" | "space" | "escape"))
        {
            self.look_action(&k.key, w, cx)
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::{FolderMap, Order, Target};

    #[test]
    fn filtered_order_preserves_imported_ids_across_a_folder_move_and_deletion() {
        let mut maps = [FolderMap::default(), FolderMap::default()];
        let mut node = videron_map::Scene::demo().nodes.remove(0);
        for id in ["🚲", "skip", "a", "дом/1"] {
            node.id = id.to_owned();
            maps[0].scene.nodes.push(node.clone());
        }
        let target = Target::new(&maps, 0, 3).unwrap();
        let mut order =
            Order::capture(&maps[0].scene.nodes, &target, [2, 3, 0].into_iter()).unwrap();
        assert_eq!(order.current().id, "дом/1");
        maps[0].scene.nodes.pop();
        let moved = maps[0].scene.nodes.remove(0);
        maps[1].scene.nodes.push(moved);
        assert!(order.rebase(&maps, |_| true));
        assert_eq!(order.current().node(&maps).unwrap().id, "🚲");
        order.step(true);
        assert_eq!(order.current().node(&maps).unwrap().id, "a");
        assert!(!order.rebase(&maps, |_| false));
    }
}
