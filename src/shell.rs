//! Composition of the desktop window. Input routing, feedback and each
//! workspace surface have separate modules so inactive panels stay lazy.
use super::*;

mod commands;
mod feedback;
mod keyboard;
mod keyboard_menu;
pub(crate) use keyboard_menu::KeyboardMenu;
mod pointer;
mod preview;
mod standalone;
mod surface;

/// One snapshot for the current map frame. A selected drawing counts as
/// an item but must never trigger the actions for a single note.
#[derive(Clone, Copy, Default)]
pub(crate) struct MapSelection {
    pub(crate) total: usize,
    pub(crate) only_note: Option<usize>,
}
impl MapSelection {
    fn from_map(map: &FolderMap) -> Self {
        let mut selected = map
            .scene
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| n.selected.then_some(i));
        let first = selected.next();
        let total = map.selected_ink.len() + usize::from(first.is_some()) + selected.count();
        Self {
            total,
            only_note: first.filter(|_| total == 1),
        }
    }
}

#[derive(Default)]
pub(super) struct ZoomFrame {
    pending: Option<(usize, videron_map::Camera, bool)>,
    pub(super) closer: bool,
}

impl MapView {
    pub(super) fn record_zoom(&mut self, before: videron_map::Camera, stationary: bool) {
        let camera = self.scene().camera;
        if camera.zoom != before.zoom {
            self.zoom_frame.pending =
                Some((self.idx, camera, stationary && camera.zoom > before.zoom));
        }
    }

    // Let each new zoom reach the screen before taking another physics step.
    // The first input-free frame restores exact geometry and restarts the
    // simulation without charging it for the time spent zooming.
    pub(super) fn advance_layout(&mut self, visible: bool) -> bool {
        let zoom = self
            .zoom_frame
            .pending
            .take()
            .filter(|&(page, camera, _)| page == self.idx && camera == self.scene().camera);
        self.zoom_frame.closer = zoom.is_some_and(|(_, _, closer)| closer);
        if zoom.is_some() || !visible || !self.scene().settling() {
            self.last_frame = None;
            return zoom.is_some() && visible;
        }
        let now = Instant::now();
        let delta = self
            .last_frame
            .replace(now)
            .map_or(1. / 60., |t| now.duration_since(t).as_secs_f32());
        let running = self.scene_mut().tick(delta);
        if !running {
            self.last_frame = None;
        }
        running
    }
}

impl Render for MapView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.library.language.bind();
        #[cfg(target_os = "macos")]
        if w.is_window_active() {
            crate::mac_menu::refresh(&self.library.language, cx);
        }
        self.refresh_file_drop(w, cx);
        self.refresh_pair(w);
        self.normalize_folder_cursor(w);
        if let Some(options) = self.initial_display.take() {
            display::Display::install(options, w, cx);
        }
        for time in [&mut self.library.reveal, &mut self.library.opened] {
            time.take_if(|start| start.elapsed() >= std::time::Duration::from_millis(120));
        }
        if (self.library.reveal.is_some() || self.library.opened.is_some())
            && self.reduced_motion(cx)
        {
            self.library.reveal = None;
            self.library.opened = None;
        }
        self.reconcile_mcp(cx);
        self.pen.clear_clip();
        self.frames += 1;
        self.explorer.tile_previews.begin_frame(cx);
        self.display.dark.set(self.dark(w));
        let pal = if self.dark(w) { DARK } else { LIGHT };
        if session::pending(cx) || self.shielded() || self.io.store.is_none() {
            self.focus_mode = Default::default();
        }
        if session::pending(cx) {
            self.explorer.look.clear();
            self.clear_routes();
            self.metrics = Default::default();
            self.transition.clear();
            self.explorer.reading.reset();
            return div().size_full().bg(rgb(pal.bg)).into_any_element();
        }
        if self.shielded() {
            self.explorer.look.clear();
            self.clear_routes();
            self.metrics = Default::default();
            self.transition.clear();
            self.explorer.reading.reset();
            self.sync_access(w, cx);
            return div()
                .id("shield")
                .relative()
                .size_full()
                .flex()
                .justify_center()
                .items_center()
                .font_family(ui_font())
                .text_size(px(13.))
                .text_color(rgb(pal.text))
                .bg(rgb(pal.bg))
                .track_focus(&self.focus)
                .capture_key_down(|_, w, cx| session::input(w, cx))
                .on_key_down(cx.listener(Self::key))
                .child(session::pointer_monitor(&self.explorer.look))
                .child(self.lock_screen(w, pal, cx))
                .when(self.io.blocked() && !self.access.writing, |r| {
                    r.child(self.io_panel(w, pal, cx))
                })
                .into_any_element();
        }
        if self.imported && self.io.store.is_none() && self.archive.version.is_none() {
            self.sync_access(w, cx);
            return self.library_landing(w, pal, cx);
        }
        self.expire_notes(w, cx);
        self.sync_picker(cx);
        self.sync_access(w, cx);
        self.sync_quick(w, cx);
        if !self.io.opening_locked_note() {
            self.sync_note_tabs();
        }
        self.sync_map_search(w, cx);
        if !self.can_return_search() {
            self.search_return = Default::default();
        }
        self.tasks.clear_stale_target(
            self.preview
                .and_then(|i| self.maps[self.idx].scene.nodes.get(i))
                .map(|n| n.id.as_str()),
        );
        self.sync_editor(w, pal, cx);
        if self.editors.current.is_none() || self.archive.version.is_some() {
            self.focus_mode = Default::default();
        }
        self.sync_idea(cx);
        self.sync_metrics();
        if self.editors.current.is_none() {
            self.sync_reader(cx);
        }
        self.sync_color(cx);
        self.scroll_tabs_during_drag(w);
        let view = self.extent(w);
        self.pan_stages(view, w);
        self.sync_tiles();
        if !self.show_tiles() && !self.seen[self.idx] && view.y > 0. {
            if self.idx >= FOLDERS {
                self.maps[self.idx].fit_initial(view);
            } else {
                self.maps[self.idx].fit(view);
            }
            self.seen[self.idx] = true;
        }
        self.sync_routes(w, cx);
        let effect = self.transition_frame(w, cx);
        self.observe_views(cx);
        let visible = !self.show_tiles() && w.is_visible() && !self.io.blocked();
        if self.advance_layout(visible) {
            w.request_animation_frame()
        }
        if self.idx >= FOLDERS && !self.scene().settling() {
            self.finish_board();
        }
        self.sync_autosave(w, cx);
        for f in self
            .library
            .name
            .iter()
            .chain(self.library.body.iter())
            .chain(self.library.passwords.iter().flatten())
            .chain(self.library.move_password.iter())
            .chain(self.library.server.password.iter())
        {
            let dark = self.dark(w);
            if f.read(cx).dark != dark {
                f.update(cx, |input, cx| {
                    input.dark = dark;
                    cx.notify();
                });
            }
        }
        let classic = self.library.profile.is_some();
        let stale_undo = self.update_notice(classic, cx);
        let selection = if (self.editors.current.is_none() || effect.opening)
            && !self.listing()
            && !self.show_tiles()
        {
            MapSelection::from_map(&self.maps[self.idx])
        } else {
            MapSelection::default()
        };
        self.note_dock = self.note_actions(selection, view.x);
        self.sync_reading(w, cx);
        let body = self.workspace_body(w, view, selection, effect, pal, cx);
        div()
            .id("map")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(ui_font())
            .text_size(px(12.))
            .text_color(rgb(pal.text))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                session::input(w, cx);
                // Leave the native IME in charge on both the capture and
                // bubble passes, including navigation in its candidate list.
                if shortcuts::prefers_text(e) || shortcuts::composing(w) {
                    return;
                }
                if e.is_held
                    && (e.keystroke.key == "escape" || e.keystroke.key == "enter" && v.io.blocked())
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if v.io.blocked() {
                    return;
                }
                if v.access.menu && v.extension_key(e, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if v.explorer.ancestors.is_some() && !v.io.blocked() && !v.access.menu {
                    v.ancestor_key(e, w, cx);
                    return;
                }
                if e.keystroke.key != "space" {
                    v.explorer.look.cancel_tap();
                }
                if v.explorer.look.open() && !v.io.blocked() && !v.access.menu {
                    v.look_key(e, w, cx);
                    return;
                }
                // Let macOS text fields handle word movement before history
                // navigation. An open matches list still owns its paging keys.
                if crate::ink_text::owns_word_motion(&e.keystroke, w)
                    && (!v.search.occurrences_open() || e.keystroke.modifiers.shift)
                {
                    return;
                }
                if v.search.open
                    && e.keystroke.modifiers.alt
                    && matches!(
                        e.keystroke.key.as_str(),
                        "left" | "right" | "up" | "down" | "home" | "end"
                    )
                {
                    v.search_key(&e.keystroke, w, cx);
                    return;
                }
                if v.quick.showing() {
                    v.quick_key(e, w, cx);
                    return;
                }
                if v.location_key(e, w, cx) || v.capture_settings_key(e, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                } else if !v.metrics.open() && v.destinations().is_none() {
                    v.capture_tab_key(e, w, cx);
                }
            }))
            .capture_any_mouse_down(cx.listener(|v, e: &MouseDownEvent, w, cx| {
                // A list row opens its editor on the first click. The rest of
                // that multi-click must not operate controls that just appeared
                // under the pointer. Double-clicks within one editor still select words.
                if e.button == MouseButton::Left {
                    let editor = v.editors.current.as_ref().map(|e| e.entity_id());
                    if e.click_count <= 1 {
                        v.editors.click_origin = editor;
                    } else if editor.is_some() && editor != v.editors.click_origin {
                        w.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                }
                if v.folder_cursor.take().is_some() {
                    cx.notify();
                }
                v.explorer.look.cancel_tap();
                v.explorer.tree_pointer = None;
                if v.explorer.hover.take().is_some() {
                    cx.notify();
                }
                v.explorer.look.keyboard_at = None;
                if !v.access.menu && !v.io.blocked() && v.explorer.tree_cursor.take().is_some() {
                    cx.notify();
                }
                v.tool_cursor = None;
                v.transition.interrupt(cx)
            }))
            .capture_pinch(cx.listener(|v, _, _, cx| {
                v.explorer.look.cancel_tap();
                v.transition.interrupt(cx)
            }))
            .child(session::pointer_monitor(&self.explorer.look))
            .when(self.tracking_workspace_drag(cx), |r| {
                r.child(Self::outside_drag(cx))
            })
            .on_drag_move(cx.listener(Self::move_workspace_file))
            .on_drop(cx.listener(Self::drop_workspace_file))
            .on_key_down(cx.listener(Self::key))
            .capture_key_up(cx.listener(Self::release_look))
            .on_mouse_move(cx.listener(Self::motion))
            .on_mouse_exit(cx.listener(|v, _, w, cx| {
                v.focus_hover(f32::INFINITY, w, cx);
                v.cancel_tab_copy(cx);
                v.explorer.stop_tree_drag();
                v.explorer.look.cancel_tap();
                if !v.explorer.routes.playing() && v.explorer.reading.reset() {
                    cx.notify();
                }
                if v.grid_hover.take().is_some() {
                    cx.notify();
                }
                if v.grid_drag.is_some() && !v.explorer.pane.open {
                    v.cancel_grid_drag();
                    cx.notify();
                }
                if v.explorer.pane.drag.take().is_some() {
                    cx.notify();
                }
                v.clear_hover(cx)
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::up))
            .map(|root| {
                let (canvas, under) = if let Some(ed) = &self.editors.current {
                    let backdrop = effect.opening.then(|| {
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(self.library_header(w, pal, cx))
                            .child(self.folder_surface(body, pal, w, cx))
                    });
                    let surface = self
                        .drawing_surface(pal, cx)
                        .unwrap_or_else(|| ed.clone().into_any_element());
                    (surface, backdrop)
                } else {
                    (
                        self.folder_surface(body, pal, w, cx).into_any_element(),
                        None,
                    )
                };
                if classic && self.focus_mode.active {
                    root.child(self.focus_surface(canvas, w, pal, cx))
                } else if classic {
                    root.when(self.tab_height() > 0., |r| {
                        r.child(self.tabs_row(w, pal, cx))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .when(self.sidebar(w) > 0., |row| {
                                row.child(self.library_sidebar(w, pal, cx))
                            })
                            .child(
                                effect.cover(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .flex_1()
                                        .relative()
                                        .child(if let Some(e) = &self.editors.current {
                                            self.editor_header(e, pal, cx)
                                        } else {
                                            self.library_header(w, pal, cx)
                                        })
                                        .children(self.idea_panel(w, pal, cx))
                                        .child(
                                            div()
                                                .relative()
                                                .flex()
                                                .flex_1()
                                                .min_h_0()
                                                .opacity(
                                                    0.65 + 0.35
                                                        * library_panel::phase(
                                                            self.library.reveal,
                                                            0.12,
                                                            w,
                                                        ),
                                                )
                                                .child(canvas),
                                        )
                                        .when(
                                            self.links_panel && self.editors.current.is_some(),
                                            |d| d.child(self.editor_links(pal, cx)),
                                        ),
                                    under,
                                    self.map_size(w) + p(0., HEADER),
                                    pal,
                                ),
                            ),
                    )
                } else {
                    root.child(self.standalone_header(w, pal, cx))
                        .when(self.idx >= FOLDERS, |r| r.child(self.nav_bar(pal, cx)))
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_h_0()
                                .when(self.sidebar(w) > 0., |r| r.child(self.tree(pal, w, cx)))
                                .child(canvas),
                        )
                        .child(self.standalone_footer(w, pal, cx))
                }
            })
            .children(self.file_drop_frame(w, pal))
            .when(
                self.idx >= FOLDERS
                    && self.preview.is_none()
                    && !self.explorer.selection.is_empty()
                    && self.explorer.picker.is_none()
                    && !self.io.blocked()
                    && self.explorer.naming.is_none()
                    && !self.access.menu
                    && !self.tasks.open
                    && !self.search.open,
                |root| root.child(self.batch_bar(w, pal, cx)),
            )
            .when_some(
                self.preview
                    .filter(|_| self.editors.current.is_none() && !self.io.opening_locked_note()),
                |root, i| root.child(self.read_only_preview(i, w, pal, cx)),
            )
            .when(
                classic
                    && self.links_panel
                    && self.preview.is_some()
                    && self.editors.current.is_none(),
                |r| r.child(self.editor_links(pal, cx)),
            )
            .when(
                (classic || stale_undo.is_some())
                    && !self.access.menu
                    && !self.io.blocked()
                    && self.draft.is_none(),
                |root| {
                    let hint = self
                        .explorer
                        .transfer
                        .moving_block()
                        .then_some("Отпустите на вкладке или у линии   ·   Esc — отменить");
                    let error = self.io.shared.save_message(self.io.auto.error);
                    root.when_some(error.or(self.notice).or(hint), |r, msg| {
                        r.child(self.notice_panel(msg, stale_undo, w, pal, cx))
                    })
                },
            )
            .when(self.metrics.open(), |r| {
                r.child(self.metric_panel(w, pal, cx))
            })
            .when(self.note_style.is_some(), |r| {
                r.child(self.style_panel(w, pal, cx))
            })
            .when(self.color_edit.is_some(), |r| {
                r.child(self.color_panel(w, pal, cx))
            })
            .when(self.explorer.picker.is_some(), |r| {
                r.child(self.tab_picker(w, pal, cx))
            })
            .when(self.explorer.naming.is_some(), |r| {
                r.child(self.name_panel(pal, cx))
            })
            .when(
                self.assignment.is_some() || self.explorer.selection.choosing,
                |r| r.child(self.assignment_panel(w, pal, cx)),
            )
            .when_some(self.explorer.row_menu.as_ref(), |r, menu| {
                r.child(menu.panel(w, pal, cx))
            })
            .when_some(self.explorer.ancestors.as_ref(), |r, menu| {
                r.child(menu.panel(self.view_top(), w, pal, cx))
            })
            .when_some(self.stage_popup.as_ref(), |r, panel| {
                r.child(panel.render(self, w, pal, cx))
            })
            .when(self.archive.open, |r| {
                r.child(self.versions_panel(w, pal, cx))
            })
            .when(self.tasks.open, |r| r.child(self.task_menu(w, pal, cx)))
            .when_some(self.search_hint(pal), |r, hint| r.child(hint))
            .when(self.search.open, |r| r.child(self.search_menu(w, pal, cx)))
            .when(self.access.menu, |r| r.child(self.session_menu(w, pal, cx)))
            .when(self.io.blocked(), |r| {
                r.child(self.switch_progress(w, pal, cx))
            })
            .children(self.quick_overlay(w, pal, cx))
            .when(self.explorer.resizing.is_some(), |root| {
                // Keep the resize cursor across the full drag, including at the width limit.
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .cursor(CursorStyle::ResizeLeftRight),
                )
            })
            .children(self.look_panel(w, pal, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{FolderMap, MapSelection, Scene};

    #[test]
    fn only_a_single_note_enables_note_specific_tools() {
        let mut map = FolderMap {
            scene: Scene::stress(3),
            ..Default::default()
        };
        map.scene.select_all(false);
        let check = |m: &FolderMap, total, only| {
            let frame = MapSelection::from_map(m);
            assert_eq!(frame.total, total);
            assert_eq!(frame.only_note, only);
        };
        check(&map, 0, None);
        map.scene.nodes[2].selected = true;
        check(&map, 1, Some(2));
        map.selected_ink.insert(7);
        check(&map, 2, None);
        map.scene.nodes[2].selected = false;
        check(&map, 1, None);
        map.selected_ink.clear();
        map.scene.select_all(true);
        check(&map, 3, None);
    }
}
