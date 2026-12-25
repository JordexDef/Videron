//! Folder layout commands for both the floating pane and the docked map.
use super::*;
use crate::{library_tools::Hint, session_panel::control};
use std::collections::HashSet;
use videron_map::folder_layout::{self, Mode};

#[derive(Default)]
pub(super) struct LayoutChecks {
    // A clean legacy folder should not become a write just by opening it.
    checked: HashSet<usize>,
    // A stationary map may redraw on hover, pan or zoom. Test for stacks
    // once per board revision, never once per frame.
    stacks: std::cell::Cell<Option<(usize, u64, bool)>>,
}

impl MapView {
    // Reserve room for the toolbars above and below the rows. The fit is
    // local to this pane and never modifies a child map's camera.
    pub(super) fn fit_arrangement(&mut self, w: &Window) {
        let view = self.extent(w);
        let classic = self.library.profile.is_some();
        let top = (if classic { 106_f32 } else { 58. }).min(view.y * 0.30);
        let bottom = (if classic { 72_f32 } else { 28. }).min(view.y * 0.22);
        let map = &mut self.maps[self.idx];
        map.fit(p(view.x, (view.y - top - bottom).max(1.)));
        let cam = &mut map.scene.camera;
        cam.center.y -= (top - bottom) / (2. * cam.zoom);
        self.seen[self.idx] = true;
        self.last_frame = None;
        *self.label_hits.borrow_mut() = LabelHits::default();
    }

    /// Only an explicit visit to the folder map triggers a legacy repair.
    /// Search, note tabs, history navigation and read-only snapshots do not.
    pub(super) fn prepare_open_folder(&mut self, w: &Window) {
        self.sync_tiles();
        if self.map_search.is_some() && self.preview.is_none() && !self.listing() {
            self.frame_search_page(None, w);
            return;
        }
        if self.show_tiles()
            || self.idx <= FOLDERS
            || self.preview.is_some()
            || self.listing()
            || self.io.store.is_none()
            || self.archive.version.is_some()
            || self.io.blocked()
            || self.maps[self.idx].layout_prepared
            || self.explorer.layout_checks.checked.contains(&self.idx)
        {
            return;
        }
        let page = self.idx - FOLDERS;
        match self.board.prepare_folder(&mut self.maps[FOLDERS..], page) {
            Ok(moved) => {
                self.explorer.layout_checks.checked.insert(self.idx);
                if moved {
                    self.fit_arrangement(w);
                    self.notice = Some("Совпавшие заметки разведены  ·  Ctrl+Z — отменить");
                }
            }
            Err(why) => self.notice = Some(why),
        }
    }

    pub(super) fn arrange_current_folder(&mut self, mode: Mode, w: &Window) {
        if self.idx <= FOLDERS || self.listing() || self.archive.version.is_some() {
            return;
        }
        let page = self.idx - FOLDERS;
        match self
            .board
            .arrange_folder(&mut self.maps[FOLDERS..], page, mode)
        {
            Ok(true) => {
                self.maps[self.idx].layout_prepared = true;
                self.selected_grid = None;
                self.grid_hover = None;
                self.fit_arrangement(w);
                self.notice = Some(match mode {
                    Mode::Arrange => "Папка упорядочена  ·  Ctrl+Z — отменить",
                    Mode::Separate => "Совпавшие заметки разведены  ·  Ctrl+Z — отменить",
                });
            }
            Ok(false) => {
                self.notice = Some(match mode {
                    Mode::Arrange => "Свободные элементы уже на своих местах",
                    Mode::Separate => "Совпавших заметок нет",
                })
            }
            Err(why) => self.notice = Some(why),
        }
    }

    pub(super) fn arrangement_actions(
        &self,
        bar: Div,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let cache = &self.explorer.layout_checks.stacks;
        let revision = self.board.revision();
        let stacked = match cache.get() {
            Some((index, seq, stacked)) if index == self.idx && seq == revision => stacked,
            _ => {
                let found = folder_layout::has_stacks(&self.maps[self.idx]);
                cache.set(Some((self.idx, revision, found)));
                found
            }
        };
        bar.child(
            control("tidy-folder", pal, false)
                .text_size(px(13.))
                .child(library_tools::icon(library_tools::Icon::Grid, pal.muted))
                .child(crate::tr("Упорядочить"))
                .tooltip(move |_, cx| {
                    cx.new(move |_| Hint("Сначала подпапки, затем свободные заметки по имени", pal))
                        .into()
                })
                .on_click(cx.listener(|v, _, w, cx| v.act(Action::Arrange(Mode::Arrange), w, cx))),
        )
        .when(stacked, |b| {
            b.child(
                control("split-stacks", pal, false)
                    .text_size(px(13.))
                    .child(crate::tr("Развести совпавшие заметки"))
                    .tooltip(move |_, cx| {
                        cx.new(move |_| Hint("Сдвинуть только заметки, попавшие в одну точку", pal))
                            .into()
                    })
                    .on_click(
                        cx.listener(|v, _, w, cx| v.act(Action::Arrange(Mode::Separate), w, cx)),
                    ),
            )
        })
    }
}
