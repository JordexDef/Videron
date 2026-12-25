//! A hover is a visual hint. It must not move the camera, expand a branch,
//! modify selection, arm reading cards or change a pending link.
use super::*;
use crate::explorer::Explorer;
use videron_map::directory::{Item, StageKey, TrackKey};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Folder(usize),
    Note(usize, usize),
    Track(TrackKey, Option<usize>),
}

impl From<Item> for Target {
    fn from(row: Item) -> Self {
        match (row.note, row.track) {
            (Some(i), _) => Self::Note(row.page, i),
            (_, Some(key)) => Self::Track(key, row.column),
            _ => Self::Folder(row.page),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pair {
    map: Target,
    tree: Target,
}

pub(super) fn indicator(pal: Palette) -> impl IntoElement {
    div()
        .absolute()
        .left_0()
        .top(px(6.))
        .bottom(px(6.))
        .w(px(2.))
        .rounded_full()
        .bg(rgb(pal.highlight))
}

impl Explorer {
    pub(super) fn paired_row(&self, row: Item) -> bool {
        self.hover.is_some_and(|p| p.tree == row.into())
    }
    pub(super) fn paired_folder(&self) -> Option<usize> {
        match self.hover?.map {
            Target::Folder(page) => Some(page),
            _ => None,
        }
    }
    pub(super) fn paired_note(&self) -> Option<usize> {
        match self.hover?.map {
            Target::Note(_, i) => Some(i),
            _ => None,
        }
    }
    // A deeply nested item is represented by its first folder on this map.
    fn pair_for_row(&self, page: usize, row: Item) -> Option<Pair> {
        let tree = row.into();
        let map = if row.page == page {
            row.note.map(|i| Target::Note(page, i))?
        } else {
            let mut child = row.page;
            for ancestor in self.index.ancestors(row.page).skip(1) {
                if ancestor == page {
                    return Some(Pair {
                        map: Target::Folder(child),
                        tree,
                    });
                }
                child = ancestor;
            }
            return None;
        };
        Some(Pair { map, tree })
    }
    fn map_partner(&self, page: usize, map: &FolderMap, target: Target) -> Pair {
        // Only walk the ancestor chain on a target change. Never scan all
        // tree rows on mouse motion, even for notes on collapsed tracks.
        let mut tree = target;
        if let Some(parent) = self
            .index
            .ancestors(page)
            .filter(|p| self.collapsed.contains(p))
            .last()
        {
            tree = Target::Folder(parent);
        } else if let Target::Note(_, index) = target
            && (!self.closed_tracks.is_empty() || !self.closed_stages.is_empty())
            && let Some(n) = map.scene.nodes.get(index)
            && map.scene.seated(n)
        {
            for g in map.grids.iter().filter(|g| g.is_track() && g.cols > 0) {
                if let Some(slot) = g.slots.iter().position(|id| id.as_ref() == Some(&n.id)) {
                    let track = TrackKey { page, grid: g.id };
                    let column = slot % g.cols;
                    if self.closed_tracks.contains(&track) {
                        tree = Target::Track(track, None);
                    } else if self.closed_stages.contains(&StageKey { track, column }) {
                        tree = Target::Track(track, Some(column));
                    }
                    break;
                }
            }
        }
        Pair { map: target, tree }
    }
}

impl MapView {
    fn tree_pair(&self, at: Pos, w: &Window) -> Option<Pair> {
        if at.x < 4. || at.x >= self.sidebar(w) - 5. {
            return None;
        }
        let nav = &self.explorer;
        let row = nav.tree_item(at.y - self.tree_origin(), self.tree_height(w))?;
        nav.hover
            .filter(|p| p.tree == row.into() && nav.tree_pointer.is_some())
            .or_else(|| nav.pair_for_row(self.idx - FOLDERS, row))
    }
    // A scroll can recycle the row under a stationary mouse. Resolve by the
    // current scroll offset on redraw, without starting an animation loop.
    pub(super) fn refresh_pair(&mut self, w: &Window) {
        if self.explorer.hover.is_none() && self.explorer.tree_pointer.is_none() {
            return;
        }
        if self.idx < FOLDERS
            || !self.explorer.tree
            || self.listing()
            || self.show_tiles()
            || self.preview.is_some()
            || self.editors.current.is_some()
            || self.explorer.row_menu.is_some()
            || self.explorer.ancestors.is_some()
            || self.io.blocked()
            || self.search.open
            || self.explorer.look.open()
            || self.hand
            || self.space
            || !self.drawing.choosing()
        {
            self.explorer.tree_pointer = None;
            self.explorer.hover = None;
        } else if let Some(at) = self.explorer.tree_pointer {
            self.explorer.hover = self.tree_pair(at, w);
        }
    }
    pub(super) fn pair_motion(
        &mut self,
        e: &MouseMoveEvent,
        local: Pos,
        in_map: bool,
        note: Option<usize>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let at = pos(e.position);
        let enabled = self.idx >= FOLDERS
            && self.explorer.tree
            && self.preview.is_none()
            && self.explorer.row_menu.is_none()
            && self.explorer.ancestors.is_none()
            && e.pressed_button.is_none()
            && self.drawing.choosing()
            && !self.hand
            && !self.space
            && !self.scene().active();
        let tree = enabled && at.x < self.sidebar(w);
        let was_tree = self.explorer.tree_pointer.is_some();
        let next = if tree {
            self.tree_pair(at, w)
        } else if enabled && in_map {
            let page = self.idx - FOLDERS;
            let map = &self.maps[self.idx];
            let hit = workspace::marker_at(map, local, None)
                .map(Target::Folder)
                .or_else(|| note.map(|i| Target::Note(page, i)));
            hit.map(|target| {
                self.explorer
                    .hover
                    .filter(|p| !was_tree && p.map == target)
                    .unwrap_or_else(|| self.explorer.map_partner(page, map, target))
            })
        } else {
            None
        };
        self.explorer.tree_pointer = tree.then_some(at);
        if self.explorer.hover != next {
            self.explorer.hover = next;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Explorer, FolderMap, Item, Target};
    use videron_map::folders::Marker;

    #[test]
    fn deep_rows_point_to_their_own_branch_and_closed_ancestors_stay_closed() {
        let mut maps: Vec<_> = (0..=1025).map(|_| FolderMap::default()).collect();
        for i in 1..=1024 {
            maps[i - 1].markers.push(Marker {
                title: "folder".into(),
                target: i,
                count: 1,
                pinned: false,
                pos: Default::default(),
            });
        }
        let mut nav = Explorer::new(&maps);
        let row = Item {
            page: 1024,
            note: Some(0),
            depth: 1025,
            track: None,
            column: None,
        };
        let note = Target::Note(1024, 0);
        assert_eq!(nav.pair_for_row(0, row).unwrap().map, Target::Folder(1));
        assert_eq!(nav.pair_for_row(700, row).unwrap().map, Target::Folder(701));
        assert_eq!(nav.pair_for_row(1024, row).unwrap().map, note);
        assert!(nav.pair_for_row(1025, row).is_none());
        nav.collapsed.clear();
        nav.collapsed.extend([3, 5, 1024]);
        let pair = nav.map_partner(1024, &maps[1024], note);
        assert_eq!(pair.tree, Target::Folder(3));
        assert_eq!(nav.collapsed.len(), 3);
        nav.collapsed.clear();
        assert_eq!(nav.map_partner(1024, &maps[1024], note).tree, note);
    }
}
