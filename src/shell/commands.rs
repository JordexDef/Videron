//! Map commands and navigation. Callers share this dispatch across mouse, keyboard and accessibility.
use super::*;

impl MapView {
    pub(crate) fn act(&mut self, a: Action, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(a, Action::SessionMenu) && self.keep_live_dictation(cx) {
            return;
        }
        self.explorer.ancestors = None;
        self.explorer.row_menu = None;
        self.tools = None;
        if self.io.blocked() {
            if matches!(a, Action::DialogOk | Action::DialogCancel | Action::Discard) {
                self.dialog_action(a, window, cx);
            }
            return;
        }
        if self.shielded() || self.access.menu || session::pending(cx) {
            return;
        }
        if self.explorer.routes.editing() {
            match a {
                Action::Browse(Browse::Note(page, i)) => {
                    self.route_cmd(map_routes::Cmd::Pick(FOLDERS + page, i), window, cx);
                    return;
                }
                Action::Browse(Browse::Jump(page)) => {
                    self.route_cmd(map_routes::Cmd::Folder(FOLDERS + page), window, cx);
                    return;
                }
                Action::Browse(
                    Browse::Fold(_)
                    | Browse::FoldTrack(_)
                    | Browse::FoldStage(_)
                    | Browse::ToggleTree,
                )
                | Action::Theme
                | Action::Zoom(_)
                | Action::Reset
                | Action::Fit => {}
                _ => return,
            }
        } else if self.explorer.routes.open() && !matches!(a, Action::Theme) {
            self.clear_routes();
        }
        if self.explorer.naming.is_some() && !matches!(a, Action::Browse(Browse::NameEnd(_))) {
            return;
        }
        if self.drawing.editing() && !matches!(a, Action::Ink(InkAction::Caption(_))) {
            self.end_caption(true, window, cx);
        }
        self.commit_data_cell(cx);
        self.color_edit = None;
        self.note_style = None;
        self.stage_popup = None;
        self.assignment = None;
        self.explorer.picker = None;
        if matches!(
            a,
            Action::SaveFile
                | Action::CopyFile
                | Action::ProtectNote
                | Action::LibraryPassword(_)
                | Action::RenameNote
        ) {
            self.remember_io_focus(window, cx);
        }
        let menu_return = matches!(a, Action::SessionMenu)
            .then(|| window.focused(cx))
            .flatten();
        self.focus.focus(window, cx);
        self.cancel_drag();
        self.skipped = 0;
        self.notice = None;
        if !matches!(
            a,
            Action::Connect
                | Action::Zoom(_)
                | Action::Fit
                | Action::Reset
                | Action::Theme
                | Action::Grid
                | Action::Labels
                | Action::Links
        ) {
            self.connect = None;
        }
        if !self.explorer.selection.is_empty()
            && matches!(
                a,
                Action::Connect
                    | Action::Ink(_)
                    | Action::NewCanvas
                    | Action::NewQuick
                    | Action::NewData(_)
                    | Action::NewNote
                    | Action::DraftNote
                    | Action::Edit(Edit::NewFolder)
            )
        {
            self.clear_selection();
        }
        match a {
            Action::Connect => self.begin_connection(window, cx),
            Action::LockNote => self.lock_note(cx),
            Action::AddFiles => {
                self.catalog_action(
                    library_ui::Command::Import(import_ui::Action::Open),
                    window,
                    cx,
                );
                self.catalog_action(
                    library_ui::Command::Import(import_ui::Action::Pick(None)),
                    window,
                    cx,
                );
            }
            Action::DraftNote => self.catalog_action(library_ui::Command::Note, window, cx),
            Action::NewCanvas => self.create_canvas(cx),
            Action::NewQuick => self.create_quick(cx),
            Action::NewData(lang) => self.create_data(lang, cx),
            Action::NewNote => self.create_text_note(String::new(), String::new(), cx),
            Action::DeleteNotes => self.ask_delete_notes(false, window, cx),
            Action::RemoveFrame => {
                self.edit(Edit::Separate, window);
                if self.notice.is_none() {
                    self.scene_mut().select_all(false);
                    self.notice = Some("Рамка убрана. Заметки остались на карте");
                }
            }
            Action::SessionMenu => {
                self.io.error = None;
                self.open_catalog(cx);
                self.library.return_focus = menu_return.map(|f| f.downgrade());
                self.archive.open = false;
            }
            Action::Ink(a) => self.handle_ink_action(a, window, cx),
            Action::Browse(b) => self.browse(b, window, cx),
            Action::Edit(Edit::NewFolder) => self.begin_name(None, window, cx),
            Action::Edit(Edit::NewGrid) => self.grid_settings(None, None, window, cx),
            Action::Edit(Edit::ResizeGrid) => {
                if let Some(id) = self.selected_grid {
                    self.grid_settings(Some(id), None, window, cx);
                }
            }
            Action::Edit(edit) => self.edit(edit, window),
            Action::Undo(redo) if self.idx >= FOLDERS => self.map_history(redo, window, cx),
            Action::SkipStaleUndo(conflict) => {
                if self.idx >= FOLDERS && self.board.skip_stale_undo(conflict) {
                    self.notice = Some("Действие пропущено");
                }
            }
            Action::ReleaseSeats if self.idx >= FOLDERS => {
                let ids: Vec<_> = self
                    .scene()
                    .nodes
                    .iter()
                    .filter(|n| n.selected)
                    .map(|n| n.id.clone())
                    .collect();
                self.apply_pins(&ids, None, window, cx);
            }
            Action::Automatic | Action::Pin if self.idx >= FOLDERS => {
                if matches!(a, Action::Automatic) {
                    self.finish_board();
                    self.maps[self.idx]
                        .scene
                        .restore_automatic(!self.free_layout);
                }
                self.board.auto_or_pin(
                    &mut self.maps[FOLDERS..],
                    self.idx - FOLDERS,
                    matches!(a, Action::Pin),
                );
                if matches!(a, Action::Automatic) {
                    self.free_layout = !self.scene().automatic();
                    // Apply the rule to both the floating folder and its
                    // backdrop, without running a simulation off screen.
                    for map in &mut self.maps[FOLDERS..] {
                        map.scene.restore_automatic(!self.free_layout);
                    }
                } else {
                    self.refresh_collection();
                    self.search.invalidate_map();
                }
                self.last_frame = None;
            }
            Action::Grids => self.show_grids(),
            Action::OpenFile => self.choose_workspace(cx),
            Action::ProtectNote => self.ask_protect(window, cx),
            Action::LibraryPassword(remove) => self.library_password(remove, window, cx),
            Action::SaveFile => self.save_file(false, cx),
            Action::CopyFile => self.choose_copy(window, cx),
            Action::RenameNote | Action::UnlockNote => {
                self.ask_note(matches!(a, Action::UnlockNote), window, cx)
            }
            Action::DialogOk | Action::DialogCancel | Action::Discard => return,
            Action::Versions => self.toggle_versions(cx),
            Action::Export(i) => self.export_file(i, cx),
            Action::Wider => self.reader.large = !self.reader.large,
            Action::ActualSize => self.reader.actual = !self.reader.actual,
            Action::NewTrack | Action::AppendStage | Action::NameGrid => {
                self.stage_toolbar(a, window, cx)
            }
            Action::Scene(i) => {
                if i == FOLDERS {
                    self.switch_workspace(false);
                }
                self.trail.clear();
                self.navigate(i, None);
            }
            Action::Arrange(mode) => self.arrange_current_folder(mode, window),
            Action::EnterFolder(i) => {
                let floating = self.idx == FOLDERS || self.explorer.pane.open;
                self.trail.push((self.idx, None));
                self.navigate_in(i, None, floating);
                self.prepare_open_folder(window);
            }
            Action::Back => {
                if let Some((i, preview)) = self.trail.pop() {
                    self.navigate_in(i, preview, self.explorer.pane.open)
                }
            }
            Action::Follow(i, n) => {
                self.trail.push((self.idx, self.preview));
                self.navigate_in(i, Some(n), self.explorer.pane.open);
                if !self.seen[i] {
                    let view = self.extent(window);
                    self.maps[i].fit_initial(view);
                    self.seen[i] = true;
                }
                let half = self.extent(window) * 0.5;
                let preview_on_map = self.library.profile.is_none();
                let s = self.scene_mut();
                let screen = s.camera.screen(s.nodes[n].pos);
                if preview_on_map
                    && (screen.x.abs() > half.x - 60.
                        || screen.x > half.x - 395.
                        || screen.y.abs() > half.y - 70.)
                {
                    s.camera.center = s.nodes[n].pos + p(165. / s.camera.zoom, 0.);
                }
                s.select_all(false);
                s.nodes[n].selected = true;
                self.maps[self.idx].selected_ink.clear();
                board::expand_selection(&mut self.maps[self.idx]);
            }
            Action::Automatic => {
                if self.maps[self.idx].markers.is_empty() {
                    let next = !self.scene().automatic();
                    self.scene_mut().set_automatic(next);
                    self.last_frame = None;
                }
            }
            Action::ReleaseSeats => {}
            Action::Pin => self.scene_mut().toggle_pins(),
            Action::Hand(hand) => {
                self.hand = hand;
                self.drawing.close();
            }
            Action::Undo(redo) => {
                self.skipped = self.scene_mut().history(redo).skipped;
            }
            Action::Zoom(z) => {
                let before = self.scene().camera;
                if self.free_folder_map() {
                    self.scene_mut()
                        .camera
                        .pinch(Pos::default(), Pos::default(), z, 0.08..=4.);
                } else {
                    self.scene_mut().camera.zoom_at(Pos::default(), z);
                }
                self.record_zoom(before, true);
                self.explorer.reading.zoom(None);
            }
            Action::ReadOnZoom => {
                self.read_on_zoom = !self.read_on_zoom;
                self.explorer.reading.reset();
            }
            Action::Reset => self.scene_mut().camera.zoom = 1.,
            Action::Fit => {
                let size = self.extent(window);
                self.maps[self.idx].fit(size);
                if self.free_folder_map() {
                    let camera = &mut self.scene_mut().camera;
                    camera.zoom = camera.zoom.clamp(0.08, 4.);
                }
            }
            Action::Grid => self.grid = !self.grid,
            Action::Links => {
                if !self.free_layout || self.idx < FOLDERS {
                    self.links = !self.links;
                }
            }
            Action::Labels => {
                self.labels = !self.labels;
                *self.label_hits.borrow_mut() = LabelHits::default()
            }
            Action::Theme => self.set_theme(Some(!self.dark(window)), cx),
            Action::Close => {
                if !self.return_to_tasks(window, cx) {
                    self.transition.back();
                    self.preview = None;
                }
            }
        }
        cx.notify()
    }
    pub(crate) fn navigate(&mut self, i: usize, preview: Option<usize>) {
        self.navigate_in(i, preview, false);
    }
    pub(crate) fn navigate_in(&mut self, i: usize, preview: Option<usize>, floating: bool) {
        self.set_view(i, preview, floating);
        self.sync_explorer(true);
    }

    pub(crate) fn set_view(&mut self, i: usize, preview: Option<usize>, floating: bool) {
        self.cancel_folder_import();
        self.cancel_ai();
        self.folder_cursor = None;
        self.transition.clear();
        self.clear_routes();
        self.explorer.reading.reset();
        self.explorer.look.clear();
        self.clear_selection();
        self.explorer.pane.open =
            floating && i > FOLDERS && !self.explorer.tabs.contains(&Tab::Folder(i - FOLDERS));
        self.connect = None;
        self.links_panel = false;
        self.finish_board();
        self.drawing.close();
        self.selected_grid = None;
        self.scene_mut().finish_layout();
        self.last_frame = None;
        self.idx = i;
        if i >= FOLDERS && self.io.store.is_some() {
            self.maps[i].scene.restore_automatic(!self.free_layout);
        }
        self.stage_popup = None;
        self.assignment = None;
        self.grid_hover = None;
        self.preview = preview;
        *self.label_hits.borrow_mut() = LabelHits::default();
    }
}
