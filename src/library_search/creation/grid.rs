//! An empty grid-scoped search is a destination, never a fallback to its parent.
use super::*;
use crate::grid_picker::{self, Choice};
use videron_map::{grid::Grid, storage::UndoSpace};

pub(super) struct GridOffer {
    pub ordinal: usize,
    id: u64,
    revision: u64,
    space: Option<UndoSpace>,
    dimensions: (usize, usize),
    pub full: bool,
    pub choice: Choice,
}

impl GridOffer {
    pub(super) fn new(view: &MapView, page: usize, id: u64) -> Option<Self> {
        let mut grids = view
            .maps
            .get(page)?
            .grids
            .iter()
            .enumerate()
            .filter(|(_, g)| g.id == id);
        let (ordinal, grid) = grids.next()?;
        if grids.next().is_some() {
            return None;
        }
        let mut choice = Choice::default();
        let full = if let Some(slot) = view.search.pending_slot {
            grid_picker::select(&mut choice, grid, slot);
            // If that seat was taken meanwhile, a queued Enter must not
            // create in a different seat. Require an explicit selection.
            choice.selected.is_none() && grid.slots.iter().all(Option::is_some)
        } else {
            grid_picker::navigate(&mut choice, grid, "home");
            choice.selected.is_none()
        };
        Some(Self {
            ordinal,
            id,
            revision: view.board.revision(),
            space: view.io.store.as_ref()?.undo_space(),
            dimensions: (grid.cols, grid.rows),
            full,
            choice,
        })
    }

    pub(super) fn live<'a>(&self, v: &'a MapView, page: usize) -> Option<&'a Grid> {
        let g = v.maps.get(page)?.grids.get(self.ordinal)?;
        (self.revision == v.board.revision()
            && self.space == v.io.store.as_ref()?.undo_space()
            && g.id == self.id
            && (g.cols, g.rows) == self.dimensions)
            .then_some(g)
    }

    pub(super) fn render(
        &self,
        v: &MapView,
        page: usize,
        height: f32,
        pal: Palette,
        cx: &mut Context<MapView>,
    ) -> impl IntoElement {
        let grid = &v.maps[page].grids[self.ordinal];
        let caption = self
            .choice
            .selected
            .map(|k| grid_picker::cell_title(grid, k))
            .unwrap_or_else(|| crate::tr_owned("Выберите свободную ячейку"));
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .w_full()
                    .h(px(22.))
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(caption),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(pal.muted))
                            .child("Alt + ← ↑ ↓ →"),
                    ),
            )
            .child(grid_picker::cells(
                v,
                &self.choice,
                grid_picker::Panel {
                    page: page - FOLDERS,
                    ordinal: self.ordinal,
                    height,
                    from_editor: false,
                    selection: |v| Some(&mut v.search.creation.as_mut()?.grid.as_mut()?.choice),
                },
                pal,
                cx,
            ))
    }
}

impl MapView {
    // Plain arrows still change type or edit the query. In empty results
    // Alt+arrows cannot conflict with stepping through occurrences.
    pub(in crate::library_search) fn grid_creation_key(&mut self, key: &Keystroke) -> bool {
        if !key.modifiers.alt
            || key.modifiers.control
            || key.modifiers.platform
            || key.modifiers.shift
            || !matches!(
                key.key.as_str(),
                "up" | "down" | "left" | "right" | "home" | "end"
            )
        {
            return false;
        }
        let Some(offer) = self.search.creation.as_mut() else {
            return false;
        };
        let Some(target) = &mut offer.grid else {
            return false;
        };
        if !target.full
            && target.revision == self.board.revision()
            && let Some(grid) = self
                .maps
                .get(offer.page)
                .and_then(|m| m.grids.get(target.ordinal))
            && grid.id == target.id
        {
            grid_picker::navigate(&mut target.choice, grid, &key.key);
        }
        true
    }
}
